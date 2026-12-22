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
    /// Mappings read for a bare address: those whose legacy intent or note is the address itself
    /// (`epr flow context <old-intent-cid>`), so a mapping that is not followed is still shown.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub mappings: Vec<super::mapping::MappingReading>,
    /// The document's named lines of habits that have a stations file, by §8's classes (design
    /// 2026-12-10): references, proposals and the rest. Empty for a habit with no file.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<stations::PlanLine>,
    /// The stations files this reading names: the habit's own, on a habit atom or a stations
    /// file; each file a reference line points into, on a plan.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<stations::DeclaringFile>,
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
    /// For a station: each mapping that names it as its destination (§7.2), followed or shown.
    /// A followed mapping lists the old records it joins as `reconstructed`; none of them decides
    /// the station's state, its acceptance or the action it asks for (§7.5).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub mappings: Vec<super::mapping::MappingReading>,
    /// For a station of a habit's stations file that is no longer live (retired, or removed with
    /// no live successor; design 2026-12-10 §7): its row keeps its records and any standing claim
    /// as history, and it is offered as no work (station `ledgers-fold-once/Flow-root-retire`).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub gone: bool,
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
    /// What the station's stations file adds (design 2026-12-10): revision, spec, checks with
    /// their commands, lineage, the plan lines that refer to it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub declaration: Option<Box<stations::FileStation>>,
    /// The stations its `After:` names, each with its state, and whether it waits on one (design
    /// 2026-12-10 §6, §15 item 6). `None` when it has no `After:`. Shown, never refused.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waiting: Option<super::station_order::Waiting>,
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
    /// On a station, every commitment but the newest is history and carries its own state here
    /// (`accepted`, `fulfilled`, `claimed`, `discharged, unattributed`, `open`); the newest decides
    /// the station's state and carries none (P2d ruling 1).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub history: Option<String>,
    /// For a claim joined through a station's lineage (design 2026-12-10 §7): `as made when named
    /// <P>` when it is folded into the station's state, `descends from <P>` when it is history.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lineage: Option<String>,
    /// For a claim on a station declared in a stations file: its `spec:` pin as read here,
    /// `habit:<id>@<n>`, `claimed against @<n>`, `declared outside this tree's history` or
    /// `unpinned` (§5). Information only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spec: Option<String>,
    pub issues: Vec<String>,
    /// What admitted siblings recorded on this commitment (Review-crosses): one line per
    /// attributed record, counted with the criterion it met, or not counted and why. A record
    /// past a gap in its chain reads `unknown`, never absent.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub crossed: Vec<String>,
    /// The independence criterion the deciding acceptance met, when another device recorded it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub independence: Option<String>,
}

impl CommitmentEvidence {
    /// Whether this commitment decides its assertion and its ACTIONABLE row: every commitment but
    /// a station's history (P2e ruling 2). History is listed with its own state and never sets the
    /// assertion's acceptance or the action it asks for.
    pub fn decides(&self) -> bool {
        self.history.is_none()
    }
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
    let mut declared = path.and_then(|rel| stations::declared_for(root, rel));
    if let Some(declared) = declared.as_mut() {
        super::mapping::attach(root, records, declared);
    }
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
        (Some(declared), Some(rel)) if !incomplete => declared.shown_at(rel),
        _ => Vec::new(),
    };
    for station in &declared_here {
        let Ok(id) = station.intent.parse::<Cid>() else {
            continue;
        };
        let mut commitments = Vec::new();
        let mut state_evidence = Vec::new();
        // A station that continues another folds its records in (design 2026-12-10 §7): the
        // carried commitments stay on their own addresses and are read here as the station's.
        let folded = stations::folded_intents(station);
        // The newest commitment decides the station (P2d ruling 1); only its seal is judged.
        let newest = newest_commitment_among(records, &folded);
        for (cid, record) in records {
            if let FlowRecord::Commitment(c) = record {
                let joined = folded.iter().find(|(i, _)| c.satisfies.contains(i));
                if let Some((_, formerly)) = joined {
                    linked.insert(*cid);
                    let mut own_issues = issues.clone();
                    let sealed =
                        stations::slot(&c.resource_spec.classified_as, stations::WORDING_SLOT);
                    let decides = newest == Some(*cid);
                    let wording = match sealed {
                        None => "unsealed".to_string(),
                        Some(sealed) => match station.wording_verdict(sealed) {
                            super::edges::Verdict::Ok => "ok".to_string(),
                            // A registered session checked the work against the new words and
                            // recorded a ruling carrying them: fresh again (first slice §6).
                            _ if stations::wording_cleared(root, records, cid, station) => {
                                "ok".to_string()
                            }
                            // An older commitment's stale seal is its own reading, never an issue
                            // that asks the station to revalidate.
                            _ if !decides => "stale".to_string(),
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
                    if wording == "stale" && decides {
                        state_evidence.push(commitment_evidence(
                            root,
                            cid,
                            c,
                            records,
                            issues.clone(),
                        ));
                    }
                    let mut evidence = commitment_evidence(root, cid, c, records, own_issues);
                    if !(wording == "stale" && decides) {
                        state_evidence.push(evidence.clone());
                    }
                    evidence.wording = Some(wording);
                    evidence.lineage = formerly.clone();
                    if station.declaration.is_some() {
                        evidence.spec = Some(super::station_files::pin_reading(
                            station,
                            &c.resource_spec.classified_as,
                        ));
                    }
                    commitments.push(evidence);
                }
            }
        }
        mark_history(root, &mut commitments, &state_evidence, records);
        // Descent carries no state (§7): the predecessors' records are listed as history.
        for (intent, label) in stations::descended_intents(station) {
            for (cid, record) in records {
                if let FlowRecord::Commitment(c) = record {
                    if c.satisfies.contains(&intent) {
                        linked.insert(*cid);
                        let mut evidence =
                            commitment_evidence(root, cid, c, records, issues.clone());
                        evidence.history =
                            Some(commitment_state(root, &evidence, cid, records).to_string());
                        evidence.lineage = Some(label.clone());
                        commitments.push(evidence);
                    }
                }
            }
        }
        let state = station_reading_of(root, records, station, &state_evidence);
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
            declaration: station.declaration.clone(),
            waiting: None,
        });
        if station.declaration.as_ref().is_some_and(|d| d.uncommitted) {
            row.naming = Some(
                "uncommitted: declared in the working tree's stations file and not in HEAD's; \
                 not claimable until the file is committed"
                    .into(),
            );
        }
        row.mappings = declared
            .map(|d| {
                d.mappings
                    .iter()
                    .filter(|m| m.shown_under(&station.address))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        assertions.push(row);
    }
    // What each station waits on, read from the states just computed (§15 item 6); a predecessor
    // this reading shows no row for is read as its row here would read.
    if let (Some(declared), false) = (declared, incomplete) {
        super::station_order::attach(&mut assertions, declared, |p| {
            station_reading(root, records, p, &issues)
        });
    }
    // On a habit's atom or its stations file: its retired stations and the names it dropped with
    // no live successor, each with its records, so no record of theirs reads as an orphan (§7).
    if let (Some(declared), Some(rel), false) = (declared, path, incomplete) {
        for gone in declared.gone_at(rel) {
            let Ok(id) = gone.intent.parse::<Cid>() else {
                continue;
            };
            let mut commitments = Vec::new();
            for (cid, record) in records {
                if let FlowRecord::Commitment(c) = record {
                    if c.satisfies.contains(&id) {
                        linked.insert(*cid);
                        commitments.push(commitment_evidence(
                            root,
                            cid,
                            c,
                            records,
                            issues.clone(),
                        ));
                    }
                }
            }
            let decided = commitments.clone();
            mark_history(root, &mut commitments, &decided, records);
            let state = station_state_of(root, &decided, records);
            let standing = commitments.iter().any(|c| c.decides()) && state == "claimed";
            let mut row = assertion(
                Some(id.to_string()),
                &[format!("{state}, {}", gone.reading), gone.address.clone()],
                commitments,
            );
            row.naming = Some(gone.reading.clone());
            // A station that left the process asks for no work: its minted intent is not a claim
            // waiting to be made, and a claim still standing on it is named below, never resumed.
            row.gone = true;
            // A claim still standing is named whether the station was retired or removed with
            // no successor, so its claimant is told; nothing closes it (§7).
            let kind = if gone.retired { "retired" } else { "removed" };
            if standing {
                row.issues.push(format!("claim on a {kind} station"));
            }
            // A review or acceptance still owed is named too. Whether leaving the process
            // discharges it is not ruled (§7 is silent), so it stays open and visible.
            if state == "fulfilled" {
                row.issues.push(format!(
                    "fulfilment awaiting acceptance on a {kind} station"
                ));
            }
            match row.acceptance.as_str() {
                "changes-requested" => row
                    .issues
                    .push(format!("changes requested on a {kind} station")),
                "contested" => row
                    .issues
                    .push(format!("contested decisions on a {kind} station")),
                "revalidation-required" => row
                    .issues
                    .push(format!("revalidation required on a {kind} station")),
                _ => {}
            }
            let left = if gone.retired {
                "the station is retired"
            } else {
                "the station is no longer in its stations file"
            };
            row.remaining_action = if row.issues.is_empty() {
                format!("none: {left}; its records read as history")
            } else {
                format!(
                    "no new work: {left}; what its issues name stays open until it is resolved \
                     or ruled on"
                )
            };
            assertions.push(row);
        }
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
            mark_history(root, &mut commitments, &decided, records);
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
    // A record a followed mapping lists under its station is no longer an unverified label match.
    let reconstructed: HashSet<String> = declared
        .map(|d| {
            d.mappings
                .iter()
                .filter(|m| m.followed)
                .flat_map(|m| m.records.iter().map(|r| r.record.clone()))
                .collect()
        })
        .unwrap_or_default();
    if let Some(path) = path {
        for (cid, record) in records {
            if reconstructed.contains(&cid.to_string()) {
                continue;
            }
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
        lines: match (declared, path) {
            (Some(declared), Some(rel)) => declared
                .lines
                .iter()
                .filter(|l| l.path == rel)
                .cloned()
                .collect(),
            _ => Vec::new(),
        },
        files: match (declared, path) {
            (Some(declared), Some(rel)) => declared.files_at(rel),
            _ => Vec::new(),
        },
        mappings: match (declared, path) {
            (Some(declared), None) => declared
                .mappings
                .iter()
                .filter(|m| m.legacy_intent == scope.to_string() || m.note == scope.to_string())
                .cloned()
                .collect(),
            _ => Vec::new(),
        },
    }
}

/// A station's state, computed from the ledger and never copied from a slot (§6): the state of its
/// newest commitment by ledger order (P2d ruling 1, [`commitment_state`]): `accepted` (an
/// established acceptance), `fulfilled` (a Produce fulfilment by the actor claim pinned to that
/// commitment), `claimed` (a standing claim: Active, and no event fulfils it), `discharged,
/// unattributed` (fulfilled by some event, but not by its pinned actor — the station may be
/// claimed afresh), else `open`. A station with no commitment is `open`.
pub fn station_state_of(
    root: &(impl acceptance::EvidenceResources + ?Sized),
    commitments: &[CommitmentEvidence],
    records: &[(Cid, FlowRecord)],
) -> &'static str {
    let _leg = super::timing::leg("evidence.station-state");
    // One rule (P2d ruling 1): the newest commitment on the station, by ledger order, decides its
    // state. Every older commitment is history, listed with its own state.
    let position = |c: &CommitmentEvidence| {
        let cid = c.commitment.parse::<Cid>().ok()?;
        Some((records.iter().position(|(id, _)| *id == cid)?, cid))
    };
    commitments
        .iter()
        .filter_map(|c| position(c).map(|(at, cid)| (at, c, cid)))
        .max_by_key(|(at, ..)| *at)
        .map_or("open", |(_, c, cid)| {
            commitment_state(root, c, &cid, records)
        })
}

/// The newest commitment satisfying any of `intents`, by ledger order: the one that decides a
/// station whose lineage folds predecessors in (design 2026-12-10 §7).
pub(crate) fn newest_commitment_among(
    records: &[(Cid, FlowRecord)],
    intents: &[(Cid, Option<String>)],
) -> Option<Cid> {
    records.iter().rev().find_map(|(cid, record)| match record {
        FlowRecord::Commitment(c) if intents.iter().any(|(i, _)| c.satisfies.contains(i)) => {
            Some(*cid)
        }
        _ => None,
    })
}

/// One commitment's own state: `accepted`, `fulfilled` (by its own pinned registered actor, §6,
/// §7.5), `claimed` (standing, with exactly `claim.rs` `standing_claims` semantics: Active, no
/// event fulfils it), `discharged, unattributed` (fulfilled by anyone else), else `open`.
fn commitment_state(
    root: &(impl acceptance::EvidenceResources + ?Sized),
    c: &CommitmentEvidence,
    cid: &Cid,
    records: &[(Cid, FlowRecord)],
) -> &'static str {
    if c.acceptance == "accepted" {
        return "accepted";
    }
    // A report by anyone other than the pinned claimant does not lend it the claimant's standing,
    // even with the pin copied.
    if c.attribution.eligible
        && c.attribution
            .actor_claim
            .as_deref()
            .is_some_and(|pinned| attributed_fulfilment(root, records, cid, pinned))
    {
        return "fulfilled";
    }
    let discharged = records
        .iter()
        .any(|(_, record)| matches!(record, FlowRecord::Event(e) if e.fulfills.contains(cid)));
    if discharged {
        return "discharged, unattributed";
    }
    let active = records.iter().any(|(id, record)| {
        matches!(record, FlowRecord::Commitment(k)
            if id == cid && k.state == elohim_epr_rea::CommitmentState::Active)
    });
    if active {
        "claimed"
    } else {
        "open"
    }
}

/// List every commitment but the newest as history, with its own state computed from the evidence
/// the station's state is computed from (`decided`), so a stale seal does not change what it was.
fn mark_history(
    root: &(impl acceptance::EvidenceResources + ?Sized),
    listed: &mut [CommitmentEvidence],
    decided: &[CommitmentEvidence],
    records: &[(Cid, FlowRecord)],
) {
    let position = |c: &str| {
        let cid = c.parse::<Cid>().ok()?;
        Some((records.iter().position(|(id, _)| *id == cid)?, cid))
    };
    let newest = decided
        .iter()
        .filter_map(|c| position(&c.commitment).map(|(at, _)| (at, c.commitment.clone())))
        .max_by_key(|(at, _)| *at)
        .map(|(_, c)| c);
    for c in listed.iter_mut() {
        if Some(&c.commitment) == newest.as_ref() {
            continue;
        }
        let own = decided.iter().find(|d| d.commitment == c.commitment);
        if let (Some(own), Some((_, cid))) = (own, position(&c.commitment)) {
            c.history = Some(commitment_state(root, own, &cid, records).to_string());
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

/// Step 1 of the resolver (§6): the station intent a `<habit>/<name>` address names, when it names
/// one. A declared station resolves to its deterministic intent; a name declared twice is refused
/// naming both lines; a station only the ledger still holds (its line removed) resolves to that
/// intent, so its history stays addressable. Anything else is `None` and resolves as before.
pub fn station_intent_on(
    root: &Path,
    on: &str,
    records: &[(Cid, FlowRecord)],
) -> super::FlowResult<Option<Cid>> {
    Ok(station_intents_on(root, on, records)?
        .and_then(|intents| intents.first().map(|(cid, _)| *cid)))
}

/// [`station_intent_on`], with the intents of each name the station continues after its own
/// (design 2026-12-10 §7, "formerly"): the set a verb's station form resolves its commitment over,
/// so a claim carried from an old name is the one a fulfil or a supersede takes.
pub fn station_intents_on(
    root: &Path,
    on: &str,
    records: &[(Cid, FlowRecord)],
) -> super::FlowResult<Option<stations::FoldedIntents>> {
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
        let own = station.intent()?.0;
        let mut intents = vec![(own, None)];
        intents.extend(
            stations::folded_intents(station)
                .into_iter()
                .filter(|(cid, _)| *cid != own),
        );
        return Ok(Some(intents));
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
            Some(vec![(*cid, None)])
        }
        _ => None,
    }))
}

/// The intents whose commitments decide the station `address` names now: the folded set of the
/// station that is the address or continues it (§7), else `intent` alone.
pub(crate) fn station_folded_for(
    root: &Path,
    address: &str,
    intent: Cid,
) -> stations::FoldedIntents {
    let declared = stations::declared(root);
    match declared.resolve(address).now {
        Some(station) => {
            let folded = stations::folded_intents(station);
            if folded.iter().any(|(cid, _)| *cid == intent) {
                folded
            } else {
                vec![(intent, None)]
            }
        }
        None => vec![(intent, None)],
    }
}

/// The one commitment a verb given a station address targets (§6, step 2; P2e ruling 1): the
/// station's newest commitment by ledger order, the one that decides its state, and only when it
/// is in the verb's set. `fulfill` takes it when it is a standing claim; a verdict, an appointment
/// and an acceptance take it when it is fulfilled by its own pinned actor and not yet accepted.
/// Anything else refuses, naming the newest commitment and its state. Older commitments are
/// history, reachable only by exact CID.
pub fn station_commitment(
    root: &Path,
    records: &[(Cid, FlowRecord)],
    intents: &[(Cid, Option<String>)],
    address: &str,
    set: StationSet,
) -> super::FlowResult<Cid> {
    let wanted = match set {
        StationSet::Standing => "claimed",
        StationSet::FulfilledUnaccepted => "fulfilled",
    };
    let Some((cid, provider, state)) = station_newest(root, records, intents) else {
        return Err(super::FlowError::InvalidArguments(format!(
            "station `{address}` has no commitment, so the station form is refused. Next: claim \
             it, `epr flow claim --on {address}`"
        )));
    };
    if state == wanted {
        return Ok(cid);
    }
    Err(super::FlowError::InvalidArguments(format!(
        "station `{address}`'s newest commitment {cid} (by {provider}) is {state}, so the station \
         form is refused. Next: {}. History CIDs are for notes and reviews only",
        next_step(set, state, address)
    )))
}

/// What a refused station-form verb does next, given the state of the station's newest commitment
/// (P2g): the address always names the newest, so the next step is never an older CID.
pub(crate) fn next_step(set: StationSet, state: &str, address: &str) -> String {
    match (set, state) {
        (_, "accepted") => "done; the station is accepted".into(),
        (StationSet::Standing, "fulfilled") => {
            "it awaits review; a verdict on the station names it".into()
        }
        (StationSet::Standing, "claimed") => format!(
            "fulfil it by address, `--on {address}`, from the session holding its claim; claimed by \
             another actor, take it over with `epr flow claim --on {address} --supersede`"
        ),
        (StationSet::FulfilledUnaccepted, "claimed") => {
            "it awaits its claimant's fulfil; to take it over, `epr flow claim --on {address} \
             --supersede`"
                .replace("{address}", address)
        }
        (_, "discharged, unattributed") => format!(
            "it was discharged without its claimant's fulfilment; claim it afresh, `epr flow claim \
             --on {address}`"
        ),
        _ => format!("claim it, `epr flow claim --on {address}`"),
    }
}

/// A station's newest commitment by ledger order, with its provider and its own state: the one
/// commitment that decides the station (P2d ruling 1), resolves its address (P2e ruling 1) and
/// alone takes a fulfil (P2f ruling 2).
pub(crate) fn station_newest(
    root: &Path,
    records: &[(Cid, FlowRecord)],
    intents: &[(Cid, Option<String>)],
) -> Option<(Cid, String, &'static str)> {
    let cid = newest_commitment_among(records, intents)?;
    let commitment = records.iter().find_map(|(id, record)| match record {
        FlowRecord::Commitment(c) if *id == cid => Some(c),
        _ => None,
    })?;
    let evidence = commitment_evidence(root, &cid, commitment, records, Vec::new());
    let state = commitment_state(root, &evidence, &cid, records);
    Some((cid, commitment.provider.0.clone(), state))
}

/// How a reader lists a station whose wording changed under its claim (P2b ruling 7).
pub const STALE_READING: &str = "stale: revalidate";

/// Whether a station reads stale: the newest commitment on it (the one that decides its state,
/// P2d ruling 1) sealed a wording that no longer matches the declaration. Older seals are history,
/// so an accepted revalidation reads clean; an unsealed newest commitment reads no staleness.
pub fn station_stale(
    root: &(impl acceptance::EvidenceResources + ?Sized),
    records: &[(Cid, FlowRecord)],
    station: &Station,
) -> bool {
    let _leg = super::timing::leg("evidence.stale-check");
    let folded = stations::folded_intents(station);
    records
        .iter()
        .rev()
        .find_map(|(cid, record)| match record {
            FlowRecord::Commitment(c) if folded.iter().any(|(i, _)| c.satisfies.contains(i)) => {
                Some((cid, c))
            }
            _ => None,
        })
        .is_some_and(|(cid, c)| commitment_stale(root, records, station, cid, c))
}

/// Whether one commitment's sealed wording no longer matches the station's span, after any
/// clearing ruling (the first slice's §6): a `run:ruling` note on the commitment carrying the
/// station's current `wording:` digest reads it fresh again. An unsealed commitment is not stale.
pub fn commitment_stale(
    root: &(impl acceptance::EvidenceResources + ?Sized),
    records: &[(Cid, FlowRecord)],
    station: &Station,
    cid: &Cid,
    commitment: &Commitment,
) -> bool {
    let Some(sealed) = stations::slot(
        &commitment.resource_spec.classified_as,
        stations::WORDING_SLOT,
    ) else {
        return false;
    };
    if matches!(station.wording_verdict(sealed), super::edges::Verdict::Ok) {
        return false;
    }
    !stations::wording_cleared(root, records, cid, station)
}

/// The state one commitment reads on its own: `claimed`, `fulfilled`, `accepted` …
pub(crate) fn commitment_state_of(
    root: &Path,
    records: &[(Cid, FlowRecord)],
    cid: &Cid,
    commitment: &Commitment,
) -> &'static str {
    let evidence = commitment_evidence(root, cid, commitment, records, Vec::new());
    commitment_state(root, &evidence, cid, records)
}

/// The state of a station, its lineage folded in (design 2026-12-10 §7): what the arrival line
/// and the placement budget read, as `context` reads it.
pub fn station_state_folded(
    root: &(impl acceptance::EvidenceResources + ?Sized),
    records: &[(Cid, FlowRecord)],
    station: &Station,
) -> &'static str {
    let folded = stations::folded_intents(station);
    let evidence: Vec<CommitmentEvidence> = records
        .iter()
        .filter_map(|(cid, record)| match record {
            FlowRecord::Commitment(c) if folded.iter().any(|(i, _)| c.satisfies.contains(i)) => {
                Some(commitment_evidence(root, cid, c, records, Vec::new()))
            }
            _ => None,
        })
        .collect();
    station_state_of(root, &evidence, records)
}

/// A station's state as its row reads it, from the evidence its state is computed from: the
/// newest commitment's state, then `stale: revalidate` when that claim's sealed wording no longer
/// matches the station (P2b ruling 7).
pub(super) fn station_reading_of(
    root: &(impl acceptance::EvidenceResources + ?Sized),
    records: &[(Cid, FlowRecord)],
    station: &Station,
    evidence: &[CommitmentEvidence],
) -> String {
    let state = station_state_of(root, evidence, records);
    if station_stale(root, records, station) {
        format!("{state}, {STALE_READING}")
    } else {
        state.to_string()
    }
}

/// A station's state as its row would read it in a reading whose source issues are `issues`:
/// every commitment its lineage folds in, each read with those issues, as [`reconcile_declared`]
/// reads them. What a station named in an `After:` reads when the reading shows no row for it
/// (design 2026-12-10 §15 item 6), so a plan that refers to one station reads its predecessor as
/// the habit's atom does.
pub fn station_reading(
    root: &(impl acceptance::EvidenceResources + ?Sized),
    records: &[(Cid, FlowRecord)],
    station: &Station,
    issues: &[String],
) -> String {
    let folded = stations::folded_intents(station);
    let evidence: Vec<CommitmentEvidence> = records
        .iter()
        .filter_map(|(cid, record)| match record {
            FlowRecord::Commitment(c) if folded.iter().any(|(i, _)| c.satisfies.contains(i)) => {
                Some(commitment_evidence(root, cid, c, records, issues.to_vec()))
            }
            _ => None,
        })
        .collect();
    station_reading_of(root, records, station, &evidence)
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
    // History commitments are listed but never decide (P2e ruling 2).
    let deciding: Vec<&CommitmentEvidence> = commitments.iter().filter(|c| c.decides()).collect();
    let acceptance = [
        "contested",
        "revalidation-required",
        "changes-requested",
        "acceptance-unestablished",
    ]
    .into_iter()
    .find(|state| deciding.iter().any(|c| c.acceptance == *state))
    .unwrap_or(if deciding.is_empty() {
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
        _ if deciding.is_empty() => "claim and implement the assertion, then review and accept",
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
        mappings: Vec::new(),
        gone: false,
    }
}

pub(super) fn commitment_evidence(
    root: &(impl acceptance::EvidenceResources + ?Sized),
    id: &Cid,
    commitment: &Commitment,
    records: &[(Cid, FlowRecord)],
    mut issues: Vec<String>,
) -> CommitmentEvidence {
    let _leg = super::timing::leg("evidence.commitment");
    // Records admitted siblings made on this commitment count here, as the notes their authors
    // recorded, after this device's own checks (`station_crossing::household`). They follow the
    // local records, so a local record never moves; their actor claims answer from the household.
    let household = root.household();
    let sibling = household
        .as_deref()
        .map_or(&[][..], |household| household.events(id));
    let local_len = records.len();
    let combined: Vec<(Cid, FlowRecord)>;
    let records: &[(Cid, FlowRecord)] = if sibling.is_empty() {
        records
    } else {
        combined = records.iter().chain(sibling).cloned().collect();
        &combined
    };
    let empty = super::station_crossing::household::Household::default();
    let resources = acceptance::WithHousehold::new(root, household.as_deref().unwrap_or(&empty));
    let root = &resources;
    let mut crossed = household
        .as_deref()
        .map(|household| household.lines(id).to_vec())
        .unwrap_or_default();
    // Nothing read is not nothing crossed: a household that could not be read says so, and what
    // siblings recorded on this commitment is unknown here (review of eaaa1163b570, T2).
    if let Some(why) = household.as_deref().and_then(|h| h.unreadable()) {
        crossed.push(format!(
            "unknown: what admitted siblings crossed could not be read here ({why})"
        ));
    }
    let mut fulfillments = Vec::new();
    let mut produced = Vec::new();
    let mut technical_reviews = Vec::new();
    let mut unrecognized_records = Vec::new();
    let mut decisions = Vec::new();
    let mut superseded = HashSet::<String>::new();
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
            let _validation = super::timing::leg("evidence.validate-record");
            // A sibling's acceptance whose linked record is not counted here (a third device's
            // review that has not crossed yet, say) is unknown on this device: never accepted,
            // and not a damaged record to revalidate (review of eaaa1163b570, T2). A local
            // acceptance with a missing link is damage, and still reads so.
            let unknown_link = (index >= local_len)
                .then(|| {
                    ["appointment:", "fulfillment:", "review:", "supersedes:"]
                        .into_iter()
                        .find_map(|prefix| {
                            let link: Cid = slot(e, prefix)?.parse().ok()?;
                            (!records.iter().any(|(held, _)| *held == link))
                                .then(|| (prefix.trim_end_matches(':'), link))
                        })
                })
                .flatten();
            let error = match unknown_link {
                Some((name, link)) => Err(acceptance::refused(format!(
                    "not established: unknown: its {name} {link} is not counted on this device \
                     (it has not crossed here yet, or its crossed copy is not counted; see the \
                     crossed lines)"
                ))),
                None => acceptance::validate_structure(root, records, e),
            }
            .and_then(|()| {
                if let Some(pin) = slot(e, "supersedes:") {
                    superseded.insert(pin.to_owned());
                }
                acceptance::validate_artifacts(root, records, e)
            })
            .err()
            .map(|err| err.to_string());
            decisions.push((index, *cid, e, error));
        }
    }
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
    // Sibling records follow every local record in the combined slice, but that is not their
    // order: each is placed by the fulfilment of this device it judged and by its place in its
    // own store's chain (`Order`; review of eaaa1163b570, finding E2).
    let local_produced = produced.iter().map(|(index, _)| *index).max();
    let order = Order {
        records,
        local_len,
        produced: &produced,
        household: household.as_deref(),
    };
    let baselines: Vec<Place> = if leaves.is_empty() {
        local_produced
            .map(|newest| Place::Local {
                index: newest,
                judged: Some(newest),
            })
            .into_iter()
            .collect()
    } else {
        leaves
            .iter()
            .map(|(index, cid, decision, _)| order.decision(*index, cid, decision, local_produced))
            .collect()
    };
    if !baselines.is_empty() {
        for (index, (later_id, later)) in records.iter().enumerate() {
            let place = order.place(index, later_id);
            if !baselines.iter().all(|baseline| place.is_after(baseline)) {
                continue;
            }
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
    // A household that could not be read hides what siblings recorded here, a red or a second
    // decision among them, so `accepted` is withheld: the local acceptance stays in the evidence
    // and the reason is said (review of 627ffe224a07). A household read as empty, or a view that
    // reads none (a captured one), leaves the reading as it was.
    if status == "accepted" {
        if let Some(why) = household.as_deref().and_then(|h| h.unreadable()) {
            status = "acceptance-unestablished";
            issues.push(format!(
                "not established: unknown: accepted here, but what admitted siblings recorded on \
                 this commitment could not be read ({why}); not reported as accepted until it can be"
            ));
        }
    }
    fulfillments.sort();
    technical_reviews.sort();
    unrecognized_records.sort();
    let mut acceptance_records: Vec<_> = decisions
        .iter()
        .map(|(_, cid, _, _)| cid.to_string())
        .collect();
    acceptance_records.sort();
    let independence = (status == "accepted" || status == "changes-requested")
        .then(|| leaves.first())
        .flatten()
        .filter(|(index, _, _, _)| *index >= local_len)
        .and_then(|(_, _, decision, _)| slot(decision, "independence:"))
        .map(|criterion| {
            format!(
                "{criterion}: {}",
                super::station_crossing::household::criterion_text(criterion)
            )
        });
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
        lineage: None,
        spec: None,
        issues,
        crossed,
        independence,
    }
}

/// Where one record of a commitment's combined evidence stands, for the one question the
/// revalidation scan asks: is it later than this decision? (review of eaaa1163b570, finding E2.)
/// A sibling's ledger is not interleaved with this one, so a sibling record is ordered only by
/// what is known: the fulfilment of this device it judged, and its place in its own chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// A record of this device's own ledger, at `index`; as a decision, `judged` is the index of
    /// the fulfilment it pins, when that is one of this commitment's productions here.
    Local { index: usize, judged: Option<usize> },
    /// A counted sibling record: the index of this device's fulfilment it judged (`None`: it names
    /// none produced here), and its store's chain with its place in that chain's counted prefix.
    Sibling {
        judged: Option<usize>,
        chain: Option<(Cid, usize)>,
    },
}

impl Place {
    fn judged(&self) -> Option<usize> {
        match self {
            Place::Local { judged, .. } | Place::Sibling { judged, .. } => *judged,
        }
    }

    /// Whether a record at this place is later than the decision at `baseline`. Where the order
    /// is not known, the answer is yes: an unordered red is never hidden behind an acceptance.
    /// - Two local records: by ledger index, as before.
    /// - A local record against a sibling's decision: later than the fulfilment that decision
    ///   judged.
    /// - Two records of one sibling chain: by their place in it.
    /// - Otherwise a sibling record is later unless it judged an older fulfilment than the
    ///   decision did: a red on F1 says nothing against an acceptance of F2, while a red on the
    ///   same fulfilment, or on none known here, counts.
    fn is_after(&self, baseline: &Place) -> bool {
        match (self, baseline) {
            (Place::Local { index, .. }, Place::Local { index: base, .. }) => index > base,
            (Place::Local { index, .. }, Place::Sibling { judged, .. }) => {
                judged.is_none_or(|judged| *index > judged)
            }
            (
                Place::Sibling {
                    chain: Some((store, order)),
                    ..
                },
                Place::Sibling {
                    chain: Some((base_store, base_order)),
                    ..
                },
            ) if store == base_store => order > base_order,
            (Place::Sibling { judged, .. }, _) => match (judged, baseline.judged()) {
                (Some(judged), Some(base)) => *judged >= base,
                _ => true,
            },
        }
    }
}

/// What places a commitment's records: the combined slice, where the local records end, this
/// commitment's productions here, and the household's placements of the sibling records.
struct Order<'a> {
    records: &'a [(Cid, FlowRecord)],
    local_len: usize,
    produced: &'a [(usize, Cid)],
    household: Option<&'a super::station_crossing::household::Household>,
}

impl Order<'_> {
    /// The index of `fulfilment` among this commitment's productions here.
    fn production(&self, fulfilment: &Cid) -> Option<usize> {
        self.produced
            .iter()
            .map(|(index, _)| *index)
            .find(|index| self.records[*index].0 == *fulfilment)
    }

    fn place(&self, index: usize, cid: &Cid) -> Place {
        if index < self.local_len {
            return Place::Local {
                index,
                judged: None,
            };
        }
        let placed = self.household.and_then(|household| household.placed(cid));
        Place::Sibling {
            judged: placed
                .and_then(|p| p.judged)
                .and_then(|fulfilment| self.production(&fulfilment)),
            chain: placed.map(|p| (p.store, p.order)),
        }
    }

    /// A decision's place: where it stands, and the fulfilment it pins (a sibling's that names
    /// none known here is read from `newest`, this device's newest production).
    fn decision(
        &self,
        index: usize,
        cid: &Cid,
        decision: &FlowEvent,
        newest: Option<usize>,
    ) -> Place {
        let pinned = slot(decision, "fulfillment:")
            .and_then(|pin| pin.parse::<Cid>().ok())
            .and_then(|fulfilment| self.production(&fulfilment));
        match self.place(index, cid) {
            Place::Local { index, .. } => Place::Local {
                index,
                judged: pinned,
            },
            Place::Sibling { judged, chain } => Place::Sibling {
                judged: judged.or(pinned).or(newest),
                chain,
            },
        }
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
            if let Some(d) = assertion
                .station
                .as_ref()
                .and_then(|s| s.declaration.as_ref())
            {
                render_declaration(&mut text, d);
            }
            if let Some(waiting) = assertion.station.as_ref().and_then(|s| s.waiting.as_ref()) {
                let _ = writeln!(text, "      {}", waiting.line());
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
                if let Some(lineage) = &c.lineage {
                    let _ = writeln!(text, "      {lineage}");
                }
                if let Some(spec) = &c.spec {
                    let _ = writeln!(text, "      spec: {spec}");
                }
                for issue in &c.issues {
                    let _ = writeln!(text, "      {issue}");
                }
            }
            for mapping in &assertion.mappings {
                render_mapping(&mut text, mapping);
            }
        }
        if !self.lines.is_empty() {
            let _ = writeln!(
                text,
                "  PLAN LINES ({}; named lines of habits that have a stations file)",
                self.lines.len()
            );
            for line in self.lines.iter().take(limit) {
                let _ = writeln!(
                    text,
                    "    {}:{} {} — {}{}",
                    line.path,
                    line.line,
                    line.address,
                    line.reading,
                    line.differs
                        .as_deref()
                        .map(|d| format!("; {d}"))
                        .unwrap_or_default()
                );
                if let Some(command) = &line.command {
                    let _ = writeln!(text, "      declare it: {command}");
                }
            }
        }
        for file in &self.files {
            let _ = writeln!(
                text,
                "  STATIONS FILE {} (habit {}; {}{})",
                file.path,
                file.habit,
                file.spec.as_deref().unwrap_or("no spec"),
                if file.uncommitted {
                    ", uncommitted".to_string()
                } else {
                    format!(", read at {}", file.revision)
                }
            );
            if let Some(unreadable) = &file.unreadable {
                let _ = writeln!(text, "    {unreadable}");
            }
            for over in &file.passed_over {
                let _ = writeln!(
                    text,
                    "    revision {over} does not parse; lineage passes over it"
                );
            }
            if let Some(history) = &file.history {
                let _ = writeln!(text, "    history: {history}");
            }
        }
        if !self.mappings.is_empty() {
            let _ = writeln!(text, "  MAPPINGS ({})", self.mappings.len());
            for mapping in self.mappings.iter().take(limit) {
                render_mapping(&mut text, mapping);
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

/// What a station's stations file says of it: where, which revision, its checks and lineage.
fn render_declaration(text: &mut String, d: &stations::FileStation) {
    use std::fmt::Write;
    let _ = writeln!(
        text,
        "      declared in its stations file at {}{}",
        d.revision,
        d.spec
            .as_deref()
            .map(|s| format!(" ({s})"))
            .unwrap_or_default()
    );
    for check in &d.checks {
        match (&check.command, check.reading) {
            (Some(command), _) => {
                let _ = writeln!(text, "      check {}: {command}", check.id);
            }
            (None, reading) => {
                let _ = writeln!(
                    text,
                    "      check {}: {}",
                    check.id,
                    reading.unwrap_or(super::station_files::UNKNOWN_CHECK)
                );
            }
        }
    }
    if let Some(checked) = d.checked {
        let _ = writeln!(text, "      {checked}");
    }
    for link in &d.lineage {
        let _ = writeln!(
            text,
            "      {} {}{}",
            link.relation.label(),
            link.station,
            link.via
                .as_deref()
                .map(|v| format!(" (through {v})"))
                .unwrap_or_default()
        );
    }
    for reference in &d.references {
        let _ = writeln!(text, "      referred to at {reference}");
    }
}

/// One mapping under its station: the old intent, how it reads, and the records it joins.
fn render_mapping(text: &mut String, mapping: &super::mapping::MappingReading) {
    use std::fmt::Write;
    let found: Vec<&str> = mapping.found_in.iter().map(|p| p.0.as_str()).collect();
    let _ = writeln!(
        text,
        "      mapped from {} ({}; {}) — {} · authority: {}",
        mapping.legacy_intent,
        mapping.legacy_id.as_deref().unwrap_or("no id"),
        if found.is_empty() {
            "not found".to_string()
        } else {
            format!("in {}", found.join(", "))
        },
        mapping.reading,
        mapping.authority
    );
    for record in &mapping.records {
        let _ = writeln!(
            text,
            "        {} {} ({}, in {}){}",
            record.kind,
            record.record,
            record.reading,
            record
                .found_in
                .iter()
                .map(|p| p.0.as_str())
                .collect::<Vec<_>>()
                .join(", "),
            record
                .independence
                .as_deref()
                .map(|i| format!(" · independence: {i}"))
                .unwrap_or_default()
        );
    }
}
