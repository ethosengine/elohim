//! Acceptance-aware local projection. Historical production is evidence, never an
//! instruction to hide an assertion. This reader does not change REA stock discharge.
use std::collections::HashSet;
use std::path::Path;

use cid::Cid;
use elohim_epr_rea::{Commitment, FlowEvent, FlowRecord, Magnitude, ReaVerb};
use serde::Serialize;
use sha2::{Digest, Sha256};

use super::stations::{self, Declared, Station};
use super::{acceptance, Labels};

#[derive(Debug, Serialize)]
pub struct Reconciliation {
    pub version: &'static str,
    pub evaluator: serde_json::Value,
    pub scope_cid: String,
    pub record_set_fingerprint: String,
    pub assertions: Vec<Assertion>,
    pub historical_candidates: Vec<HistoricalCandidate>,
    /// Checkbox lines of this document that could not become stations (no name, or not exactly
    /// one habit). Reported by line; never minted (station-identity design §5).
    pub unplaced: Vec<stations::Unplaced>,
    /// Names this document declares that another line also declares under the same habit: neither
    /// line is a station, and both are named (§4).
    pub collisions: Vec<stations::Collision>,
    /// Why the repository's station declarations could not be read in full, when they could not.
    /// A station the read could not establish is not read, and no claim is attached to it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stations_unavailable: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Assertion {
    pub intent: Option<String>,
    /// The assertion's subject: a station's `<habit>/<name>` address, or the older slot-1 id.
    pub gap_id: Option<String>,
    /// For a station, its state computed from the ledger (`open`, `claimed`, `fulfilled`,
    /// `accepted`, or `discharged, unattributed`); for any other assertion, its slot-0 tag.
    pub authored_state: Option<String>,
    /// The declaring line, for a station.
    pub station: Option<StationLocation>,
    /// For a positional working item read against the declarations (§5): `unnamed`, with the hint
    /// that naming its line makes it a station, or why its named line is not one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub naming: Option<String>,
    pub issues: Vec<String>,
    pub commitments: Vec<CommitmentEvidence>,
    pub acceptance: String,
    pub remaining_action: String,
}

/// Where a station assertion is declared now.
#[derive(Debug, Serialize)]
pub struct StationLocation {
    pub habit: String,
    pub path: String,
    pub line: usize,
    pub title: String,
    /// The line's own `@requires:` capabilities, so a blocker joins on the declaration and is
    /// never lost to a renumbering.
    pub requires_env: Vec<String>,
    pub wording: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CommitmentEvidence {
    pub commitment: String,
    /// For a claim on a station: `ok` when its sealed `wording:` still matches the declaration's
    /// span, `stale` (re-verify) when it does not, `unsealed` when the claim carries none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wording: Option<String>,
    pub attribution: acceptance::AttributionEligibility,
    pub fulfillments: Vec<String>,
    pub technical_reviews: Vec<String>,
    pub acceptance_records: Vec<String>,
    pub unrecognized_records: Vec<String>,
    pub acceptance: String,
    /// `accepted (earlier wording)` on an acceptance older than its station's newest cycle: it is
    /// history, and the newer work decides the station's state (P2c ruling 4).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub history: Option<String>,
    pub issues: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct HistoricalCandidate {
    pub record: String,
    pub scope_cid: String,
    pub label: String,
    pub linkage: &'static str,
}

fn slot<'a>(event: &'a FlowEvent, prefix: &str) -> Option<&'a str> {
    acceptance::slot(event, prefix)
}

fn tag(event: &FlowEvent, value: &str) -> bool {
    event.classified_as.first().is_some_and(|s| s == value)
}

fn source_issues(
    root: &(impl acceptance::EvidenceResources + ?Sized),
    scope: &Cid,
    path: Option<&str>,
) -> Vec<String> {
    let Some(path) = path else {
        return vec![
            "current source unestablished: no resolvable source path or label for this scope"
                .into(),
        ];
    };
    let actual = root.read_text(path).ok().map(|text| super::body_cid(&text));
    if actual.as_ref() == Some(scope) {
        Vec::new()
    } else {
        vec![format!(
            "source missing or revised: {path}; historical scope requires revalidation"
        )]
    }
}

fn feedback_source_issues(
    root: &(impl acceptance::EvidenceResources + ?Sized),
    scope: &Cid,
) -> Vec<String> {
    let checked = root.feedback_entry(scope).and_then(|entry| {
        entry.verify()?;
        if entry.cid != *scope
            || !matches!(
                entry.record,
                elohim_epr_rea::feedback::Feedback::Occurrence(_)
            )
        {
            return Err(super::FlowError::Unavailable(
                "feedback source must be the exact retained occurrence".into(),
            ));
        }
        Ok(())
    });
    checked.err().map_or_else(Vec::new, |error| {
        vec![format!("current feedback source unestablished: {error}")]
    })
}

/// All decisions use this borrowed append-order snapshot. Labels supply candidate
/// discovery only; they never establish continuity between different content addresses.
pub fn reconcile(
    root: &Path,
    scope: &Cid,
    path: Option<&str>,
    records: &[(Cid, FlowRecord)],
) -> Reconciliation {
    let labels: Labels = std::fs::read_to_string(root.join(".eprfs/status/labels.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let declared = path.and_then(|rel| stations::declared_for(root, rel));
    reconcile_declared(
        root,
        scope,
        path,
        records,
        &labels,
        crate::govern::evaluator_identity(),
        declared.as_ref(),
    )
}

/// [`reconcile`] over declarations the caller already read, so one screen walks them once.
pub fn reconcile_at(
    root: &Path,
    scope: &Cid,
    path: Option<&str>,
    records: &[(Cid, FlowRecord)],
    declared: Option<&Declared>,
) -> Reconciliation {
    let labels: Labels = std::fs::read_to_string(root.join(".eprfs/status/labels.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    reconcile_declared(
        root,
        scope,
        path,
        records,
        &labels,
        crate::govern::evaluator_identity(),
        declared,
    )
}

/// Pure reading over an explicit record set, labels and supporting byte resources.
pub fn reconcile_with(
    root: &(impl acceptance::EvidenceResources + ?Sized),
    scope: &Cid,
    path: Option<&str>,
    records: &[(Cid, FlowRecord)],
    labels: &Labels,
    evaluator: serde_json::Value,
) -> Reconciliation {
    reconcile_declared(root, scope, path, records, labels, evaluator, None)
}

/// [`reconcile_with`], joined to the repository's station declarations (station-identity design
/// §5–§8). Each station declared in `path` is an assertion keyed on its computed intent, whether or
/// not that intent is stored yet; a station whose line is gone reads `undeclared`; every record
/// whose chain reaches a positional `gap:*` intent whose line, on that intent's own current body,
/// is now a placed station is history, never an assertion. Every other positional item (an unnamed line, a gap-items document) reads
/// exactly as before the design.
pub fn reconcile_declared(
    root: &(impl acceptance::EvidenceResources + ?Sized),
    scope: &Cid,
    path: Option<&str>,
    records: &[(Cid, FlowRecord)],
    labels: &Labels,
    evaluator: serde_json::Value,
    declared: Option<&Declared>,
) -> Reconciliation {
    // The existing proposal names its source kind. A label is discovery metadata, never
    // substitute authority for private occurrence bytes (or permission to read them in a view).
    let feedback_source = records.iter().any(|(_, record)| {
        matches!(record, FlowRecord::Intent(intent)
            if intent.in_scope_of == *scope
                && intent.resource_spec.classified_as.first().is_some_and(|tag| tag == "feedback:repair"))
    });
    let issues = if feedback_source {
        feedback_source_issues(root, scope)
    } else {
        source_issues(
            root,
            scope,
            path.or_else(|| {
                labels
                    .get(&scope.to_string())
                    .map(String::as_str)
                    .filter(|label| !label.starts_with("repo:"))
            }),
        )
    };
    let no_declarations = Declared::default();
    let legacy = stations::legacy_records(records, declared.unwrap_or(&no_declarations));
    let mut assertions = Vec::new();
    let mut linked = HashSet::new();
    // An incomplete declaration set is never read as complete (P2b ruling 1): a document the walk
    // could not read may collide with a line it did, so no station is read and no claim attached.
    let incomplete = declared.is_some_and(|d| d.read_issue.is_some());
    let declared_here: Vec<&Station> = match (declared, path) {
        (Some(declared), Some(rel)) if !incomplete => declared.in_path(rel).collect(),
        _ => Vec::new(),
    };
    for station in &declared_here {
        let Ok(id) = station.intent.parse::<Cid>() else {
            continue;
        };
        let mut commitments = Vec::new();
        let mut state_evidence = Vec::new();
        for (cid, record) in records {
            if let FlowRecord::Commitment(c) = record {
                if c.satisfies.contains(&id) {
                    linked.insert(*cid);
                    let mut own_issues = issues.clone();
                    let sealed =
                        stations::slot(&c.resource_spec.classified_as, stations::WORDING_SLOT);
                    let wording = match sealed {
                        None => "unsealed".to_string(),
                        Some(sealed) => match station.wording_verdict(sealed) {
                            super::edges::Verdict::Ok => "ok".to_string(),
                            _ => {
                                own_issues.push(format!(
                                    "wording stale: station `{}` changed since this claim was made \
                                     (sealed {sealed}, now {}); re-verify",
                                    station.address, station.wording
                                ));
                                "stale".to_string()
                            }
                        },
                    };
                    // Stale is a reading, never a filter (P2b ruling 7): the state is computed
                    // as if the wording still held, and the stale claim reads revalidation.
                    if wording == "stale" {
                        state_evidence.push(commitment_evidence(
                            root,
                            cid,
                            c,
                            records,
                            issues.clone(),
                        ));
                    }
                    let mut evidence = commitment_evidence(root, cid, c, records, own_issues);
                    if wording != "stale" {
                        state_evidence.push(evidence.clone());
                    }
                    evidence.wording = Some(wording);
                    commitments.push(evidence);
                }
            }
        }
        mark_earlier_acceptances(&mut commitments, &state_evidence, records);
        let state = station_state_of(root, &state_evidence, records);
        let state = if station_stale(records, station) {
            format!("{state}, {STALE_READING}")
        } else {
            state.to_string()
        };
        let mut row = assertion(
            Some(id.to_string()),
            &[state, station.address.clone()],
            commitments,
        );
        row.station = Some(StationLocation {
            habit: station.habit.clone(),
            path: station.path.clone(),
            line: station.line,
            title: station.title.clone(),
            requires_env: station.requires_env.clone(),
            wording: station.wording.clone(),
        });
        assertions.push(row);
    }
    for (id, record) in records {
        let FlowRecord::Intent(intent) = record else {
            continue;
        };
        if intent.in_scope_of != *scope || legacy.contains(id) {
            continue;
        }
        let mut commitments = Vec::new();
        for (cid, record) in records {
            if let FlowRecord::Commitment(c) = record {
                if c.satisfies.contains(id) {
                    linked.insert(*cid);
                    let mut own_issues = issues.clone();
                    if c.in_scope_of != *scope {
                        own_issues.push("commitment scope differs from intent scope".into());
                    }
                    commitments.push(commitment_evidence(root, cid, c, records, own_issues));
                }
            }
        }
        if stations::is_station_intent(intent) {
            if incomplete {
                continue;
            }
            // A stored station intent is read only while the one lookup declares it: a removed or
            // colliding station is history (`undeclared`), never an actionable assertion (§5).
            if let Some(declared) = declared {
                let declared_now = intent
                    .resource_spec
                    .classified_as
                    .get(1)
                    .is_some_and(|address| declared.find(address).is_some());
                if !declared_now {
                    continue;
                }
            }
            // A station intent read by its habit scope: its state is computed, never slot 0.
            let decided = commitments.clone();
            mark_earlier_acceptances(&mut commitments, &decided, records);
            let state = station_state_of(root, &commitments, records);
            let address = intent
                .resource_spec
                .classified_as
                .get(1)
                .cloned()
                .unwrap_or_default();
            assertions.push(assertion(
                Some(id.to_string()),
                &[state.to_string(), address],
                commitments,
            ));
        } else {
            let mut row = assertion(
                Some(id.to_string()),
                &intent.resource_spec.classified_as,
                commitments,
            );
            if let (Some(declared), true) = (declared, stations::is_positional_intent(intent)) {
                row.naming = intent
                    .resource_spec
                    .classified_as
                    .get(1)
                    .map(|gap| declared.naming_of(scope, gap));
            }
            assertions.push(row);
        }
    }
    for (cid, record) in records {
        if let FlowRecord::Commitment(c) = record {
            if c.in_scope_of == *scope
                && !linked.contains(cid)
                && !legacy.contains(cid)
                && !(incomplete && stations::station_join(records, c).is_station())
            {
                assertions.push(assertion(
                    None,
                    &c.resource_spec.classified_as,
                    vec![commitment_evidence(root, cid, c, records, issues.clone())],
                ));
            }
        }
    }
    if !issues.is_empty() {
        for assertion in &mut assertions {
            assertion.issues = issues.clone();
            if assertion.acceptance != "contested" {
                assertion.acceptance = "revalidation-required".into();
                assertion.remaining_action =
                    "inspect missing or revised source before continuing".into();
            }
        }
    }
    assertions.sort_by_key(|a| {
        (
            a.acceptance == "accepted",
            a.intent
                .clone()
                .unwrap_or_else(|| a.commitments[0].commitment.clone()),
        )
    });
    let mut historical_candidates = Vec::new();
    // Positional intents on this very version whose line is now a station are history (§8), and
    // so is every commitment whose `satisfies` names one, whatever its slot 1 holds and whichever
    // body it is scoped to: legacy is decided by links, never by slots (§7.3, P1d finding 7).
    let legacy_here: HashSet<Cid> = records
        .iter()
        .filter_map(|(cid, record)| match record {
            FlowRecord::Intent(i) if i.in_scope_of == *scope && legacy.contains(cid) => Some(*cid),
            _ => None,
        })
        .collect();
    for (cid, record) in records {
        let own_scope = match record {
            FlowRecord::Intent(i) if legacy_here.contains(cid) => i.in_scope_of,
            FlowRecord::Commitment(c)
                if legacy.contains(cid) && c.satisfies.iter().any(|i| legacy_here.contains(i)) =>
            {
                c.in_scope_of
            }
            _ => continue,
        };
        historical_candidates.push(HistoricalCandidate {
            record: cid.to_string(),
            scope_cid: own_scope.to_string(),
            label: path.unwrap_or_default().into(),
            linkage: "positional item whose line is now a named station; history, never a station",
        });
    }
    // The reports, verdicts and notes on those records are history with them (§7.3): the fold
    // follows `fulfills` and a note's target, so the reading lists what the fold reached.
    let mut listed: HashSet<Cid> = historical_candidates
        .iter()
        .filter_map(|c| c.record.parse::<Cid>().ok())
        .collect();
    loop {
        let mut grew = false;
        for (cid, record) in records {
            let FlowRecord::Event(e) = record else {
                continue;
            };
            if listed.contains(cid) || !legacy.contains(cid) {
                continue;
            }
            if e.fulfills.iter().any(|c| listed.contains(c)) || listed.contains(&e.resource) {
                listed.insert(*cid);
                historical_candidates.push(HistoricalCandidate {
                    record: cid.to_string(),
                    scope_cid: e.in_scope_of.to_string(),
                    label: path.unwrap_or_default().into(),
                    linkage: "report or note on a positional item whose line is now a named \
                              station; history, never a station",
                });
                grew = true;
            }
        }
        if !grew {
            break;
        }
    }
    // A station whose declaring line is gone (Q2): it stays in the ledger by its identity and reads
    // `undeclared`, naming the path from its newest claim's `declared-in:` slot.
    if let (Some(declared), Some(rel), false) = (declared, path, incomplete) {
        let mut seen = HashSet::new();
        for (cid, record) in records {
            let FlowRecord::Intent(intent) = record else {
                continue;
            };
            if !stations::is_station_intent(intent) || !seen.insert(*cid) {
                continue;
            }
            let Some(address) = intent.resource_spec.classified_as.get(1) else {
                continue;
            };
            if declared.declares(address) {
                continue;
            }
            if stations::last_declared_in(records, cid).as_deref() == Some(rel) {
                historical_candidates.push(HistoricalCandidate {
                    record: cid.to_string(),
                    scope_cid: intent.in_scope_of.to_string(),
                    label: format!("{address} (last declared in {rel})"),
                    linkage: "undeclared",
                });
            }
        }
    }
    if let Some(path) = path {
        for (cid, record) in records {
            let old_scope = match record {
                FlowRecord::Intent(i) => i.in_scope_of,
                FlowRecord::Commitment(c) => c.in_scope_of,
                _ => continue,
            };
            if old_scope != *scope
                && labels
                    .get(&old_scope.to_string())
                    .is_some_and(|label| label == path)
            {
                historical_candidates.push(HistoricalCandidate {
                    record: cid.to_string(),
                    scope_cid: old_scope.to_string(),
                    label: path.into(),
                    linkage: "unverified historical label match",
                });
            }
        }
    }
    historical_candidates.sort_by(|a, b| a.record.cmp(&b.record));
    let mut hasher = Sha256::new();
    for (cid, _) in records {
        hasher.update(cid.to_string());
        hasher.update(b"\n");
    }
    Reconciliation {
        version: "acceptance-reconciliation-v1",
        evaluator,
        scope_cid: scope.to_string(),
        record_set_fingerprint: format!("sha256:{:x}", hasher.finalize()),
        assertions,
        historical_candidates,
        unplaced: match (declared, path) {
            (Some(declared), Some(rel)) => declared.unplaced_in(rel).cloned().collect(),
            _ => Vec::new(),
        },
        collisions: match (declared, path) {
            (Some(declared), Some(rel)) => declared.collisions_in(rel).cloned().collect(),
            _ => Vec::new(),
        },
        stations_unavailable: declared.and_then(|d| d.read_issue.clone()),
    }
}

/// A station's state, computed from the ledger and never copied from a slot (§6):
/// `accepted` (an established acceptance), `fulfilled` (a Produce fulfilment by the actor claim
/// pinned to that commitment), `claimed` (a standing claim: Active, and no event fulfils it),
/// `discharged, unattributed` (fulfilled by some event, but not by its pinned actor — the station
/// may be claimed afresh), else `open`.
pub fn station_state_of(
    root: &(impl acceptance::EvidenceResources + ?Sized),
    commitments: &[CommitmentEvidence],
    records: &[(Cid, FlowRecord)],
) -> &'static str {
    // State follows the newest cycle (P2c ruling 4): an acceptance decides the station only
    // while no commitment newer than it is open. A claim made after it, under changed wording or
    // not, is new work, and the older acceptance is history.
    let parsed: Vec<(&CommitmentEvidence, Cid)> = current_cycle(commitments, records);
    if parsed.iter().any(|(c, _)| c.acceptance == "accepted") {
        return "accepted";
    }
    // Fulfilled (§6, §7.5): a Produce fulfilment whose OWN actor is the registered actor claim
    // pinned to that commitment: its provider is that claim's actor and it carries that pin. A
    // report by anyone else does not lend it the claimant's standing, even with the pin copied.
    if parsed.iter().any(|(c, cid)| {
        c.attribution.eligible
            && c.attribution
                .actor_claim
                .as_deref()
                .is_some_and(|pinned| attributed_fulfilment(root, records, cid, pinned))
    }) {
        return "fulfilled";
    }
    // Claimed: a standing claim, with exactly `claim.rs` `standing_claims` semantics — an Active
    // commitment that no event's `fulfills` names. Any fulfilling event discharges it.
    let discharged: HashSet<Cid> = records
        .iter()
        .filter_map(|(_, record)| match record {
            FlowRecord::Event(e) => Some(e.fulfills.iter().copied()),
            _ => None,
        })
        .flatten()
        .collect();
    let standing = parsed.iter().any(|(_, cid)| {
        !discharged.contains(cid)
            && records.iter().any(|(id, record)| {
                matches!(record, FlowRecord::Commitment(k)
                    if id == cid && k.state == elohim_epr_rea::CommitmentState::Active)
            })
    });
    if standing {
        return "claimed";
    }
    if parsed.iter().any(|(_, cid)| discharged.contains(cid)) {
        return "discharged, unattributed";
    }
    "open"
}

/// The commitments of a station's newest cycle, with their CIDs: those appended after its newest
/// accepted commitment, when any is; otherwise every commitment (P2c ruling 4).
fn current_cycle<'a>(
    commitments: &'a [CommitmentEvidence],
    records: &[(Cid, FlowRecord)],
) -> Vec<(&'a CommitmentEvidence, Cid)> {
    let position = |cid: &Cid| records.iter().position(|(id, _)| id == cid);
    let parsed: Vec<(&CommitmentEvidence, Cid, Option<usize>)> = commitments
        .iter()
        .filter_map(|c| {
            let cid = c.commitment.parse::<Cid>().ok()?;
            Some((c, cid, position(&cid)))
        })
        .collect();
    let newest_accepted = parsed
        .iter()
        .filter(|(c, ..)| c.acceptance == "accepted")
        .filter_map(|(.., at)| *at)
        .max();
    let after: Vec<_> = parsed
        .iter()
        .filter(|(.., at)| matches!((newest_accepted, at), (Some(n), Some(at)) if at > &n))
        .map(|(c, cid, _)| (*c, *cid))
        .collect();
    if after.is_empty() {
        parsed.into_iter().map(|(c, cid, _)| (c, cid)).collect()
    } else {
        after
    }
}

/// How an acceptance older than the station's newest cycle is listed (P2c ruling 4).
pub const EARLIER_ACCEPTANCE: &str = "accepted (earlier wording)";

/// Mark each acceptance older than the station's newest cycle as history, on the listed
/// commitments, deciding by the evidence the state is computed from (`decided`), so a reworded
/// acceptance listed with its stale wording is still recognised as the acceptance it was.
fn mark_earlier_acceptances(
    listed: &mut [CommitmentEvidence],
    decided: &[CommitmentEvidence],
    records: &[(Cid, FlowRecord)],
) {
    let current: HashSet<String> = current_cycle(decided, records)
        .into_iter()
        .map(|(c, _)| c.commitment.clone())
        .collect();
    let earlier: HashSet<&str> = decided
        .iter()
        .filter(|c| c.acceptance == "accepted" && !current.contains(&c.commitment))
        .map(|c| c.commitment.as_str())
        .collect();
    for c in listed.iter_mut() {
        if earlier.contains(c.commitment.as_str()) {
            c.history = Some(EARLIER_ACCEPTANCE.to_string());
        }
    }
}

/// Whether a Produce event fulfils `commitment` as the pinned actor claim itself: it carries
/// `actor-claim:<pinned>` and its provider is that registered claim's actor. An unregistered or
/// unreadable claim establishes no actor, so nothing is attributed to it.
pub(crate) fn attributed_fulfilment(
    root: &(impl acceptance::EvidenceResources + ?Sized),
    records: &[(Cid, FlowRecord)],
    commitment: &Cid,
    pinned: &str,
) -> bool {
    let Some(actor) = pinned
        .parse::<Cid>()
        .ok()
        .and_then(|claim| root.actor_identity(&claim).ok())
    else {
        return false;
    };
    records.iter().any(|(_, record)| {
        matches!(record, FlowRecord::Event(e)
            if e.action == ReaVerb::Produce
                && e.fulfills.contains(commitment)
                && e.provider.0 == actor
                && slot(e, "actor-claim:") == Some(pinned))
    })
}

/// Which of a station's commitments a verb reads (§6, step 2). "Active" has two meanings in the
/// code, so each verb names its set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StationSet {
    /// `fulfill`: an Active commitment no event fulfils (`claim::standing_claims` semantics).
    Standing,
    /// A verdict, an appointment and an acceptance: fulfilled by its own pinned registered actor
    /// (the §6 rule `station_state_of` applies) and not yet accepted.
    FulfilledUnaccepted,
}

/// Whether a commitment is fulfilled by its own pinned registered actor.
pub fn attributed(
    root: &(impl acceptance::EvidenceResources + ?Sized),
    records: &[(Cid, FlowRecord)],
    commitment: &Cid,
) -> bool {
    let eligibility = acceptance::attribution_eligibility(root, records, commitment);
    eligibility.eligible
        && eligibility
            .actor_claim
            .as_deref()
            .is_some_and(|pinned| attributed_fulfilment(root, records, commitment, pinned))
}

/// Step 1 of the resolver (§6): the station intent a `<habit>/<name>` address names, when it names
/// one. A declared station resolves to its deterministic intent; a name declared twice is refused
/// naming both lines; a station only the ledger still holds (its line removed) resolves to that
/// intent, so its history stays addressable. Anything else is `None` and resolves as before.
pub fn station_intent_on(
    root: &Path,
    on: &str,
    records: &[(Cid, FlowRecord)],
) -> super::FlowResult<Option<Cid>> {
    if on.parse::<Cid>().is_ok() || !on.contains('/') {
        return Ok(None);
    }
    let declared = stations::declared(root);
    // A station address never resolves over an incomplete set (P2c ruling 5).
    if stations::address_shaped(root, on) {
        stations::require_complete(&declared)?;
    }
    if let Some(collision) = declared.collisions.iter().find(|c| c.address == on) {
        return Err(super::FlowError::InvalidArguments(format!(
            "station `{on}` is declared more than once under its habit, so neither line is a \
             station: {} — rename one",
            collision.at.join(", ")
        )));
    }
    if let Some(station) = declared.find(on) {
        return Ok(Some(station.intent()?.0));
    }
    Ok(records.iter().find_map(|(cid, record)| match record {
        FlowRecord::Intent(intent)
            if stations::is_station_intent(intent)
                && intent
                    .resource_spec
                    .classified_as
                    .get(1)
                    .map(String::as_str)
                    == Some(on) =>
        {
            Some(*cid)
        }
        _ => None,
    }))
}

/// The one commitment a verb given a station address targets (§6, step 2). With none, several,
/// or a fulfilled commitment and a newer standing claim both present, the station form is refused,
/// naming every candidate, and the caller passes an exact commitment CID instead.
pub fn station_commitment(
    root: &Path,
    records: &[(Cid, FlowRecord)],
    intent: &Cid,
    address: &str,
    set: StationSet,
) -> super::FlowResult<Cid> {
    let discharged: HashSet<Cid> = records
        .iter()
        .filter_map(|(_, record)| match record {
            FlowRecord::Event(e) => Some(e.fulfills.iter().copied()),
            _ => None,
        })
        .flatten()
        .collect();
    let mut standing: Vec<(usize, Cid, String)> = Vec::new();
    let mut fulfilled: Vec<(usize, Cid, String)> = Vec::new();
    for (index, (cid, record)) in records.iter().enumerate() {
        let FlowRecord::Commitment(c) = record else {
            continue;
        };
        if !c.satisfies.contains(intent) {
            continue;
        }
        if c.state == elohim_epr_rea::CommitmentState::Active && !discharged.contains(cid) {
            standing.push((index, *cid, c.provider.0.clone()));
        } else if attributed(root, records, cid)
            && commitment_evidence(root, cid, c, records, Vec::new()).acceptance != "accepted"
        {
            fulfilled.push((index, *cid, c.provider.0.clone()));
        }
    }
    // Mixed is judged over the full sets (P2b ruling 6): any fulfilled commitment older than any
    // standing claim, wherever each falls, refuses the station form.
    let mixed = match (
        fulfilled.iter().map(|(i, ..)| *i).min(),
        standing.iter().map(|(i, ..)| *i).max(),
    ) {
        (Some(oldest_fulfilled), Some(newest_standing)) => newest_standing > oldest_fulfilled,
        _ => false,
    };
    let (chosen, wanted) = match set {
        StationSet::Standing => (&standing, "one standing claim"),
        StationSet::FulfilledUnaccepted => (&fulfilled, "one fulfilled, unaccepted commitment"),
    };
    if chosen.len() == 1 && !mixed {
        return Ok(chosen[0].1);
    }
    let mut candidates: Vec<String> = standing
        .iter()
        .map(|(_, cid, by)| format!("  {cid}  standing claim by {by}"))
        .chain(
            fulfilled
                .iter()
                .map(|(_, cid, by)| format!("  {cid}  fulfilled, unaccepted, by {by}")),
        )
        .collect();
    let why = if mixed {
        "has a fulfilled commitment and a newer standing claim".to_string()
    } else if chosen.is_empty() {
        format!("has no {}", &wanted[4..])
    } else {
        format!("has {} candidates where {wanted} is needed", chosen.len())
    };
    if candidates.is_empty() {
        candidates.push("  (none)".into());
    }
    Err(super::FlowError::InvalidArguments(format!(
        "station `{address}` {why}, so the station form is refused; pass an exact commitment \
         CID instead:\n{}",
        candidates.join("\n")
    )))
}

/// How a reader lists a station whose wording changed under its claim (P2b ruling 7).
pub const STALE_READING: &str = "stale: revalidate";

/// Whether a station reads stale: its newest claim that sealed a wording sealed one that no longer
/// matches the declaration. A newer claim made against the new wording clears it; an older claim's
/// seal does not keep the station stale for good.
pub fn station_stale(records: &[(Cid, FlowRecord)], station: &Station) -> bool {
    let Ok(intent) = station.intent.parse::<Cid>() else {
        return false;
    };
    records
        .iter()
        .rev()
        .find_map(|(_, record)| match record {
            FlowRecord::Commitment(c) if c.satisfies.contains(&intent) => {
                stations::slot(&c.resource_spec.classified_as, stations::WORDING_SLOT)
            }
            _ => None,
        })
        .is_some_and(|sealed| !matches!(station.wording_verdict(sealed), super::edges::Verdict::Ok))
}

/// The state of one station intent, for readers that do not run a whole reconciliation.
pub fn station_state(root: &Path, records: &[(Cid, FlowRecord)], intent: &Cid) -> &'static str {
    let evidence: Vec<CommitmentEvidence> = records
        .iter()
        .filter_map(|(cid, record)| match record {
            FlowRecord::Commitment(c) if c.satisfies.contains(intent) => {
                Some(commitment_evidence(root, cid, c, records, Vec::new()))
            }
            _ => None,
        })
        .collect();
    station_state_of(root, &evidence, records)
}

fn assertion(
    intent: Option<String>,
    slots: &[String],
    mut commitments: Vec<CommitmentEvidence>,
) -> Assertion {
    commitments.sort_by(|a, b| a.commitment.cmp(&b.commitment));
    let acceptance = [
        "contested",
        "revalidation-required",
        "changes-requested",
        "acceptance-unestablished",
    ]
    .into_iter()
    .find(|state| commitments.iter().any(|c| c.acceptance == *state))
    .unwrap_or(if commitments.is_empty() {
        "acceptance-unestablished"
    } else {
        "accepted"
    });
    let remaining_action = match acceptance {
        "accepted" => "none within the accepted evidence scope",
        "contested" => "resolve conflicting unsuperseded decisions explicitly",
        "revalidation-required" => {
            "inspect changed or contrary evidence and obtain a fresh acceptance"
        }
        "changes-requested" => "address the acceptor's requested changes",
        _ if commitments.is_empty() => "claim and implement the assertion, then review and accept",
        _ => "complete missing fulfillment, technical review, or independent acceptance",
    };
    Assertion {
        intent,
        gap_id: slots.get(1).cloned(),
        authored_state: slots.first().cloned(),
        station: None,
        naming: None,
        issues: Vec::new(),
        commitments,
        acceptance: acceptance.into(),
        remaining_action: remaining_action.into(),
    }
}

fn commitment_evidence(
    root: &(impl acceptance::EvidenceResources + ?Sized),
    id: &Cid,
    commitment: &Commitment,
    records: &[(Cid, FlowRecord)],
    mut issues: Vec<String>,
) -> CommitmentEvidence {
    let mut fulfillments = Vec::new();
    let mut produced = Vec::new();
    let mut technical_reviews = Vec::new();
    let mut unrecognized_records = Vec::new();
    let mut decisions = Vec::new();
    for (index, (cid, record)) in records.iter().enumerate() {
        let FlowRecord::Event(e) = record else {
            continue;
        };
        if e.action == ReaVerb::Produce && e.fulfills.contains(id) {
            fulfillments.push(cid.to_string());
            produced.push((index, e.resource));
        }
        if e.resource != *id {
            continue;
        }
        if slot(e, "bind-actor:").is_some() {
            if let Err(error) = acceptance::validate_record(root, records, e) {
                unrecognized_records.push(cid.to_string());
                issues.push(format!("invalid attribution witness {cid}: {error}"));
            }
            continue;
        }
        let purpose = slot(e, "purpose:");
        let acceptance_metadata = [
            "appointment:",
            "fulfillment:",
            "review:",
            "report-path:",
            "report-cid:",
            "scope-cid:",
            "supersedes:",
        ]
        .iter()
        .any(|prefix| slot(e, prefix).is_some());
        if purpose.is_some_and(|purpose| purpose != "acceptance")
            || (purpose.is_none() && acceptance_metadata)
        {
            unrecognized_records.push(cid.to_string());
            issues.push(format!(
                "unrecognized acceptance metadata requires revalidation: {cid}"
            ));
        } else if tag(e, "run:verdict") && purpose.is_none() {
            technical_reviews.push(cid.to_string());
        }
        if purpose == Some("acceptance") {
            let error = acceptance::validate_record(root, records, e)
                .err()
                .map(|err| err.to_string());
            decisions.push((index, *cid, e, error));
        }
    }
    let superseded: HashSet<String> = decisions
        .iter()
        .filter(|(_, _, event, _)| acceptance::validate_structure(root, records, event).is_ok())
        .filter_map(|(_, _, e, _)| slot(e, "supersedes:").map(str::to_string))
        .collect();
    let leaves: Vec<_> = decisions
        .iter()
        .filter(|(_, cid, _, _)| !superseded.contains(&cid.to_string()))
        .collect();
    if commitment
        .resource_spec
        .classified_as
        .first()
        .is_some_and(|s| s == "a2o:scenario-green")
    {
        if let Some(path) = commitment.resource_spec.classified_as.get(1) {
            // Validate the evidence the live decision actually names. Historical
            // scenario revisions remain facts, not permanent poison for a fresh acceptance.
            let selected: Vec<Cid> = if leaves.is_empty() {
                produced
                    .last()
                    .map(|(_, resource)| vec![*resource])
                    .unwrap_or_default()
            } else {
                leaves
                    .iter()
                    .filter_map(|(_, _, e, _)| slot(e, "fulfillment:"))
                    .filter_map(|pin| records.iter().find(|(cid, _)| cid.to_string() == pin))
                    .filter_map(|(_, r)| match r {
                        FlowRecord::Event(e) => Some(e.resource),
                        _ => None,
                    })
                    .collect()
            };
            for resource in selected {
                issues.extend(source_issues(root, &resource, Some(path)));
            }
        }
    }
    let mut status = "acceptance-unestablished";
    // A station acceptance whose replay refuses it (§7.5: an unattributed fulfilment, a
    // self-review, or unmeasured independence) is not established; there is nothing to
    // revalidate, so the reason is an issue and the state stays unestablished.
    let mut not_established = false;
    if !leaves.is_empty() {
        status = if leaves.len() > 1 {
            "contested"
        } else {
            let (_, _, decision, error) = leaves[0];
            if error
                .as_deref()
                .is_some_and(|e| e.contains("not established: "))
            {
                not_established = true;
                "acceptance-unestablished"
            } else if error.is_some() {
                "revalidation-required"
            } else if slot(decision, "verdict:") == Some("changes-requested") {
                "changes-requested"
            } else {
                "accepted"
            }
        };
    }
    // A decision can arrive after new work while still naming an old receipt.
    // Check the explicitly examined production, not merely the note's arrival.
    if let Some((latest_index, _)) = produced.last() {
        let latest_id = records[*latest_index].0.to_string();
        for (_, _, decision, _) in &leaves {
            if slot(decision, "fulfillment:") != Some(latest_id.as_str()) {
                issues.push(format!(
                    "newer unexamined fulfillment requires revalidation: {latest_id}"
                ));
            }
        }
    }
    // No acceptance may hide a later red observation; legacy fulfilled work must
    // expose regression too. Append order witnesses arrival, not adjudication.
    let baseline = leaves
        .iter()
        .map(|(index, _, _, _)| *index)
        .max()
        .or_else(|| produced.iter().map(|(index, _)| *index).max());
    if let Some(baseline) = baseline {
        for (later_id, later) in records.iter().skip(baseline + 1) {
            if let FlowRecord::Event(e) = later {
                let concerns = e.resource == *id
                    || e.resource == commitment.in_scope_of
                    || produced.iter().any(|(_, resource)| *resource == e.resource);
                let red_run = e.action == ReaVerb::Dismiss
                    && matches!(&e.quantity, Magnitude::Count { unit, .. } if unit == "red-run");
                let contrary = red_run
                    || tag(e, "run:correction")
                    || tag(e, "a2o:scenario-red")
                    || (tag(e, "run:verdict")
                        && slot(e, "purpose:") != Some("acceptance")
                        && slot(e, "verdict:") == Some("changes-requested"));
                let new_production = e.action == ReaVerb::Produce && e.fulfills.contains(id);
                if (concerns && contrary) || new_production {
                    issues.push(format!(
                        "subsequent evidence requires revalidation: {later_id}"
                    ));
                }
            }
        }
    }
    for (_, cid, _, error) in &leaves {
        if let Some(error) = error {
            issues.push(format!("acceptance {cid}: {error}"));
        }
    }
    if !issues.is_empty() && status != "contested" && !not_established {
        status = "revalidation-required";
    }
    fulfillments.sort();
    technical_reviews.sort();
    unrecognized_records.sort();
    let mut acceptance_records: Vec<_> = decisions
        .iter()
        .map(|(_, cid, _, _)| cid.to_string())
        .collect();
    acceptance_records.sort();
    CommitmentEvidence {
        commitment: id.to_string(),
        wording: None,
        attribution: acceptance::attribution_eligibility(root, records, id),
        fulfillments,
        technical_reviews,
        acceptance_records,
        unrecognized_records,
        acceptance: status.into(),
        history: None,
        issues,
    }
}

impl Reconciliation {
    /// Text and JSON share the same decisions; this only limits presentation.
    pub fn render_text(&self, limit: usize) -> String {
        use std::fmt::Write;
        let mut text = format!(
            "\n  RECONCILIATION ({} assertions; unresolved first, CID order)\n",
            self.assertions.len()
        );
        if let Some(reason) = &self.stations_unavailable {
            let _ = writeln!(
                text,
                "    stations unavailable: {reason}; no station is read and no claim attached"
            );
        }
        for assertion in self.assertions.iter().take(limit) {
            let subject = assertion
                .gap_id
                .as_deref()
                .unwrap_or("(unlabelled assertion)");
            let _ = match &assertion.station {
                Some(station) => writeln!(
                    text,
                    "    {subject} ({}, line {}) [{}] — {}",
                    assertion.authored_state.as_deref().unwrap_or("open"),
                    station.line,
                    assertion.acceptance,
                    assertion.remaining_action
                ),
                None => writeln!(
                    text,
                    "    {subject} [{}] — {}",
                    assertion.acceptance, assertion.remaining_action
                ),
            };
            if let Some(naming) = &assertion.naming {
                let _ = writeln!(text, "      {naming}");
            }
            for issue in &assertion.issues {
                let _ = writeln!(text, "      {issue}");
            }
            for c in &assertion.commitments {
                let _ = writeln!(
                    text,
                    "      {}: fulfillment {} · technical review {} · acceptance {}",
                    c.commitment,
                    c.fulfillments.len(),
                    c.technical_reviews.len(),
                    c.acceptance_records.len()
                );
                if let Some(history) = &c.history {
                    let _ = writeln!(text, "      history: {history}");
                }
                for issue in &c.issues {
                    let _ = writeln!(text, "      {issue}");
                }
            }
        }
        if self.assertions.len() > limit {
            let _ = writeln!(
                text,
                "    … and {} more assertions (--json for all)",
                self.assertions.len() - limit
            );
        }
        if !self.collisions.is_empty() {
            let _ = writeln!(
                text,
                "  COLLISIONS ({}; one name under one habit, so neither line is a station)",
                self.collisions.len()
            );
            for collision in self.collisions.iter().take(limit) {
                let _ = writeln!(
                    text,
                    "    {} — {}",
                    collision.address,
                    collision.at.join(", ")
                );
            }
        }
        if !self.unplaced.is_empty() {
            let _ = writeln!(
                text,
                "  UNPLACED ({} checkbox line(s) that are not stations)",
                self.unplaced.len()
            );
            for line in self.unplaced.iter().take(limit) {
                let _ = writeln!(text, "    {}:{} — {}", line.path, line.line, line.reason);
            }
            if self.unplaced.len() > limit {
                let _ = writeln!(
                    text,
                    "    … and {} more unplaced lines (--json for all)",
                    self.unplaced.len() - limit
                );
            }
        }
        let _ = writeln!(
            text,
            "  HISTORICAL CANDIDATES ({}; linkage unverified)",
            self.historical_candidates.len()
        );
        for candidate in self.historical_candidates.iter().take(limit) {
            let _ = writeln!(text, "    {} — {}", candidate.record, candidate.label);
        }
        if self.historical_candidates.len() > limit {
            let _ = writeln!(
                text,
                "    … and {} more historical candidates (--json for all)",
                self.historical_candidates.len() - limit
            );
        }
        text
    }
}
