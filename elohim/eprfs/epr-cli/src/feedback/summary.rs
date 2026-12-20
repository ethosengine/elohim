//! FB-4a. Only explicitly declared steward summaries leave the private feedback
//! store. A folded report is historical evidence about one sibling, never a
//! local experience, a repair request or another independent principal.
use super::{load_policy, readings, spool, Result};
use crate::flow::{carry::DeviceFold, ledger_view, station_crossing};
use chrono::NaiveDate;
use cid::Cid;
use elohim_device_runtime::bin_store::{Registry, Store};
use elohim_epr_rea::{
    atom_cid,
    feedback::{Entry, Feedback},
    AgentRef, FlowEvent, FlowRecord, FlowStore, Magnitude, ReaVerb,
};
use eprfs_peer::CrossingAllowList;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

/// EPR owns the recorder-unavailable terms. Brit's ordinary command
/// declarations are device-only and never inherited by the steward.
pub(super) fn declaration(id: &str) -> Option<(&'static str, &'static str)> {
    spool::CAUSES
        .contains(&id.strip_prefix("epr/recorder-unavailable:")?)
        .then_some(("negative", "warn"))
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub(super) struct Summary {
    pub claim: String,
    pub emitter: String,
    pub polarity: String,
    pub severity: String,
    pub state: String,
    pub class: String,
    pub sessions: u64,
    pub first_day: NaiveDate,
    pub last_day: NaiveDate,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dropped: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
}

impl Summary {
    fn event(&self, revision: u64) -> Result<FlowEvent> {
        let emitter = self
            .emitter
            .strip_prefix("release:")
            .ok_or("unknown emitter")?
            .parse::<Cid>()?;
        if format!("release:{emitter}") != self.emitter
            || emitter.hash().size() != 32
            || !matches!(emitter.codec(), 0x55 | 0x71)
            || !matches!(emitter.hash().code(), 0x12 | 0x1e)
            || declaration(&self.claim) != Some((self.polarity.as_str(), self.severity.as_str()))
            || self.class != "real"
            || !matches!(
                self.state.as_str(),
                "open" | "cured" | "retired" | "reopened"
            )
            || self.dropped.is_some() != matches!(self.state.as_str(), "cured" | "retired")
            || self.bytes.is_some() != self.dropped.is_some()
            || self.first_day > self.last_day
            || self.sessions == 0
            || revision == 0
        {
            return Err("invalid feedback summary".into());
        }
        Ok(FlowEvent {
            action: ReaVerb::Cite,
            provider: AgentRef("agent:feedback".into()),
            receiver: AgentRef("agent:feedback".into()),
            resource: atom_cid(self)?,
            in_scope_of: emitter,
            quantity: Magnitude::Count {
                value: 1.,
                unit: "feedback-claim".into(),
            },
            process: None,
            fulfills: vec![],
            satisfies: vec![],
            occurred_at: format!("{}T00:00:00Z", self.last_day),
            classified_as: vec![
                "feedback:summary".into(),
                self.claim.clone(),
                "measure:feedback-claim@1".into(),
                format!("reason:{}", self.state),
                format!("revision:{revision}"),
                format!("summary:{}", serde_json::to_string(self)?),
            ],
        })
    }
}

fn decode(event: &FlowEvent) -> Result<(u64, Summary)> {
    let [_, _, _, _, revision, payload] = event.classified_as.as_slice() else {
        return Err("wrong slots".into());
    };
    if payload.len() > 1024 {
        return Err("oversize summary".into());
    }
    let revision = revision
        .strip_prefix("revision:")
        .ok_or("missing revision")?
        .parse()?;
    let summary: Summary =
        serde_json::from_str(payload.strip_prefix("summary:").ok_or("missing summary")?)?;
    // Rebuild every byte-bearing field, including actor, process, dates and
    // resource. No spare label or free-form diagnostic survives either end.
    if summary.event(revision)? != *event {
        return Err("noncanonical feedback event".into());
    }
    Ok((revision, summary))
}

pub(crate) fn validate(event: &FlowEvent) -> std::result::Result<(), String> {
    decode(event)
        .map(|_| ())
        .map_err(|_| "invalid feedback-claim@1".into())
}

fn collect(root: &Path) -> Result<(Vec<Summary>, Value)> {
    let store = Store::from_environment("brit", &Registry::discover()?)?;
    let (cid, path) = store.current_artifact()?;
    let record: Value = serde_json::from_slice(&std::fs::read(
        path.parent().ok_or("no release")?.join("record.json"),
    )?)?;
    if record["cid"] != cid || record["tool"] != "brit" {
        return Err("wrong Brit release".into());
    }
    let head = record["version"]
        .as_str()
        .and_then(|v| v.strip_prefix("brit "))
        .ok_or("unknown Brit version")?;
    let landed = record["landedAt"].as_str().ok_or("missing landing")?;
    let policy = load_policy(root)?;
    let mut entries = crate::flow::plane::open_feedback(root, policy.clone())?.read()?;
    let scan = spool::scan(&spool::dir(&|k| std::env::var_os(k)).ok_or("no spool")?)?;
    let mut known: BTreeSet<_> = entries.iter().map(|e| e.cid).collect();
    let release_id = format!("release:{cid}");
    let mut unknown = 0;
    for gap in &scan.gaps {
        if gap.emitter.as_ref() != Some(&release_id) {
            unknown += 1;
            continue;
        }
        let mut entry = Entry::new(policy.clone(), Feedback::Occurrence(spool::occurrence(gap)))?;
        entry.automatic = Some(true);
        if known.insert(entry.cid) {
            entries.push(entry)
        }
    }
    let reports = readings::summaries(&entries, &release_id, head, landed)?;
    Ok((
        reports,
        json!({"waiting":scan.gaps.len(),"unmatchedRelease":unknown,"skipped":scan.skipped,"bounded":scan.bounded||scan.unwalked}),
    ))
}

type Reports = BTreeMap<(String, String, String), (u64, Summary)>;

fn latest(events: impl Iterator<Item = FlowEvent>, allow: &CrossingAllowList) -> Reports {
    let mut reports = Reports::new();
    for mut event in events {
        if event.classified_as.first().map(String::as_str) != Some("feedback:summary") {
            continue;
        }
        let device = if let Some(via) = station_crossing::via(&event) {
            let did = via.to_owned();
            event.classified_as.pop();
            did
        } else {
            String::new()
        };
        if !allow.admits(&event) {
            continue;
        }
        let Ok((revision, row)) = decode(&event) else {
            continue;
        };
        let key = (device, row.claim.clone(), row.emitter.clone());
        if reports
            .get(&key)
            .is_none_or(|(previous, _)| *previous < revision)
        {
            reports.insert(key, (revision, row));
        }
    }
    reports
}

fn publish(root: &Path, policy: &Path, handle: &str) -> Result<()> {
    let config: Value = serde_json::from_slice(&std::fs::read(policy)?)?;
    let consent = config["berth"]["channel"]["feedbackStewards"]
        .as_array()
        .is_some_and(|names| names.iter().any(|name| name == handle));
    let allow = CrossingAllowList::from_policy(&config, &station_crossing::shape_registry())?;
    if !consent || !allow.shape_enabled("feedback-claim@1") {
        return Ok(());
    }
    let (reports, _) = collect(root)?;
    if reports.is_empty() {
        return Ok(());
    }
    let mut store = ledger_view::open_raw_for_crossing(root)?;
    let previous = latest(store.events()?.into_iter().map(|(_, e)| e), &allow);
    let mut batch = vec![];
    for row in reports {
        let prior = previous.get(&(String::new(), row.claim.clone(), row.emitter.clone()));
        if prior.is_some_and(|(_, r)| r == &row) {
            continue;
        }
        let revision = prior
            .map_or(0, |(n, _)| *n)
            .checked_add(1)
            .ok_or("revision exhausted")?;
        let event = row.event(revision)?;
        if allow.admits(&event) {
            batch.push(FlowRecord::Event(event))
        }
    }
    if !batch.is_empty() {
        store.append_batch(batch)?;
    }
    Ok(())
}

/// Run outside the exchange loop. No network call or live agent is needed.
pub(crate) async fn serve(root: std::path::PathBuf, policy: std::path::PathBuf, handle: String) {
    loop {
        let (r, p, h) = (root.clone(), policy.clone(), handle.clone());
        let result =
            tokio::task::spawn_blocking(move || publish(&r, &p, &h).map_err(|e| e.to_string()))
                .await;
        match result {
            Ok(Ok(())) => {}
            Ok(Err(error)) => eprintln!("epr peer: feedback unavailable: {error}"),
            Err(error) => eprintln!("epr peer: feedback task interrupted: {error}"),
        }
        tokio::time::sleep(std::time::Duration::from_secs(300)).await;
    }
}

pub(crate) fn report(root: &Path) -> Result<Value> {
    let fold = DeviceFold::read(root);
    let table = fold.heads.as_ref().ok_or("peer view unavailable")?;
    let policy = table.rules.as_ref().ok_or("no serving policy")?;
    let loaded =
        eprfs_peer::Rules::from_policy_file(&policy.policy, &station_crossing::shape_registry())?;
    if loaded.digest() != policy.digest || policy.pending.is_some() {
        return Err("peer policy change pending".into());
    }
    let place = table.store.as_ref().ok_or("no served store")?;
    if !place.log.is_file() {
        return Err("served flow log unavailable".into());
    }
    let allow = loaded.allow();
    let (local, spool) = match collect(&fold.root) {
        Ok((rows, scan)) => (json!(rows), scan),
        Err(e) => (Value::Null, json!({"unavailable":e.to_string()})),
    };
    let reports = latest(
        ledger_view::open_raw_for_crossing(&fold.root)?
            .events()?
            .into_iter()
            .map(|(_, e)| e),
        allow,
    );
    let now = chrono::Utc::now().timestamp_millis() as u64;
    let mut peers = vec![];
    let mut counts = BTreeMap::<String, (u64, u64)>::new();
    for (device, head) in &table.devices {
        if !fold.admits(device) || fold.me.as_ref() == Some(device) {
            continue;
        }
        let fresh = fold.station_head(device).is_some()
            && fold.freshness_s.is_some_and(|ttl| {
                now.checked_sub(head.folded_at)
                    .is_some_and(|age| age / 1000 <= ttl)
            });
        let rows: Vec<_> = reports
            .iter()
            .filter(|((did, _, _), _)| did == device)
            .map(|(_, (_, row))| row)
            .collect();
        let mut seen = BTreeSet::new();
        for row in &rows {
            if fresh && matches!(row.state.as_str(), "open" | "reopened") {
                let count = counts.entry(row.claim.clone()).or_default();
                if seen.insert(&row.claim) {
                    count.0 += 1
                }
                count.1 = count.1.saturating_add(row.sessions);
            }
        }
        peers.push(json!({"device":device,"head":head.seq,"freshCompleteFold":fresh,"lastReported":rows,"observed":!rows.is_empty()}));
    }
    let totals: Vec<_> = counts.into_iter().map(|(claim,(devices,sessions))| {
        json!({"claim": claim, "devices": devices, "sessions": sessions})
    }).collect();
    Ok(
        json!({"enabled":allow.shape_enabled("feedback-claim@1"),"local":local,"localSpool":spool,"peers":peers,"lastReportedOpen":totals}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row() -> Summary {
        Summary {
            claim: "epr/recorder-unavailable:refused".into(),
            emitter: format!("release:{}", atom_cid(&"fixture").unwrap()),
            polarity: "negative".into(),
            severity: "warn".into(),
            state: "open".into(),
            class: "real".into(),
            sessions: 2,
            dropped: None,
            bytes: None,
            first_day: "2026-12-05".parse().unwrap(),
            last_day: "2026-12-10".parse().unwrap(),
        }
    }

    #[test]
    fn closed_at_both_ends_and_never_forwarded() {
        let shapes = station_crossing::shape_registry();
        let policy = json!({"berth":{"channel":{"shaped":{"feedback-claim@1":{"shape":"feedback-claim@1","kinds":["open"]}}}}});
        let allow = CrossingAllowList::from_policy(&policy, &shapes).unwrap();
        let event = row().event(1).unwrap();
        assert!(allow.admits(&event));
        assert!(
            !CrossingAllowList::from_policy(&policy, &eprfs_peer::ShapeRegistry::none())
                .unwrap()
                .admits(&event)
        );
        assert!(!CrossingAllowList::new([("feedback-claim@1", ["open"])], &shapes).admits(&event));
        let mut bad = event.clone();
        bad.provider = AgentRef("human:matthew".into());
        assert!(!allow.admits(&bad));
        let mut bad = event.clone();
        bad.classified_as[5] = bad.classified_as[5].replace('{', r#"{"session":"private","#);
        assert!(!allow.admits(&bad));
        let mut bad = event.clone();
        bad.classified_as.push("via:one".into());
        assert!(!allow.admits(&bad));
        let mut newer = row();
        newer.sessions = 3;
        let mut update = newer.event(2).unwrap();
        update.classified_as.push("via:one".into());
        let reports = latest([update, bad.clone(), bad].into_iter(), &allow);
        assert_eq!(reports.len(), 1);
        assert_eq!(reports.values().next().unwrap().1, newer);
        assert!(station_crossing::local_records(vec![(
            atom_cid(&event).unwrap(),
            FlowRecord::Event(event)
        )])
        .is_empty());
    }

    #[test]
    fn rejects_open_fields_unknown_emitter_and_device_only_declarations() {
        for claim in [
            "brit/command:push",
            "epr/recorder-unavailable:private",
            "epr/recorder-unavailable:timeout extra",
        ] {
            let mut x = row();
            x.claim = claim.into();
            assert!(x.event(1).is_err());
        }
        let mut x = row();
        x.emitter = "unrecorded:fixture".into();
        assert!(x.event(1).is_err());
        let mut x = row();
        x.first_day = "2026-12-11".parse().unwrap();
        assert!(x.event(1).is_err());
    }
}
