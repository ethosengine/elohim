//! `epr flow claim` — an actor TAKES one intent (spec §5.1,
//! `genesis/docs/superpowers/specs/2026-09-05-valueflow-authoring-surface-design.md`).
//!
//! The projection already derives one `Intent` per gap item, and `fulfill` already discharges
//! a2o scenario commitments from a sprint report. Between those two there was nothing: no verb
//! by which a named actor took a task, so task-level work had no plan-level record and
//! therefore no drain path. This is that verb.
//!
//! **The claim is the promise, not the work.** It mints exactly one `Commitment` in
//! `CommitmentState::Active` whose `satisfies` names the intent, whose `provider` is the
//! resolved actor, and whose `in_scope_of` is COPIED from the intent so `walk`'s scoped-intents
//! contract does not move. The brief, when one is given, is carried as the content address of
//! the brief document rather than as its text: the brief IS the claim, and an address is the
//! only reference that stays true when the file is edited afterwards.
//!
//! **Never guess which task an author meant.** `--on` resolves in three shapes — an intent's
//! content address, a gap id, or a repository path — and the path arm REFUSES when it resolves
//! to more than one intent, naming every candidate. A claim minted against the wrong intent is
//! a promise made in someone else's name.
//!
//! **A duplicate is a refusal, not a second promise.** An active, undischarged commitment
//! already satisfying the intent stops the claim and names the incumbent — including the
//! `tool:decompose-claim` commitments the Python decompose step still mints for items in the
//! CLAIMED state. `--supersede` mints anyway and reports what it superseded, so taking a task
//! from another actor is possible but never silent.
//!
//! Identity is the atom address, as everywhere on this path: re-running the SAME claim against
//! the SAME tree appends nothing and reports `appended: false`, and that check runs BEFORE the
//! duplicate refusal so an idempotent re-run is never mistaken for a second claimant.

use crate::flow::ledger_view::LocalFlowStore;
use std::path::{Path, PathBuf};

use cid::Cid;
use elohim_epr_rea::{
    AgentRef, Commitment, CommitmentState, FlowRecord, FlowStore, Intent, ReaVerb, ResourceSpec,
};
use serde::Serialize;

use super::note::{named_identity, non_empty, resolve_attribution, NoteActor};
use super::registers;
use super::stations;
use super::{
    body_cid_of_file, confine_under, head_commit_provenance, rel_to_root, short_cid, FlowError,
    FlowResult,
};

/// Slot-0 tag on a claimed commitment — the same `gap:<state>` vocabulary the projection uses
/// for gap items, so a claim reads as the same kind of thing the decompose step mints.
const CLAIM_TAG: &str = "gap:claimed";

/// Prefix on the optional slot carrying the brief's canonical body address.
const BRIEF_SLOT_PREFIX: &str = "brief:";
/// A station claim made with `--supersede` names the newest commitment it takes over (P2f).
const SUPERSEDES_SLOT_PREFIX: &str = "supersedes:";

/// Prefix on the optional slot naming the habit this work is accounted to.
///
/// A habit is a SCOPE in REA terms, but `in_scope_of` stays the plan document on purpose (spec
/// §3): moving it would silently re-home every scoped-intents read. The habit is carried as a
/// classification slot instead, which is additive and reads back exactly as well.
const HABIT_SLOT_PREFIX: &str = "habit:";

/// What the caller asked for, already split out of argv.
pub struct ClaimRequest<'a> {
    pub on: &'a str,
    pub brief: Option<&'a str>,
    pub serves: Option<&'a str>,
    pub supersede: bool,
    pub actor: &'a NoteActor,
}

/// The machine-facing result of one `claim` act (`--json` consumers read this).
#[derive(Debug, Serialize)]
pub struct ClaimOutcome {
    /// The intent this commitment satisfies.
    pub intent: String,
    /// The intent's own subject slot — the gap id, when it has one.
    pub gap_id: String,
    pub commitment_cid: String,
    /// Who promised: the claimed identity when one was named, else the commit author.
    pub provider: String,
    /// The git-signing human answerable for the tree, carried only on the agent arms.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub steward: Option<String>,
    /// The brief's canonical body address, when `--brief` named one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brief: Option<String>,
    /// The habit this claim is accounted to, when `--serves` named one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub habit: Option<String>,
    /// Git HEAD's author date — the tree the promise was made against.
    pub valid_from: String,
    /// `false` when this exact commitment was already in the sidecar and the append was a no-op.
    pub appended: bool,
    /// The incumbent commitment(s) this claim took the intent from, under `--supersede`. Empty
    /// on an ordinary claim; a duplicate without `--supersede` never gets this far.
    pub superseded_by: Vec<String>,
    /// Set when the claim is on a positional working item (`<slug>#n`): its records are keyed on
    /// the document's current bytes, so they will not survive an edit. Nothing is refused
    /// (station-identity design §5). Without `--json` the verb prints each once to stderr; with
    /// `--json` they are carried here only, so stdout stays the one machine record.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

/// The one warning a claim on a positional working item carries. `named_reason` is why a NAMED
/// line is not a station (unplaced, or a refused collision); `None` is an unnamed line, which the
/// warning tells how to name.
pub fn positional_warning(gap_id: &str, named_reason: Option<&str>) -> String {
    match named_reason {
        Some(reason) => format!(
            "warning: `{gap_id}` is a positional item: its line is named but not a station: \
             {reason}. This claim's records will not survive an edit to the document."
        ),
        None => format!(
            "warning: `{gap_id}` is a positional item of an unnamed line; this claim's records \
             will not survive an edit to the document. Naming the line (`**<Name>** — `) makes it \
             a station whose records do."
        ),
    }
}

impl ClaimOutcome {
    pub fn render(&self) {
        println!(
            "claim   {} → {}  {}",
            self.provider,
            self.gap_id,
            short_cid_str(&self.commitment_cid)
        );
        println!("        intent: {}", short_cid_str(&self.intent));
        if let Some(brief) = &self.brief {
            println!("        brief: {}", short_cid_str(brief));
        }
        if let Some(habit) = &self.habit {
            println!("        serves habit: {habit}");
        }
        if let Some(steward) = &self.steward {
            println!("        steward: {steward}");
        }
        for superseded in &self.superseded_by {
            println!("        superseded: {}", short_cid_str(superseded));
        }
        if !self.appended {
            println!("        (already claimed on this tree — no-op)");
        }
    }
}

fn short_cid_str(cid: &str) -> String {
    match cid.parse::<Cid>() {
        Ok(parsed) => short_cid(&parsed),
        Err(_) => cid.to_string(),
    }
}

/// `epr flow claim --on <intent-cid|gap-id|path> [--as …] [--brief …] [--serves …]`.
///
/// Two phases, the idiom `note` and `reseal` already use: **Phase 1 resolves everything and
/// appends nothing**, **Phase 2 performs the single append**. Every refusal — an unresolvable
/// target, an ambiguous path, an unknown habit, an unreadable brief, a standing incumbent —
/// happens in Phase 1, so a refused claim leaves the sidecar byte-identical.
pub fn claim(root: &Path, request: &ClaimRequest) -> FlowResult<ClaimOutcome> {
    // ── Phase 1: resolve. Nothing below this line touches the sidecar until Phase 2. ──
    let envelope = crate::session_envelope::live_guard(request.actor.session.as_deref(), root)
        .map_err(FlowError::InvalidArguments)?;
    let root = envelope.root.as_path();
    let scope = request
        .actor
        .session
        .as_deref()
        .map(crate::session_envelope::covenant_scope)
        .transpose()
        .map_err(FlowError::InvalidArguments)?;
    let on = non_empty(request.on, "--on")?;
    let named = named_identity(request.actor.as_ref.as_deref())?;

    // `--serves` is checked against its explicit owning declaration before resolving intent:
    // an unknown habit id is a typo in the accounting, and accounting work to a habit that
    // does not exist is worse than not accounting it at all.
    let mut habit_evidence = Vec::new();
    // A station address (`<habit>/<name>`) resolves through the one declaration lookup before any
    // older shape: its intent is computed from the declaration, minted here when absent, and the
    // claim records the wording it was made against and the path it was declared in (§6, §8).
    // An old `<slug>#n` id a followed mapping joins to a station resolves to that station (§7.3).
    let mapped = super::mapping::gap_id_station_here(root, on)?;
    let on = mapped.as_deref().unwrap_or(on);
    let station = station_target(root, on)?;
    let habit = match (request.serves, &station) {
        (Some(raw), station) => {
            let id = non_empty(raw, "--serves")?;
            if let Some(station) = station {
                if station.habit != id {
                    return Err(FlowError::InvalidArguments(format!(
                        "station `{}` serves `{}`; --serves `{id}` names another habit",
                        station.address, station.habit
                    )));
                }
            }
            habit_evidence = registers::claim_habit(root, id)?;
            Some(id.to_string())
        }
        (None, Some(station)) => {
            habit_evidence = registers::claim_habit(root, &station.habit)?;
            Some(station.habit.clone())
        }
        (None, None) => None,
    };

    let backlog = match station.as_ref().and_then(|s| s.declaration.as_ref()) {
        Some(d) => super::station_verbs::backlog_intents(root, &d.satisfies)?,
        None => Vec::new(),
    };
    let mut store = LocalFlowStore::open(root)?.transaction()?;
    let records = store.records()?;
    let (intent_cid, intent) = match &station {
        Some(station) => station.intent()?,
        None => resolve_intent(root, on, &records)?,
    };
    // A station intent the one lookup does not declare now (its line removed, renamed or in
    // collision) is not claimed through an older shape, which would carry no wording seal and no
    // declaration path (P2b): it refuses, naming the address.
    if station.is_none() && stations::is_station_intent(&intent) {
        stations::require_complete(&stations::declared(root))?;
        return Err(FlowError::InvalidArguments(format!(
            "station `{}` is not declared in this checkout now, so it cannot be claimed; declare \
             its line (or name a station that is declared) and claim it by its address",
            intent
                .resource_spec
                .classified_as
                .get(1)
                .map(String::as_str)
                .unwrap_or(on)
        )));
    }
    let mint_intent = station.is_some() && !records.iter().any(|(cid, _)| cid == &intent_cid);
    // The intents whose commitments decide this station: its own, and each name it continues.
    let folded = match &station {
        Some(station) => stations::folded_intents(station),
        None => vec![(intent_cid, None)],
    };

    let brief = match request.brief {
        Some(raw) => {
            let path = non_empty(raw, "--brief")?;
            Some(brief_address(root, path)?)
        }
        None => None,
    };

    // Provenance and clock from one `git log -1`, exactly as `note` sources them: a promise is
    // dated by the tree it was made against, never by a wall clock.
    let (author, occurred_at) = head_commit_provenance(root).ok_or_else(|| {
        FlowError::InvalidArguments(format!(
            "cannot date a claim in `{}`: git has no HEAD commit to make the promise against",
            root.display()
        ))
    })?;
    let attribution = resolve_attribution(root, named, request.actor.session.as_deref(), &author);

    let gap_id = intent
        .resource_spec
        .classified_as
        .get(1)
        .cloned()
        .unwrap_or_else(|| short_cid(&intent_cid));

    let gap_id_for_warning = gap_id.clone();
    let mut classified_as = Vec::with_capacity(4);
    classified_as.push(CLAIM_TAG.to_string());
    classified_as.push(gap_id.clone());
    if let Some(brief) = &brief {
        classified_as.push(format!("{BRIEF_SLOT_PREFIX}{brief}"));
    }
    if let Some(habit) = &habit {
        classified_as.push(format!("{HABIT_SLOT_PREFIX}{habit}"));
    }
    classified_as.extend(habit_evidence.iter().cloned());
    if let Some(station) = &station {
        classified_as.push(format!("{}{}", stations::WORDING_SLOT, station.wording));
        match &station.declaration {
            // A station of a stations file names its line and pins the spec it was claimed
            // against (design 2026-12-10 §5).
            Some(declaration) => {
                classified_as.push(format!(
                    "{}{}:{}",
                    stations::DECLARED_IN_SLOT,
                    station.path,
                    station.line
                ));
                if let Some(cid) = &declaration.spec_cid {
                    classified_as.push(format!("{}{cid}", super::station_files::SPEC_SLOT));
                }
            }
            None => classified_as.push(format!("{}{}", stations::DECLARED_IN_SLOT, station.path)),
        }
        // A supersede on a station always appends (P2f ruling 1): it names the newest commitment
        // it takes over, so its bytes and CID are new and it becomes the newest. Idempotence can
        // then never hand back a history CID for a supersede.
        if request.supersede {
            if let Some(newest) = super::reconciliation::newest_commitment_among(&records, &folded)
            {
                classified_as.push(format!("{SUPERSEDES_SLOT_PREFIX}{newest}"));
            }
        }
    }
    if let Some((session, _)) = &scope {
        classified_as.push(format!("session:{session}"));
    }
    attribution.append_slots(&mut classified_as);

    let provider = AgentRef(attribution.provider(&author));
    let mut satisfies = vec![intent_cid];
    satisfies.extend(backlog.iter().map(|(cid, _)| *cid));
    if let (Some(station), Some((session, _))) = (&station, &scope) {
        satisfies.extend(super::presence::work::answers(
            &records,
            &station.address,
            session,
            &provider,
        ));
    }
    let commitment = Commitment {
        action: ReaVerb::Produce,
        provider,
        receiver: super::repository_agent(root)?,
        resource_spec: ResourceSpec {
            classified_as,
            quantity: None,
        },
        // COPIED from the intent, never re-derived: `walk` reads scoped intents and scoped
        // commitments through the same `in_scope_of`, so a claim that re-homed itself would
        // disappear from the very frontier that raised it.
        in_scope_of: intent.in_scope_of,
        valid_from: Some(occurred_at.clone()),
        valid_until: None,
        state: CommitmentState::Active,
        satisfies,
        bound: None,
    };

    let record = FlowRecord::Commitment(commitment);
    let commitment_cid = record.cid()?;
    let appended = !records.iter().any(|(cid, _)| cid == &commitment_cid);

    // The idempotence check runs FIRST. Re-running the same claim against the same tree must
    // read as the no-op it is, never as a second claimant colliding with itself.
    let mut superseded_by = Vec::new();
    if appended {
        // A claim carried from a name the station continues stands on it too (design 2026-12-10
        // §7): a second claim takes it over only with --supersede.
        let incumbents = standing_claims(&records, &folded);
        if !incumbents.is_empty() {
            if !request.supersede {
                let named: Vec<String> = incumbents
                    .iter()
                    .map(|(cid, provider)| format!("{provider} ({})", short_cid(cid)))
                    .collect();
                return Err(FlowError::InvalidArguments(format!(
                    "intent `{gap_id}` is already claimed by {} — pass --supersede to take it \
                     over, which records what it superseded",
                    named.join(", ")
                )));
            }
            superseded_by = incumbents.iter().map(|(cid, _)| cid.to_string()).collect();
        }
    }

    if let Some(habit) = habit.as_ref().filter(|_| !habit_evidence.is_empty()) {
        if registers::claim_habit(root, habit)? != habit_evidence {
            return Err(FlowError::InvalidArguments(
                "habit ownership evidence changed during claim".into(),
            ));
        }
    }
    // Distinct stations can contribute to the same need. Report overlapping
    // work without superseding a different station or borrowing its authority.
    let mut overlap = Vec::new();
    if appended && !backlog.is_empty() {
        let targets: Vec<_> = backlog.iter().map(|(cid, _)| (*cid, None)).collect();
        for (other, provider) in standing_claims(&records, &targets) {
            if !superseded_by.contains(&other.to_string()) {
                overlap.push(format!(
                    "shared backlog work: coordinate with {provider} on {other}"
                ));
            }
        }
    }
    let outcome = ClaimOutcome {
        intent: intent_cid.to_string(),
        gap_id,
        commitment_cid: commitment_cid.to_string(),
        provider: attribution.provider(&author),
        steward: attribution.steward.clone(),
        brief: brief.map(|cid| cid.to_string()),
        habit,
        valid_from: occurred_at,
        appended,
        superseded_by,
        warnings: if station.is_none() && stations::is_positional_intent(&intent) {
            let naming =
                stations::declared(root).naming_of(&intent.in_scope_of, &gap_id_for_warning);
            let reason = naming.strip_prefix(stations::NAMED_NOT_STATION);
            vec![positional_warning(&gap_id_for_warning, reason)]
        } else {
            overlap
        },
    };

    // ── Phase 2: append any absent station and backlog intents, then the one commitment. ──
    if appended {
        let mut batch = Vec::with_capacity(2 + backlog.len());
        if mint_intent {
            batch.push(FlowRecord::Intent(intent));
        }
        for (cid, item) in backlog {
            if !records.iter().any(|(known, _)| *known == cid) {
                batch.push(FlowRecord::Intent(item));
            }
        }
        batch.push(record);
        store.append_batch(batch)?;
    }
    Ok(outcome)
}

/// The declared station `--on` names, when it names one. A name declared twice under one habit is
/// refused naming both lines; anything that is not a declared station address returns `None` and
/// resolves through the older shapes.
fn station_target(root: &Path, on: &str) -> FlowResult<Option<stations::Station>> {
    // An exact station intent CID goes through the same lookup (P2b), so the claim carries the
    // wording seal, `declared-in:` and the habit exactly as a claim by address does.
    if on.parse::<Cid>().is_ok() {
        return Ok(stations::declared(root)
            .stations
            .into_iter()
            .find(|station| station.intent == on));
    }
    if !on.contains('/') {
        return Ok(None);
    }
    let declared = stations::declared(root);
    // A station is never claimed over an incomplete set (P2c ruling 5): a hidden document may
    // declare the same name.
    if stations::address_shaped(root, on) {
        stations::require_complete(&declared)?;
    }
    if let Some(collision) = declared.collisions.iter().find(|c| c.address == on) {
        return Err(FlowError::InvalidArguments(format!(
            "station `{on}` is declared more than once under its habit, so neither line is a \
             station: {} — rename one",
            collision.at.join(", ")
        )));
    }
    match declared.find(on) {
        Some(station) => {
            refuse_uncommitted(station)?;
            Ok(Some(station.clone()))
        }
        None => {
            refuse_undeclared(&declared, on)?;
            Ok(None)
        }
    }
}

/// A station of a stations file is claimed only against the file HEAD holds (design 2026-12-10
/// §5): the claim pins the spec of a committed revision, and an uncommitted one has none.
fn refuse_uncommitted(station: &stations::Station) -> FlowResult<()> {
    let Some(declaration) = &station.declaration else {
        return Ok(());
    };
    if declaration.uncommitted || declaration.revision == super::station_history::UNCOMMITTED {
        return Err(FlowError::InvalidArguments(format!(
            "station `{}` is declared in {}, which differs from HEAD; commit the stations file \
             first, so the claim can pin the spec it was made against",
            station.address, station.path
        )));
    }
    Ok(())
}

/// A name of a habit that has a stations file is claimable only when the file declares it live
/// (design 2026-12-10 §8): a proposal, a line under a file that does not parse, a retired or a
/// removed name is refused, with what declares it or what it reads as now.
fn refuse_undeclared(declared: &stations::Declared, on: &str) -> FlowResult<()> {
    let Some((habit, name)) = on.rsplit_once('/') else {
        return Ok(());
    };
    let Some(file) = declared.files.iter().find(|f| f.habit == habit) else {
        return Ok(());
    };
    let line = declared.lines.iter().find(|l| l.address == on);
    let why = match (line, &file.unreadable) {
        (_, Some(unreadable)) => format!("{} reads `{unreadable}`", file.path),
        (Some(line), None) => match &line.command {
            Some(command) => format!(
                "{}:{} proposes it; declare it with `{command}`, commit {}, then claim it",
                line.path, line.line, file.path
            ),
            None => format!("{}:{} {}", line.path, line.line, line.reading),
        },
        (None, None) => format!("{} does not declare `{name}`", file.path),
    };
    Err(FlowError::InvalidArguments(format!(
        "station `{on}` is not declared: {why}"
    )))
}

/// The brief's canonical body address, refusing an unreadable path rather than dropping the
/// slot: a claim whose brief silently vanished would read as a claim made without one.
fn brief_address(root: &Path, rel: &str) -> FlowResult<Cid> {
    let canonical_root = std::fs::canonicalize(root).map_err(|source| FlowError::Read {
        path: root.to_path_buf(),
        source,
    })?;
    let abs = if Path::new(rel).is_absolute() {
        PathBuf::from(rel)
    } else {
        canonical_root.join(rel)
    };
    let confined = confine_under(&canonical_root, &abs)?;
    body_cid_of_file(&confined).ok_or_else(|| {
        FlowError::UnknownResource(format!("{rel} (named by --brief, but it cannot be read)"))
    })
}

/// Resolve `--on` to `(intent cid, intent)` in the spec's three shapes, in order.
///
/// The shapes are tried in order of decreasing precision — an address names exactly one thing,
/// a gap id names one item of one plan, a path names a whole document — and the least precise
/// shape is the only one that can be ambiguous, which is why it is the only one that refuses on
/// ambiguity rather than choosing.
fn resolve_intent(
    root: &Path,
    on: &str,
    records: &[(Cid, FlowRecord)],
) -> FlowResult<(Cid, Intent)> {
    // (1) A content address. It must be an Intent this sidecar actually holds: `atom_cid` will
    // happily parse an address for something never recorded, and claiming against it would
    // mint a promise unreachable from every walk that starts at a real record.
    if let Ok(cid) = on.parse::<Cid>() {
        for (record_cid, record) in records {
            if record_cid == &cid {
                return match record {
                    FlowRecord::Intent(intent) => Ok((cid, intent.clone())),
                    other => Err(FlowError::InvalidArguments(format!(
                        "{on} is a {} in this sidecar, not an Intent — a claim answers an intent",
                        record_kind(other)
                    ))),
                };
            }
        }
        return Err(FlowError::UnknownResource(format!(
            "{on} (a well-formed CID, but no record in this sidecar mints it)"
        )));
    }

    // (2) A gap id, matched against the intent's slot-1 subject. One gap item can carry more
    // than one intent over its life (its `gap:<state>` slot-0 tag moves as the item moves), so
    // the LAST one in sidecar append order — the most recent projection — is the live one.
    let by_gap_id = records.iter().rev().find_map(|(cid, record)| match record {
        FlowRecord::Intent(intent)
            if intent
                .resource_spec
                .classified_as
                .get(1)
                .map(String::as_str)
                == Some(on) =>
        {
            Some((*cid, intent.clone()))
        }
        _ => None,
    });
    if let Some(found) = by_gap_id {
        return Ok(found);
    }

    // (3) A repository path: its canonical body address, then the intents scoped by it.
    let canonical_root = std::fs::canonicalize(root).map_err(|source| FlowError::Read {
        path: root.to_path_buf(),
        source,
    })?;
    let abs = if Path::new(on).is_absolute() {
        PathBuf::from(on)
    } else {
        canonical_root.join(on)
    };
    let confined = confine_under(&canonical_root, &abs)?;
    let scope = body_cid_of_file(&confined).ok_or_else(|| {
        FlowError::UnknownResource(format!(
            "{on} (not a known intent address, not a gap id, and not a readable path)"
        ))
    })?;
    let scoped: Vec<(Cid, &Intent)> = records
        .iter()
        .filter_map(|(cid, record)| match record {
            FlowRecord::Intent(intent) if intent.in_scope_of == scope => Some((*cid, intent)),
            _ => None,
        })
        .collect();
    match scoped.len() {
        0 => Err(FlowError::UnknownResource(format!(
            "{} scopes no intent — run `epr flow project` first, or name a gap id",
            rel_to_root(&canonical_root, &confined)
        ))),
        1 => Ok((scoped[0].0, scoped[0].1.clone())),
        _ => {
            let candidates: Vec<String> = scoped
                .iter()
                .map(|(cid, intent)| {
                    format!(
                        "{} ({})",
                        intent
                            .resource_spec
                            .classified_as
                            .get(1)
                            .cloned()
                            .unwrap_or_else(|| "?".to_string()),
                        short_cid(cid)
                    )
                })
                .collect();
            Err(FlowError::InvalidArguments(format!(
                "{} scopes {} intents — name the one you mean by its gap id or address: {}",
                rel_to_root(&canonical_root, &confined),
                candidates.len(),
                candidates.join(", ")
            )))
        }
    }
}

/// The active, undischarged commitments already satisfying `intent_cid`, with their providers.
///
/// "Undischarged" is the crate's one derivation of it — any event whose `fulfills` names the
/// commitment — so a claim, a fulfilment and a walk can never disagree about what is still open.
fn standing_claims(
    records: &[(Cid, FlowRecord)],
    intents: &[(Cid, Option<String>)],
) -> Vec<(Cid, String)> {
    let discharged: std::collections::HashSet<Cid> = records
        .iter()
        // Only a local event's link counts: a folded one is another device's (design §4).
        .filter_map(|(_, record)| match record {
            FlowRecord::Event(e) if !super::station_crossing::is_folded(e) => {
                Some(e.fulfills.clone())
            }
            _ => None,
        })
        .flatten()
        .collect();
    records
        .iter()
        .filter_map(|(cid, record)| match record {
            FlowRecord::Commitment(c)
                if c.state == CommitmentState::Active
                    && intents.iter().any(|(i, _)| c.satisfies.contains(i))
                    && !discharged.contains(cid) =>
            {
                Some((*cid, c.provider.0.clone()))
            }
            _ => None,
        })
        .collect()
}

fn record_kind(record: &FlowRecord) -> &'static str {
    match record {
        FlowRecord::Intent(_) => "Intent",
        FlowRecord::Commitment(_) => "Commitment",
        FlowRecord::Event(_) => "Event",
        FlowRecord::Process(_) => "Process",
        FlowRecord::Spec(_) => "Spec",
        FlowRecord::Edge(_) => "Edge",
    }
}
