//! A read of the checkout's declarations against the device's durable contribution history.
use super::{
    acceptance, arrival, misses, presence, reconciliation as rec, registers,
    station_crossing as crossing, station_order, stations, timing, FlowError, FlowResult,
};
use elohim_epr_rea::FlowRecord;
use serde_json::json;
use std::{
    path::{Path, PathBuf},
    process::ExitCode,
};

pub(super) fn ledger_root(root: &Path) -> FlowResult<PathBuf> {
    if !root.join(".git").is_file() {
        return Ok(root.to_owned());
    }
    let main = acceptance::linked_worktree_main(root).map_err(FlowError::Unavailable)?;
    Ok(main.unwrap_or_else(|| root.to_owned()))
}

fn action(state: &str, draft: bool, excluded: bool, waiting: bool, peer: bool) -> &'static str {
    match state {
        _ if draft => "uncommitted",
        _ if state.contains("stale") => "revalidate",
        "accepted" => "accepted",
        "fulfilled" => "review",
        _ if excluded => "held",
        _ if waiting => "blocked",
        _ if peer => "coordinate",
        "open" => "available",
        "claimed" => "claimed",
        _ => "inspect",
    }
}

pub(super) fn run(root: &Path, as_json: bool) -> FlowResult<ExitCode> {
    let _read = timing::read();
    let ledger = ledger_root(root)?;
    let declared = stations::declared(root);
    stations::require_complete(&declared)?;
    let habits = timing::time("habits", || registers::read_habits(root))?;
    let (raw, end) = presence::raw(&ledger, false)?;
    let mut peer_reviews = std::collections::BTreeMap::new();
    let (peers, reports) = crossing::sprint_reports(&ledger, &raw, &declared, &mut peer_reviews);
    let fresh = crossing::fresh_claims(&ledger, &peers, end, arrival::now());
    let records = timing::time("ledger.local-records", || crossing::local_records(raw));
    let requests = timing::time("sprint.requests", || {
        misses::requests_with_reports(&ledger, &records, || reports)
    });
    let draws = timing::time("sprint.draws", || {
        super::sprint_draws::summary(&ledger, &records)
    });
    #[cfg(feature = "peer")]
    let landings = timing::time("sprint.landings", || {
        super::sprint_draws::landings(&records, &requests)
    });
    #[cfg(not(feature = "peer"))]
    let landings = json!([]);
    let activity = presence::activity();
    let plate = timing::time("sprint.plate", || super::scope::Plate::load(root));
    let mut rows = Vec::new();
    let mut highlights = Vec::new();
    let mut counts = std::collections::BTreeMap::new();
    let render = timing::leg("render");
    if !as_json {
        println!(
            "Sprint · {} declarations · {} ledger",
            root.display(),
            ledger.display()
        );
        println!(
            "Gate seconds reused {} · {} verified installs ({} producer seconds) · {} artifact reads ({} producer seconds, null = unmeasured)",
            draws["gateSeconds"], draws["artifactInstalls"], draws["artifactSeconds"], draws["artifactReads"], draws["artifactReadProducerSeconds"]
        );
        println!(
            "{} verified sibling gate outputs in the fold · {} pending verification requests",
            draws["siblingGateOutputs"],
            requests.iter().filter(|r| r.pending).count()
        );
        for r in requests.iter().filter(|r| r.pending).take(5) {
            println!(
                "Verify {} {} · {} · {}",
                r.miss.project,
                r.miss.commit,
                r.miss.event,
                r.stations
                    .iter()
                    .map(|s| format!("{} ({})", s.address, s.commit_basis))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
    }
    drop(render);
    let stations_leg = timing::leg("sprint.stations");
    for s in &declared.stations {
        let links = stations::folded_intents(s);
        let claims: Vec<_> = timing::time("sprint.stations.claims", || {
            records
                .iter()
                .filter_map(|(id, r)| match r {
                    FlowRecord::Commitment(c)
                        if links.iter().any(|(i, _)| c.satisfies.contains(i)) =>
                    {
                        Some((id, c))
                    }
                    _ => None,
                })
                .collect()
        });
        let contacts: Vec<_> = peers.iter().filter(|p| p.address == s.address).collect();
        let active = habits.iter().any(|h| h.id == s.habit && h.active);
        if !active
            && !matches!(
                s.habit.as_str(),
                "sprint-lands-each-closure-once"
                    | "push-gate-pays-once"
                    | "push-delivers-within-budget"
            )
            && claims.is_empty()
            && contacts.is_empty()
        {
            continue;
        }
        let state = timing::time("sprint.stations.reading", || {
            rec::station_reading(ledger.as_path(), &records, s, &[])
        });
        let waiting = timing::time("sprint.stations.waiting-on", || {
            station_order::waiting_on(&declared, s, |p| {
                rec::station_reading(ledger.as_path(), &records, p, &[])
            })
            .map(|w| w.on())
            .unwrap_or_default()
        });
        let requirements = s.declaration.as_ref().map_or_else(
            || plate.doc_requires(&root.join(&s.path)),
            |d| d.file_requires_env.clone(),
        );
        let excluded = plate.excludes(&s.path, &s.requires_env, &requirements);
        let draft = s.declaration.as_ref().is_some_and(|d| d.uncommitted);
        let next = action(
            &state,
            draft,
            excluded,
            !waiting.is_empty(),
            contacts.iter().any(|p| p.bound),
        );
        *counts.entry(next).or_insert(0usize) += 1;
        let mut history = Vec::new();
        let mut owner = String::new();
        for (index, (id, c)) in claims.iter().enumerate() {
            let session = stations::slot(&c.resource_spec.classified_as, "session:");
            let current = index + 1 == claims.len();
            let status = if !current || !state.starts_with("claimed") {
                "historical"
            } else {
                activity.as_ref().map_or("unknown", |a| {
                    session
                        .and_then(|label| a.get(label))
                        .map_or("unobserved", String::as_str)
                })
            };
            let evidence = timing::time("sprint.stations.claim-evidence", || {
                rec::commitment_evidence(ledger.as_path(), id, c, &records, vec![])
            });
            if current {
                owner = format!(
                    " · {} ({status}) · {} fulfillment(s), {} review(s), {} acceptance record(s)",
                    session.unwrap_or(&c.provider.0),
                    evidence.fulfillments.len(),
                    evidence.technical_reviews.len(),
                    evidence.acceptance_records.len()
                );
            }
            history.push(json!({"provider":c.provider.0,"session":session,"activity":status,"latest":current,"evidence":evidence}));
        }
        if !as_json {
            let wait = if waiting.is_empty() {
                String::new()
            } else {
                format!(" · after {}", waiting.join(", "))
            };
            let priority = match next {
                _ if s.habit == "sprint-lands-each-closure-once"
                    && (s.name.starts_with("K7")
                        || s.name == "G1"
                        || s.name == "F4-ask-unattended") =>
                {
                    0
                }
                "claimed" | "review" | "revalidate" => 1,
                _ if fresh.contains(&s.address) => 2,
                "blocked" => 3,
                "available" => 4,
                _ => 5,
            };
            let mut line = format!(
                "[{next}] {} · {}{owner}{wait}",
                s.address,
                s.title
                    .split_whitespace()
                    .take(14)
                    .collect::<Vec<_>>()
                    .join(" ")
            );
            for p in &contacts {
                line.push_str(&format!(
                    "\n  {} · {}",
                    crossing::short_device(&p.device),
                    p.lines.join(", ")
                ));
            }
            highlights.push((priority, line));
        }
        rows.push(json!({"address":s.address,"peerReviews":peer_reviews.get(&s.address),"title":s.title,"verify":s.declaration.as_ref().and_then(|d|d.verify.as_deref()),"path":s.path,"line":s.line,"activeHabit":active,"state":state,"action":next,"waitingOn":waiting,"contributions":history,"freshClaim":fresh.contains(&s.address),"peers":contacts}));
    }
    drop(stations_leg);
    let _render = timing::leg("render");
    if as_json {
        println!(
            "{}",
            json!({"version":"station-sprint@1","root":root,"ledgerRoot":ledger,"counts":counts,"stations":rows,"verificationRequests":requests,"draws":draws,"landings":landings})
        );
    } else {
        println!(
            "{}",
            counts
                .iter()
                .map(|(k, v)| format!("{v} {k}"))
                .collect::<Vec<_>>()
                .join(" · ")
        );
        highlights.sort_by_key(|(rank, _)| *rank);
        for (_, line) in highlights.iter().take(16) {
            println!("{line}");
        }
        if highlights.len() > 16 {
            println!(
                "{} more · epr flow stations --sprint --json",
                highlights.len() - 16
            );
        }
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    #[test]
    fn remote_evidence_requires_coordination_and_never_grants_local_acceptance() {
        assert_eq!(
            super::action("open", false, false, false, true),
            "coordinate"
        );
        assert_eq!(super::action("open", false, false, true, false), "blocked");
        assert_eq!(
            super::action("fulfilled", false, false, false, true),
            "review"
        );
    }
}
