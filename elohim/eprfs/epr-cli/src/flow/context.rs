//! `epr flow context <path|cid>` — the one screen a fresh agent otherwise re-derives by hand
//! (spec §6, `genesis/docs/superpowers/specs/2026-09-05-valueflow-authoring-surface-design.md`).
//!
//! Historical fields retain `walk`'s authored intents and REA discharge semantics.
//! The `reconciliation` section derives fulfillment, technical review and acceptance
//! independently from the same records snapshot. Human presentation uses that section
//! so production never silently conceals missing acceptance or later contrary evidence.
//! Seals, habits, gates and governance retain their existing authoritative readers.
//!
//! **`walk`'s `Produce` filter is NOT widened.** Notes are `Cite` events and are invisible to
//! `walk` by construction, which is a stability promise its JSON consumers hold. Section 4 goes
//! to the store directly instead.
//!
//! **A bare content address skips sections 5 through 8** and says so in one line. Seals,
//! habits, gates and governance are all properties of a FILE IN THE TREE; an address has no
//! path, and printing an empty section without saying why reads as "there are none".

mod actionable;

use std::path::Path;

use cid::Cid;
use elohim_epr_rea::{CommitmentState, FlowRecord, FlowStore};
use serde::Serialize;

use super::read::{
    commitment_latest_event, notes_across_with, LabelMatch, NoteBytes, NoteFilter, NoteSource,
    NoteView,
};
use super::registers::{self, GateView, HabitEntry};
use super::walk::{self, EdgeView};
use super::{body_cid_of_file, confine_under, rel_to_root, short_cid, FlowError, FlowResult};

/// How many notes a context prints when the caller does not say.
pub const DEFAULT_NOTES: usize = 5;

/// How many rows any one list prints before it truncates with an explicit "and N more".
const RENDER_ROWS: usize = 3;

/// How many characters of a governing reason the one-line render keeps.
const REASON_CHARS: usize = 160;

/// Section 1 — what this atom IS.
#[derive(Debug, Serialize)]
pub struct Identity {
    /// Repo-relative path, absent when the target was named by address alone.
    pub path: Option<String>,
    pub cid: String,
    /// The operational labels the sidecar carries for this address.
    pub labels: Vec<String>,
}

/// Section 2 — an open intent scoped by this atom.
#[derive(Debug, Serialize)]
pub struct ContextIntent {
    pub cid: String,
    /// The intent's slot-1 subject: its gap id, when it has one.
    pub gap_id: Option<String>,
    /// The intent's slot-0 tag: `gap:open`, `gap:claimed`, …
    pub state: Option<String>,
    pub raised_by: String,
    /// For a positional working item (§5): `unnamed`, with the naming hint, or why its named line
    /// is not a station.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub naming: Option<String>,
}

/// The latest event associated with a commitment, by the one shared ordering rule.
#[derive(Debug, Serialize)]
pub struct LatestEvent {
    pub action: String,
    pub occurred_at: String,
}

/// Section 3 — an undischarged commitment on this atom.
#[derive(Debug, Serialize)]
pub struct ContextCommitment {
    pub cid: String,
    pub provider: String,
    pub state: String,
    pub gap_id: Option<String>,
    pub brief: Option<String>,
    pub habit: Option<String>,
    pub latest_event: Option<LatestEvent>,
}

/// Section 5 — the sealed contract edges this atom depends on, and what a change here breaks.
#[derive(Debug, Serialize)]
pub struct Seals {
    pub edges: Vec<EdgeView>,
    pub stale_downstream: usize,
}

/// Section 6 — a habit that covers this atom. A habit is the STANDARD the work is accounted to
/// (spec §3), so what a reader needs from it is where it stands and what would prove it.
#[derive(Debug, Serialize)]
pub struct HabitView {
    pub id: String,
    pub status: String,
    pub active: bool,
    pub first_check: Option<String>,
    /// Where the coverage claim came from: the generated register, or a `.epr-meta` declaration
    /// in an ancestor directory (which names the file).
    pub source: String,
}

/// The habit-as-scope render, used when the target IS a habit atom. A habit's own screen is not
/// the same screen as a file's: what is open ON it is the work accounted TO it.
#[derive(Debug, Serialize)]
pub struct HabitScope {
    pub id: String,
    pub status: String,
    pub active: bool,
    pub checks: Vec<String>,
    /// The specs and plans the register says name this habit.
    pub refs: Vec<String>,
    /// Undischarged commitments carrying this habit's `habit:<id>` slot, wherever they are
    /// scoped — the work accounted to the standard.
    pub open_commitments: Vec<ContextCommitment>,
}

/// Section 8 — the governance already computed by `epr explain`, reused rather than duplicated.
#[derive(Debug, Serialize)]
pub struct Governance {
    /// The capability package that owns this path, when one does.
    pub authority: Option<String>,
    /// How many `.epr-meta` manifests apply.
    pub cascade_depth: usize,
    /// How many inline rules those manifests put in force.
    pub rule_count: usize,
    /// Each bound policy whose rule matches this path, with the reason the evaluator expands it
    /// with (the binding's own `why`, else its policy's) and the address that reason was read from.
    pub reasons: Vec<crate::policy_reason::BoundPolicyReason>,
    /// Open corrections against the policy registry, read through the same closure index as
    /// NOTES, when a matching rule binds a registry policy.
    pub registry_corrections: Vec<RegistryCorrection>,
}

/// One open correction written against the policy registry's subject label.
#[derive(Debug, Serialize)]
pub struct RegistryCorrection {
    pub cid: String,
    /// The subject label the correction was written against: the registry file.
    pub target: String,
    pub reason: String,
    pub occurred_at: String,
}

/// The whole screen, in section order. Every section is PRESENT under `--json` — absent ones as
/// an explicit null or an empty collection — because a key that disappears makes "no seals" and
/// "seals not computed" the same reading, and they are not the same fact.
#[derive(Debug, Serialize)]
pub struct ContextResult {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meaning: Option<serde_json::Value>,
    pub identity: Identity,
    pub repository_agent: Option<String>,
    pub repository_identity_issue: Option<String>,
    pub reconciliation: super::reconciliation::Reconciliation,
    pub actionable: actionable::WorkQueue,
    pub habit_read_issue: Option<String>,
    pub intents: Vec<ContextIntent>,
    pub commitments: Vec<ContextCommitment>,
    pub notes: Vec<NoteView>,
    pub seals: Option<Seals>,
    pub habits: Vec<HabitView>,
    pub gate: Option<GateView>,
    /// Present only when the target is itself a `.habit.md` atom.
    pub habit_scope: Option<HabitScope>,
    pub governance: Option<Governance>,
    /// One line saying why the path-only sections are absent, when they are.
    pub scope_note: Option<String>,
    /// Where a station's state is read from, present whenever the station group is shown:
    /// [`super::stations::LEDGER_SCOPE`] and the devices records have folded from.
    pub scope: Option<String>,
    /// How each crossed station shown here reads (station-records-cross design §8): information
    /// only, counted nowhere.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub crossed: Vec<super::station_crossing::CrossedReading>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub validators: Vec<serde_json::Value>,
}

/// `epr flow context <path|cid>` with the default note window.
///
/// The plan's named entry point: tests call the library the way `tests/flow_edges.rs` already
/// calls `walk`.
pub fn context(root: &Path, target: &str) -> FlowResult<ContextResult> {
    context_with(root, target, DEFAULT_NOTES)
}

/// `context`, with the `--notes N` window the CLI passes through.
pub fn context_with(root: &Path, target: &str, notes: usize) -> FlowResult<ContextResult> {
    let _read = super::timing::read();
    let (repository_agent, repository_identity_issue) = match super::repository_agent(root) {
        Ok(agent) => (Some(agent.0), None),
        Err(error) => (None, Some(error.to_string())),
    };
    let store = super::ledger_view::open_raw_for_crossing(root)?;
    // Envelopes are read only by the crossing readings; every other section reads the local
    // ledger (station-records-cross design §3).
    let ledger_end = super::station_crossing::ledger_len(root);
    let all_records = super::timing::time("ledger.decode", || store.records())?;
    let records = super::station_crossing::local_records(all_records.clone());
    let (cid, path) = resolve_target(root, target, &records)?;

    let labels = load_label(root, &cid);

    // The one declaration lookup (station-identity design §5): the stations this document declares
    // are read now and joined to the ledger on their computed intents, storing nothing (§8).
    let mut declared = path
        .as_deref()
        .and_then(|rel| super::stations::declared_for(root, rel));
    // Mappings are read once, over these declarations, so every section below follows the same
    // ones (§7.2): a followed mapping's old records are history under their station.
    match declared.as_mut() {
        Some(declared) => super::mapping::attach(root, &records, declared),
        None if path.is_none() => {
            let mut all = super::stations::declared(root);
            super::mapping::attach(root, &records, &mut all);
            if !all.mappings.is_empty() {
                declared = Some(all);
            }
        }
        None => {}
    }
    let declared_here: Vec<&super::stations::Station> = match (&declared, &path) {
        (Some(declared), Some(rel)) => declared.shown_at(rel),
        _ => Vec::new(),
    };
    let no_declarations = super::stations::Declared::default();
    let legacy =
        super::stations::legacy_records(&records, declared.as_ref().unwrap_or(&no_declarations));
    let reconciliation = super::reconciliation::reconcile_at(
        root,
        &cid,
        path.as_deref(),
        &records,
        declared.as_ref(),
    );

    // Sections 2 and 3 come from `walk` itself when there is a path to walk — its scoped-intents
    // and unfulfilled-commitments derivations are the ones every other reader already trusts. A
    // bare address has no path, so the same two predicates are applied to the records directly.
    let walked = match &path {
        Some(rel) if root.join(rel).exists() => Some(walk::walk_with_records(root, rel, &records)?),
        Some(_) => None,
        None => None,
    };

    let (mut intents, mut commitments) = match &walked {
        Some(result) => (
            result
                .frontier
                .scoped_intents
                .iter()
                .filter(|view| !is_legacy(&legacy, &view.intent.cid))
                .map(|view| ContextIntent {
                    cid: view.intent.cid.clone(),
                    state: view.classified_as.first().cloned(),
                    gap_id: view.classified_as.get(1).cloned(),
                    raised_by: view.raised_by.clone(),
                    naming: positional_naming(
                        declared.as_ref(),
                        &cid,
                        &view.raised_by,
                        &view.classified_as,
                    ),
                })
                .collect(),
            result
                .frontier
                .unfulfilled_commitments
                .iter()
                .filter(|view| !is_legacy(&legacy, &view.commitment.cid))
                .map(|view| {
                    commitment_row(
                        &view.commitment.cid,
                        &view.provider,
                        &view.state,
                        &view.classified_as,
                        &records,
                    )
                })
                .collect(),
        ),
        None => scoped_from_records(root, &cid, &records),
    };

    // The stations' own rows: each intent with its state COMPUTED from the ledger (never slot 0),
    // and each standing claim on it. Their scope is the habit, so `walk` never reaches them.
    let discharged: std::collections::HashSet<Cid> = records
        .iter()
        .filter_map(|(_, record)| match record {
            FlowRecord::Event(e) => Some(e.fulfills.clone()),
            _ => None,
        })
        .flatten()
        .collect();
    for station in &declared_here {
        let state = reconciliation
            .assertions
            .iter()
            .find(|a| a.intent.as_deref() == Some(station.intent.as_str()))
            .and_then(|a| a.authored_state.clone());
        intents.push(ContextIntent {
            cid: station.intent.clone(),
            gap_id: Some(station.address.clone()),
            state,
            raised_by: super::stations::RAISED_BY.to_string(),
            naming: None,
        });
        let Ok(intent_cid) = station.intent.parse::<Cid>() else {
            continue;
        };
        for (record_cid, record) in &records {
            if let FlowRecord::Commitment(c) = record {
                if c.satisfies.contains(&intent_cid)
                    && matches!(c.state, CommitmentState::Proposed | CommitmentState::Active)
                    && !discharged.contains(record_cid)
                {
                    commitments.push(commitment_row(
                        &record_cid.to_string(),
                        &c.provider.0,
                        &format!("{:?}", c.state),
                        &c.resource_spec.classified_as,
                        &records,
                    ));
                }
            }
        }
    }

    // Section 4. The atom's own notes, PLUS the notes recorded on the commitments scoped by it.
    // A review seat records its verdict ON the commitment it reviewed, so a screen that showed
    // only the atom's own notes would miss exactly the record the seat left — which is what the
    // first dogfood run found. Discharged commitments are included too: the window decides what
    // fits, not the state of the promise, because a verdict does not stop being the verdict when
    // the work it judged is done.
    //
    // The atom's own source also matches by SUBJECT LABEL, so a note written against earlier
    // bytes of this path stays on its screen after an edit, marked as written against different
    // bytes; one closure index drops the corrections a later note closed.
    let closures = super::closures::index(&records);
    let mut sources = vec![NoteSource {
        resource: cid,
        via: None,
        label: path.clone().map(LabelMatch::Exact),
    }];
    let station_intents: std::collections::HashMap<Cid, String> = declared_here
        .iter()
        .filter_map(|s| s.intent.parse::<Cid>().ok().map(|c| (c, s.address.clone())))
        .collect();
    for (intent, address) in &station_intents {
        sources.push(NoteSource {
            resource: *intent,
            via: Some(address.clone()),
            label: None,
        });
    }
    for (record_cid, record) in &records {
        if let FlowRecord::Commitment(commitment) = record {
            if commitment.in_scope_of == cid
                || commitment
                    .satisfies
                    .iter()
                    .any(|i| station_intents.contains_key(i))
            {
                sources.push(NoteSource {
                    resource: *record_cid,
                    via: Some(
                        commitment
                            .resource_spec
                            .classified_as
                            .get(1)
                            .cloned()
                            .unwrap_or_else(|| short_cid(record_cid)),
                    ),
                    label: None,
                });
            }
        }
    }
    let mut notes = notes_across_with(
        root,
        &records,
        &sources,
        notes,
        &NoteFilter {
            closed: Some(&closures),
        },
    );
    // A path that resolved although it is absent here was located through its witnessed label.
    let subject_absent = path.as_deref().is_some_and(|rel| !root.join(rel).exists());
    let current = cid.to_string();
    for note in &mut notes {
        if let Some(written_against) = &note.written_against {
            note.bytes = Some(if subject_absent {
                NoteBytes::SubjectAbsent
            } else if *written_against == current {
                NoteBytes::Current
            } else {
                NoteBytes::Differ
            });
        }
    }

    let seals = walked.as_ref().map(|result| Seals {
        edges: result.edges.outgoing.clone(),
        stale_downstream: result.frontier.stale_edges.len(),
    });

    // Sections 6 and 7. The register is a GENERATED projection and is read as data; a missing
    // one is an honest empty section rather than a refusal, because `context` must still answer
    // for a repository that carries no habit register at all.
    let (register, habit_read_issue) = match registers::read_habits(root) {
        Ok(rows) => (rows, None),
        Err(error) => (vec![], Some(error.to_string())),
    };
    let habits = path
        .as_deref()
        .map(|rel| habits_for(root, rel, &register))
        .unwrap_or_default();
    let gate = path
        .as_deref()
        .and_then(|rel| registers::gate_for_path(root, rel));
    let habit_scope = path
        .as_deref()
        .and_then(|rel| habit_scope_for(rel, &register, &records));

    let governance = path
        .as_deref()
        .and_then(|rel| governance_for(root, rel, &closures));

    let scope_note = path.is_none().then(|| {
        "target named by content address: seals, habits, gate and governance are properties of a \
         file in the tree and are not computed here"
            .to_string()
    });

    let mut actionable = actionable::derive(
        root,
        path.as_deref(),
        &reconciliation,
        &records,
        &habits,
        &register,
        seals.as_ref(),
    );
    if let Some(scope) = &habit_scope {
        actionable = actionable::for_habit(root, scope, &records, &habits, &register);
    }
    // Only suggestions change. The declaration, local work and reconciliation remain available.
    let shown: std::collections::BTreeSet<String> = declared_here
        .iter()
        .map(|s| s.address.clone())
        .chain(
            reconciliation
                .assertions
                .iter()
                .filter_map(|a| a.gap_id.clone()),
        )
        .collect();
    let crossed: Vec<super::station_crossing::CrossedReading> = match &declared {
        Some(declared) => super::station_crossing::readings(root, &all_records, declared)
            .into_iter()
            .filter(|reading| shown.contains(&reading.address))
            .collect(),
        None => Vec::new(),
    };
    // Keep contact information even for stale claims.
    let elsewhere = super::station_crossing::claimed_elsewhere(&crossed);
    actionable::annotate_crossed(&mut actionable, &elsewhere);
    let fresh =
        super::station_crossing::fresh_claims(root, &crossed, ledger_end, super::arrival::now());
    actionable
        .ranked
        .retain(|item| !item.gap_id.as_ref().is_some_and(|id| fresh.contains(id)));
    // Said once for the whole output, whenever any station is shown (P2c item 10).
    // A station assertion read through a habit scope CID carries no location, so a station is
    // also recognised by its intent (P2d ruling 4).
    let station_intent = |a: &super::reconciliation::Assertion| {
        a.intent
            .as_deref()
            .and_then(|intent| intent.parse::<Cid>().ok())
            .is_some_and(|intent| {
                super::stations::station_address_of(&records, &intent, &[]).is_some()
            })
    };
    let scope = (!declared_here.is_empty()
        || reconciliation.stations_unavailable.is_some()
        || reconciliation
            .assertions
            .iter()
            .any(|a| a.station.is_some() || station_intent(a)))
    .then(|| super::stations::ledger_scope(&all_records));
    let validators = super::planning::relations::context_checks(root, &records, &reconciliation);
    Ok(ContextResult {
        validators,
        meaning: path
            .as_deref()
            .and_then(|p| super::meaning::adjacent(root, p)),
        repository_agent,
        repository_identity_issue,
        actionable,
        habit_read_issue,
        reconciliation,
        identity: Identity {
            path,
            cid: cid.to_string(),
            labels,
        },
        intents,
        commitments,
        notes,
        seals,
        habits,
        gate,
        habit_scope,
        governance,
        scope_note,
        scope,
        crossed,
    })
}

/// One commitment row, with its positional slots read back out and its latest event resolved by
/// the one shared ordering rule.
fn commitment_row(
    cid: &str,
    provider: &str,
    state: &str,
    classified_as: &[String],
    records: &[(Cid, FlowRecord)],
) -> ContextCommitment {
    let latest = cid
        .parse::<Cid>()
        .ok()
        .and_then(|parsed| commitment_latest_event(records, &parsed))
        .map(|(action, occurred_at)| LatestEvent {
            action: format!("{action:?}"),
            occurred_at,
        });
    ContextCommitment {
        cid: cid.to_string(),
        provider: provider.to_string(),
        state: state.to_string(),
        gap_id: classified_as.get(1).cloned(),
        brief: slot(classified_as, "brief:"),
        habit: slot(classified_as, "habit:"),
        latest_event: latest,
    }
}

fn slot(classified_as: &[String], prefix: &str) -> Option<String> {
    classified_as
        .iter()
        .find_map(|s| s.strip_prefix(prefix).map(str::to_string))
}

/// The `unnamed` label of a positional working item on this document (§5), else `None`.
fn positional_naming(
    declared: Option<&super::stations::Declared>,
    scope: &Cid,
    raised_by: &str,
    classified_as: &[String],
) -> Option<String> {
    let declared = declared?;
    let positional = raised_by == super::stations::RAISED_BY
        && classified_as
            .first()
            .is_some_and(|tag| tag.starts_with("gap:"));
    if !positional {
        return None;
    }
    classified_as
        .get(1)
        .map(|gap| declared.naming_of(scope, gap))
}

/// Whether a CID string names a superseded positional record (its line is now a station).
fn is_legacy(legacy: &std::collections::HashSet<Cid>, cid: &str) -> bool {
    cid.parse::<Cid>()
        .is_ok_and(|parsed| legacy.contains(&parsed))
}

/// Sections 2 and 3 for a bare-address target, by `walk`'s own two predicates: an intent scoped
/// by the atom, and a Proposed/Active commitment scoped by it that no event has discharged.
fn scoped_from_records(
    root: &Path,
    cid: &Cid,
    records: &[(Cid, FlowRecord)],
) -> (Vec<ContextIntent>, Vec<ContextCommitment>) {
    let discharged: std::collections::HashSet<Cid> = records
        .iter()
        .filter_map(|(_, record)| match record {
            FlowRecord::Event(e) => Some(e.fulfills.clone()),
            _ => None,
        })
        .flatten()
        .collect();

    let mut intents = Vec::new();
    let mut commitments = Vec::new();
    for (record_cid, record) in records {
        match record {
            FlowRecord::Intent(i) if &i.in_scope_of == cid => intents.push(ContextIntent {
                cid: record_cid.to_string(),
                // A station's state is computed from the ledger; slot 0 is only its tag.
                state: if super::stations::is_station_intent(i) {
                    Some(
                        super::reconciliation::station_state(root, records, record_cid).to_string(),
                    )
                } else {
                    i.resource_spec.classified_as.first().cloned()
                },
                gap_id: i.resource_spec.classified_as.get(1).cloned(),
                raised_by: i.raised_by.0.clone(),
                naming: None,
            }),
            FlowRecord::Commitment(c)
                if &c.in_scope_of == cid
                    && matches!(c.state, CommitmentState::Proposed | CommitmentState::Active)
                    && !discharged.contains(record_cid) =>
            {
                commitments.push(commitment_row(
                    &record_cid.to_string(),
                    &c.provider.0,
                    &format!("{:?}", c.state),
                    &c.resource_spec.classified_as,
                    records,
                ));
            }
            _ => {}
        }
    }
    (intents, commitments)
}

/// Resolve the target to `(address, optional repo-relative path)`.
///
/// A CID must already be an atom this sidecar knows — the same membership check `note` makes,
/// and for the same reason: a well-formed address for something never recorded would render an
/// empty screen that reads as "nothing is open here".
fn resolve_target(
    root: &Path,
    target: &str,
    records: &[(Cid, FlowRecord)],
) -> FlowResult<(Cid, Option<String>)> {
    if let Ok(cid) = target.parse::<Cid>() {
        let known = records.iter().any(|(record_cid, record)| {
            record_cid == &cid
                || match record {
                    FlowRecord::Event(e) => e.resource == cid || e.in_scope_of == cid,
                    FlowRecord::Commitment(c) => c.in_scope_of == cid,
                    FlowRecord::Intent(i) => i.in_scope_of == cid,
                    FlowRecord::Process(p) => {
                        p.in_scope_of == cid || p.inputs.contains(&cid) || p.outputs.contains(&cid)
                    }
                    FlowRecord::Spec(_) | FlowRecord::Edge(_) => false,
                }
        });
        if known {
            return Ok((cid, None));
        }
        return Err(FlowError::UnknownResource(format!(
            "{target} (a well-formed CID, but no record in this sidecar mints or names it)"
        )));
    }

    let canonical_root = std::fs::canonicalize(root).map_err(|source| FlowError::Read {
        path: root.to_path_buf(),
        source,
    })?;
    let abs = if Path::new(target).is_absolute() {
        std::path::PathBuf::from(target)
    } else {
        canonical_root.join(target)
    };
    let confined = confine_under(&canonical_root, &abs)?;
    let rel = rel_to_root(&canonical_root, &confined);
    let cid = body_cid_of_file(&confined)
        .or_else(|| {
            // Missing source: a witnessed label can locate historical scope, never bless it.
            let labels: super::Labels =
                std::fs::read_to_string(root.join(".eprfs/status/labels.json"))
                    .ok()
                    .and_then(|text| serde_json::from_str(&text).ok())
                    .unwrap_or_default();
            records.iter().rev().find_map(|(_, record)| {
                let scope = match record {
                    FlowRecord::Intent(i) => i.in_scope_of,
                    FlowRecord::Commitment(c) => c.in_scope_of,
                    _ => return None,
                };
                (labels.get(&scope.to_string()) == Some(&rel)).then_some(scope)
            })
        })
        .ok_or_else(|| FlowError::UnknownResource(target.to_string()))?;
    Ok((cid, Some(rel_to_root(&canonical_root, &confined))))
}

fn load_label(root: &Path, cid: &Cid) -> Vec<String> {
    let path = root.join(".eprfs").join("status").join("labels.json");
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(labels) = serde_json::from_str::<super::Labels>(&text) else {
        return Vec::new();
    };
    labels.get(&cid.to_string()).cloned().into_iter().collect()
}

/// The habits covering `rel`, in the spec's order: the register's own coverage claim first
/// (any entry whose `checks:` or `refs:` mention the path), then any habit DECLARED in the
/// nearest ancestor `.epr-meta` directory as `<id>.habit.md`.
///
/// The declaration arm reads only the file NAME and takes status, active and checks from the
/// register, which is that atom's own projection. Parsing the atom's frontmatter here would put
/// a second reader of the habit declaration in the tree, and two readers of one declaration is
/// how a projection acquires a rival.
fn habits_for(root: &Path, rel: &str, register: &[HabitEntry]) -> Vec<HabitView> {
    let mut views: Vec<HabitView> = registers::habits_covering(register, rel)
        .into_iter()
        .map(|habit| {
            habit_view(
                &habit,
                habit
                    .source
                    .clone()
                    .unwrap_or_else(|| "register".to_string()),
            )
        })
        .collect();

    let mut dir = std::path::PathBuf::from(rel);
    if !dir.pop() {
        dir = std::path::PathBuf::new();
    }
    loop {
        let meta_rel = dir.join(".epr-meta");
        if let Ok(entries) = std::fs::read_dir(root.join(&meta_rel)) {
            let mut declared: Vec<String> = entries
                .filter_map(|entry| entry.ok())
                .filter_map(|entry| {
                    let name = entry.file_name().to_string_lossy().to_string();
                    name.strip_suffix(".habit.md").map(str::to_string)
                })
                .collect();
            declared.sort();
            if !declared.is_empty() {
                for id in declared {
                    if views.iter().any(|view| view.id == id) {
                        continue;
                    }
                    let source = meta_rel
                        .join(format!("{id}.habit.md"))
                        .to_string_lossy()
                        .replace('\\', "/");
                    match register.iter().find(|habit| habit.id == id) {
                        Some(habit) => views.push(habit_view(habit, source)),
                        None => views.push(HabitView {
                            id,
                            status: "unprojected".to_string(),
                            active: false,
                            first_check: None,
                            source,
                        }),
                    }
                }
                // The NEAREST ancestor that declares habits owns the declaration arm; a further
                // ancestor's habits govern a wider concern than this atom.
                break;
            }
        }
        if !dir.pop() {
            break;
        }
    }
    views
}

fn habit_view(habit: &HabitEntry, source: String) -> HabitView {
    HabitView {
        id: habit.id.clone(),
        status: habit.status.clone(),
        active: habit.active,
        first_check: habit.checks.first().cloned(),
        source,
    }
}

/// When the target IS a habit atom, the habit renders as a SCOPE: what it holds itself to, and
/// what work is accounted to it.
fn habit_scope_for(
    rel: &str,
    register: &[HabitEntry],
    records: &[(Cid, FlowRecord)],
) -> Option<HabitScope> {
    let file = rel.rsplit('/').next()?;
    let id = file.strip_suffix(".habit.md")?.to_string();
    let habit = register.iter().find(|habit| habit.id == id);
    let slot = format!("habit:{id}");

    let discharged: std::collections::HashSet<Cid> = records
        .iter()
        .filter_map(|(_, record)| match record {
            FlowRecord::Event(e) => Some(e.fulfills.clone()),
            _ => None,
        })
        .flatten()
        .collect();

    let open_commitments = records
        .iter()
        .filter_map(|(cid, record)| match record {
            FlowRecord::Commitment(c)
                if matches!(c.state, CommitmentState::Proposed | CommitmentState::Active)
                    && !discharged.contains(cid)
                    && c.resource_spec.classified_as.iter().any(|s| s == &slot) =>
            {
                Some(commitment_row(
                    &cid.to_string(),
                    &c.provider.0,
                    &format!("{:?}", c.state),
                    &c.resource_spec.classified_as,
                    records,
                ))
            }
            _ => None,
        })
        .collect();

    Some(HabitScope {
        id,
        status: habit
            .map(|h| h.status.clone())
            .unwrap_or_else(|| "unprojected".to_string()),
        active: habit.is_some_and(|h| h.active),
        checks: habit.map(|h| h.checks.clone()).unwrap_or_default(),
        refs: habit.map(|h| h.refs.clone()).unwrap_or_default(),
        open_commitments,
    })
}

/// Section 8, best effort. An unreadable authority index or cascade yields `None` — the honest
/// absence — rather than an error: a governance line is an enrichment of the screen, and an
/// enrichment that can veto its subject is a dependency in the wrong direction.
fn governance_for(
    root: &Path,
    rel: &str,
    closures: &super::closures::ClosureIndex,
) -> Option<Governance> {
    let resolution = eprfs_meta::resolve_path(root, root.join(rel)).ok()?;
    let authority = crate::authority::AuthorityIndex::load(root)
        .ok()
        .and_then(|index| index.find(Path::new(rel)).map(|p| p.package_path.clone()));
    // The target read as an existing file: a rule matches it by its name and, for a content
    // predicate, by its current bytes. A rule that applies only to a new file does not match.
    let write = eprfs_meta::GovernanceWrite {
        content: std::fs::read_to_string(root.join(rel)).ok(),
        ..eprfs_meta::GovernanceWrite::new(rel)
    };
    let reasons = crate::policy_reason::bound_policy_reasons(root, &write, true);
    let registry_corrections = if reasons.is_empty() {
        Vec::new()
    } else {
        closures
            .open()
            .filter(|row| row.target == super::measures::POLICIES_REL)
            .map(|row| RegistryCorrection {
                cid: row.cid.clone(),
                target: row.target.clone(),
                reason: row.reason.clone(),
                occurred_at: row.occurred_at.clone(),
            })
            .collect()
    };
    Some(Governance {
        authority,
        cascade_depth: resolution.records.len(),
        rule_count: resolution.effective_rules.len(),
        reasons,
        registry_corrections,
    })
}

/// One line of at most `max` characters: whitespace runs collapse to one space and a longer text
/// ends in `…`.
fn one_line(text: &str, max: usize) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max {
        return flat;
    }
    let mut cut: String = flat.chars().take(max.saturating_sub(1)).collect();
    cut.push('…');
    cut
}

impl ContextResult {
    /// Human presentation of the same derived decisions exposed in JSON. Assertion
    /// lists truncate explicitly; evidence issues remain visible for every shown assertion.
    pub fn render(&self) {
        if let Some(m) = &self.meaning {
            super::meaning::render(m);
        }
        let target = self
            .identity
            .path
            .clone()
            .unwrap_or_else(|| short_cid_str(&self.identity.cid));
        println!("epr flow context — {target}");
        println!("  cid: {}", self.identity.cid);
        if let Some(agent) = &self.repository_agent {
            println!("  repository: {agent}");
        }
        if let Some(issue) = &self.repository_identity_issue {
            println!("  repository identity unknown: {issue}");
        }
        if let Some(label) = self.identity.labels.first() {
            println!("  label: {label}");
        }
        if let Some(note) = &self.scope_note {
            println!("  note: {note}");
        }

        print!("{}", self.actionable.render_text(RENDER_ROWS));
        print!("{}", self.reconciliation.render_text(RENDER_ROWS));
        if let Some(scope) = &self.scope {
            println!("    {scope}");
        }
        for check in self.validators.iter().take(RENDER_ROWS) {
            println!(
                "    {} validated by {} · {}",
                check["from"], check["to"], check["health"]
            );
        }
        if self.validators.len() > RENDER_ROWS {
            println!(
                "    {} more validator readings in --json",
                self.validators.len() - RENDER_ROWS
            );
        }
        for reading in &self.crossed {
            if let Some(provider) = &reading.provider {
                println!("    {}: coordinate integration with {:?} on {} via berth (session unverified, local edits and claims remain open)", reading.address, provider, super::station_crossing::short_device(&reading.device));
            }
            for line in &reading.lines {
                println!("    {}: {line}", reading.address);
            }
        }
        if let Some(issue) = &self.habit_read_issue {
            println!("\n  HABIT EVIDENCE UNKNOWN — {issue}");
        }

        println!(
            "\n  NOTES ({} shown, newest first; by address and subject, closed corrections omitted)",
            self.notes.len()
        );
        for note in &self.notes {
            let verdict = note
                .verdict
                .as_ref()
                .map(|v| format!(" [{v}]"))
                .unwrap_or_default();
            let via = note
                .via
                .as_ref()
                .map(|v| format!(" via {v}"))
                .unwrap_or_default();
            println!(
                "    • {}{}{} {} — {}",
                note.kind,
                verdict,
                via,
                note.cid,
                note.reason.as_deref().unwrap_or("")
            );
            // A gate verdict whose judged commit is unknown has no history date to print.
            let date = if note.date_unknown {
                "date unknown".to_string()
            } else {
                note.occurred_at.chars().take(10).collect()
            };
            let bytes = match note.bytes {
                None => String::new(),
                Some(NoteBytes::Current) => " · bytes: current".to_string(),
                Some(NoteBytes::Differ) => format!(
                    " · bytes: written against different bytes ({}; this checkout holds {})",
                    note.written_against.as_deref().unwrap_or("unknown"),
                    self.identity.cid
                ),
                Some(NoteBytes::SubjectAbsent) => {
                    " · bytes: subject absent in this checkout".to_string()
                }
            };
            println!("      {date}{bytes}");
        }

        match &self.seals {
            Some(seals) => {
                println!(
                    "\n  SEALS ({} outgoing · {} stale downstream)",
                    seals.edges.len(),
                    seals.stale_downstream
                );
                for edge in seals.edges.iter().take(RENDER_ROWS) {
                    println!("    {} · {} · {}", edge.verdict, edge.governor, edge.to);
                }
                print_more(seals.edges.len());
            }
            None => println!("\n  SEALS (not computed — source path unavailable)"),
        }

        if let Some(scope) = &self.habit_scope {
            println!(
                "\n  HABIT SCOPE — {} [{}{}] · {} check(s) · {} open commitment(s)",
                scope.id,
                scope.status,
                if scope.active { ", active" } else { "" },
                scope.checks.len(),
                scope.open_commitments.len()
            );
            for check in scope.checks.iter().take(RENDER_ROWS) {
                println!("    check: {check}");
            }
        } else {
            match self.habits.first() {
                Some(habit) => println!(
                    "\n  HABIT — {} [{}{}] ({})",
                    habit.id,
                    habit.status,
                    if habit.active { ", active" } else { "" },
                    habit.source
                ),
                None => println!("\n  HABIT (no habit in the register names this path)"),
            }
        }

        match &self.gate {
            // A tie names every candidate. The reader picks; this render never does.
            Some(gate) if !gate.ambiguous.is_empty() => {
                let names: Vec<String> = gate
                    .ambiguous
                    .iter()
                    .map(|name| format!("just gate {name}"))
                    .collect();
                println!("\n  GATE — ambiguous: {}", names.join(" | "));
            }
            Some(gate) => {
                println!(
                    "\n  GATE — {}",
                    gate.command.as_deref().unwrap_or("(unnamed)")
                );
                if let Some(dir) = &gate.target_dir {
                    println!(
                        "    CARGO_TARGET_DIR={dir}  RUSTFLAGS=\"{}\"",
                        gate.rustflags.as_deref().unwrap_or("")
                    );
                }
            }
            None => println!("\n  GATE (no gate project covers this path)"),
        }

        match &self.governance {
            Some(g) => {
                println!(
                    "\n  GOVERNANCE — {} manifest(s), {} rule(s), authority: {}",
                    g.cascade_depth,
                    g.rule_count,
                    g.authority.as_deref().unwrap_or("unmanaged")
                );
                for reason in &g.reasons {
                    match (&reason.why, &reason.source) {
                        (Some(why), Some(source)) => println!(
                            "    why {} ({}): {} — {}",
                            reason.policy,
                            reason.rule_id,
                            one_line(why, REASON_CHARS),
                            source
                        ),
                        _ => println!(
                            "    why {} ({}): no reason on the binding or the registry row",
                            reason.policy, reason.rule_id
                        ),
                    }
                }
                for correction in g.registry_corrections.iter().take(RENDER_ROWS) {
                    println!(
                        "    open correction {} on {}: {}",
                        correction.cid,
                        correction.target,
                        one_line(&correction.reason, REASON_CHARS)
                    );
                }
                print_more(g.registry_corrections.len());
            }
            None => println!("\n  GOVERNANCE (not computed — no path)"),
        }
    }
}

fn print_more(total: usize) {
    if total > RENDER_ROWS {
        println!("    … and {} more", total - RENDER_ROWS);
    }
}

fn short_cid_str(cid: &str) -> String {
    match cid.parse::<Cid>() {
        Ok(parsed) => short_cid(&parsed),
        Err(_) => cid.to_string(),
    }
}
