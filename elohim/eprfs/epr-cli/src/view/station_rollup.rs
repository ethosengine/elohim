//! Display-only station readings over captured bytes. No path from a serve statement
//! or roster is opened here, and no envelope is passed to local reconciliation.
use super::readings::Inputs;
use crate::flow::{
    self,
    acceptance::EvidenceResources,
    reconciliation::Reconciliation,
    station_crossing as crossing,
    station_history::{FileState, History, Step},
};
use cid::Cid;
use elohim_epr_rea::FlowRecord;
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::Path};

/// Resolve a plan line against its habit's captured declaration, including the exact
/// wording used to bind the crossed claim. A snapshot supplies no earlier revisions.
pub(super) fn declarations(
    habits: &BTreeMap<String, flow::registers::HabitEntry>,
    bytes: &BTreeMap<String, Vec<u8>>,
    inputs: &mut Vec<String>,
) -> History {
    let mut history = History::none();
    for (atom, habit) in habits {
        let path = flow::station_check::sibling(atom, &format!("{}.stations.md", habit.id));
        let Some(raw) = bytes.get(&path) else {
            continue;
        };
        inputs.push(path.clone());
        let text = std::str::from_utf8(raw)
            .map(str::to_string)
            .map_err(|e| e.to_string());
        let state = match flow::stations_file::load_from(Path::new(&path), text.clone(), true) {
            Ok(file) => FileState::Parsed(file),
            Err(errors) => FileState::Unreadable(errors),
        };
        history.habits.insert(
            habit.id.clone(),
            vec![Step {
                index: 0,
                path: Some(path),
                text: text.ok(),
                state,
            }],
        );
    }
    if !history.habits.is_empty() {
        history.timeline.push("captured".to_owned());
        history.cut_short = Some("Only the captured station declarations are available".into());
    }
    history
}

#[cfg(feature = "peer")]
fn admission(
    inputs: &Inputs<'_>,
    root: &Path,
    cache: &crossing::BindingCache,
) -> Option<eprfs_peer::Admission> {
    let roster = cache.roster.as_ref()?;
    let relative = if roster.is_absolute() {
        roster.strip_prefix(root).ok()?
    } else {
        roster
    };
    let path = relative.to_str()?;
    super::capture::relative(path).ok()?;
    if relative.extension()? != "jsonl" {
        return None;
    }
    let text = inputs.read_text(path).ok()?;
    let roster = elohim_epr_rea::Roster::from_jsonl(relative.file_stem()?.to_str()?, &text).ok()?;
    let rows: Vec<_> = roster.rows().iter().map(|(_, row)| row.clone()).collect();
    Some(eprfs_peer::Admission::from_roster(
        &rows,
        cache.chain_root.as_deref()?,
        &crate::peer::verifier(),
    ))
}

pub(super) fn contacts(
    inputs: &Inputs<'_>,
    root: &Path,
    declared: &flow::stations::Declared,
    envelopes: &[(Cid, FlowRecord)],
) -> Vec<crossing::CrossedReading> {
    if envelopes.is_empty() {
        return Vec::new();
    }
    let cache: crossing::BindingCache = inputs
        .read_text(crossing::BINDING_CACHE_REL)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    #[cfg(feature = "peer")]
    let admitted = admission(inputs, root, &cache);
    #[cfg(feature = "peer")]
    let admits = |device: &str| admitted.as_ref().is_some_and(|a| a.admits_device(device));
    #[cfg(not(feature = "peer"))]
    let admits = {
        let _ = root;
        |_: &str| false
    };
    let repository = inputs.repository_agent().ok();
    let wording = declared
        .stations
        .iter()
        .map(|s| (s.address.clone(), s.wording.clone()))
        .collect();
    crossing::readings_with(
        envelopes,
        &wording,
        &cache,
        &admits,
        repository.as_ref().map(|a| a.0.as_str()),
    )
}

pub(super) fn rows(
    reconciliation: &Reconciliation,
    contacts: &[crossing::CrossedReading],
) -> Vec<Value> {
    reconciliation
        .assertions
        .iter()
        .filter(|a| a.station.is_some() && !a.gone)
        .filter_map(|a| {
            let address = a.gap_id.as_deref()?;
            let local = a.authored_state.as_deref()?;
            let peers: Vec<_> = contacts.iter().filter(|p| p.address == address).collect();
            Some(json!({
                "address": address,
                "device": flow::sprint::device_state(local),
                "household": flow::sprint::household_state(local, &peers),
                "peers": peers,
            }))
        })
        .collect()
}
