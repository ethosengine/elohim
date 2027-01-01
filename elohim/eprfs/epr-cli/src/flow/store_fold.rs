//! `epr flow store fold`: carry what linked worktrees stranded in their own flow logs into the
//! device store (placement design
//! `genesis/docs/superpowers/specs/2026-11-23-placement-read-and-notes-store-design.md` §2.3).
//!
//! Since one flow store serves every checkout of a repository on a device, a record written in a
//! linked worktree before that change sits in the worktree's own `.eprfs/status/flows.jsonl`, and
//! is lost when the worktree goes. The fold appends those records to the main checkout's store,
//! never deleting or renaming a worktree file.
//!
//! It is dry by default. A dry run writes no store and no worktree file; reading the device log
//! advances the same verified-prefix read cache (under XDG) that any reader of the store does.
//!
//! It lists worktrees from `<git directory>/worktrees/*/gitdir` and refuses a checkout whose
//! `.epr-meta/repository.yaml` agent differs. `--apply` appends the missing actor claims first,
//! because notes pin the claims they were attributed through: a session the device store holds
//! no claim for has its claims carried whole in the worktree's order, and a session it does hold
//! keeps its current claim, the stranded ones reported as superseded on the device and left (see
//! `plan_claims`). Then it appends the missing flow records in one
//! batch, deduplicated by CID, in each worktree's append order, worktrees by ascending log mtime.
//! What is missing is computed again under the lock each append is made under (the actor log's,
//! then the flow log's transaction), so two folds, or a fold beside a writer, never append a
//! record twice or apply over a stale inversion count; the dry plan only reports.
//!
//! It skips and counts records whose `measure:` names a kind on pool-policy's
//! `berth.channel.crosses` (they cross from the device store and were never served), station
//! crossing envelopes, and `feedback:repair` intents whose referent the device's feedback store
//! does not hold. A worktree's own feedback store (`feedback/`, or the legacy `feedback.jsonl`
//! and its lock) is reported, never merged. `--apply` refuses closure-before-correction
//! inversions unless `--accept-inversions`. After an apply it leaves one marker per folded
//! worktree in the device store (see [`plane::FoldMarker`]), which silences the REVALIDATE
//! notice while that worktree's log keeps the folded length.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use cid::Cid;
use elohim_epr_rea::{ActorRecord, ActorStore as _, FlowRecord, FlowStore as _};
use serde::Serialize;

use super::ledger_view::LocalFlowStore;
use super::{plane, FlowError, FlowResult};

/// Pool policy, read from the file, for the kinds that cross rather than fold.
const POOL_POLICY_REL: &str = "genesis/agentic/pool-policy.json";
/// The gate-cycle row's measure slot, and how many of a project's newest rows the cost reader
/// takes.
const CYCLE_MEASURE: &str = "measure:gate-cycle-seconds@1";
const CYCLE_WINDOW: usize = 20;
/// The run kinds the cost reader counts (`genesis/orchestrator/gate-cost.mjs` `costOf`).
const CYCLE_RUN_KINDS: [&str; 2] = ["full-gate", "pre-push"];
/// The label a station crossing envelope without a measure slot is counted under.
const ENVELOPE: &str = "station-record envelope";

/// What one fold found, or did.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FoldReport {
    /// The device store's checkout.
    pub store: String,
    /// Whether the records were appended (`--apply`) or only counted.
    pub applied: bool,
    /// Every registered worktree, in fold order.
    pub worktrees: Vec<WorktreeFold>,
    /// Worktree entries under the common directory whose checkout is gone or unreadable.
    pub unregistered: Vec<String>,
    /// Why the worktree list itself could not be read: then no worktree was considered, which is
    /// not the same as none being there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worktrees_unreadable: Option<String>,
    /// Actor claims the device store lacks (appended, after `--apply`).
    pub claims: usize,
    /// Stranded actor claims for a session the device store already holds a claim for, left in
    /// their worktree: carrying one would change which claim is current for that session.
    pub claims_superseded: usize,
    /// Flow records the device store lacks (appended, after `--apply`).
    pub records: usize,
    /// Records skipped because their kind crosses rather than folds, per measure.
    pub crossing: BTreeMap<String, usize>,
    /// `feedback:repair` intents whose referent the device's feedback store does not hold.
    pub repairs_without_referent: usize,
    /// Notes that would stand before the correction they close.
    pub inversions: usize,
    /// Per project, the folded gate-cycle rows that would enter its newest-20 window.
    pub cycle_window: BTreeMap<String, usize>,
}

/// One worktree's part of a fold.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeFold {
    pub checkout: String,
    /// `folds`, `nothing stranded`, `refused: …` or `unparseable: …`.
    pub status: String,
    pub records: usize,
    pub claims: usize,
    /// Its claims not carried: superseded on the device.
    pub claims_superseded: usize,
    /// The parts of a feedback store of its own (`feedback/`, `feedback.jsonl`, `feedback.lock`),
    /// reported and never merged.
    pub feedback: Vec<String>,
}

/// One worktree's own logs, as the fold read them.
pub(super) struct Stranded {
    report: usize,
    checkout: PathBuf,
    mtime: std::time::SystemTime,
    /// The flow log's byte length and last line's CID when it was read, for the fold marker.
    flows_length: Option<u64>,
    last_cid: Option<String>,
    flows: Vec<(Cid, FlowRecord)>,
    actors: Vec<(Cid, ActorRecord)>,
}

/// The flow records a fold would append against one view of the device store.
#[derive(Debug, Default)]
struct RecordPlan {
    records: Vec<(Cid, FlowRecord)>,
    per_worktree: HashMap<usize, usize>,
    crossing: BTreeMap<String, usize>,
    repairs_without_referent: usize,
    inversions: usize,
    cycle_window: BTreeMap<String, usize>,
}

/// The actor claims a fold would carry against one view of the device's actor log.
#[derive(Debug, Default)]
struct ClaimPlan {
    claims: Vec<ActorRecord>,
    per_worktree: HashMap<usize, usize>,
    superseded: usize,
    superseded_per_worktree: HashMap<usize, usize>,
}

/// What an apply appended, each computed under the lock it was appended under.
pub(super) struct Applied {
    claims: ClaimPlan,
    plan: RecordPlan,
}

/// Fold the stranded logs of every linked worktree of the repository at `root` into its device
/// store. Dry unless `apply`.
///
/// # Errors
///
/// When the device store cannot be established, the main checkout's repository declaration or
/// pool policy cannot be read, `apply` meets inversions without `accept_inversions`, or an append
/// fails.
pub fn fold(root: &Path, apply: bool, accept_inversions: bool) -> FlowResult<FoldReport> {
    plane::quiet_stranded_notice();
    let main = plane::store_root(root)?;
    let agent = super::repository::repository_agent(&main)?;
    let crosses = crossing_kinds(&main)?;
    let mut report = FoldReport {
        store: main.display().to_string(),
        applied: apply,
        ..FoldReport::default()
    };

    let listed = linked_checkouts(&main);
    report.unregistered = listed.unregistered;
    report.worktrees_unreadable = listed.unreadable;
    let checkouts = listed.checkouts;
    let mut stranded = Vec::new();
    for checkout in checkouts {
        let mut entry = WorktreeFold {
            checkout: checkout.display().to_string(),
            feedback: own_feedback(&checkout),
            ..WorktreeFold::default()
        };
        match super::repository::repository_agent(&checkout) {
            Ok(theirs) if theirs == agent => {}
            Ok(theirs) => {
                entry.status = format!(
                    "refused: its repository agent `{}` is not `{}`",
                    theirs.0, agent.0
                );
                report.worktrees.push(entry);
                continue;
            }
            Err(error) => {
                entry.status = format!("refused: {error}");
                report.worktrees.push(entry);
                continue;
            }
        }
        match read_stranded(&checkout) {
            Ok(None) => {
                entry.status = "nothing stranded".into();
                report.worktrees.push(entry);
            }
            Ok(Some(mut logs)) => {
                entry.status = "folds".into();
                logs.report = report.worktrees.len();
                report.worktrees.push(entry);
                stranded.push(logs);
            }
            Err(why) => {
                entry.status = format!("unparseable: {why}");
                report.worktrees.push(entry);
            }
        }
    }
    stranded.sort_by_key(|logs| logs.mtime);

    // The dry plan, against the stores as they read now, without a lock: it reports, and it
    // refuses an apply early; it never decides what is appended.
    let device_records = if plane::flows_present(&main) {
        LocalFlowStore::open(&main)?.records()?
    } else {
        Vec::new()
    };
    let device_claims = if plane::actors_present(&main) {
        plane::open_actors(&main)?.records()?
    } else {
        Vec::new()
    };
    let claims = plan_claims(&device_claims, &stranded);
    let plan = plan_records(&device_records, &stranded, &crosses, |candidates| {
        if candidates {
            repair_referents(&main)
        } else {
            HashSet::new()
        }
    });
    if apply && plan.inversions > 0 && !accept_inversions {
        return Err(refuse_inversions(plan.inversions));
    }
    let (claims, plan) = if apply {
        let applied = append_missing(&main, &stranded, &crosses, accept_inversions)?;
        for logs in &stranded {
            if let Some(length) = logs.flows_length {
                let marker = plane::FoldMarker {
                    worktree: logs.checkout.display().to_string(),
                    length,
                    last_cid: logs.last_cid.clone(),
                };
                plane::write_fold_marker(&main, &logs.checkout, &marker)?;
            }
        }
        (applied.claims, applied.plan)
    } else {
        (claims, plan)
    };
    for (index, count) in &claims.per_worktree {
        report.worktrees[*index].claims = *count;
    }
    for (index, count) in &claims.superseded_per_worktree {
        report.worktrees[*index].claims_superseded = *count;
    }
    for (index, count) in &plan.per_worktree {
        report.worktrees[*index].records = *count;
    }
    report.claims = claims.claims.len();
    report.claims_superseded = claims.superseded;
    report.records = plan.records.len();
    report.crossing = plan.crossing;
    report.repairs_without_referent = plan.repairs_without_referent;
    report.inversions = plan.inversions;
    report.cycle_window = plan.cycle_window;
    Ok(report)
}

/// Append what the device store lacks of `stranded`, each part computed under the lock it is
/// appended under: the claims under the actor log's transaction, then the records, the referents
/// of any repairs and the inversion count under the flow log's. Whatever `stranded` was read
/// against, a record already in the store is never appended again.
///
/// # Errors
///
/// When a store cannot be opened or appended to, the feedback policy is unavailable for a repair,
/// or the flow plan holds inversions and `accept_inversions` is false. Claims are appended before
/// that refusal; a claim is an identity record that is the same whichever store holds it.
pub(super) fn append_missing(
    main: &Path,
    stranded: &[Stranded],
    crosses: &HashSet<String>,
    accept_inversions: bool,
) -> FlowResult<Applied> {
    let claims = {
        let mut store = plane::open_actors(main)?.transaction()?;
        let claims = plan_claims(&store.records()?, stranded);
        for claim in &claims.claims {
            store.append(claim.clone())?;
        }
        claims
    };
    let store = LocalFlowStore::open(main)?;
    let mut transaction = store.transaction()?;
    // Every record the log holds, crossing envelopes included, so none is appended twice.
    let device = transaction.records_for_crossing()?;
    let mut referents_error = None;
    let plan = plan_records(&device, stranded, crosses, |candidates| {
        if !candidates {
            return HashSet::new();
        }
        // Read under this transaction's lock, which also admits the repairs to the append.
        match crate::feedback::load_policy(main) {
            Ok(policy) => match transaction.feedback_records(policy) {
                Ok(entries) => entries.into_iter().map(|entry| entry.cid).collect(),
                Err(error) => {
                    referents_error = Some(error.to_string());
                    HashSet::new()
                }
            },
            Err(error) => {
                referents_error = Some(error.to_string());
                HashSet::new()
            }
        }
    });
    if let Some(error) = referents_error {
        return Err(FlowError::Unavailable(format!(
            "the device feedback store is unavailable for the repairs being folded: {error}"
        )));
    }
    if plan.inversions > 0 && !accept_inversions {
        return Err(refuse_inversions(plan.inversions));
    }
    if !plan.records.is_empty() {
        transaction.append_batch(plan.records.iter().map(|(_, r)| r.clone()).collect())?;
    }
    Ok(Applied { claims, plan })
}

fn refuse_inversions(count: usize) -> FlowError {
    FlowError::InvalidArguments(format!(
        "{count} closure-before-correction inversions: a note in the device store would stand \
         before the correction it closes; rerun with --accept-inversions to fold anyway"
    ))
}

/// The actor claims of `stranded` to carry against the device's actor log `held`.
///
/// The current claim for a session is the last one appended for it, and each claim is appended
/// and synced on its own, so a fold compares, per session, the device's claims with the
/// worktree's by CID in order:
///
/// - the device holds none for the session: the worktree's claims are carried whole, in the
///   worktree's order, so a re-claim (A, then B, then A again, whose last claim has the first
///   one's CID) keeps the worktree's current claim current;
/// - the device's claims for it are a strict prefix of the worktree's: the remainder is carried
///   (an interrupted fold resuming, so the claim current in the worktree becomes current);
/// - otherwise nothing is carried, since the device's current claim was not reached through
///   the worktree's sequence, and the worktree's claims stay where they are, counted as
///   superseded on the device (one the device holds already, by CID, is not counted).
///
/// Worktrees are taken in fold order, and what is carried from one is part of the device's
/// sequence for the next.
fn plan_claims(held: &[(Cid, ActorRecord)], stranded: &[Stranded]) -> ClaimPlan {
    let mut present: HashSet<Cid> = held.iter().map(|(cid, _)| *cid).collect();
    let mut device: HashMap<&str, Vec<Cid>> = HashMap::new();
    for (cid, record) in held {
        if let ActorRecord::Claim(claim) = record {
            device.entry(claim.session.as_str()).or_default().push(*cid);
        }
    }
    let mut plan = ClaimPlan::default();
    for logs in stranded {
        let mut sequences: HashMap<&str, Vec<Cid>> = HashMap::new();
        for (cid, record) in &logs.actors {
            if let ActorRecord::Claim(claim) = record {
                sequences
                    .entry(claim.session.as_str())
                    .or_default()
                    .push(*cid);
            }
        }
        // Per session, the index in the worktree's sequence from which its claims are carried;
        // a session absent here carries nothing.
        let carry_from: HashMap<&str, usize> = sequences
            .iter()
            .filter_map(|(session, sequence)| {
                let held = device.get(session).map(Vec::as_slice).unwrap_or_default();
                (held.len() < sequence.len() && sequence[..held.len()] == *held)
                    .then_some((*session, held.len()))
            })
            .collect();
        let mut index: HashMap<&str, usize> = HashMap::new();
        for (cid, record) in &logs.actors {
            let ActorRecord::Claim(claim) = record else {
                continue;
            };
            let session = claim.session.as_str();
            let at = index.entry(session).or_default();
            let position = *at;
            *at += 1;
            match carry_from.get(session) {
                Some(from) if position >= *from => {
                    plan.claims.push(record.clone());
                    *plan.per_worktree.entry(logs.report).or_default() += 1;
                    device.entry(session).or_default().push(*cid);
                    present.insert(*cid);
                }
                Some(_) => {}
                None if !present.contains(cid) => {
                    plan.superseded += 1;
                    *plan.superseded_per_worktree.entry(logs.report).or_default() += 1;
                }
                None => {}
            }
        }
    }
    plan
}

/// The flow records of `stranded` that `device` lacks, less the kinds the fold skips. `referents`
/// is asked once, with whether any candidate is a repair, for the device's feedback entries.
fn plan_records(
    device: &[(Cid, FlowRecord)],
    stranded: &[Stranded],
    crosses: &HashSet<String>,
    referents: impl FnOnce(bool) -> HashSet<Cid>,
) -> RecordPlan {
    let mut plan = RecordPlan::default();
    let mut seen: HashSet<Cid> = device.iter().map(|(cid, _)| *cid).collect();
    let mut candidates = Vec::new();
    for logs in stranded {
        for (cid, record) in &logs.flows {
            if seen.contains(cid) {
                continue;
            }
            if let Some(kind) = crossing_kind(record, crosses) {
                *plan.crossing.entry(kind).or_default() += 1;
                continue;
            }
            seen.insert(*cid);
            candidates.push((logs.report, *cid, record.clone()));
        }
    }
    let referents = referents(
        candidates
            .iter()
            .any(|(_, _, record)| is_repair(record).is_some()),
    );
    for (index, cid, record) in candidates {
        if is_repair(&record).is_some_and(|referent| !referents.contains(&referent)) {
            plan.repairs_without_referent += 1;
            continue;
        }
        *plan.per_worktree.entry(index).or_default() += 1;
        plan.records.push((cid, record));
    }
    plan.inversions = inversions(device, &plan.records);
    plan.cycle_window = cycle_window(device, &plan.records);
    plan
}

/// The linked worktrees the main checkout's common directory registers.
#[derive(Debug, Default)]
struct Listed {
    checkouts: Vec<PathBuf>,
    /// Entries whose checkout cannot be found.
    unregistered: Vec<String>,
    /// Why the list could not be read (an absent `worktrees` directory is no worktrees).
    unreadable: Option<String>,
}

/// Every linked worktree's checkout, from `worktrees/*/gitdir` in the git directory of `main` (for a
/// submodule, the one its `.git` file names). A relative `gitdir`
/// (Git's `worktree.useRelativePaths`) is read against its administrative directory, never the
/// process's working directory.
fn linked_checkouts(main: &Path) -> Listed {
    let mut listed = Listed::default();
    let dir = crate::git::worktrees_dir(main);
    let entries = match std::fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return listed,
        Err(error) => {
            listed.unreadable = Some(format!("{}: {error}", dir.display()));
            return listed;
        }
    };
    let mut entries = match entries.collect::<std::io::Result<Vec<_>>>() {
        Ok(entries) => entries,
        Err(error) => {
            listed.unreadable = Some(format!("{}: {error}", dir.display()));
            return listed;
        }
    };
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let name = entry.file_name().to_string_lossy().to_string();
        let admin = entry.path();
        let checkout = std::fs::read_to_string(admin.join("gitdir"))
            .ok()
            .map(|gitdir| admin.join(gitdir.trim()))
            .and_then(|gitdir| gitdir.parent().map(Path::to_path_buf))
            .filter(|checkout| checkout.is_dir())
            .and_then(|checkout| checkout.canonicalize().ok());
        match checkout {
            Some(checkout) => listed.checkouts.push(checkout),
            None => listed.unregistered.push(name),
        }
    }
    listed
}

/// The parts of a feedback store `checkout` holds of its own.
fn own_feedback(checkout: &Path) -> Vec<String> {
    let own = plane::own_store(checkout);
    [
        (own.feedback_dir.is_dir(), "feedback/"),
        (own.feedback_log.exists(), "feedback.jsonl"),
        (own.feedback_lock.exists(), "feedback.lock"),
    ]
    .into_iter()
    .filter(|(present, _)| *present)
    .map(|(_, name)| name.to_string())
    .collect()
}

/// A worktree's own flow and actor logs, decoded; `None` when it holds neither. An unterminated
/// last line is an append in progress and is not read.
pub(super) fn read_stranded(checkout: &Path) -> Result<Option<Stranded>, String> {
    let own = plane::own_store(checkout);
    let read = |path: &Path| match std::fs::read_to_string(path) {
        Ok(text) => {
            let length = text.len() as u64;
            let end = text.rfind('\n').map_or(0, |at| at + 1);
            Ok(Some((length, text[..end].to_string())))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{}: {error}", path.display())),
    };
    let flows = read(&own.flows)?;
    let actors = read(&own.actors)?;
    if flows.is_none() && actors.is_none() {
        return Ok(None);
    }
    let mtime = [&own.flows, &own.actors]
        .iter()
        .find_map(|path| std::fs::metadata(path).and_then(|m| m.modified()).ok())
        .unwrap_or(std::time::UNIX_EPOCH);
    let flows_length = flows.as_ref().map(|(length, _)| *length);
    let last_cid = flows.as_ref().and_then(|(_, text)| {
        text.lines()
            .last()
            .and_then(|line| plane::line_cid(line.as_bytes()))
    });
    let flows = match flows {
        // Envelopes included: they are counted as crossing, never folded.
        Some((_, text)) => super::ledger_view::decode_for_crossing(&text)
            .map_err(|error| format!("{}: {error}", own.flows.display()))?,
        None => Vec::new(),
    };
    let actors = match actors {
        Some((_, text)) => elohim_epr_rea::decode_actor_records(&text)
            .map_err(|error| format!("{}: {error}", own.actors.display()))?,
        None => Vec::new(),
    };
    Ok(Some(Stranded {
        report: 0,
        checkout: checkout.to_path_buf(),
        mtime,
        flows_length,
        last_cid,
        flows,
        actors,
    }))
}

/// The measures pool policy names under `berth.channel.crosses`. A checkout without the policy
/// file declares none.
fn crossing_kinds(main: &Path) -> FlowResult<HashSet<String>> {
    let path = main.join(POOL_POLICY_REL);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(HashSet::new()),
        Err(source) => return Err(FlowError::Read { path, source }),
    };
    let policy: serde_json::Value = serde_json::from_str(&text)?;
    Ok(policy["berth"]["channel"]["crosses"]
        .as_object()
        .map(|kinds| kinds.keys().cloned().collect())
        .unwrap_or_default())
}

/// A record's classification slots, whatever its kind.
fn slots(record: &FlowRecord) -> &[String] {
    match record {
        FlowRecord::Event(event) => &event.classified_as,
        FlowRecord::Intent(intent) => &intent.resource_spec.classified_as,
        FlowRecord::Commitment(commitment) => &commitment.resource_spec.classified_as,
        _ => &[],
    }
}

/// The label a crossing record is counted under: a station crossing envelope, or a kind pool
/// policy says crosses.
///
/// A station crossing envelope is derived from the store it was written in (that store's earlier
/// records and its incarnation record), and before one store served every checkout, a crossing
/// run from a worktree wrote its envelopes into the worktree's own log. Folding one would make it
/// describe a store it was not derived from, so it is skipped, counted and printed with the other
/// crossing kinds, whether or not pool policy names its measure.
fn crossing_kind(record: &FlowRecord, crosses: &HashSet<String>) -> Option<String> {
    let measure = slots(record)
        .iter()
        .find_map(|slot| slot.strip_prefix("measure:"));
    if super::station_crossing::is_envelope_record(record) {
        return Some(measure.unwrap_or(ENVELOPE).to_string());
    }
    measure
        .filter(|measure| crosses.contains(*measure))
        .map(str::to_string)
}

/// The referent of a `feedback:repair` intent.
fn is_repair(record: &FlowRecord) -> Option<Cid> {
    match record {
        FlowRecord::Intent(intent)
            if intent
                .resource_spec
                .classified_as
                .iter()
                .any(|tag| tag == "feedback:repair") =>
        {
            Some(intent.in_scope_of)
        }
        _ => None,
    }
}

/// The feedback entries the device store holds, read without a lock for the dry plan; none when
/// its policy or store cannot be read.
fn repair_referents(main: &Path) -> HashSet<Cid> {
    let Ok(policy) = crate::feedback::load_policy(main) else {
        return HashSet::new();
    };
    plane::open_feedback(main, policy)
        .and_then(|store| store.read())
        .map(|entries| entries.into_iter().map(|entry| entry.cid).collect())
        .unwrap_or_default()
}

/// Folded records that a `closes:<cid>` note would stand before: the closed correction is folded
/// after the note that closes it, in the store's append order.
fn inversions(device: &[(Cid, FlowRecord)], folded: &[(Cid, FlowRecord)]) -> usize {
    let order: HashMap<String, usize> = device
        .iter()
        .chain(folded)
        .enumerate()
        .map(|(at, (cid, _))| (cid.to_string(), at))
        .collect();
    device
        .iter()
        .chain(folded)
        .enumerate()
        .filter(|(at, (_, record))| {
            slots(record).iter().any(|slot| {
                slot.strip_prefix("closes:")
                    .and_then(|closed| order.get(closed))
                    .is_some_and(|closed| closed > at && *closed >= device.len())
            })
        })
        .count()
}

/// Per project, how many folded gate-cycle rows would be among its newest [`CYCLE_WINDOW`] rows
/// in the device store. Only the rows the cost reader counts are taken: a project-tagged row of
/// run kind `full-gate` or `pre-push` (`genesis/orchestrator/gate-cost.mjs` `costOf`).
fn cycle_window(
    device: &[(Cid, FlowRecord)],
    folded: &[(Cid, FlowRecord)],
) -> BTreeMap<String, usize> {
    let mut rows: BTreeMap<String, Vec<bool>> = BTreeMap::new();
    let sequence = device
        .iter()
        .map(|(_, record)| (false, record))
        .chain(folded.iter().map(|(_, record)| (true, record)));
    for (is_folded, record) in sequence {
        let slots = slots(record);
        if !slots.iter().any(|slot| slot == CYCLE_MEASURE) {
            continue;
        }
        let kind = slots
            .iter()
            .find_map(|slot| slot.strip_prefix("env:run-kind="));
        if !kind.is_some_and(|kind| CYCLE_RUN_KINDS.contains(&kind)) {
            continue;
        }
        if let Some(project) = slots
            .iter()
            .find_map(|slot| slot.strip_prefix("env:project="))
        {
            rows.entry(project.to_string()).or_default().push(is_folded);
        }
    }
    rows.into_iter()
        .filter_map(|(project, rows)| {
            let entering = rows.iter().rev().take(CYCLE_WINDOW).filter(|f| **f).count();
            (entering > 0).then_some((project, entering))
        })
        .collect()
}

impl FoldReport {
    /// The text a person reads.
    pub fn render(&self) -> String {
        let mut out = String::new();
        out.push_str(if self.applied {
            "store fold: applied\n"
        } else {
            "store fold: dry run (no store or worktree file written; --apply folds)\n"
        });
        out.push_str(&format!("device store: {}\n", self.store));
        for worktree in &self.worktrees {
            if worktree.status == "nothing stranded" && worktree.feedback.is_empty() {
                continue;
            }
            out.push_str(&format!(
                "worktree {}: {}",
                worktree.checkout, worktree.status
            ));
            if worktree.status == "folds" {
                out.push_str(&format!(
                    " ({} records, {} claims",
                    worktree.records, worktree.claims
                ));
                if worktree.claims_superseded > 0 {
                    out.push_str(&format!(
                        ", {} claims superseded on the device",
                        worktree.claims_superseded
                    ));
                }
                out.push(')');
            }
            if !worktree.feedback.is_empty() {
                out.push_str(&format!(
                    "; its own feedback store ({}) is reported, not merged",
                    worktree.feedback.join(", ")
                ));
            }
            out.push('\n');
        }
        if !self.unregistered.is_empty() {
            out.push_str(&format!(
                "worktree entries with no checkout: {}\n",
                self.unregistered.join(", ")
            ));
        }
        if let Some(why) = &self.worktrees_unreadable {
            out.push_str(&format!(
                "worktree list unreadable, so no worktree was considered: {why}\n"
            ));
        }
        let verb = if self.applied { "folded" } else { "to fold" };
        out.push_str(&format!("actor claims {verb}: {}\n", self.claims));
        if self.claims_superseded > 0 {
            out.push_str(&format!(
                "actor claims not carried: superseded on the device: {} (the device holds a \
                 claim for their session, and a fold never changes which claim is current)\n",
                self.claims_superseded
            ));
        }
        out.push_str(&format!("flow records {verb}: {}\n", self.records));
        if !self.crossing.is_empty() {
            let kinds: Vec<String> = self
                .crossing
                .iter()
                .map(|(kind, count)| format!("{kind} {count}"))
                .collect();
            out.push_str(&format!(
                "crossing kinds not folded: {} (they cross from the device store and were never \
                 served)\n",
                kinds.join(" · ")
            ));
        }
        if self.repairs_without_referent > 0 {
            out.push_str(&format!(
                "feedback repairs without a referent, not folded: {}\n",
                self.repairs_without_referent
            ));
        }
        out.push_str(&format!(
            "closure-before-correction inversions: {}\n",
            self.inversions
        ));
        let window = "full-gate and pre-push cycle rows that would enter a project's last-20 \
                      window in the device store";
        if self.cycle_window.is_empty() {
            out.push_str(&format!("{window}: none\n"));
        } else {
            let projects: Vec<String> = self
                .cycle_window
                .iter()
                .map(|(project, count)| format!("{project} {count}"))
                .collect();
            out.push_str(&format!("{window}: {}\n", projects.join(" · ")));
        }
        out
    }
}

/// `epr flow store fold [--apply] [--accept-inversions] [--json] [--root DIR]`.
pub(super) fn run(args: &[String]) -> FlowResult<ExitCode> {
    let (opts, rest) = super::parse_global(args)?;
    let usage = "usage: epr flow store fold [--apply] [--accept-inversions] [--json] [--root DIR] \
                 (dry by default: count what linked worktrees stranded in their own flow logs; a \
                 dry run writes no store and no worktree file, and reading the device log \
                 advances the same read cache any reader does; --apply appends what the device \
                 store lacks and leaves one fold marker per worktree in the device store; no \
                 worktree file is deleted or renamed)";
    if super::wants_help(&rest) {
        println!("{usage}");
        return Ok(ExitCode::SUCCESS);
    }
    let mut apply = false;
    let mut accept_inversions = false;
    let mut words = rest.iter();
    if words.next().map(String::as_str) != Some("fold") {
        return Err(FlowError::InvalidArguments(usage.into()));
    }
    for word in words {
        match word.as_str() {
            "--apply" => apply = true,
            "--accept-inversions" => accept_inversions = true,
            other => {
                return Err(FlowError::InvalidArguments(format!(
                    "unknown store fold argument `{other}`{}\n{usage}",
                    super::flag_hint(other, &["--apply", "--accept-inversions"])
                )))
            }
        }
    }
    let report = fold(&opts.root, apply, accept_inversions)?;
    if opts.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        print!("{}", report.render());
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use elohim_epr_rea::{AgentRef, FlowEvent, Magnitude, ReaVerb, SidecarFlowStore};

    fn event(text: &str) -> FlowRecord {
        FlowRecord::Event(FlowEvent {
            action: ReaVerb::Cite,
            provider: AgentRef("agent:fixture@test".into()),
            receiver: AgentRef("repo:fixture".into()),
            resource: crate::flow::body_cid(text),
            quantity: Magnitude::Count {
                value: 1.0,
                unit: "note".into(),
            },
            process: None,
            in_scope_of: crate::flow::body_cid("scope"),
            fulfills: vec![],
            satisfies: vec![],
            occurred_at: "2026-12-19T00:00:00Z".into(),
            classified_as: vec!["run:note".into()],
        })
    }

    fn claim(claimed: &str, session: &str) -> ActorRecord {
        ActorRecord::Claim(
            elohim_epr_rea::ActorClaim::new(claimed, session, "2026-12-19T00:00:00Z", None)
                .unwrap(),
        )
    }

    /// A main checkout and a linked worktree registered in its common directory, as `git
    /// worktree add` leaves them: (temp dir, canonical main, worktree).
    fn linked() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let main = dir.path().join("main");
        let private = main.join(".git/worktrees/wt");
        std::fs::create_dir_all(&private).unwrap();
        std::fs::write(private.join("commondir"), "../..\n").unwrap();
        let worktree = dir.path().join("wt");
        std::fs::create_dir_all(&worktree).unwrap();
        std::fs::write(
            worktree.join(".git"),
            format!("gitdir: {}\n", private.display()),
        )
        .unwrap();
        std::fs::write(
            private.join("gitdir"),
            format!("{}\n", worktree.join(".git").display()),
        )
        .unwrap();
        let main = main.canonicalize().unwrap();
        (dir, main, worktree)
    }

    /// The worktree's own actor log, as one written before the plane served every checkout.
    fn own_claims(worktree: &Path, claims: &[ActorRecord]) {
        let mut own = elohim_epr_rea::SidecarActorStore::open(worktree).unwrap();
        for record in claims {
            own.append(record.clone()).unwrap();
        }
    }

    fn current(main: &Path, session: &str) -> Option<String> {
        plane::open_actors(main)
            .unwrap()
            .current_for(session)
            .unwrap()
            .map(|(_, claim)| claim.claimed.0)
    }

    /// Two folds that read the same stranded logs before either appended (a stale plan each) are
    /// two calls of the locked step: the second appends nothing, records or claims.
    #[test]
    fn a_second_fold_planned_from_the_same_reading_appends_nothing() {
        let (_dir, main, worktree) = linked();
        let mut own = SidecarFlowStore::open(&worktree).unwrap();
        own.append(event("one")).unwrap();
        own.append(event("two")).unwrap();
        own_claims(
            &worktree,
            &[claim("agent:a@fixture", "s"), claim("agent:b@fixture", "s")],
        );
        let reading = vec![read_stranded(&worktree).unwrap().unwrap()];

        let first = append_missing(&main, &reading, &HashSet::new(), false).unwrap();
        assert_eq!(first.plan.records.len(), 2);
        assert_eq!(first.claims.claims.len(), 2);
        let log = main.join(plane::FLOWS_REL);
        let length = std::fs::metadata(&log).unwrap().len();
        let actors = main.join(plane::ACTORS_REL);
        let actors_length = std::fs::metadata(&actors).unwrap().len();
        let second = append_missing(&main, &reading, &HashSet::new(), false).unwrap();
        assert_eq!(second.plan.records.len(), 0, "planned under the lock");
        assert_eq!(second.claims.claims.len(), 0, "planned under the lock");
        assert_eq!(second.claims.superseded, 0, "held by CID, not superseded");
        assert_eq!(std::fs::metadata(&log).unwrap().len(), length);
        assert_eq!(std::fs::metadata(&actors).unwrap().len(), actors_length);
        assert_eq!(current(&main, "s").as_deref(), Some("agent:b@fixture"));
    }

    /// Review 2, finding 3: a session the device holds a claim for keeps its current claim; the
    /// worktree's claims for it are not carried and are reported as superseded on the device.
    #[test]
    fn a_fold_never_changes_the_current_claim_of_a_session_the_device_holds() {
        let (_dir, main, worktree) = linked();
        plane::open_actors(&main)
            .unwrap()
            .append(claim("agent:device@fixture", "s"))
            .unwrap();
        own_claims(
            &worktree,
            &[claim("agent:a@fixture", "s"), claim("agent:b@fixture", "s")],
        );
        let reading = vec![read_stranded(&worktree).unwrap().unwrap()];
        let applied = append_missing(&main, &reading, &HashSet::new(), false).unwrap();
        assert_eq!(applied.claims.claims.len(), 0);
        assert_eq!(applied.claims.superseded, 2);
        assert_eq!(current(&main, "s").as_deref(), Some("agent:device@fixture"));
    }

    /// Review 2, finding 3: a session the device holds no claim for is carried whole, in the
    /// worktree's order, so a re-claim (A, B, A: the last has the first one's CID) stays current.
    #[test]
    fn a_session_new_to_the_device_is_carried_whole_in_the_worktrees_order() {
        let (_dir, main, worktree) = linked();
        let a = claim("agent:a@fixture", "s");
        own_claims(&worktree, &[a.clone(), claim("agent:b@fixture", "s"), a]);
        let reading = vec![read_stranded(&worktree).unwrap().unwrap()];
        let applied = append_missing(&main, &reading, &HashSet::new(), false).unwrap();
        assert_eq!(applied.claims.claims.len(), 3);
        assert_eq!(applied.claims.superseded, 0);
        assert_eq!(current(&main, "s").as_deref(), Some("agent:a@fixture"));
    }

    /// Review 3, finding B: a fold of a new session's A then B interrupted after A was appended
    /// leaves the device holding a strict prefix of the worktree's sequence; the retry carries
    /// the remainder, so B becomes current.
    #[test]
    fn an_interrupted_fold_resumes_and_carries_the_rest_of_the_sequence() {
        let (_dir, main, worktree) = linked();
        let a = claim("agent:a@fixture", "s");
        own_claims(&worktree, &[a.clone(), claim("agent:b@fixture", "s")]);
        // The interrupted fold: A reached the device, B did not.
        plane::open_actors(&main).unwrap().append(a).unwrap();
        assert_eq!(current(&main, "s").as_deref(), Some("agent:a@fixture"));
        let reading = vec![read_stranded(&worktree).unwrap().unwrap()];
        let applied = append_missing(&main, &reading, &HashSet::new(), false).unwrap();
        assert_eq!(applied.claims.claims.len(), 1);
        assert_eq!(applied.claims.superseded, 0);
        assert_eq!(current(&main, "s").as_deref(), Some("agent:b@fixture"));
        // A third fold finds the sequences equal and appends nothing.
        let again = append_missing(&main, &reading, &HashSet::new(), false).unwrap();
        assert_eq!(again.claims.claims.len(), 0);
        assert_eq!(again.claims.superseded, 0);
        assert_eq!(current(&main, "s").as_deref(), Some("agent:b@fixture"));
    }

    /// Review 3, finding B, the counter-case: the device holds A then C, the worktree A then B.
    /// The device's claims are not a prefix of the worktree's, so nothing is carried, B is
    /// counted superseded and C stays current.
    #[test]
    fn a_device_sequence_that_diverged_from_the_worktrees_carries_nothing() {
        let (_dir, main, worktree) = linked();
        let a = claim("agent:a@fixture", "s");
        own_claims(&worktree, &[a.clone(), claim("agent:b@fixture", "s")]);
        let mut device = plane::open_actors(&main).unwrap();
        device.append(a).unwrap();
        device.append(claim("agent:c@fixture", "s")).unwrap();
        drop(device);
        let reading = vec![read_stranded(&worktree).unwrap().unwrap()];
        let applied = append_missing(&main, &reading, &HashSet::new(), false).unwrap();
        assert_eq!(applied.claims.claims.len(), 0);
        assert_eq!(applied.claims.superseded, 1);
        assert_eq!(current(&main, "s").as_deref(), Some("agent:c@fixture"));
    }

    /// Review 2, finding 4: a relative `gitdir` is read against its administrative directory,
    /// and a worktree list that cannot be read is an error in the report, never zero worktrees.
    #[test]
    fn a_relative_gitdir_resolves_and_an_unreadable_list_is_reported() {
        let (_dir, main, worktree) = linked();
        let private = main.join(".git/worktrees/wt");
        // `worktree.useRelativePaths`: relative to `<main>/.git/worktrees/wt/`.
        std::fs::write(private.join("gitdir"), "../../../../wt/.git\n").unwrap();
        let listed = linked_checkouts(&main);
        assert_eq!(listed.checkouts, vec![worktree.canonicalize().unwrap()]);
        assert!(listed.unregistered.is_empty());
        assert_eq!(listed.unreadable, None);
        // No worktrees directory: no linked worktrees.
        std::fs::remove_dir_all(main.join(".git/worktrees")).unwrap();
        let listed = linked_checkouts(&main);
        assert!(listed.checkouts.is_empty() && listed.unreadable.is_none());
        // One that cannot be listed.
        std::fs::write(main.join(".git/worktrees"), "not a directory\n").unwrap();
        let listed = linked_checkouts(&main);
        assert!(listed.unreadable.is_some(), "{listed:?}");
        let report = FoldReport {
            worktrees_unreadable: listed.unreadable,
            ..FoldReport::default()
        };
        assert!(report.render().contains("worktree list unreadable"));
    }

    /// Review 2, finding 8: the preview counts only the rows the cost reader takes.
    #[test]
    fn the_cycle_window_preview_takes_only_the_readers_run_kinds() {
        let row = |kind: &str| {
            let mut record = event(kind);
            if let FlowRecord::Event(event) = &mut record {
                event.classified_as = vec![
                    "run:observation".into(),
                    ".".into(),
                    CYCLE_MEASURE.into(),
                    "env:project=eprfs".into(),
                    format!("env:run-kind={kind}"),
                ];
            }
            (crate::flow::body_cid(kind), record)
        };
        let folded = vec![row("full-gate"), row("pre-push"), row("hook-only")];
        let window = cycle_window(&[], &folded);
        assert_eq!(window.get("eprfs"), Some(&2), "{window:?}");
    }
}
