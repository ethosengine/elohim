//! An unsigned reading of the commitments fulfilled in a fetched landing range, for one intent or
//! (`--all`, the form a release reads) for every intent in the store.

#[cfg(test)]
mod tests;

use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    process::ExitCode,
};

use cid::Cid;
use elohim_epr_rea::{FlowEvent, FlowRecord, Magnitude, ReaVerb};
use serde::Serialize;

use super::{
    misses::{git_landing_status, one_slot, Landing, INTEGRATION_REFS},
    parse_global, station_check, FlowError, FlowResult,
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Entry<'a> {
    commitments: Vec<String>,
    /// The classification of each intent those commitments satisfy: which station or plan item.
    satisfies: BTreeSet<&'a [String]>,
    fulfilment: String,
    commits_in_range: BTreeSet<String>,
    status: Option<&'a str>,
    action: &'static str,
    resource: String,
    scope: String,
    process: Option<String>,
    quantity: &'a Magnitude,
    linked_uses: Vec<Draw<'a>>,
}

#[derive(Serialize)]
struct Draw<'a> {
    event: String,
    quantity: &'a Magnitude,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Changelog<'a> {
    /// Absent when the range was read for every intent.
    #[serde(skip_serializing_if = "Option::is_none")]
    intent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    classification: Option<&'a [String]>,
    base: String,
    tip: String,
    entries: Vec<Entry<'a>>,
    /// A fulfilment without a resolvable commit cannot be placed by its date.
    unplaced_fulfilments: BTreeSet<String>,
}

enum Placement {
    Within(String),
    Outside,
    Unknown,
}

fn place(root: &Path, name: &str, base: &str, tip: &str) -> Placement {
    if !(4..=64).contains(&name.len()) || !name.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Placement::Unknown;
    }
    let Ok(commit) = station_check::resolve(root, name) else {
        return Placement::Unknown;
    };
    match (
        git_landing_status(root, &commit, tip),
        git_landing_status(root, &commit, base),
    ) {
        (Landing::Landed, Landing::NotLanded) => Placement::Within(commit),
        (Landing::NotLanded, _) | (_, Landing::Landed) => Placement::Outside,
        _ => Placement::Unknown,
    }
}

fn project<'a>(
    records: &'a [(Cid, FlowRecord)],
    intent: Option<Cid>,
    base: String,
    tip: String,
    mut place_commit: impl FnMut(&str) -> Placement,
) -> FlowResult<Changelog<'a>> {
    let intents: BTreeMap<Cid, &[String]> = records
        .iter()
        .filter_map(|(cid, r)| match r {
            FlowRecord::Intent(i) if intent.is_none_or(|wanted| wanted == *cid) => {
                Some((*cid, i.resource_spec.classified_as.as_slice()))
            }
            _ => None,
        })
        .collect();
    let classification = match intent {
        Some(wanted) => Some(*intents.get(&wanted).ok_or_else(|| {
            FlowError::UnknownResource(format!("no intent {wanted} in this store"))
        })?),
        None => None,
    };
    let commitments: BTreeMap<Cid, BTreeSet<&[String]>> = records
        .iter()
        .filter_map(|(cid, r)| match r {
            FlowRecord::Commitment(c) => {
                let satisfied: BTreeSet<_> = c
                    .satisfies
                    .iter()
                    .filter_map(|i| intents.get(i).copied())
                    .collect();
                (!satisfied.is_empty()).then_some((*cid, satisfied))
            }
            _ => None,
        })
        .collect();
    let mut uses = BTreeMap::<Cid, BTreeMap<Cid, &FlowEvent>>::new();
    for (cid, record) in records {
        let FlowRecord::Event(event) = record else {
            continue;
        };
        if event.action == ReaVerb::Use {
            if let Some(produce) =
                one_slot(event, "env:produce=").and_then(|c| c.parse::<Cid>().ok())
            {
                uses.entry(produce).or_default().insert(*cid, event);
            }
        }
    }
    let mut entries = BTreeMap::new();
    let mut unplaced = BTreeSet::new();
    let mut placements = BTreeMap::new();
    for (cid, record) in records {
        let FlowRecord::Event(event) = record else {
            continue;
        };
        let fulfilled: BTreeSet<_> = event
            .fulfills
            .iter()
            .filter(|c| commitments.contains_key(*c))
            .copied()
            .collect();
        if fulfilled.is_empty() {
            continue;
        }
        let mut commits_in_range = BTreeSet::new();
        let mut names = event
            .classified_as
            .iter()
            .filter_map(|s| {
                s.strip_prefix("commit:")
                    .or_else(|| s.strip_prefix("env:commit="))
            })
            .peekable();
        if names.peek().is_none() {
            unplaced.insert(cid.to_string());
        }
        for name in names {
            match placements.entry(name).or_insert_with(|| place_commit(name)) {
                Placement::Outside => (),
                Placement::Within(commit) => {
                    commits_in_range.insert(commit.clone());
                }
                Placement::Unknown => {
                    unplaced.insert(cid.to_string());
                }
            }
        }
        if commits_in_range.is_empty() {
            continue;
        }
        let linked_uses = uses
            .get(cid)
            .into_iter()
            .flatten()
            .filter(|(_, draw)| event.action == ReaVerb::Produce && draw.resource == event.resource)
            .map(|(use_cid, draw)| Draw {
                event: use_cid.to_string(),
                quantity: &draw.quantity,
            })
            .collect();
        entries.insert(
            *cid,
            Entry {
                satisfies: fulfilled
                    .iter()
                    .filter_map(|c| commitments.get(c))
                    .flatten()
                    .copied()
                    .collect(),
                commitments: fulfilled.iter().map(ToString::to_string).collect(),
                fulfilment: cid.to_string(),
                commits_in_range,
                status: event
                    .classified_as
                    .first()
                    .and_then(|s| s.strip_prefix("report:")),
                action: event.action.as_action(),
                resource: event.resource.to_string(),
                scope: event.in_scope_of.to_string(),
                process: event.process.map(|p| p.to_string()),
                quantity: &event.quantity,
                linked_uses,
            },
        );
    }
    Ok(Changelog {
        intent: intent.map(|i| i.to_string()),
        classification,
        base,
        tip,
        entries: entries.into_values().collect(),
        unplaced_fulfilments: unplaced,
    })
}

pub(super) fn run(args: &[String]) -> FlowResult<ExitCode> {
    let (opts, rest) = parse_global(args)?;
    let [intent, range] = rest.as_slice() else {
        return Err(FlowError::InvalidArguments(
            "usage: epr flow changelog <intent-cid>|--all <base>..<tip> [--json] [--root DIR]"
                .into(),
        ));
    };
    let intent =
        if intent == "--all" {
            None
        } else {
            Some(intent.parse::<Cid>().map_err(|_| {
                FlowError::InvalidArguments("expected an intent CID, or --all".into())
            })?)
        };
    let (base, tip) = station_check::parse_range(range)?;
    let base = station_check::resolve(&opts.root, base)?;
    let tip = station_check::resolve(&opts.root, tip)?;
    if git_landing_status(&opts.root, &base, &tip) != Landing::Landed {
        return Err(FlowError::InvalidArguments(
            "the base must be a known ancestor of the tip".into(),
        ));
    }
    if !INTEGRATION_REFS
        .iter()
        .any(|r| git_landing_status(&opts.root, &tip, r) == Landing::Landed)
    {
        return Err(FlowError::Unavailable(
            "the tip is not known to have landed on fetched origin/dev or origin/main".into(),
        ));
    }
    let records = super::carry::fold_records(&opts.root)?;
    let report = project(&records, intent, base.clone(), tip.clone(), |name| {
        place(&opts.root, name, &base, &tip)
    })?;
    if opts.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!(
            "{} fulfilled event(s) in {}..{} for {}",
            report.entries.len(),
            base,
            tip,
            intent.map_or_else(|| "every intent".to_string(), |i| i.to_string())
        );
        for entry in &report.entries {
            println!(
                "  {} {} ({})",
                entry.status.unwrap_or(entry.action),
                entry.commitments.join(", "),
                entry.fulfilment
            );
            for classification in &entry.satisfies {
                println!("    satisfies {}", classification.join(" · "));
            }
            println!(
                "    commits {} · resource {} · quantity {}",
                entry
                    .commits_in_range
                    .iter()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", "),
                entry.resource,
                serde_json::to_string(entry.quantity)?
            );
            for draw in &entry.linked_uses {
                println!(
                    "    linked Use {} · quantity {}",
                    draw.event,
                    serde_json::to_string(draw.quantity)?
                );
            }
        }
        for event in &report.unplaced_fulfilments {
            println!("  unplaced fulfilment {event}");
        }
    }
    Ok(ExitCode::SUCCESS)
}
