//! `epr flow fulfill <report.json>` — the a2o-verdict → REA-fulfillment emitter (spec §5
//! joint 5, slice-3's a2o leg,
//! `genesis/docs/superpowers/specs/2026-07-18-epr-rea-valueflow-fabric-design.md`).
//!
//! Reads a sprint-report's `summary.byConcern` rollup and, for each concern's distinct
//! `scenarios[].surface` (a repo-relative feature-file path under `genesis/a2o`), resolves
//! the ONE open `a2o:scenario-green` `Commitment` the `project` command minted for that
//! feature file (`project.rs::derive_scenario`), then:
//!
//! - **all-green** (`failed==0 && pending==0 && passed>0`) and not yet discharged → append a
//!   `Produce` `FlowEvent` fulfilling the commitment (unit `green-run`).
//! - **all-green**, discharged, and the LATEST event associated with the commitment — ordered
//!   by `occurred_at` (RFC3339), tie-broken by sidecar append order, mirroring
//!   `.claude/scripts/saga-status.py`'s `index_flow_state`/`_sort_key` EXACTLY (see
//!   `read::commitment_latest_event`) — is a `Dismiss` → **regression re-commitment**: append a
//!   fresh `Produce` `FlowEvent` (unit `green-run`) re-fulfilling it, counted `refulfilled` —
//!   distinct from `fulfilled_new` (a first-ever fulfillment) and `already_fulfilled`
//!   (steady-state, nothing to do). Without this, a chapter that regresses once (a red run
//!   after a prior green) stays "regressed" forever even after CI goes green again, because the
//!   ordinary `discharged` check only asks "was there ever a Produce", not "is the LATEST event
//!   (by time) a Produce" — saga-status reads the same sidecar and derives its `regressed`
//!   state from that same latest-BY-TIME-event question, so the two tools must agree on
//!   "latest". Ordering by *append* order alone (the pre-fix behavior) diverges from
//!   saga-status under replay/backfill: a delayed green report can append AFTER a chronologically
//!   newer Dismiss, making append-order "latest" say Produce while time-order (saga-status'
//!   truth) still correctly says Dismiss — exactly the bug this fix closes.
//! - This regression re-commitment is additionally gated on **freshness**: the incoming
//!   report's `generatedAt` must be STRICTLY NEWER (same timestamp-comparison rule) than the
//!   latest Dismiss's `occurredAt`. A backfilled OLD green report must never re-produce over a
//!   chronologically newer regression still standing — that's counted `skipped_stale_recovery`,
//!   not `refulfilled`.
//! - **all-green**, discharged, and the latest associated event (by time) is a `Produce` (no
//!   intervening regression, or a regression already re-committed) → no-op, counted
//!   `already_fulfilled`.
//! - **red** (`failed>0`) and discharged → append a `Dismiss` `FlowEvent` (unit `red-run`,
//!   `fulfills` empty) — a regression on a previously-green chapter.
//! - **red** and never discharged → no-op, counted `skipped_red` (nothing to reverse).
//! - **neither green nor red** (still `pending`) → no-op, counted `skipped_pending`.
//!
//! Identity is the atom CID exactly as everywhere else in this crate: an event's CID is
//! fully determined by its fields (including `occurred_at`, sourced from the report's own
//! `generatedAt` — never a wall-clock read), so re-running the SAME report is naturally a
//! no-op. For a first-ever fulfillment this is the `discharged`-set check before an event is
//! even constructed; for a regression re-commitment, re-running the SAME recovery report
//! finds the LATEST event is now the recovery `Produce` itself (not a `Dismiss` anymore), so
//! the second run falls into the ordinary `already_fulfilled` no-op path without ever
//! re-examining the atom-CID dedupe — the state-machine already advanced. `--dry-run` runs the
//! full matching pass and skips only the append.

use crate::flow::ledger_view::{LocalFlowStore, LocalFlowTransaction};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use cid::Cid;
use elohim_epr_rea::{
    AgentRef, CommitmentState, FlowEvent, FlowRecord, FlowStore, Magnitude, ReaVerb,
};
use serde::{Deserialize, Serialize};

use super::note::{named_identity, non_empty, resolve_attribution, NoteActor};
use super::read::{commitment_latest_event, is_strictly_newer, OccurredAtKey};
use super::{
    body_cid_of_file, confine_under, head_commit_provenance, rel_to_root, FlowError, FlowResult,
};

/// The synthetic CI agent standing in for the a2o run that observed the verdict.
const CI_AGENT: &str = "ci:dataplane";

// ---------------------------------------------------------------------------
// Sprint-report shape (only the fields `fulfill` reads — schema:
// genesis/a2o/schemas/sprint-report.schema.json)
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SprintReport {
    generated_at: String,
    run_id: String,
    summary: Summary,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Summary {
    #[serde(default)]
    by_concern: BTreeMap<String, ConcernRollup>,
}

#[derive(Debug, Deserialize)]
struct ConcernRollup {
    #[serde(default)]
    passed: u32,
    #[serde(default)]
    failed: u32,
    #[serde(default)]
    pending: u32,
    #[serde(default)]
    scenarios: Vec<ConcernScenario>,
}

#[derive(Debug, Deserialize)]
struct ConcernScenario {
    surface: String,
}

// ---------------------------------------------------------------------------
// Options + summary
// ---------------------------------------------------------------------------

pub struct FulfillOptions {
    pub dry_run: bool,
    /// Joined with a scenario's `surface` (`{prefix}/{surface}`) to resolve the commitment
    /// path a report's feature-file surface refers to. Defaults to `genesis/a2o` — cucumber
    /// surfaces are repo-relative under that directory.
    pub surface_prefix: String,
}

impl Default for FulfillOptions {
    fn default() -> Self {
        Self {
            dry_run: false,
            surface_prefix: "genesis/a2o".to_string(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct FulfillSummary {
    pub run_id: String,
    pub generated_at: String,
    pub dry_run: bool,
    pub fulfilled_new: usize,
    pub already_fulfilled: usize,
    /// A regression re-commitment: the commitment was discharged, then regressed (its
    /// LATEST-BY-TIME associated event was a `Dismiss`), and this all-green report re-fulfills
    /// it with a fresh `Produce` — distinct from a first-ever `fulfilled_new`.
    pub refulfilled: usize,
    /// A regressed commitment's LATEST-BY-TIME event is a `Dismiss`, but this all-green
    /// report's `generatedAt` is NOT strictly newer than that Dismiss's `occurredAt` — a
    /// backfilled/delayed old green report arriving after a chronologically newer regression.
    /// The newer regression stands; no recovery `Produce` is emitted.
    pub skipped_stale_recovery: usize,
    pub skipped_red: usize,
    pub skipped_pending: usize,
    pub regressions_dismissed: usize,
    pub unmatched_surfaces: Vec<String>,
}

impl FulfillSummary {
    pub fn render(&self) {
        println!(
            "epr flow fulfill — run {} @ {}",
            self.run_id, self.generated_at
        );
        if self.dry_run {
            println!("  (dry run — no records appended)");
        }
        println!("  fulfilled (new):       {}", self.fulfilled_new);
        println!("  re-fulfilled (recovery): {}", self.refulfilled);
        println!("  already fulfilled:     {}", self.already_fulfilled);
        println!(
            "  skipped (stale recovery): {}",
            self.skipped_stale_recovery
        );
        println!("  skipped (red):         {}", self.skipped_red);
        println!("  skipped (pending):     {}", self.skipped_pending);
        println!("  regressions dismissed: {}", self.regressions_dismissed);
        println!("  unmatched surfaces:    {}", self.unmatched_surfaces.len());
        if !self.unmatched_surfaces.is_empty() {
            for s in &self.unmatched_surfaces {
                println!("    ? {s}");
            }
            println!(
                "    hint: run `epr flow project` first to mint commitments for every feature"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// fulfill
// ---------------------------------------------------------------------------

pub fn fulfill(
    root: &Path,
    report_path: &Path,
    opts: &FulfillOptions,
) -> FlowResult<FulfillSummary> {
    let text = std::fs::read_to_string(report_path).map_err(|source| FlowError::Read {
        path: report_path.to_path_buf(),
        source,
    })?;
    let report: SprintReport = serde_json::from_str(&text)?;

    let mut store = LocalFlowStore::open(root)?.transaction()?;
    let records = store.records()?;

    // Index open scenario commitments: `classified_as == ["a2o:scenario-green", <path>]`,
    // state Active. `classified_as[1]` is the repo-relative feature-file path
    // (`project.rs::derive_scenario`).
    let mut commitments: Vec<(Cid, String)> = Vec::new();
    for (cid, record) in &records {
        let FlowRecord::Commitment(c) = record else {
            continue;
        };
        if c.state != CommitmentState::Active {
            continue;
        }
        let classified = &c.resource_spec.classified_as;
        if classified.first().map(String::as_str) != Some("a2o:scenario-green") {
            continue;
        }
        if let Some(path) = classified.get(1) {
            commitments.push((*cid, path.clone()));
        }
    }

    // The discharged set — exactly the walk.rs:170-179 derivation: any event whose
    // `fulfills` names the commitment. `Dismiss` events carry an empty `fulfills`, so only
    // a prior `Produce` fulfillment ever discharges a commitment here.
    let discharged: HashSet<Cid> = records
        .iter()
        .filter_map(|(_, record)| match record {
            FlowRecord::Event(e) => Some(e.fulfills.clone()),
            _ => None,
        })
        .flatten()
        .collect();

    let existing_cids: HashSet<Cid> = records.iter().map(|(cid, _)| *cid).collect();
    let repo_scope = super::repository_scope(root)?;

    let mut summary = FulfillSummary {
        run_id: report.run_id.clone(),
        generated_at: report.generated_at.clone(),
        dry_run: opts.dry_run,
        fulfilled_new: 0,
        already_fulfilled: 0,
        refulfilled: 0,
        skipped_stale_recovery: 0,
        skipped_red: 0,
        skipped_pending: 0,
        regressions_dismissed: 0,
        unmatched_surfaces: Vec::new(),
    };

    let mut to_append: Vec<FlowRecord> = Vec::new();
    let mut staged_cids: HashSet<Cid> = HashSet::new();
    let prefix = opts.surface_prefix.trim_end_matches('/');

    let stories = super::walk::story_concerns(root);
    let tagged: HashSet<_> = stories.values().flatten().collect();
    for (concern, rollup) in &report.summary.by_concern {
        let all_green = rollup.failed == 0 && rollup.pending == 0 && rollup.passed > 0;
        let is_red = rollup.failed > 0;

        let mut surfaces: Vec<&str> = rollup
            .scenarios
            .iter()
            .map(|s| s.surface.as_str())
            .collect();
        surfaces.sort_unstable();
        surfaces.dedup();

        for surface in surfaces {
            let joined = format!("{prefix}/{surface}");
            let candidates: Vec<&(Cid, String)> = commitments
                .iter()
                .filter(|(_, path)| path.ends_with(&joined))
                .collect();

            let (commit_cid, commit_path) = match candidates.len() {
                0 => {
                    summary.unmatched_surfaces.push(surface.to_string());
                    continue;
                }
                1 => candidates[0],
                _ => {
                    let list: Vec<&str> =
                        candidates.iter().map(|(_, path)| path.as_str()).collect();
                    return Err(FlowError::InvalidArguments(format!(
                        "ambiguous surface `{surface}` (concern `{concern}`) matches {} \
                         commitments — never guess: {}",
                        list.len(),
                        list.join(", ")
                    )));
                }
            };

            // A rollup for a different tag on this surface proves nothing
            // about the declared check. Keep legacy untagged stories usable.
            let proof = if tagged.contains(commit_path) {
                if !stories
                    .get(concern)
                    .is_some_and(|paths| paths.contains(commit_path))
                {
                    summary.unmatched_surfaces.push(surface.to_string());
                    continue;
                }
                vec![format!("concern:{concern}")]
            } else {
                Vec::new()
            };

            if all_green {
                if discharged.contains(commit_cid) {
                    let body = body_cid_of_file(&root.join(commit_path));
                    let previous = if let Some(check) = proof.first() {
                        latest_check(&records, commit_cid, check, body).map(|e| {
                            let exact = e.action == ReaVerb::Produce
                                && e.classified_as == proof
                                && Some(e.resource) == body;
                            (exact, e.occurred_at.clone())
                        })
                    } else {
                        commitment_latest_event(&records, commit_cid)
                            .map(|(action, at)| (action != ReaVerb::Dismiss, at))
                    };
                    if let Some((exact, at)) = previous {
                        if exact {
                            summary.already_fulfilled += 1;
                            continue;
                        }
                        if !is_strictly_newer(&report.generated_at, &at) {
                            summary.skipped_stale_recovery += 1;
                            continue;
                        }
                    }
                }
                let resource = body_cid_of_file(&root.join(commit_path))
                    .ok_or_else(|| FlowError::UnknownResource(commit_path.clone()))?;
                let event = FlowEvent {
                    action: ReaVerb::Produce,
                    provider: AgentRef(CI_AGENT.to_string()),
                    receiver: super::repository_agent(root)?,
                    resource,
                    quantity: Magnitude::Count {
                        value: 1.0,
                        unit: "green-run".to_string(),
                    },
                    process: None,
                    in_scope_of: repo_scope,
                    fulfills: vec![*commit_cid],
                    satisfies: Vec::new(),
                    classified_as: proof,
                    occurred_at: report.generated_at.clone(),
                };
                stage_or_count(
                    event,
                    &existing_cids,
                    &mut staged_cids,
                    &mut to_append,
                    if discharged.contains(commit_cid) {
                        &mut summary.refulfilled
                    } else {
                        &mut summary.fulfilled_new
                    },
                    &mut summary.already_fulfilled,
                )?;
            } else if is_red {
                if !discharged.contains(commit_cid) {
                    summary.skipped_red += 1;
                    continue;
                }
                let resource = body_cid_of_file(&root.join(commit_path))
                    .ok_or_else(|| FlowError::UnknownResource(commit_path.clone()))?;
                let event = FlowEvent {
                    action: ReaVerb::Dismiss,
                    provider: AgentRef(CI_AGENT.to_string()),
                    receiver: super::repository_agent(root)?,
                    resource,
                    quantity: Magnitude::Count {
                        value: 1.0,
                        unit: "red-run".to_string(),
                    },
                    process: None,
                    in_scope_of: repo_scope,
                    fulfills: Vec::new(),
                    satisfies: Vec::new(),
                    classified_as: proof,
                    occurred_at: report.generated_at.clone(),
                };
                // A Dismiss that duplicates one already in the sidecar (same report,
                // already dismissed) is a true no-op — it does not recount the regression.
                let mut discard = 0usize;
                stage_or_count(
                    event,
                    &existing_cids,
                    &mut staged_cids,
                    &mut to_append,
                    &mut summary.regressions_dismissed,
                    &mut discard,
                )?;
            } else {
                summary.skipped_pending += 1;
            }
        }
    }

    if !opts.dry_run {
        store.append_batch(to_append)?;
    }

    Ok(summary)
}

/// One feature can declare multiple concerns. A sibling verdict is
/// neither a recovery nor a regression of the requested concern. Keep
/// unlabelled historical evidence for ordering, never for exact credit.
pub(super) fn latest_check<'a>(
    records: &'a [(Cid, FlowRecord)],
    id: &Cid,
    check: &str,
    body: Option<Cid>,
) -> Option<&'a FlowEvent> {
    records
        .iter()
        .filter_map(|(_, row)| {
            let FlowRecord::Event(e) = row else {
                return None;
            };
            if e.provider.0 != CI_AGENT
                || !(e.classified_as.is_empty()
                    || matches!(e.classified_as.as_slice(), [tag] if tag == check))
            {
                return None;
            }
            match e.action {
                ReaVerb::Produce if e.fulfills.contains(id) => Some(e),
                ReaVerb::Dismiss if Some(e.resource) == body => Some(e),
                _ => None,
            }
        })
        .max_by_key(|e| {
            (
                OccurredAtKey::parse(&e.occurred_at),
                e.action == ReaVerb::Dismiss,
            )
        })
}

/// Stage a freshly-built event for append unless its atom CID is already present (either in
/// the sidecar from a prior run, or already staged earlier in THIS run) — the idempotency
/// mechanism shared with `project`'s dedup-by-CID.
fn stage_or_count(
    event: FlowEvent,
    existing_cids: &HashSet<Cid>,
    staged_cids: &mut HashSet<Cid>,
    to_append: &mut Vec<FlowRecord>,
    new_counter: &mut usize,
    present_counter: &mut usize,
) -> FlowResult<()> {
    let record = FlowRecord::Event(event);
    let cid = record.cid()?;
    if existing_cids.contains(&cid) || staged_cids.contains(&cid) {
        *present_counter += 1;
    } else {
        staged_cids.insert(cid);
        to_append.push(record);
        *new_counter += 1;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// The task-report arm: `epr flow fulfill --on <commitment|gap-id> --report … --status …`
//
// A SECOND ARM ON ONE VERB, not a second verb. The positional sprint-report path above is
// untouched — its records, its counters and its CIDs are byte-identical — because a2o's
// scenario-green discharge is a CI observation and this one is an authored delivery, and the
// two must stay distinguishable in the ledger while meaning the same thing to the drain: an
// event whose `fulfills` names a commitment.
//
// The status gate is the load-bearing part. `NEEDS_CONTEXT`, `BLOCKED` and `HOLD` are REFUSED
// rather than recorded as a weaker discharge, because the dev-system-equilibrium habit's
// outflow classifier keys on `fulfills` — a non-discharging status that emitted the field would
// read as a drain that never happened, which is exactly the over-claim that habit's invariant
// names. The refusal names `note --kind observation` as the record those three actually want.
// ---------------------------------------------------------------------------

/// The unit a task-report discharge is counted in — distinct from `green-run` so a CI verdict
/// and an authored delivery can never be folded together by a unit-keyed stock.
const TASK_REPORT_UNIT: &str = "task-report";

const REPORT_SLOT_PREFIX: &str = "report:";
const EVIDENCE_SLOT_PREFIX: &str = "evidence:";
const COMMIT_SLOT_PREFIX: &str = "commit:";

/// The two statuses that DISCHARGE a commitment.
const DISCHARGING: [&str; 2] = ["DONE", "DONE_WITH_CONCERNS"];

/// The three that do not, and that this verb refuses by name.
const NON_DISCHARGING: [&str; 3] = ["NEEDS_CONTEXT", "BLOCKED", "HOLD"];

/// What the caller asked for, already split out of argv.
pub struct FulfillOnRequest<'a> {
    pub on: &'a str,
    pub report: &'a str,
    pub status: &'a str,
    pub commits: &'a [String],
    pub actor: &'a NoteActor,
    /// The arguments the verb was given, after `fulfill`, so a refusal can print the exact command
    /// to repeat with every one of them kept. Empty for a library caller; the refusal then builds
    /// the command from the fields above.
    pub argv: &'a [String],
}

/// The machine-facing result of one task-report fulfilment.
#[derive(Debug, Serialize)]
pub struct FulfillOnOutcome {
    pub commitment: String,
    /// The commitment's subject slot — the gap id, when it has one.
    pub gap_id: String,
    pub status: String,
    /// The report's repo-relative path.
    pub report: String,
    /// The report's canonical body address — the evidence, carried by reference.
    pub evidence: String,
    pub commits: Vec<String>,
    pub provider: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub steward: Option<String>,
    pub occurred_at: String,
    /// The event's atom address, absent when nothing was minted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub record_cid: Option<String>,
    pub appended: bool,
    /// `true` when the commitment was ALREADY discharged, so this call appended nothing.
    pub already_fulfilled: bool,
    /// On a station: the `path:line` whose box this checkout now shows ticked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ticked: Option<String>,
    /// On a station whose line could not be ticked here: why. The record stands.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tick_missing: Option<String>,
    /// On a station: each observation or correction on it that no later note closes. Reported,
    /// never refused; omitted when there are none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub open_findings: Vec<OpenFinding>,
}

/// One finding a fulfilment leaves open on its station, with the note that would disposition it.
#[derive(Debug, Serialize)]
pub struct OpenFinding {
    pub cid: String,
    /// `run:observation` or `run:correction`.
    pub kind: String,
    /// The subject label the finding was written under, which its closure must repeat.
    pub subject: String,
    pub reason: String,
    /// The closing note to run: one shell command whose `--reason` is a placeholder for one of
    /// the three dispositions (became a position, superseded, or understood with no action).
    pub close: String,
}

impl FulfillOnOutcome {
    pub fn render(&self) {
        println!("fulfill {} → {}", self.status, self.gap_id);
        println!("        report: {} ({})", self.report, self.evidence);
        if !self.commits.is_empty() {
            println!("        commits: {}", self.commits.join(", "));
        }
        println!("        by: {}", self.provider);
        if let Some(steward) = &self.steward {
            println!("        steward: {steward}");
        }
        if let Some(at) = &self.ticked {
            println!("        box: {at} ticked");
        }
        if let Some(why) = &self.tick_missing {
            println!("        box: not ticked — {why} (the record stands)");
        }
        if self.already_fulfilled {
            println!("        (already discharged — no-op)");
        } else if !self.appended {
            println!("        (already recorded — no-op)");
        }
        if !self.open_findings.is_empty() {
            println!(
                "        findings left open: {} — incomplete until each is dispositioned as became \
                 a position, superseded, or understood with no action",
                self.open_findings.len()
            );
            println!("          reason, one of: {DISPOSITIONS}");
            for finding in &self.open_findings {
                let reason: String = finding.reason.chars().take(120).collect();
                let cut = if finding.reason.chars().count() > 120 {
                    "…"
                } else {
                    ""
                };
                println!("          {} {} — {reason}{cut}", finding.kind, finding.cid);
                println!("            {}", finding.close);
            }
        }
    }
}

/// The reason a printed closing command carries until its reader writes the disposition.
const DISPOSITION_PLACEHOLDER: &str = "<disposition>";

/// The three dispositions a closing note's reason takes, as text for a person to choose from. They
/// stay out of the command itself, so a copied command is one command.
const DISPOSITIONS: &str = "became <policy id@version, guard or .epr-meta path> · superseded by \
                            <CID> · understood, no action: <why>";

mod station_notes;
pub(super) use station_notes::StationNotes;

/// Normalize and gate `--status`.
///
/// Case and hyphens are forgiven (`done-with-concerns` is the same declaration as
/// `DONE_WITH_CONCERNS`); the VOCABULARY is not. An unknown status is refused naming all five,
/// because a status this verb silently accepted would classify a delivery by a word nothing
/// downstream reads.
fn gate_status(raw: &str) -> FlowResult<String> {
    let normalized = raw.trim().to_ascii_uppercase().replace('-', "_");
    if DISCHARGING.contains(&normalized.as_str()) {
        return Ok(normalized);
    }
    if NON_DISCHARGING.contains(&normalized.as_str()) {
        return Err(FlowError::InvalidArguments(format!(
            "status `{normalized}` does not discharge a commitment — only {} do. \
             Record it instead as `epr flow note --on <gap-id> --kind observation --reason '…'`; \
             a non-discharging status that emitted `fulfills` would read as a drain that never \
             happened",
            DISCHARGING.join(" and ")
        )));
    }
    Err(FlowError::InvalidArguments(format!(
        "unknown --status `{raw}` — the report vocabulary is closed: {}|{}",
        DISCHARGING.join("|"),
        NON_DISCHARGING.join("|")
    )))
}

/// `epr flow fulfill --on <commitment-cid|gap-id> --report <path> --status <STATUS>`.
///
/// Two phases, the idiom this family uses everywhere: Phase 1 resolves and refuses, Phase 2
/// appends exactly one record or none.
pub fn fulfill_on(root: &Path, request: &FulfillOnRequest) -> FlowResult<FulfillOnOutcome> {
    fulfill_with_projection(root, false, request)
}

pub(super) fn fulfill_with_projection(
    root: &Path,
    defer_tick: bool,
    request: &FulfillOnRequest,
) -> FlowResult<FulfillOnOutcome> {
    // The owner check `claim` applies (P2c ruling 2): a session label the caller does not own is
    // refused here, before any read, by the same function.
    let envelope = crate::session_envelope::live_guard(request.actor.session.as_deref(), root)
        .map_err(FlowError::InvalidArguments)?;
    let root = envelope.root.as_path();
    // Current attribution reads the envelope; take its scope before the flow lock,
    // matching closure's sessions-before-flow order.
    let _scope = request
        .actor
        .session
        .as_deref()
        .map(crate::session_envelope::covenant_scope)
        .transpose()
        .map_err(FlowError::InvalidArguments)?;
    let on = non_empty(request.on, "--on")?;
    let report_rel = non_empty(request.report, "--report")?;
    let status = gate_status(request.status)?;
    let named = named_identity(request.actor.as_ref.as_deref())?;

    let mut store = LocalFlowStore::open(root)?.transaction()?;
    let records = store.records()?;
    let (commit_cid, commitment) = resolve_commitment(root, on, &records)?;
    // The one station join (P2c ruling 1), read from the commitment and never from whether its
    // intent record is present (P2b ruling 3). A label that disagrees with `satisfies` is
    // malformed, and is not fulfilled as a commitment on no station.
    let mut station_intent = None;
    let station = match super::stations::station_join(&records, &commitment) {
        super::stations::StationJoin::None => None,
        super::stations::StationJoin::Station { address, intent } => {
            // A fulfil on a station applies only to its newest commitment, by address or by
            // exact CID (P2f ruling 2): history is reached by exact CID for notes and reviews,
            // never fulfilled, so nothing is appended and nothing is ticked.
            let folded = super::reconciliation::station_folded_for(root, &address, intent);
            match super::reconciliation::station_newest(root, &records, &folded) {
                Some((newest, provider, state)) if newest != commit_cid => {
                    return Err(FlowError::InvalidArguments(format!(
                        "fulfil on station `{address}` refused: commitment {commit_cid} is \
                         history; the station's newest commitment is {newest} (by {provider}), \
                         which is {state}. Next: {}. A fulfil applies only to the newest \
                         commitment; history CIDs are for notes and reviews only",
                        super::reconciliation::next_step(
                            super::reconciliation::StationSet::Standing,
                            state,
                            &address
                        )
                    )))
                }
                _ => {
                    station_intent = Some(intent);
                    Some(address)
                }
            }
        }
        super::stations::StationJoin::Disagrees { address, label, .. } => {
            return Err(FlowError::InvalidArguments(format!(
                "not established: station label disagrees — commitment {commit_cid} satisfies \
                 station `{address}`'s intent, but its label reads `{}`",
                label.as_deref().unwrap_or("(none)")
            )))
        }
    };

    let canonical_root = std::fs::canonicalize(root).map_err(|source| FlowError::Read {
        path: root.to_path_buf(),
        source,
    })?;
    let report_abs = if Path::new(report_rel).is_absolute() {
        std::path::PathBuf::from(report_rel)
    } else {
        canonical_root.join(report_rel)
    };
    let report_abs = confine_under(&canonical_root, &report_abs)?;
    let evidence = body_cid_of_file(&report_abs).ok_or_else(|| {
        FlowError::UnknownResource(format!(
            "{report_rel} (named by --report, but it cannot be read) — \
             the evidence is carried by address, so the report must exist to have one"
        ))
    })?;
    let report_label = rel_to_root(&canonical_root, &report_abs);

    let (author, occurred_at) = head_commit_provenance(root).ok_or_else(|| {
        FlowError::InvalidArguments(format!(
            "cannot date a fulfilment in `{}`: git has no HEAD commit to date it against",
            root.display()
        ))
    })?;
    let attribution = resolve_attribution(root, named, request.actor.session.as_deref(), &author);
    if let Some(address) = &station {
        verified_station_actor(root, request, address, &commit_cid, &records, &attribution)?;
    }

    // The local planning host verifies, reviews and replays one immutable
    // revision. A check mark is a later projection of its native record.
    if defer_tick
        && (!matches!(
            station.as_deref(),
            Some("planning-converges/Resiliency" | "planning-converges/Lenses")
        ) || request.commits.len() != 1
            || request.actor.session.is_none()
            || request.actor.as_ref.is_some())
    {
        return Err(FlowError::InvalidArguments(
            "deferred tick requires one pilot revision and a registered implementer".into(),
        ));
    }
    let gap_id = commitment
        .resource_spec
        .classified_as
        .get(1)
        .cloned()
        .unwrap_or_else(|| commit_cid.to_string());

    // Already discharged? The crate's one derivation of it — any event whose `fulfills` names
    // the commitment — so this verb, `claim`, `walk` and the stock fold never disagree.
    let already_fulfilled = records.iter().any(|(_, record)| match record {
        FlowRecord::Event(e) => e.fulfills.contains(&commit_cid),
        _ => false,
    });

    let mut classified_as = Vec::with_capacity(4 + request.commits.len());
    classified_as.push(format!("{REPORT_SLOT_PREFIX}{status}"));
    classified_as.push(gap_id.clone());
    classified_as.push(format!("{EVIDENCE_SLOT_PREFIX}{evidence}"));
    let mut commits = Vec::with_capacity(request.commits.len());
    for sha in request.commits {
        let sha = non_empty(sha, "--commit")?.to_string();
        classified_as.push(format!("{COMMIT_SLOT_PREFIX}{sha}"));
        commits.push(sha);
    }
    attribution.append_slots(&mut classified_as);

    let event = FlowEvent {
        action: ReaVerb::Produce,
        provider: AgentRef(attribution.provider(&author)),
        receiver: super::repository_agent(root)?,
        resource: evidence,
        quantity: Magnitude::Count {
            value: 1.0,
            unit: TASK_REPORT_UNIT.to_string(),
        },
        process: None,
        // The commitment's OWN scope, copied: the delivery is accounted to the container that
        // raised the promise, not to a scope this verb invented.
        in_scope_of: commitment.in_scope_of,
        fulfills: vec![commit_cid],
        satisfies: Vec::new(),
        classified_as,
        occurred_at: occurred_at.clone(),
    };

    let record = FlowRecord::Event(event);
    let record_cid = record.cid()?;
    let already_recorded = records.iter().any(|(cid, _)| cid == &record_cid);
    let appended = !already_fulfilled && !already_recorded;

    let outcome = FulfillOnOutcome {
        commitment: commit_cid.to_string(),
        gap_id,
        status,
        report: report_label,
        evidence: evidence.to_string(),
        commits,
        provider: attribution.provider(&author),
        steward: attribution.steward.clone(),
        occurred_at,
        record_cid: appended.then(|| record_cid.to_string()),
        appended,
        already_fulfilled,
        ticked: None,
        tick_missing: None,
        open_findings: Vec::new(),
    };

    if appended {
        store.append(record)?;
    }
    let mut outcome = outcome;
    // The box means fulfilled by a registered actor (§6): it is ticked only when this verified
    // fulfilment is on record, never over a discharge some other record made. The ledger's
    // transaction stays held through the tick (P2c ruling 3), so two fulfils on one plan tick one
    // after the other and neither rename restores the other's empty box.
    if defer_tick && (appended || already_recorded) {
        outcome.tick_missing =
            Some("planning tick deferred to preserve the reviewed revision".into());
    } else if let Some(address) = station.as_ref().filter(|_| appended || already_recorded) {
        match tick_station_line(root, address, &store, &mut || {}) {
            Ok(at) => outcome.ticked = Some(at),
            Err(why) => outcome.tick_missing = Some(why),
        }
    } else if station.is_some() {
        outcome.tick_missing = Some(
            "the commitment was already discharged by another record, which is not this \
             verified fulfilment"
                .into(),
        );
    }
    drop(store);
    // Reported on a station, never refused: a finding is dispositioned by a closing note. Read from
    // the snapshot after the transaction is released, so the listing holds no lock; the one record
    // this call may have appended is a fulfilment, which is no finding and closes none.
    if let Some(intent) = station_intent {
        outcome.open_findings =
            StationNotes::new(root, &records).open_findings(&intent.to_string());
    }
    Ok(outcome)
}

/// A fulfilment on a station appends only for a verified actor (§6): the ACTING session holds the
/// registered actor claim the commitment is bound to, by its direct pin or by one `--bind-actor`
/// ruling (P2b ruling 4). The device's standing fallback never satisfies this: a claim the session
/// does not hold would produce a `fulfills` link the session cannot answer for. Each refusal names
/// both ways to bind the commitment and repeats the full original command.
fn verified_station_actor(
    root: &Path,
    request: &FulfillOnRequest,
    address: &str,
    commitment: &Cid,
    records: &[(Cid, FlowRecord)],
    attribution: &super::note::Attribution,
) -> FlowResult<()> {
    use super::acceptance::EvidenceResources;
    use crate::session_envelope::same_session;
    let bound = super::acceptance::bound_claim(root, records, commitment);
    let session = request.actor.session.as_deref();
    // Sessions compare the way the envelope compares them (P2c ruling 7): a successor generation
    // holds the claims registered under `<id>/generations/N`.
    let of_session = |claim: &Cid, session: &str| {
        root.actor_session(claim)
            .is_ok_and(|held| same_session(&held, session))
    };
    let holds = |bound: &Cid, session: &str| {
        of_session(bound, session) && attribution.claim_cid().as_ref() == Some(bound)
    };
    let held = attribution
        .claim_cid()
        .filter(|held| session.is_some_and(|session| of_session(held, session)));
    let why = match (&bound, session) {
        _ if request.actor.as_ref.is_some() => {
            "a named --as pins no registered actor claim".to_string()
        }
        (_, None) => "no session acts here, and a station is fulfilled only by the session \
                      holding the claim it is bound to"
            .to_string(),
        (Err(error), _) => {
            format!("the commitment is bound to no registered actor claim ({error})")
        }
        (Ok(bound), Some(session)) if holds(bound, session) => return Ok(()),
        (Ok(bound), Some(session)) => match &held {
            Some(held) => format!(
                "it is bound to actor claim {bound}, and session `{session}` holds {held}; the \
                 session holding its claim fulfils it"
            ),
            None => format!(
                "it is bound to actor claim {bound}, which session `{session}` does not hold \
                 (the session holds no registered actor claim of its own)"
            ),
        },
    };
    let session = session.unwrap_or("<id>");
    // Registration is printed only for a session holding no claim. It registers THIS session's
    // actor (P2d ruling 2): the role the commitment's claim was made in, and the model this
    // session's own envelope declares, never the previous claimant's model.
    // The role is the registered claim's when the commitment is bound to one, else the claim's own
    // provider's (`agent:<role>@…`, P2e ruling 3), read through the parser registration validates
    // with, so a printed role always registers.
    let register = held.is_none().then(|| {
        let provider = records.iter().find_map(|(id, record)| match record {
            FlowRecord::Commitment(c) if id == commitment => Some(c.provider.0.clone()),
            _ => None,
        });
        let role = bound
            .as_ref()
            .ok()
            .and_then(|bound| root.actor_identity(bound).ok())
            .or(provider)
            .and_then(|actor| elohim_epr_rea::parse_agent_ref(&actor).ok())
            .map(|(role, _)| role);
        // A model registration would refuse is no model to print: the operator supplies it.
        let model = crate::session_envelope::envelope_model(session)
            .filter(|model| elohim_epr_rea::parse_agent_ref(&format!("agent:r@{model}")).is_ok());
        Registration { role, model }
    });
    let pinned = records.iter().any(|(id, record)| match record {
        FlowRecord::Commitment(c) if id == commitment => {
            super::stations::slot(&c.resource_spec.classified_as, "actor-claim:").is_some()
        }
        _ => false,
    });
    // Every printed line carries the root the failing command ran with (P2d ruling 3).
    let root_arg = root_of(request).unwrap_or_else(|| root.display().to_string());
    Err(FlowError::InvalidArguments(format!(
        "fulfil on station `{address}` refused: {why}. A box means fulfilled by a registered \
         actor, so a station is fulfilled only by the session holding the claim it is bound \
         to.\n{}",
        cure(request, address, commitment, register, pinned, session, &root_arg)
    )))
}

/// The actor a cure registers for the acting session: the role of the claim being taken over and
/// this session's own model (`None` when its envelope declares none).
struct Registration {
    role: Option<String>,
    model: Option<String>,
}

/// The `--root` the failing command was given, if it was given one.
fn root_of(request: &FulfillOnRequest) -> Option<String> {
    let mut args = request.argv.iter();
    while let Some(arg) = args.next() {
        if arg == "--root" {
            return args.next().cloned();
        }
        if let Some(root) = arg.strip_prefix("--root=") {
            return Some(root.to_string());
        }
    }
    None
}

/// The sequence that succeeds as printed (P2c ruling 8, as amended): register this session (when
/// it holds no claim), claim the station again from it, then fulfil the exact commitment that
/// claim printed, every other original argument kept. Every line names the same root (P2d ruling
/// 3). A `--bind-actor` ruling is offered only when the commitment carries no direct pin, the one
/// case where it can bind.
fn cure(
    request: &FulfillOnRequest,
    address: &str,
    commitment: &Cid,
    register: Option<Registration>,
    pinned: bool,
    session: &str,
    root: &str,
) -> String {
    let quoted = super::shell_quote(session);
    let root_q = super::shell_quote(root);
    let mut steps = Vec::new();
    let mut notes = Vec::new();
    if let Some(Registration { role, model }) = register {
        let role = role.unwrap_or_else(|| {
            notes.push(
                "the claim names no agent role: replace `<role>` with the role this session \
                 acts in"
                    .to_string(),
            );
            "<role>".into()
        });
        let model = model.unwrap_or_else(|| {
            notes.push(
                "this session's envelope declares no model: replace `<model>` with the model \
                 this session runs"
                    .to_string(),
            );
            "<model>".into()
        });
        steps.push(format!(
            "epr actor claim --as {} --session {quoted} --root {root_q}",
            super::shell_quote(&format!("agent:{role}@{model}"))
        ));
    }
    steps.push(format!(
        "epr flow claim --on {} --supersede --session {quoted} --json --root {root_q}",
        super::shell_quote(address)
    ));
    steps.push(retry_command(request, session, Some(CLAIMED_CID), root));
    notes.push(format!(
        "`{CLAIMED_CID}` is the `commitment_cid` that claim prints; the earlier claim stays as \
         history"
    ));
    let mut text = format!(
        "Bind it to this session, in this order:\n  {}\n({}.)",
        steps.join("\n  "),
        notes.join("; ")
    );
    if !pinned {
        text.push_str(&format!(
            "\nOr, as the commitment carries no direct pin, bind it with a --bind-actor ruling and \
             repeat the fulfil:\n  epr flow note --on {commitment} --kind ruling --bind-actor \
             <actor-claim-cid> --session {quoted} --reason '<why>' --root {root_q}\n  {}",
            retry_command(request, session, None, root)
        ));
    }
    text
}

/// The placeholder the cure names for the commitment CID its claim step prints.
pub const CLAIMED_CID: &str = "<commitment-cid>";

/// The fulfil to repeat: the original arguments, every one kept (`--commit`, `--root`, `--json`
/// and the rest), with `--as` dropped, `--session` set to the acting session, `--on` replaced
/// when `on` names another target, and `--root` added when the original named none.
fn retry_command(
    request: &FulfillOnRequest,
    session: &str,
    on: Option<&str>,
    root: &str,
) -> String {
    let mut form = vec!["epr".to_string(), "flow".into(), "fulfill".into()];
    let target = on.unwrap_or(request.on);
    let quote = |arg: &str| {
        if arg == CLAIMED_CID {
            arg.to_string()
        } else {
            super::shell_quote(arg)
        }
    };
    if request.argv.is_empty() {
        form.push("--on".into());
        form.push(quote(target));
        form.extend(
            ["--report", request.report, "--status", request.status].map(super::shell_quote),
        );
        for sha in request.commits {
            form.push("--commit".into());
            form.push(super::shell_quote(sha));
        }
    } else {
        let mut i = 0;
        while i < request.argv.len() {
            match request.argv[i].as_str() {
                "--as" | "--session" => i += 2,
                "--on" => {
                    form.push("--on".into());
                    form.push(quote(target));
                    i += 2;
                }
                arg if arg.starts_with("--on=") => {
                    form.push("--on".into());
                    form.push(quote(target));
                    i += 1;
                }
                arg => {
                    form.push(super::shell_quote(arg));
                    i += 1;
                }
            }
        }
    }
    form.push("--session".into());
    form.push(super::shell_quote(session));
    if root_of(request).is_none() {
        form.push("--root".into());
        form.push(super::shell_quote(root));
    }
    form.join(" ")
}

/// Write `[x]` on the station's declaring line in THIS checkout, and nowhere else (§6, P2b ruling
/// 5). Returns `path:line`, or why the line was not ticked; the record stands either way.
///
/// The line is found by re-parsing the document's bytes as they stand now and matching the
/// station's habit and name, never by a line number read earlier, so a reorder cannot tick another
/// station. The file is replaced through a temporary file and a rename, and only when its bytes
/// are still the ones read; otherwise it is read again, at most three times, then left alone. A
/// path whose canonical form leaves this checkout is refused. `before_rename` is the seam the tests
/// drive to change the file between the read and the rename.
fn tick_station_line(
    root: &Path,
    address: &str,
    ledger: &LocalFlowTransaction,
    before_rename: &mut dyn FnMut(),
) -> Result<String, String> {
    let declared = super::stations::declared(root);
    // An incomplete set authorises no write (P2c ruling 5).
    if let Some(issue) = &declared.read_issue {
        return Err(format!("declarations incomplete: {issue}"));
    }
    // A claim made under a name its station has since been renamed from ticks the station that
    // continues it (design 2026-12-10 §7).
    let station = declared
        .resolve(address)
        .now
        .ok_or_else(|| format!("station `{address}` has no declaring line in this checkout"))?;
    // A station of a stations file is ticked on every plan line that refers to it, in this
    // checkout, and on no other kind of line (design 2026-12-10 §9); the stations file itself
    // carries no box.
    if station.declaration.is_some() {
        let mut ticked = Vec::new();
        let mut refused = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        for line in declared.lines.iter().filter(|l| {
            l.address == station.address && l.class == super::stations::LineClass::Reference
        }) {
            if !seen.insert(line.path.clone()) {
                continue;
            }
            // Every reference to the station in one plan is ticked in one write.
            match tick_file(
                root,
                &line.path,
                &station.habit,
                &station.name,
                true,
                ledger,
                before_rename,
            ) {
                Ok(at) => ticked.push(at),
                Err(why) => refused.push(why),
            }
        }
        if !refused.is_empty() {
            return Err(refused.join("; "));
        }
        if ticked.is_empty() {
            return Err(format!(
                "station `{address}` is declared in {} and no plan line refers to it, so there \
                 is no box to tick",
                station.path
            ));
        }
        return Ok(ticked.join(", "));
    }
    tick_file(
        root,
        &station.path,
        &station.habit,
        &station.name,
        false,
        ledger,
        before_rename,
    )
}

/// [`tick_station_line`] on one document: `rel`'s `habit`/`name` line, found on its bytes as they
/// stand at each attempt; with `every`, each line naming the station (a plan's references to a
/// station of a stations file), else exactly one (a plan's own declaring line).
/// `_ledger` is the flow ledger's transaction, held by the caller across the whole read, compare
/// and rename (P2c ruling 3): the existing exclusive lock, so no second fulfil ticks between them.
fn tick_file(
    root: &Path,
    rel: &str,
    habit: &str,
    name: &str,
    every: bool,
    _ledger: &LocalFlowTransaction,
    before_rename: &mut dyn FnMut(),
) -> Result<String, String> {
    let tick = |text: &str| -> Result<(Vec<usize>, Option<String>), String> {
        if every {
            tick_every_in(text, habit, name)
        } else {
            tick_in(text, habit, name).map(|(line, out)| (vec![line], out))
        }
    };
    let at_lines = |lines: &[usize]| -> String {
        lines
            .iter()
            .map(|l| format!("{rel}:{l}"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let canonical_root = root
        .canonicalize()
        .map_err(|e| format!("this checkout could not be resolved: {e}"))?;
    let path = root
        .join(rel)
        .canonicalize()
        .map_err(|e| format!("{} could not be resolved: {e}", rel))?;
    // A plan path is ticked only as itself (P2c ruling 3, as amended): a path whose canonical form
    // differs from the path as given (a symlink anywhere on it, into another checkout or not) is
    // refused, and the report names the line to tick by hand.
    if path != canonical_root.join(rel) {
        let by_hand = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| tick(&text).ok())
            .map_or_else(|| rel.to_string(), |(lines, _)| at_lines(&lines));
        return Err(format!(
            "{rel} resolves to {}, not to itself in this checkout, so it was not written; the \
             record stands — tick {by_hand} by hand",
            path.display()
        ));
    }
    for _ in 0..3 {
        let read = std::fs::read(&path).map_err(|e| format!("{} could not be read: {e}", rel))?;
        let text = String::from_utf8(read.clone()).map_err(|_| format!("{} is not text", rel))?;
        let (lines, ticked) = tick(&text).map_err(|why| format!("{}: {why}", rel))?;
        let at = at_lines(&lines);
        let Some(ticked) = ticked else {
            return Ok(at);
        };
        let temp = path.with_file_name(format!(
            ".{}.tick-{}",
            path.file_name()
                .map(|n| n.to_string_lossy())
                .unwrap_or_default(),
            std::process::id()
        ));
        std::fs::write(&temp, ticked.as_bytes())
            .map_err(|e| format!("{at} could not be written: {e}"))?;
        if let Ok(meta) = std::fs::metadata(&path) {
            let _ = std::fs::set_permissions(&temp, meta.permissions());
        }
        before_rename();
        if std::fs::read(&path).ok().as_deref() != Some(read.as_slice()) {
            let _ = std::fs::remove_file(&temp);
            continue;
        }
        std::fs::rename(&temp, &path).map_err(|e| {
            let _ = std::fs::remove_file(&temp);
            format!("{at} could not be written: {e}")
        })?;
        return Ok(at);
    }
    Err(format!(
        "{} changed while its box was being ticked, three times; it was left alone",
        rel
    ))
}

/// The document with every line naming the `habit`/`name` station ticked, found by re-parsing
/// `text` as [`tick_in`] does: `(lines, Some(new text))`, or `(lines, None)` when every box is
/// already ticked. A plan may refer to one station of a stations file more than once.
pub(crate) fn tick_every_in(
    text: &str,
    habit: &str,
    name: &str,
) -> Result<(Vec<usize>, Option<String>), String> {
    let fm = super::parse_frontmatter(text);
    let found: Vec<_> = super::gaps::stations(text, &fm)
        .stations
        .into_iter()
        .filter(|line| line.habit == habit && line.name == name)
        .collect();
    if found.is_empty() {
        return Err(format!("no line refers to station `{habit}/{name}` now"));
    }
    let lines: Vec<usize> = found.iter().map(|l| l.line).collect();
    let open: std::collections::BTreeSet<usize> =
        found.iter().filter(|l| !l.ticked).map(|l| l.line).collect();
    if open.is_empty() {
        return Ok((lines, None));
    }
    let mut out = String::with_capacity(text.len());
    for (index, raw) in text.split_inclusive('\n').enumerate() {
        if open.contains(&(index + 1)) {
            let at = raw
                .find("[ ]")
                .ok_or_else(|| format!("line {} has no open box", index + 1))?;
            out.push_str(&raw[..at]);
            out.push_str("[x]");
            out.push_str(&raw[at + 3..]);
        } else {
            out.push_str(raw);
        }
    }
    Ok((lines, Some(out)))
}

/// The document with the `habit`/`name` station's box ticked, found by re-parsing `text`:
/// `(line, Some(new text))`, or `(line, None)` when that box is already ticked. Exactly the bullet
/// and indent forms `gaps::stations` recognises are accepted (`-` or `*`, spaces or tabs).
pub(crate) fn tick_in(
    text: &str,
    habit: &str,
    name: &str,
) -> Result<(usize, Option<String>), String> {
    let fm = super::parse_frontmatter(text);
    let found: Vec<_> = super::gaps::stations(text, &fm)
        .stations
        .into_iter()
        .filter(|line| line.habit == habit && line.name == name)
        .collect();
    let line = match found.as_slice() {
        [one] => one,
        [] => return Err(format!("no line declares station `{habit}/{name}` now")),
        _ => {
            return Err(format!(
                "station `{habit}/{name}` is declared more than once"
            ))
        }
    };
    if line.ticked {
        return Ok((line.line, None));
    }
    let mut out = String::with_capacity(text.len());
    for (index, raw) in text.split_inclusive('\n').enumerate() {
        if index + 1 == line.line {
            let open = raw
                .find("[ ]")
                .ok_or_else(|| format!("line {} has no open box", line.line))?;
            out.push_str(&raw[..open]);
            out.push_str("[x]");
            out.push_str(&raw[open + 3..]);
        } else {
            out.push_str(raw);
        }
    }
    Ok((line.line, Some(out)))
}

/// Resolve `--on` to `(commitment cid, commitment)`: an address this sidecar holds, or a gap id.
///
/// The gap-id arm picks the NEWEST active commitment carrying that id — newest by `valid_from`
/// with sidecar append order as the tie-break, the same ordering rule
/// [`crate::flow::read::commitment_latest_event`] holds. A superseded claim and the claim that
/// took it over both carry the id; discharging the older one would leave the live promise open.
fn resolve_commitment(
    root: &Path,
    on: &str,
    records: &[(Cid, FlowRecord)],
) -> FlowResult<(Cid, elohim_epr_rea::Commitment)> {
    if let Ok(cid) = on.parse::<Cid>() {
        for (record_cid, record) in records {
            if record_cid == &cid {
                return match record {
                    FlowRecord::Commitment(c) => Ok((cid, c.clone())),
                    _ => Err(FlowError::InvalidArguments(format!(
                        "{on} is not a Commitment in this sidecar — a fulfilment discharges a \
                         promise, and only a commitment is one"
                    ))),
                };
            }
        }
        return Err(FlowError::UnknownResource(format!(
            "{on} (a well-formed CID, but no record in this sidecar mints it)"
        )));
    }

    // An old `<slug>#n` id a followed mapping joins to a station resolves to that station (§7.3).
    let mapped = super::mapping::gap_id_station(root, records, on)?;
    let on = mapped.as_deref().unwrap_or(on);
    // A station address: its one standing claim, or a refusal naming the candidates (§6).
    if let Some(intents) = super::reconciliation::station_intents_on(root, on, records)? {
        let cid = super::reconciliation::station_commitment(
            root,
            records,
            &intents,
            on,
            super::reconciliation::StationSet::Standing,
        )?;
        return records
            .iter()
            .find_map(|(id, record)| match record {
                FlowRecord::Commitment(c) if *id == cid => Some((cid, c.clone())),
                _ => None,
            })
            .ok_or_else(|| FlowError::UnknownResource(cid.to_string()));
    }

    let mut candidates: Vec<(usize, Cid, &elohim_epr_rea::Commitment)> = records
        .iter()
        .enumerate()
        .filter_map(|(index, (cid, record))| match record {
            FlowRecord::Commitment(c)
                if c.state == CommitmentState::Active
                    && c.resource_spec.classified_as.iter().any(|s| s == on) =>
            {
                Some((index, *cid, c))
            }
            _ => None,
        })
        .collect();
    candidates.sort_by(|a, b| {
        let left = OccurredAtKey::parse(a.2.valid_from.as_deref().unwrap_or_default());
        let right = OccurredAtKey::parse(b.2.valid_from.as_deref().unwrap_or_default());
        left.cmp(&right).then_with(|| a.0.cmp(&b.0))
    });
    match candidates.last() {
        Some((_, cid, commitment)) => Ok((*cid, (*commitment).clone())),
        None => Err(FlowError::UnknownResource(format!(
            "{on} names no active commitment — claim it first with \
             `epr flow claim --on {on} --as agent:<role>@<model>`"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use elohim_epr_rea::atom_cid;

    const STAR: &str = "* [ ] **S — a star bullet** (serves h)";
    const TAB: &str = "-\t[ ]\t**T — a tab after the bullet** (serves h)";
    const DASH: &str = "- [ ] **D — a dash** (serves h)";

    /// P2b ruling 5: exactly the forms `gaps::stations` reads are ticked, `*` and tabs included.
    #[test]
    fn tick_in_ticks_every_bullet_form_gaps_reads() {
        let text = format!("# Plan\n\n{STAR}\n{TAB}\n{DASH}\n");
        let (line, out) = tick_in(&text, "h", "S").unwrap();
        assert_eq!(line, 3);
        assert!(out.unwrap().contains("* [x] **S"));
        let (line, out) = tick_in(&text, "h", "T").unwrap();
        assert_eq!(line, 4);
        assert!(out.unwrap().contains("-\t[x]\t**T"));
        let ticked = text.replace("- [ ] **D", "- [x] **D");
        assert_eq!(
            tick_in(&ticked, "h", "D").unwrap(),
            (5, None),
            "already ticked"
        );
        assert!(
            tick_in(&text, "h", "Z").is_err(),
            "an undeclared station ticks nothing"
        );
    }

    fn repo(text: &str) -> tempfile::TempDir {
        let dir = tempfile::TempDir::new().unwrap();
        std::fs::write(dir.path().join("plan.md"), text).unwrap();
        dir
    }

    /// The flow ledger's transaction on `root`: the lock a tick is held under.
    fn ledger(root: &Path) -> LocalFlowTransaction {
        LocalFlowStore::open(root).unwrap().transaction().unwrap()
    }

    /// P2b ruling 5: the line is found on the bytes as they stand at the rename, so a reorder
    /// between the read and the rename ticks the named station, never the line number read first.
    #[test]
    fn a_reorder_before_the_rename_ticks_the_station_on_its_new_line() {
        let dir = repo(&format!("{STAR}\n{DASH}\n"));
        let path = dir.path().join("plan.md");
        let mut once = true;
        let held = ledger(dir.path());
        let at = tick_file(dir.path(), "plan.md", "h", "S", false, &held, &mut || {
            if std::mem::take(&mut once) {
                std::fs::write(&path, format!("{DASH}\n{STAR}\n")).unwrap();
            }
        })
        .unwrap();
        assert_eq!(at, "plan.md:2");
        let now = std::fs::read_to_string(&path).unwrap();
        assert_eq!(now, format!("{DASH}\n{}\n", STAR.replace("[ ]", "[x]")));
    }

    /// P2b ruling 5: a file that keeps changing is left alone after three attempts.
    #[test]
    fn a_file_changing_on_every_attempt_is_left_alone() {
        let dir = repo(&format!("{STAR}\n"));
        let path = dir.path().join("plan.md");
        let mut n = 0;
        let held = ledger(dir.path());
        let err = tick_file(dir.path(), "plan.md", "h", "S", false, &held, &mut || {
            n += 1;
            std::fs::write(&path, format!("{STAR}\n{}\n", "x".repeat(n))).unwrap();
        })
        .unwrap_err();
        assert!(err.contains("left alone"), "{err}");
        assert_eq!(n, 3);
        assert!(!std::fs::read_to_string(&path).unwrap().contains("[x]"));
        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".tick-"))
            .collect();
        assert!(leftovers.is_empty(), "no temporary file is left behind");
    }

    /// P2b ruling 4: the device's standing fallback never satisfies a station fulfil, even when
    /// it carries the very claim the commitment is bound to: only the session holding that claim
    /// fulfils it, and the refusal repeats every original argument.
    #[test]
    fn the_device_standing_never_satisfies_a_station_fulfil() {
        let dir = tempfile::TempDir::new().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join(".epr-meta")).unwrap();
        std::fs::write(
            root.join(".epr-meta/repository.yaml"),
            "version: 1\nagent: repo:fixture/stations\n",
        )
        .unwrap();
        for args in [
            &["init", "-q"][..],
            &["add", "-A"],
            &["commit", "-qm", "fixture"],
        ] {
            let out = crate::process::build_command("git", args, root, &[])
                .env("GIT_AUTHOR_NAME", "Fixture")
                .env("GIT_AUTHOR_EMAIL", "fixture@example.test")
                .env("GIT_COMMITTER_NAME", "Fixture")
                .env("GIT_COMMITTER_EMAIL", "fixture@example.test")
                .output()
                .unwrap();
            assert!(out.status.success(), "{args:?}");
        }
        let claim = crate::actor::claim(root, "human:fixture", "s0").unwrap();
        let claim: Cid = claim.record_cid.parse().unwrap();
        let (intent, _) = crate::flow::stations::intent_for("h", "S").unwrap();
        let commitment_cid = atom_cid(&"station commitment".to_string()).unwrap();
        let records = vec![(
            commitment_cid,
            FlowRecord::Commitment(elohim_epr_rea::Commitment {
                action: ReaVerb::Produce,
                provider: AgentRef("human:fixture".into()),
                receiver: AgentRef("repo:fixture/stations".into()),
                resource_spec: elohim_epr_rea::ResourceSpec {
                    classified_as: vec![
                        "gap:claimed".into(),
                        "h/S".into(),
                        format!("actor-claim:{claim}"),
                    ],
                    quantity: None,
                },
                in_scope_of: intent,
                valid_from: None,
                valid_until: None,
                state: elohim_epr_rea::CommitmentState::Active,
                satisfies: vec![intent],
                bound: None,
            }),
        )];
        let standing = super::super::note::Attribution::standing(crate::actor::Standing {
            subject: "human:fixture".into(),
            handle: "fixture".into(),
            record_cid: claim.to_string(),
            witnessed_by: None,
            claimed_at: String::new(),
            device: "did:key:fixture".into(),
            roster: None,
        });
        let commits = ["abc1234".to_string()];
        let argv: Vec<String> = [
            "--on", "h/S", "--report", "r.md", "--status", "DONE", "--commit", "abc1234", "--json",
        ]
        .map(String::from)
        .to_vec();
        fn request<'a>(
            actor: &'a NoteActor,
            commits: &'a [String],
            argv: &'a [String],
        ) -> FulfillOnRequest<'a> {
            FulfillOnRequest {
                on: "h/S",
                report: "r.md",
                status: "DONE",
                commits,
                actor,
                argv,
            }
        }
        for session in [None, Some("s1")] {
            let actor = NoteActor {
                as_ref: None,
                session: session.map(String::from),
            };
            let err = verified_station_actor(
                root,
                &request(&actor, &commits, &argv),
                "h/S",
                &commitment_cid,
                &records,
                &standing,
            )
            .expect_err("the standing fallback is not the session holding the claim")
            .to_string();
            assert!(err.contains("--commit abc1234"), "{err}");
            assert!(err.contains("--json"), "{err}");
            // P2c ruling 8: the commitment carries a direct pin, so only the sequence that
            // succeeds is printed: claim again, then fulfil the exact CID the claim prints.
            assert!(!err.contains("--bind-actor"), "{err}");
            assert!(err.contains("epr flow claim --on h/S --supersede"), "{err}");
            assert!(err.contains(&format!("--on {CLAIMED_CID}")), "{err}");
        }
        // The session that holds the bound claim is verified.
        let actor = NoteActor {
            as_ref: None,
            session: Some("s0".into()),
        };
        let held =
            super::super::note::resolve_attribution_on(root, None, Some("s0"), None, "", None);
        verified_station_actor(
            root,
            &request(&actor, &commits, &argv),
            "h/S",
            &commitment_cid,
            &records,
            &held,
        )
        .unwrap();
    }

    /// P2b ruling 5: a declaring path whose canonical form leaves the checkout is refused.
    #[test]
    fn a_symlink_leaving_the_checkout_is_refused() {
        let outside = repo(&format!("{STAR}\n"));
        let root = tempfile::TempDir::new().unwrap();
        std::os::unix::fs::symlink(outside.path().join("plan.md"), root.path().join("plan.md"))
            .unwrap();
        let held = ledger(root.path());
        let err =
            tick_file(root.path(), "plan.md", "h", "S", false, &held, &mut || {}).unwrap_err();
        assert!(err.contains("not to itself"), "{err}");
        assert!(!std::fs::read_to_string(outside.path().join("plan.md"))
            .unwrap()
            .contains("[x]"));
    }

    /// P2c ruling 3 (as amended): a plan reached through a symlinked directory inside the checkout
    /// (`.worktrees/<other>` linked in, say) is not ticked, even though its canonical form stays
    /// under this checkout; the refusal names the line to tick by hand.
    #[test]
    fn a_plan_under_a_symlinked_directory_is_refused_and_named_for_a_hand_tick() {
        let root = tempfile::TempDir::new().unwrap();
        let other = root.path().join(".worktrees/other/docs");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join("plan.md"), format!("{DASH}\n{STAR}\n")).unwrap();
        std::os::unix::fs::symlink(&other, root.path().join("docs")).unwrap();
        let held = ledger(root.path());
        let err = tick_file(
            root.path(),
            "docs/plan.md",
            "h",
            "S",
            false,
            &held,
            &mut || {},
        )
        .unwrap_err();
        assert!(err.contains("not to itself"), "{err}");
        assert!(err.contains("tick docs/plan.md:2 by hand"), "{err}");
        assert!(!std::fs::read_to_string(other.join("plan.md"))
            .unwrap()
            .contains("[x]"));
    }

    /// P2c ruling 3: the tick runs under the flow ledger's exclusive lock, held across the read,
    /// compare and rename, so a second fulfil cannot take the ledger (and tick) in between.
    #[test]
    fn a_tick_holds_the_ledger_lock_through_its_rename() {
        let dir = repo(&format!("{STAR}\n{DASH}\n"));
        let root = dir.path().to_path_buf();
        let held = ledger(&root);
        let (sent, taken) = std::sync::mpsc::channel();
        let mut second = None;
        tick_file(&root, "plan.md", "h", "S", false, &held, &mut || {
            let (root, sent) = (root.clone(), sent.clone());
            second = Some(std::thread::spawn(move || {
                let _lock = ledger(&root);
                let _ = sent.send(());
            }));
            assert!(
                taken
                    .recv_timeout(std::time::Duration::from_millis(300))
                    .is_err(),
                "a second fulfil took the ledger between the read and the rename"
            );
        })
        .unwrap();
        drop(held);
        second.unwrap().join().unwrap();
    }

    /// Pinned so canonical dag-cbor encoding of the fulfillment `FlowEvent` can never
    /// silently drift (mirrors `elohim_epr_rea::model::tests::depedge_cid_is_stable`).
    #[test]
    fn fulfillment_event_cid_is_stable() {
        let resource = atom_cid(&"golden-feature-body".to_string()).expect("cid");
        let commitment = atom_cid(&"golden-commitment".to_string()).expect("cid");
        let repo_scope = atom_cid(&"golden-repo-scope".to_string()).expect("cid");
        let event = FlowEvent {
            action: ReaVerb::Produce,
            provider: AgentRef(CI_AGENT.to_string()),
            receiver: AgentRef("repo:ethosengine/elohim".to_string()),
            resource,
            quantity: Magnitude::Count {
                value: 1.0,
                unit: "green-run".to_string(),
            },
            process: None,
            in_scope_of: repo_scope,
            fulfills: vec![commitment],
            satisfies: Vec::new(),
            classified_as: Vec::new(),
            occurred_at: "2026-07-25T00:00:00Z".to_string(),
        };
        let cid = atom_cid(&event).expect("cid");
        assert_eq!(
            cid.to_string(),
            "bafyreigjk7tsn6vczrzkwhetpvb5lkdh5jrw5fvhd4uu4e6rx32u5bj2ze"
        );
    }
}
