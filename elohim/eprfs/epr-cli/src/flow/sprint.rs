//! A read of the checkout's declarations against the device's durable contribution history.
use super::{
    acceptance, arrival, misses, presence, reconciliation as rec, registers,
    station_crossing as crossing, station_order, stations, timing, FlowError, FlowResult,
};
use elohim_epr_rea::FlowRecord;
use serde_json::json;
use std::collections::BTreeMap;
use std::{
    path::{Path, PathBuf},
    process::ExitCode,
};

mod readings;
use readings::Readings;

const STATES: [&str; 4] = ["no claim", "claimed", "fulfilled", "accepted"];

/// The ledger coverage view counts a shared station once, with the same
/// local evidence and lineage rules as the scoped sprint read.
pub(super) fn local_coverage(
    root: &Path,
    declared: &stations::Declared,
    records: &[(cid::Cid, FlowRecord)],
) -> BTreeMap<&'static str, usize> {
    let readings = Readings::new(root, records);
    let mut counts = BTreeMap::new();
    for station in &declared.stations {
        let state = readings.state(station);
        *counts.entry(device_state(&state)).or_default() += 1;
    }
    counts
}

pub(crate) fn device_state(local: &str) -> &'static str {
    let base = local.split(',').next().unwrap_or_default();
    STATES.into_iter().find(|s| *s == base).unwrap_or(STATES[0])
}

/// The household is a display projection. Never feed this result to action or waiting_on.
pub(crate) fn household_state(local: &str, contacts: &[&crossing::CrossedReading]) -> &'static str {
    let here = device_state(local);
    STATES
        .into_iter()
        .rev()
        .find(|&state| {
            state == here
                || contacts
                    .iter()
                    .any(|p| p.bound && p.recorded_state == Some(state))
        })
        .unwrap_or(STATES[0])
}

// A stale local record still contributes to the historical count. Only a
// delivery against the current wording can account for a checked box.
fn current_delivery(local: &str, contacts: &[&crossing::CrossedReading]) -> bool {
    matches!(local, "fulfilled" | "accepted")
        || contacts
            .iter()
            .any(|peer| peer.bound && matches!(peer.recorded_state, Some("fulfilled" | "accepted")))
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Counts {
    device_counts: BTreeMap<&'static str, usize>,
    household_counts: BTreeMap<&'static str, usize>,
    differ: Vec<String>,
}

impl Counts {
    fn new() -> Self {
        let zero = || STATES.map(|s| (s, 0)).into_iter().collect();
        Self {
            device_counts: zero(),
            household_counts: zero(),
            differ: vec![],
        }
    }

    fn add(&mut self, address: &str, device: &'static str, household: &'static str) {
        *self.device_counts.entry(device).or_default() += 1;
        *self.household_counts.entry(household).or_default() += 1;
        if device != household {
            self.differ.push(address.to_owned());
        }
    }

    fn print(&self, name: &str) {
        let show = |counts: &BTreeMap<&str, usize>| {
            STATES
                .iter()
                .rev()
                .map(|s| format!("{} {s}", counts[s]))
                .collect::<Vec<_>>()
                .join(" · ")
        };
        println!(
            "{name} · device {} · household {}",
            show(&self.device_counts),
            show(&self.household_counts)
        );
        if !self.differ.is_empty() {
            println!("  differ · {}", self.differ.join(", "));
        }
    }
}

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

// Use the declaration walk's classification. A plan can mix legacy declarations
// and references, and a repeated reference still names just one station.
struct Scope {
    path: String,
    members: std::collections::BTreeMap<String, Option<bool>>,
    issues: Vec<String>,
}

impl Scope {
    fn read(
        root: &Path,
        on: &str,
        declared: &stations::Declared,
        habits: &[registers::HabitEntry],
        include_legacy: bool,
    ) -> FlowResult<Self> {
        let root = root.canonicalize()?;
        let file = super::confine_under(&root, &root.join(on))?;
        let path = super::rel_to_root(&root, &file);
        let mut members = std::collections::BTreeMap::new();
        let mut issues = Vec::new();
        if let Some(h) = habits.iter().find(|h| h.source.as_deref() == Some(&path)) {
            issues.extend(
                declared
                    .files
                    .iter()
                    .filter(|f| f.atom == path)
                    .filter_map(|f| f.unreadable.clone()),
            );
            for s in &declared.stations {
                if s.habit == h.id {
                    members.insert(s.address.clone(), None);
                }
            }
        } else {
            if path.ends_with(".stations.md") {
                return Err(FlowError::InvalidArguments(
                    "use the habit atom beside the stations file".into(),
                ));
            }
            for s in declared.shown_at(&path) {
                members.insert(s.address.clone(), Some(s.ticked));
            }
            for line in declared.lines.iter().filter(|l| l.path == path) {
                if line.class == stations::LineClass::Reference {
                    if let Some(tick) = members.get_mut(&line.address) {
                        *tick = Some(line.ticked);
                    }
                    if let Some(reason) = &line.differs {
                        issues.push(format!("{}:{} {reason}", line.address, line.line));
                    }
                } else {
                    issues.push(format!("{}:{} {}", line.address, line.line, line.reading));
                }
            }
            issues.extend(
                declared
                    .unplaced_in(&path)
                    .map(|l| format!("line {}: {}", l.line, l.reason)),
            );
            issues.extend(
                declared
                    .collisions_in(&path)
                    .map(|c| format!("collision: {}", c.address)),
            );
            if include_legacy
                && members.is_empty()
                && issues.is_empty()
                && path.ends_with(".md")
                && [
                    "genesis/docs/superpowers/plans/",
                    "genesis/docs/superpowers/specs/",
                    "genesis/docs/plans/",
                ]
                .iter()
                .any(|prefix| path.starts_with(prefix))
            {
                issues.push(
                    "No station references found. Check legacy assertions in flow context.".into(),
                );
            }
            if members.is_empty() && issues.is_empty() {
                return Err(FlowError::InvalidArguments(format!(
                    "expected a declared habit atom or plan with stations: {path}"
                )));
            }
        }
        Ok(Self {
            path,
            members,
            issues,
        })
    }
}

pub(super) fn run(root: &Path, as_json: bool, on: Option<&str>) -> FlowResult<ExitCode> {
    run_view(root, as_json, on, None)
}

pub(super) fn run_view(
    root: &Path,
    as_json: bool,
    on: Option<&str>,
    page: Option<super::planning::Query>,
) -> FlowResult<ExitCode> {
    let _read = timing::read();
    let ledger = ledger_root(root)?;
    // These inputs are independent. In particular, the bounded berth query must
    // not add its timeout to the history walk on a busy device.
    let (declared, activity, ledger_read) = std::thread::scope(|threads| {
        let contacts = threads.spawn(|| {
            if page.is_some() {
                None
            } else {
                presence::activity()
            }
        });
        let raw = threads.spawn(|| presence::raw(&ledger, false));
        let declarations = stations::declared(root);
        (declarations, contacts.join().ok().flatten(), raw.join())
    });
    stations::require_complete(&declared)?;
    let habits = timing::time("habits", || registers::read_habits(root))?;
    let scope = on
        .map(|path| Scope::read(root, path, &declared, &habits, page.is_some()))
        .transpose()?;
    let mut skipped = 0usize;
    let (raw, end) = ledger_read
        .map_err(|_| FlowError::Unavailable("station ledger reader failed".into()))??;
    let mut peer_reviews = std::collections::BTreeMap::new();
    let (peers, reports) = crossing::sprint_reports(&ledger, &raw, &declared, &mut peer_reviews);
    let fresh = crossing::fresh_claims(&ledger, &peers, end, arrival::now());
    let meaning = scope
        .as_ref()
        .filter(|_| page.as_ref().is_some_and(|p| p.convergence))
        .and_then(|q| super::meaning::for_planning(root, &q.path, &ledger, &raw));
    let records = timing::time("ledger.local-records", || crossing::local_records(raw));
    // Gate draws and landing history are unrelated to a single plan or habit.
    let global_sprint = scope.is_none() && page.is_none();
    let requests = if global_sprint {
        timing::time("sprint.requests", || {
            misses::requests_with_reports(&ledger, &records, || reports)
        })
    } else {
        Vec::new()
    };
    let draws = if global_sprint {
        timing::time("sprint.draws", || {
            super::sprint_draws::summary(&ledger, &records)
        })
    } else {
        serde_json::Value::Null
    };
    #[cfg(feature = "peer")]
    let landings = if global_sprint {
        timing::time("sprint.landings", || {
            super::sprint_draws::landings(&records, &requests)
        })
    } else {
        Vec::new()
    };
    #[cfg(not(feature = "peer"))]
    let landings = json!([]);
    let mut total = Counts::new();
    let mut by_habit = BTreeMap::new();
    let notes = timing::time("sprint.notes", || {
        super::fulfill::StationNotes::new(&ledger, &records)
    });
    let presence::read::SprintPresence {
        here,
        offers,
        heads,
        warnings,
    } = presence::read::sprint_presence(&ledger);
    let plate = timing::time("sprint.plate", || super::scope::Plate::load(root));
    let mut rows = Vec::new();
    let mut highlights = Vec::new();
    let mut counts = std::collections::BTreeMap::new();
    let render = timing::leg("render");
    if !as_json && global_sprint {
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
    let readings = Readings::new(&ledger, &records);
    let inventory = (scope.is_none() && page.is_some())
        .then(|| super::planning::inventory_members(root, &declared));
    for s in &declared.stations {
        if scope
            .as_ref()
            .is_some_and(|q| !q.members.contains_key(&s.address))
        {
            continue;
        }
        let tick = if let Some(members) = &inventory {
            let Some(tick) = members.get(&s.address) else {
                continue;
            };
            Some(*tick)
        } else {
            scope.as_ref().and_then(|q| q.members[&s.address])
        };
        let claims = timing::time("sprint.stations.claims", || readings.claims(s));
        let contacts: Vec<_> = peers.iter().filter(|p| p.address == s.address).collect();
        let active = habits.iter().any(|h| h.id == s.habit && h.active);
        if global_sprint
            && !active
            && !matches!(
                s.habit.as_str(),
                "sprint-lands-each-closure-once"
                    | "push-gate-pays-once"
                    | "push-delivers-within-budget"
            )
            && claims.is_empty()
            && contacts.is_empty()
        {
            skipped += 1;
            continue;
        }
        let state = timing::time("sprint.stations.reading", || readings.state(s));
        let device = device_state(&state);
        let household = household_state(&state, &contacts);
        let unsupported_tick = tick == Some(true) && !current_delivery(&state, &contacts);
        total.add(&s.address, device, household);
        by_habit
            .entry(&s.habit)
            .or_insert_with(Counts::new)
            .add(&s.address, device, household);
        let why = notes.why(&s.intent);
        let subject = format!("station:{}", s.address);
        let intentions: Vec<_> = offers
            .iter()
            .filter(|o| o["subject"] == subject && o["currentView"] == true)
            .collect();
        let waiting = timing::time("sprint.stations.waiting-on", || {
            station_order::waiting_on(&declared, s, |p| readings.state(p))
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
        if page.is_some() {
            rows.push(
                json!({"address":s.address, "device":device, "household":household,
                "intent":s.intent,"state":state,"activeHabit":active,"specCid":s.declaration.as_ref().and_then(|d|d.spec_cid.as_deref()),
                "team": !intentions.is_empty() || fresh.contains(&s.address),
                "action":next, "waiting":waiting.len(), "unsupportedTick":unsupported_tick,
                "commitment":claims.last().map(|(id,_)|id.to_string())}),
            );
            continue;
        }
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
                readings.evidence(id, c)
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
            let title = if scope.is_some() {
                s.title.clone()
            } else {
                s.title
                    .split_whitespace()
                    .take(14)
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            let mut line = format!("[{next}] {} · {title}{owner}{wait}", s.address);
            line.push_str(&format!(" · device {device} · household {household}"));
            if state.contains("stale") || state.starts_with("discharged") {
                line.push_str(&format!(" ({state})"));
            }
            if let Some(ticked) = tick {
                line.push_str(if ticked { " [x]" } else { " [ ]" });
                if unsupported_tick {
                    line.push_str(" tick without current delivery");
                }
            }
            if let Some(reason) = why.line() {
                line.push_str(&format!("\n  {reason}"));
            }
            for offer in &intentions {
                line.push_str(&format!(
                    "\n  {} session {} intends this station",
                    offer["device"], offer["session"]
                ));
            }
            for p in &contacts {
                line.push_str(&format!(
                    "\n  store {} · {} · {}",
                    p.store,
                    if p.served_by.is_empty() {
                        format!("passed by {}", crossing::short_device(&p.device))
                    } else {
                        format!(
                            "served by {}",
                            p.served_by
                                .iter()
                                .map(|d| crossing::short_device(d))
                                .collect::<Vec<_>>()
                                .join(", ")
                        )
                    },
                    p.lines.join(", ")
                ));
            }
            highlights.push((priority, line));
        }
        rows.push(json!({
            "address": s.address, "tick": tick, "unsupportedTick": unsupported_tick, "deviceState": device, "householdState": household,
            "intentions": intentions, "why": why, "peerReviews": peer_reviews.get(&s.address),
            "title": s.title, "verify": s.declaration.as_ref().and_then(|d| d.verify.as_deref()),
            "path": s.path, "line": s.line, "activeHabit": active, "state": state,
            "action": next, "waitingOn": waiting, "contributions": history,
            "freshClaim": fresh.contains(&s.address), "peers": contacts
        }));
    }
    drop(stations_leg);
    let _render = timing::leg("render");
    let basis = "Sibling fulfilments and acceptances are as recorded there, checked there only. This device's notes only. Crossed record ages and records not yet folded are unknown.";
    if let Some(page) = page {
        let mut view = super::planning::View {
            meaning,
            rows,
            summary: json!({"observer":here,"device":total.device_counts,"household":total.household_counts,
                "differences":total.differ.len(),"peerHeads":heads.len(),
                "freshCompleteHeads":heads.values().filter(|h|h["fresh"]==true && h["incomplete"]==false && h["disclosure"]==true).count(),
                "basis":basis}),
            issues: scope.as_ref().map(|q| q.issues.clone()).unwrap_or_default(),
            peer_warnings: warnings,
        };
        if page.convergence {
            // Peer age changes on every read. Pin the actual disclosed heads and
            // freshness class, without copying peer identities into the roll-up.
            let pins: BTreeMap<_, _> = heads
                .iter()
                .map(|(device, h)| {
                    (
                        device,
                        (
                            &h["root"],
                            &h["foldedSeq"],
                            &h["fresh"],
                            &h["incomplete"],
                            &h["disclosure"],
                        ),
                    )
                })
                .collect();
            view.summary["peerBasisCid"] = json!(eprfs_core::BlobCid::compute_raw(
                &serde_json::to_vec(&pins)?
            )
            .as_cid()
            .to_string());
        }
        return match scope.as_ref() {
            Some(q) => {
                super::planning::render(root, &q.path, &declared, page, as_json, view, &records)
            }
            None => {
                // Use the same validator and prerequisite walk as a feature. This
                // pass needs no navigation links and runs once for the population.
                super::planning::relations::project(
                    root,
                    &declared,
                    &records,
                    &page,
                    &mut view.rows,
                    "",
                )?;
                super::planning::inventory_view(root, page.page, as_json, &declared, Some(&view))
            }
        };
    }
    if as_json {
        println!(
            "{}",
            json!({
                "version": "station-sprint@1", "basis": basis, "here": here, "heads": heads, "issues": warnings,
                "deviceCounts": total.device_counts, "householdCounts": total.household_counts,
                "differ": total.differ, "habits": by_habit, "scope": scope.as_ref().map(|q| &q.path),
                "scopeIssues": scope.as_ref().map(|q| &q.issues), "skipped": skipped,
                "root": root, "ledgerRoot": ledger, "counts": counts, "stations": rows,
                "verificationRequests": requests, "draws": draws, "landings": landings
            })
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
        if let Some(q) = &scope {
            println!("{} · {} stations · working tree", q.path, rows.len());
            println!("A plan tick [x] marks fulfilment. Acceptance is separate. Actions and prerequisites use this device’s records. A claim against other wording leaves that local action unchanged.");
            for issue in &q.issues {
                println!("  {issue}");
            }
        } else {
            println!("{skipped} skipped (inactive, no claim or contact)");
        }
        println!(
            "Here {} · evidence from {}",
            here.as_deref()
                .map(crossing::short_device)
                .unwrap_or_else(|| "unknown".into()),
            ledger.display()
        );
        println!("{basis}");
        total.print("All");
        for (habit, counts) in by_habit {
            counts.print(habit);
        }
        for (did, head) in heads {
            println!(
                "{} · head folded {}",
                crossing::short_device(&did),
                head["ageS"]
                    .as_u64()
                    .map_or_else(|| "at unknown time".into(), |s| format!("{s} s ago"))
            );
        }
        for warning in warnings {
            println!("{warning}");
        }
        let limit = if scope.is_some() {
            highlights.len()
        } else {
            16
        };
        if scope.is_none() {
            highlights.sort_by_key(|(rank, _)| *rank);
        }
        for (_, line) in highlights.iter().take(limit) {
            println!("{line}");
        }
        if highlights.len() > limit {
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
    fn stale_local_delivery_needs_a_current_bound_copy_to_support_a_tick() {
        let mut peer = super::crossing::CrossedReading {
            address: "tend/A".into(),
            device: "sibling".into(),
            served_by: vec![],
            recorded_state: Some("fulfilled"),
            lines: vec![],
            claimed: false,
            complete_claim: false,
            provider: None,
            bound: false,
            store: "store".into(),
        };
        for state in ["fulfilled", "accepted"] {
            let stale = format!("{state}, {}", super::rec::STALE_READING);
            assert_eq!(super::household_state(&stale, &[]), state);
            assert!(super::current_delivery(state, &[]));
            assert!(!super::current_delivery(&stale, &[]));
            peer.bound = false;
            assert!(!super::current_delivery(&stale, &[&peer]));
            peer.bound = true;
            assert!(super::current_delivery(&stale, &[&peer]));
        }
    }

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
