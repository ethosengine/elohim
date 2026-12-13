//! A station mapping: one `run:ruling` note on an old positional intent that names the station
//! continuing it (station-identity design
//! `genesis/docs/superpowers/specs/2026-12-08-station-seated-in-habit-scope-design.md` §7.2–§7.3).
//!
//! Positional records (`<slug>#n` on a body that has since changed) cannot say which station they
//! were the history of: `<slug>#n` cannot tell lines apart once a line is inserted. A mapping says
//! it, after the fact, under a covenant clause the steward recorded for exactly that act. Nothing
//! is rewritten: the old records stay where they are, in whichever store holds them, and a reader
//! follows the mapping to list them under the station as `reconstructed`. A mapping raises no
//! record's standing: it never changes a station's state, and anything that admits an acceptance
//! never rests on it (§7.5).
//!
//! The two verbs are [`map`] (`epr flow note --on <old-intent> --kind ruling --station
//! <habit>/<name> --covenant <clause> --session <id> --reason …`) and the batch form behind
//! `epr flow reconcile --map <file>`. The reader is [`attach`], which every screen that shows
//! station history calls once over its declarations.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use chrono::{DateTime, SecondsFormat, Utc};
use cid::Cid;
use elohim_epr_rea::{
    decode_flow_records, AgentRef, FlowEvent, FlowRecord, FlowStore, Intent, Magnitude, ReaVerb,
    SidecarFlowStore,
};
use serde::Serialize;

use super::stations::{self, Declared, Station};
use super::{FlowError, FlowResult};
use crate::covenant::mapping::{mapping_clause, Authority, MappingClauseStatus};

/// The tag a mapping carries in slot 0: a ruling, the same shape as `--bind-actor` (§7.2).
pub const RULING_TAG: &str = "run:ruling";
/// The destination station's address, `<habit>/<name>`.
pub const STATION_SLOT: &str = "station:";
/// The destination's intent CID, recomputed from the declaration at admission.
pub const STATION_INTENT_SLOT: &str = "station-intent:";
/// The legacy intent's own slot-1 id (`<slug>#n`), so a reader can resolve an old id through the
/// mapping without decoding every store; checked against the intent on every read.
pub const LEGACY_ID_SLOT: &str = "legacy-id:";
/// The exact covenant clause the mapping rests on.
pub const COVENANT_SLOT: &str = "covenant:";
/// The verb's own statement of its admission instant (§7.2 "When it was made").
pub const ADMITTED_AT_SLOT: &str = "admitted-at:";
/// What every mapping's reason says, so no reader takes it for a record made at the time.
pub const RECONSTRUCTED: &str = "reconstructed after the fact";
/// The batch a note belongs to: the CID of the batch's own content (see [`batch_id`]). The store
/// has no rollback, so all-or-none is the reader's: a batch is followed only when the distinct
/// pairs its notes carry recompute its id and every note holds. A single `flow note --station` is
/// a batch over its one pair.
pub const BATCH_SLOT: &str = "batch:";

/// A batch's id: the CID of its canonical content, the sorted and deduplicated set of
/// (old intent CID, station address) pairs, with the clause and the mapper's session. Content
/// derived, so a reason-only duplicate is idempotent, a missing pair is visible, and rerunning
/// the same map recomputes the same id and completes a partial batch.
pub fn batch_id(pairs: &BTreeSet<(String, String)>, clause: &str, session: &str) -> String {
    let mut text = format!("mapping batch v1\nclause {clause}\nsession {session}\n");
    for (intent, station) in pairs {
        text.push_str(&format!("{intent}\t{station}\n"));
    }
    super::body_cid(&text).to_string()
}

const FLOW_LOG_REL: &str = ".eprfs/status/flows.jsonl";
const ACTOR_LOG_REL: &str = ".eprfs/status/actors.jsonl";
const RETIRED_REL: &str = ".eprfs/status/retired";

// ---------------------------------------------------------------------------
// the lineage seam
// ---------------------------------------------------------------------------

/// The station a mapping's destination resolves to now.
///
/// The complete model (`2026-12-10-station-is-a-stage-of-its-habits-process-design.md` §7) has a
/// reader follow a mapping to the station that continues its destination. This slice has no
/// lineage record, so the answer is the destination itself when the declarations name it now, and
/// nothing otherwise: such a mapping is shown and not followed. The lineage reader replaces this
/// one function; nothing else asks the question.
pub fn station_now<'a>(declared: &'a Declared, address: &str) -> Option<&'a Station> {
    declared.find(address)
}

// ---------------------------------------------------------------------------
// other stores, read where they are
// ---------------------------------------------------------------------------

/// Where a record was found: the main ledger, a live worktree's store, or an archived store.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Provenance(pub String);

/// The main checkout a reading or an admission resolves stores against: `root` itself unless it is
/// a linked worktree.
fn main_checkout(root: &Path) -> PathBuf {
    super::acceptance::linked_worktree_main(root)
        .ok()
        .flatten()
        .unwrap_or_else(|| root.to_path_buf())
}

/// Every flow store other than `main`'s own ledger: each archive under `.eprfs/status/retired/`
/// (its `flows.jsonl`, and any `flows.jsonl` under its `files/`), and each live linked worktree's
/// ledger. Read-only; a store that cannot be listed is skipped, because a lookup that finds
/// nothing refuses on its own.
fn other_stores(main: &Path) -> Vec<(Provenance, PathBuf)> {
    let mut stores = Vec::new();
    // gate-reads: .eprfs/status/retired
    if let Ok(entries) = std::fs::read_dir(main.join(RETIRED_REL)) {
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let name = entry.file_name().to_string_lossy().to_string();
            let archive = entry.path();
            let ledger = archive.join("flows.jsonl");
            if ledger.is_file() {
                stores.push((Provenance(format!("retired {name}")), ledger));
            }
            let pattern = archive.join("files/**/flows.jsonl");
            if let Some(pattern) = pattern.to_str() {
                for path in glob::glob(pattern).into_iter().flatten().flatten() {
                    stores.push((Provenance(format!("retired {name}")), path));
                }
            }
        }
    }
    if let Ok(entries) = std::fs::read_dir(main.join(".git/worktrees")) {
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let Ok(gitdir) = std::fs::read_to_string(entry.path().join("gitdir")) else {
                continue;
            };
            let Some(checkout) = Path::new(gitdir.trim()).parent() else {
                continue;
            };
            let ledger = checkout.join(FLOW_LOG_REL);
            if ledger.is_file() {
                let name = checkout
                    .file_name()
                    .map_or_else(|| entry.file_name(), |n| n.to_os_string())
                    .to_string_lossy()
                    .to_string();
                stores.push((Provenance(format!("worktree {name}")), ledger));
            }
        }
    }
    stores
}

/// Every complete line of `bytes`, decoded and CID-verified; an unterminated last line (an append
/// in progress) and a line that does not verify are not read.
fn ledger_rows(bytes: &[u8]) -> Vec<(Cid, FlowRecord)> {
    let mut rows = Vec::new();
    let mut start = 0;
    while start < bytes.len() {
        let Some(end) = bytes[start..].iter().position(|&b| b == b'\n') else {
            break;
        };
        let line = &bytes[start..start + end + 1];
        start += end + 1;
        if let Ok(text) = std::str::from_utf8(line) {
            if let Ok(decoded) = decode_flow_records(text) {
                rows.extend(decoded);
            }
        }
    }
    rows
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty()
        && haystack
            .windows(needle.len())
            .any(|window| window == needle)
}

/// One legacy intent and where it was found. "One" means one CID, however many stores hold it.
#[derive(Debug, Clone)]
pub struct LegacyTarget {
    pub cid: Cid,
    pub intent: Intent,
    pub found_in: BTreeSet<Provenance>,
}

/// Every intent the main ledger (`records`) and every other store hold, by CID, with where each is
/// held. Built once per verb from stores already read: the other stores are tens of megabytes
/// together, and reading them again for each mapping cost about 12 GB of reads per
/// `epr flow context` once 174 mappings were recorded.
type IntentIndex = HashMap<Cid, LegacyTarget>;

fn intent_index(records: &[(Cid, FlowRecord)], others: &[OtherStore]) -> IntentIndex {
    let mut index: IntentIndex = HashMap::new();
    let mut add = |cid: Cid, intent: &Intent, at: &Provenance| {
        index
            .entry(cid)
            .or_insert_with(|| LegacyTarget {
                cid,
                intent: intent.clone(),
                found_in: BTreeSet::new(),
            })
            .found_in
            .insert(at.clone());
    };
    let main = Provenance("main".into());
    for (cid, record) in records {
        if let FlowRecord::Intent(intent) = record {
            add(*cid, intent, &main);
        }
    }
    for (at, rows) in others {
        for (cid, record) in rows {
            if let FlowRecord::Intent(intent) = record {
                add(*cid, intent, at);
            }
        }
    }
    index
}

/// Every intent `on` names, in any store: by exact CID, or by its slot-1 id (`<slug>#n`).
fn legacy_candidates(index: &IntentIndex, on: &str) -> BTreeMap<Cid, LegacyTarget> {
    match on.parse::<Cid>() {
        Ok(wanted) => index
            .get(&wanted)
            .map(|t| (wanted, t.clone()))
            .into_iter()
            .collect(),
        Err(_) => index
            .iter()
            .filter(|(_, t)| {
                t.intent
                    .resource_spec
                    .classified_as
                    .get(1)
                    .map(String::as_str)
                    == Some(on)
            })
            .map(|(cid, t)| (*cid, t.clone()))
            .collect(),
    }
}

/// The legacy intent with exactly this CID, wherever it is held, when it is the old positional
/// shape.
fn legacy_at(index: &IntentIndex, cid: &Cid) -> Option<LegacyTarget> {
    index
        .get(cid)
        .filter(|t| stations::is_positional_intent(&t.intent))
        .cloned()
}

/// One other store's records, read as a ledger, with where it is held.
type OtherStore = (Provenance, Vec<(Cid, FlowRecord)>);

/// Every record of every other store, read as a ledger (§7.1): linked history that lives only in
/// an archive or a worktree is followed there too.
fn other_records(main: &Path) -> Vec<OtherStore> {
    other_stores(main)
        .into_iter()
        .filter_map(|(at, path)| {
            #[cfg(test)]
            tests::STORE_READS.with(|reads| reads.set(reads.get() + 1));
            let bytes = std::fs::read(&path).ok()?;
            Some((at, ledger_rows(&bytes)))
        })
        .collect()
}

/// A registered actor claim: its CID, session and identity.
#[derive(Debug, Clone)]
struct Claimed {
    cid: Cid,
    session: String,
    identity: String,
}

/// Every actor claim the reader can resolve a pin against: the main checkout's actor log, and the
/// actor log beside each other store's ledger.
fn claim_book(main: &Path) -> HashMap<Cid, Claimed> {
    let mut logs = vec![main.join(ACTOR_LOG_REL)];
    for (_, ledger) in other_stores(main) {
        if let Some(dir) = ledger.parent() {
            logs.push(dir.join("actors.jsonl"));
        }
    }
    let mut book = HashMap::new();
    for log in logs {
        let Ok(text) = std::fs::read_to_string(&log) else {
            continue;
        };
        let end = text.rfind('\n').map_or(0, |at| at + 1);
        let Ok(rows) = elohim_epr_rea::decode_actor_records(&text[..end]) else {
            continue;
        };
        for (cid, record) in rows {
            if let elohim_epr_rea::ActorRecord::Claim(claim) = record {
                book.entry(cid).or_insert(Claimed {
                    cid,
                    session: claim.session,
                    identity: claim.claimed.0,
                });
            }
        }
    }
    book
}

/// The registered claim an event's `actor-claim:` pin resolves to.
fn pinned<'a>(book: &'a HashMap<Cid, Claimed>, event: &FlowEvent) -> Result<&'a Claimed, String> {
    let pin = slot(event, "actor-claim:").ok_or("it carries no actor-claim pin")?;
    let pin: Cid = pin
        .parse()
        .map_err(|_| format!("its actor-claim pin `{pin}` is not a CID"))?;
    book.get(&pin)
        .ok_or_else(|| format!("its pinned claim {pin} is in no actor log read here"))
}

// ---------------------------------------------------------------------------
// writing
// ---------------------------------------------------------------------------

/// One requested mapping: an old intent (CID or `<slug>#n`), its destination and why.
#[derive(Debug, Clone)]
pub struct MapRow {
    pub on: String,
    pub station: String,
    pub reason: String,
}

/// What one admitted mapping recorded.
#[derive(Debug, Clone, Serialize)]
pub struct MapOutcome {
    pub legacy_intent: String,
    pub legacy_id: String,
    pub found_in: Vec<Provenance>,
    pub station: String,
    pub station_intent: String,
    pub plan: String,
    pub covenant: String,
    pub authority: String,
    pub admitted_at: String,
    pub reason: String,
    pub record_cid: String,
    /// `false` when the same mapping was already recorded: the verb is a no-op then.
    pub appended: bool,
}

impl MapOutcome {
    pub fn render(&self) {
        println!(
            "mapping {} ({}) → {}  {}",
            short_cid_str(&self.legacy_intent),
            self.legacy_id,
            self.station,
            short_cid_str(&self.record_cid)
        );
        let found: Vec<&str> = self.found_in.iter().map(|p| p.0.as_str()).collect();
        println!("        found in: {}", found.join(", "));
        println!("        plan: {}", self.plan);
        println!(
            "        covenant: {} ({})",
            short_cid_str(&self.covenant),
            self.authority
        );
        println!("        admitted at: {}", self.admitted_at);
        println!("        reason: {}", self.reason);
        if !self.appended {
            println!("        (already recorded — no-op)");
        }
    }
}

/// The reason a mapping carries: the caller's, said to be reconstructed after the fact.
fn reconstructed_reason(reason: &str) -> FlowResult<String> {
    let reason = reason.trim();
    if reason.is_empty() {
        return Err(FlowError::InvalidArguments(
            "a mapping needs --reason: why this old record continues that station".into(),
        ));
    }
    Ok(if reason.to_lowercase().contains(RECONSTRUCTED) {
        reason.to_string()
    } else {
        format!("{RECONSTRUCTED}: {reason}")
    })
}

fn short_cid_str(cid: &str) -> String {
    cid.parse::<Cid>()
        .map_or_else(|_| cid.to_string(), |parsed| super::short_cid(&parsed))
}

fn refuse(message: impl Into<String>) -> FlowError {
    FlowError::InvalidArguments(format!("mapping refused: {}", message.into()))
}

/// One admitted row, resolved before anything is appended.
struct Admitted {
    target: LegacyTarget,
    legacy_id: String,
    station: Station,
    reason: String,
}

/// Record mappings, all or none (§7.2 Admission). Every row is admitted before the append lock is
/// taken, and checked again for a conflicting mapping under it; one refused row refuses the batch.
/// The notes of one run carry one content-derived batch id, and a reader follows a batch only
/// whole, because an append that fails part-way cannot be rolled back; rerunning the same rows
/// appends only the ones missing.
pub fn map(
    root: &Path,
    rows: &[MapRow],
    covenant: &str,
    session: Option<&str>,
    named: Option<&str>,
) -> FlowResult<Vec<MapOutcome>> {
    if named.is_some() {
        return Err(refuse(
            "the mapper is a session (`--session <id>`), never a bare `--as`, which supplies an \
             unsigned provider string",
        ));
    }
    let session = session
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            refuse("a mapping needs --session <id>: the session the clause belongs to")
        })?;
    if rows.is_empty() {
        return Err(refuse("there is nothing to map"));
    }
    match super::acceptance::linked_worktree_main(root) {
        Ok(None) => {}
        Ok(Some(main)) => {
            return Err(refuse(format!(
                "mappings live only in the main checkout's ledger, and `{}` is a linked \
                 worktree; run it there: `epr flow note --root {} …` (the same arguments)",
                root.display(),
                super::shell_quote(&main.display().to_string())
            )))
        }
        Err(error) => {
            return Err(refuse(format!(
                "the main checkout cannot be established from `{}`: {error}",
                root.display()
            )))
        }
    }
    let (pin, identity, claim_session) = match crate::actor::current_claim(root, session) {
        Ok(Some((cid, claim))) => (cid, claim.claimed.0, claim.session),
        Ok(None) => {
            return Err(refuse(format!(
                "session `{session}` registered no actor claim; the mapper must be a registered \
                 session (`epr actor claim --as <identity> --session {session}`)"
            )))
        }
        Err(error) => return Err(refuse(format!("session `{session}`: {error}"))),
    };
    let clause = match mapping_clause(root, covenant) {
        MappingClauseStatus::Verified(clause) => clause,
        MappingClauseStatus::Absent(why)
        | MappingClauseStatus::Unverifiable(why)
        | MappingClauseStatus::Unavailable(why) => {
            return Err(refuse(format!("clause {covenant} is not verified: {why}")))
        }
    };
    let declared = stations::declared(root);
    stations::require_complete(&declared)?;
    // The admission instant is recorded to the microsecond and judged as recorded, so the verb
    // and every later reader check the clause against the same instant.
    let admitted_at = Utc::now().to_rfc3339_opts(SecondsFormat::Micros, true);
    let now = DateTime::parse_from_rfc3339(&admitted_at)
        .map_err(|e| refuse(format!("the admission instant could not be read back: {e}")))?
        .with_timezone(&Utc);
    let snapshot = super::station_crossing::local_records(SidecarFlowStore::open(root)?.records()?);
    let index = intent_index(&snapshot, &other_records(root));

    let mut admitted: Vec<Admitted> = Vec::new();
    let mut authority = String::new();
    for row in rows {
        let station = match station_now(&declared, &row.station) {
            Some(station) => station.clone(),
            None if declared.collisions.iter().any(|c| c.address == row.station) => {
                return Err(refuse(format!(
                    "station `{}` collides (two lines declare it), so it is no station",
                    row.station
                )))
            }
            None => {
                return Err(refuse(format!(
                    "station `{}` is not declared now; a station that is only in the ledger \
                     cannot be a destination",
                    row.station
                )))
            }
        };
        let (recomputed, _) = stations::intent_for(&station.habit, &station.name)?;
        if recomputed.to_string() != station.intent {
            return Err(refuse(format!(
                "station `{}`: its declared intent {} is not the intent its identity computes \
                 ({recomputed})",
                station.address, station.intent
            )));
        }
        match clause.judge(session, &station.path, now, now) {
            Authority::Valid(why) | Authority::UnmeasuredAfter(why) => authority = why,
            Authority::Refused(why) => return Err(refuse(why)),
        }
        let mut candidates = legacy_candidates(&index, &row.on);
        let total = candidates.len();
        candidates.retain(|_, t| stations::is_positional_intent(&t.intent));
        let target = match (candidates.len(), total) {
            (1, _) => candidates
                .into_values()
                .next()
                .unwrap_or_else(|| unreachable!()),
            (0, 0) => {
                return Err(refuse(format!(
                    "`{}` names no intent in the main ledger or any archived or worktree store",
                    row.on
                )))
            }
            (0, _) => {
                return Err(refuse(format!(
                    "`{}` is not a legacy intent: only an intent raised by `tool:decompose` with a \
                     `gap:*` slot 0 can be mapped",
                    row.on
                )))
            }
            (_, _) => {
                let cids: Vec<String> = candidates
                    .values()
                    .map(|t| {
                        let at: Vec<&str> = t.found_in.iter().map(|p| p.0.as_str()).collect();
                        format!("  {} (in {})", t.cid, at.join(", "))
                    })
                    .collect();
                return Err(refuse(format!(
                    "`{}` names {} legacy intents; map one by its CID:\n{}",
                    row.on,
                    cids.len(),
                    cids.join("\n")
                )));
            }
        };
        let legacy_id = target
            .intent
            .resource_spec
            .classified_as
            .get(1)
            .cloned()
            .unwrap_or_default();
        if let Some(earlier) = admitted
            .iter()
            .find(|a| a.target.cid == target.cid && a.station.address != station.address)
        {
            return Err(refuse(format!(
                "{} is mapped to `{}` and to `{}` in the same request",
                target.cid, earlier.station.address, station.address
            )));
        }
        admitted.push(Admitted {
            target,
            legacy_id,
            station,
            reason: reconstructed_reason(&row.reason)?,
        });
    }

    let (_author, occurred_at) = super::head_commit_provenance(root).ok_or_else(|| {
        refuse(format!(
            "git has no HEAD commit in `{}` to date the mapping against",
            root.display()
        ))
    })?;
    let receiver = super::repository_agent(root)?;
    let scope = super::repository_scope(root)?;

    // ── under the append lock: no mapping of the same intent to a different station. ──
    let mut store = SidecarFlowStore::open(root)?.transaction()?;
    let records = super::station_crossing::local_records(store.records()?);
    // The batch is the request's content: every row's pair, the clause and the session.
    let pairs: BTreeSet<(String, String)> = admitted
        .iter()
        .map(|row| (row.target.cid.to_string(), row.station.address.clone()))
        .collect();
    let batch = batch_id(&pairs, covenant, &claim_session);
    // A row is a no-op only when a note with its pair already carries this batch: a rerun of
    // the same map appends exactly the rows a failed run left out.
    let mut existing_of: Vec<Option<Cid>> = Vec::new();
    for row in &admitted {
        let existing: Vec<(Cid, String, Option<String>)> = mapping_notes(&records)
            .filter(|(_, e)| e.resource == row.target.cid)
            .filter_map(|(cid, e)| {
                slot(e, STATION_SLOT)
                    .map(|s| (*cid, s.to_string(), slot(e, BATCH_SLOT).map(str::to_string)))
            })
            .collect();
        if let Some((note, other, _)) = existing.iter().find(|(_, s, _)| *s != row.station.address)
        {
            return Err(refuse(format!(
                "{} is already mapped to `{other}` by note {note}; a second mapping to a different \
                 station is refused",
                row.target.cid
            )));
        }
        existing_of.push(
            existing
                .iter()
                .find(|(_, _, b)| b.as_deref() == Some(batch.as_str()))
                .map(|(note, _, _)| *note),
        );
    }
    let mut outcomes = Vec::new();
    let mut appends: Vec<(Cid, FlowRecord)> = Vec::new();
    for (row, existing) in admitted.iter().zip(&existing_of) {
        let outcome = |record_cid: String, appended: bool| MapOutcome {
            legacy_intent: row.target.cid.to_string(),
            legacy_id: row.legacy_id.clone(),
            found_in: row.target.found_in.iter().cloned().collect(),
            station: row.station.address.clone(),
            station_intent: row.station.intent.clone(),
            plan: row.station.path.clone(),
            covenant: covenant.to_string(),
            authority: authority.clone(),
            admitted_at: admitted_at.clone(),
            reason: row.reason.clone(),
            record_cid,
            appended,
        };
        if let Some(note) = existing {
            outcomes.push(outcome(note.to_string(), false));
            continue;
        }
        let mut classified_as = vec![
            RULING_TAG.to_string(),
            row.target.cid.to_string(),
            format!("{}{}", super::note::REASON_SLOT_PREFIX, row.reason),
            format!("{STATION_SLOT}{}", row.station.address),
            format!("{STATION_INTENT_SLOT}{}", row.station.intent),
            format!("{LEGACY_ID_SLOT}{}", row.legacy_id),
            format!("{COVENANT_SLOT}{covenant}"),
            format!("{ADMITTED_AT_SLOT}{admitted_at}"),
            format!("{BATCH_SLOT}{batch}"),
        ];
        super::note::Attribution::pinned(pin, identity.clone(), clause.party.clone())
            .append_slots(&mut classified_as);
        let record = FlowRecord::Event(FlowEvent {
            action: ReaVerb::Cite,
            provider: AgentRef(identity.clone()),
            receiver: receiver.clone(),
            resource: row.target.cid,
            quantity: Magnitude::Count {
                value: 1.0,
                unit: super::note::NOTE_UNIT.to_string(),
            },
            process: None,
            in_scope_of: scope,
            fulfills: Vec::new(),
            satisfies: Vec::new(),
            classified_as,
            occurred_at: occurred_at.clone(),
        });
        let record_cid = record.cid()?;
        match appends.iter().find(|(_, r)| match r {
            FlowRecord::Event(e) => {
                e.resource == row.target.cid && slot(e, STATION_SLOT) == Some(&row.station.address)
            }
            _ => false,
        }) {
            Some((first, _)) => outcomes.push(outcome(first.to_string(), false)),
            None => {
                appends.push((record_cid, record));
                outcomes.push(outcome(record_cid.to_string(), true));
            }
        }
    }
    // The store has no rollback: a failure part-way leaves a partial batch, which every reader
    // shows as incomplete and does not follow.
    for (_, record) in appends {
        store.append(record)?;
    }
    Ok(outcomes)
}

/// Parse a mapping file for `epr flow reconcile --map`: tab-separated rows. A header naming
/// `old_intent_cid` and `proposed_station` selects those columns (and `reason` or `evidence` when
/// present); without a header, column 1 is the old intent, column 2 the station, and an optional
/// column 3 the reason. Blank lines, `#` comments and a station of `none` or `-` are skipped.
pub fn parse_map(text: &str, file: &str) -> FlowResult<Vec<MapRow>> {
    let body_cid = super::body_cid(text);
    let short = super::short_cid(&body_cid);
    let mut lines = text.lines().enumerate().peekable();
    let mut columns: Option<(usize, usize, Option<usize>)> = None;
    while let Some((_, line)) = lines.peek() {
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            lines.next();
            continue;
        }
        let header: Vec<&str> = line.split('\t').map(str::trim).collect();
        let at = |name: &str| header.iter().position(|h| *h == name);
        if let (Some(on), Some(station)) = (at("old_intent_cid"), at("proposed_station")) {
            columns = Some((on, station, at("reason").or_else(|| at("evidence"))));
            lines.next();
        }
        break;
    }
    let (on_col, station_col, reason_col) = columns.unwrap_or((0, 1, Some(2)));
    let mut rows = Vec::new();
    for (index, line) in lines {
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split('\t').map(str::trim).collect();
        let (Some(on), Some(station)) = (fields.get(on_col), fields.get(station_col)) else {
            return Err(FlowError::InvalidArguments(format!(
                "{file} row {}: needs an old intent and a station, tab-separated",
                index + 1
            )));
        };
        if station.is_empty() || matches!(*station, "none" | "-") {
            continue;
        }
        let given = reason_col
            .and_then(|c| fields.get(c))
            .filter(|r| !r.is_empty());
        let origin = format!("map {file} ({short}) row {}", index + 1);
        rows.push(MapRow {
            on: (*on).to_string(),
            station: (*station).to_string(),
            reason: match given {
                Some(reason) => format!("{RECONSTRUCTED} from {origin}: {reason}"),
                None => format!("{RECONSTRUCTED} from {origin}"),
            },
        });
    }
    Ok(rows)
}

// ---------------------------------------------------------------------------
// reading
// ---------------------------------------------------------------------------

fn slot<'a>(event: &'a FlowEvent, prefix: &str) -> Option<&'a str> {
    event
        .classified_as
        .iter()
        .find_map(|s| s.strip_prefix(prefix))
}

/// Every mapping note in a record set: a ruling that carries a `station:` slot.
fn mapping_notes(records: &[(Cid, FlowRecord)]) -> impl Iterator<Item = (&Cid, &FlowEvent)> {
    records.iter().filter_map(|(cid, record)| match record {
        FlowRecord::Event(e)
            if e.classified_as.first().map(String::as_str) == Some(RULING_TAG)
                && slot(e, STATION_SLOT).is_some() =>
        {
            Some((cid, e))
        }
        _ => None,
    })
}

impl MappingReading {
    /// Whether a reader of `address` shows this mapping: its destination, or a station the
    /// destination's lineage resolves to now.
    pub fn shown_under(&self, address: &str) -> bool {
        if self.under.is_empty() {
            self.station == address
        } else {
            self.under.iter().any(|u| u == address)
        }
    }
}

/// One record a followed mapping lists under its station.
#[derive(Debug, Clone, Serialize)]
pub struct ReconstructedRecord {
    pub record: String,
    /// `intent`, `commitment`, `fulfilment`, `verdict` or `note`.
    pub kind: &'static str,
    /// Always `reconstructed`: a mapped record keeps its own standing, never more (§7.5).
    pub reading: &'static str,
    pub provider: String,
    /// Every store the record was read from: `main`, `retired <archive>`, `worktree <name>`.
    pub found_in: Vec<Provenance>,
    /// For a verdict: `independent`, `not independent: <why>` or `unmeasured: <why>`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub independence: Option<String>,
}

/// How one mapping reads now.
#[derive(Debug, Clone, Serialize)]
pub struct MappingReading {
    pub note: String,
    /// The stations it is shown under now when its destination is no longer declared (design
    /// 2026-12-10 §7, "A mapping follows its station"): the station that continues it, or each
    /// station that descends from it, or the retired destination itself.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub under: Vec<String>,
    pub legacy_intent: String,
    pub legacy_id: Option<String>,
    /// The destination the note records.
    pub station: String,
    pub followed: bool,
    /// `true` when another mapping note of the same intent names a different station, whether or
    /// not either passes its own re-check.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub conflicted: bool,
    /// The batch it belongs to: the CID of the batch's content.
    pub batch: Option<String>,
    /// `reconstructed` when followed; otherwise `shown, not followed: <why>`.
    pub reading: String,
    pub authority: String,
    pub mapper: Option<String>,
    pub found_in: Vec<Provenance>,
    pub records: Vec<ReconstructedRecord>,
}

/// Re-check every mapping note against the declarations, the stores and its clause, and join the
/// followed ones to the station they continue (§7.2 "On read"). Returns nothing, cheaply, when no
/// mapping note exists.
///
/// A note is followed only when (1) it passes its own re-check, (2) no mapping note of the same
/// intent, valid or not, names a different station, and (3) every row of its batch is present and
/// passes (1) and (2).
pub fn readings(
    root: &Path,
    records: &[(Cid, FlowRecord)],
    declared: &Declared,
) -> Vec<MappingReading> {
    let notes: Vec<(&Cid, &FlowEvent)> = mapping_notes(records).collect();
    if notes.is_empty() {
        return Vec::new();
    }
    let main = main_checkout(root);
    let book = claim_book(&main);
    let others = other_records(&main);
    let index = intent_index(records, &others);
    let now = Utc::now();
    let mut clauses: HashMap<String, MappingClauseStatus> = HashMap::new();
    let mut targets: HashMap<Cid, Option<LegacyTarget>> = HashMap::new();
    let mut mappers: HashMap<String, Claimed> = HashMap::new();
    let mut out: Vec<MappingReading> = Vec::new();
    // Each note's own failure, if any.
    let mut own: Vec<Option<String>> = Vec::new();
    // Each note's clause, for the batch check.
    let mut covenant_of: Vec<Option<String>> = Vec::new();
    for (note, event) in notes {
        let station = slot(event, STATION_SLOT).unwrap_or_default().to_string();
        let mut reading = MappingReading {
            note: note.to_string(),
            legacy_intent: event.resource.to_string(),
            legacy_id: slot(event, LEGACY_ID_SLOT).map(str::to_string),
            station: station.clone(),
            under: Vec::new(),
            followed: false,
            conflicted: false,
            batch: slot(event, BATCH_SLOT).map(str::to_string),
            reading: String::new(),
            authority: "unmeasured".into(),
            mapper: None,
            found_in: Vec::new(),
            records: Vec::new(),
        };
        let verdict = (|| -> Result<String, String> {
            let target = targets
                .entry(event.resource)
                .or_insert_with(|| legacy_at(&index, &event.resource))
                .clone()
                .ok_or_else(|| {
                    format!(
                        "its target {} is no legacy intent in any store read here",
                        event.resource
                    )
                })?;
            reading.found_in = target.found_in.iter().cloned().collect();
            let id = target.intent.resource_spec.classified_as.get(1).cloned();
            if reading.legacy_id.is_some() && reading.legacy_id != id {
                return Err(format!(
                    "its legacy id `{}` is not its target's `{}`",
                    reading.legacy_id.clone().unwrap_or_default(),
                    id.unwrap_or_default()
                ));
            }
            reading.legacy_id = id;
            // The destination is read through the stations files' lineage (design 2026-12-10
            // §7): to the station that continues it, else shown under each station descending
            // from it, else under its own retired or dropped name.
            let resolved = declared.resolve(&station);
            let Some(path) = resolved.path.clone() else {
                return Err(format!("station `{station}` is not declared now"));
            };
            let intent = match station.rsplit_once('/') {
                Some((habit, name)) => stations::intent_for(habit, name)
                    .map(|(cid, _)| cid.to_string())
                    .map_err(|e| format!("station `{station}` has no intent: {e}"))?,
                None => return Err(format!("`{station}` is no station address")),
            };
            let recorded = slot(event, STATION_INTENT_SLOT).unwrap_or_default();
            if recorded != intent {
                return Err(format!(
                    "its destination CID `{recorded}` is not station `{station}`'s intent {intent}"
                ));
            }
            // Only a moved destination is shown elsewhere; a station still declared under its
            // own address keeps `under` empty, so the reading is unchanged for every mapping
            // whose station never moved.
            if resolved.under != [station.clone()] {
                reading.under = resolved.under.clone();
            }
            let mapper = pinned(&book, event)
                .map_err(|why| format!("its mapper is unmeasured: {why}"))?
                .clone();
            reading.mapper = Some(mapper.identity.clone());
            mappers.insert(note.to_string(), mapper.clone());
            if reading.batch.is_none() {
                return Err(
                    "it names no batch, so whether its batch is whole is unmeasured".into(),
                );
            }
            let covenant = slot(event, COVENANT_SLOT)
                .ok_or("it cites no covenant clause")?
                .to_string();
            let at = slot(event, ADMITTED_AT_SLOT)
                .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                .ok_or("it carries no readable admitted-at instant")?
                .with_timezone(&Utc);
            let status = clauses
                .entry(covenant.clone())
                .or_insert_with(|| mapping_clause(root, &covenant));
            let clause = match status {
                MappingClauseStatus::Verified(clause) => clause,
                MappingClauseStatus::Absent(why)
                | MappingClauseStatus::Unverifiable(why)
                | MappingClauseStatus::Unavailable(why) => {
                    return Err(format!("authority unmeasured: clause {covenant}: {why}"))
                }
            };
            match clause.judge(&mapper.session, &path, at, now) {
                Authority::Valid(why) => Ok(format!("clause {covenant}: {why}")),
                Authority::UnmeasuredAfter(until) => Ok(format!("unmeasured after {until}")),
                Authority::Refused(why) => Err(why),
            }
        })();
        match verdict {
            Ok(authority) => {
                reading.authority = authority;
                own.push(None);
            }
            Err(why) => {
                if why.contains("authority revoked") {
                    reading.authority = "authority revoked".into();
                }
                own.push(Some(why));
            }
        }
        covenant_of.push(slot(event, COVENANT_SLOT).map(str::to_string));
        out.push(reading);
    }

    // (2) Conflict over every mapping note of an intent, valid or not.
    let mut stations_of: HashMap<String, BTreeSet<String>> = HashMap::new();
    let mut notes_of: HashMap<String, Vec<String>> = HashMap::new();
    for r in &out {
        stations_of
            .entry(r.legacy_intent.clone())
            .or_default()
            .insert(r.station.clone());
        notes_of
            .entry(r.legacy_intent.clone())
            .or_default()
            .push(format!("{} → {}", r.note, r.station));
    }
    for r in &mut out {
        r.conflicted = stations_of
            .get(&r.legacy_intent)
            .is_some_and(|s| s.len() > 1);
    }

    // (3) A batch is whole when every row is present, and good when each passes (1) and (2).
    // Notes group by (batch id, clause, mapper session): a note from another context that copies
    // an id forms its own group, fails recomputation there, and cannot touch the genuine batch.
    type BatchKey = (String, Option<String>, Option<String>);
    let key_of = |j: usize| -> Option<BatchKey> {
        Some((
            out[j].batch.clone()?,
            covenant_of[j].clone(),
            mappers.get(&out[j].note).map(|m| m.session.clone()),
        ))
    };
    let mut members: HashMap<BatchKey, Vec<usize>> = HashMap::new();
    for j in 0..out.len() {
        if let Some(key) = key_of(j) {
            members.entry(key).or_default().push(j);
        }
    }
    let batch_issue = |i: usize| -> Option<String> {
        let key = key_of(i)?;
        let rows = members.get(&key).map_or(&[][..], Vec::as_slice);
        let (batch, clause, session) = &key;
        let (Some(clause), Some(session)) = (clause, session) else {
            return Some(format!(
                "incomplete batch {batch}: this note names no clause or resolves no mapper \
                 session, so its batch cannot be recomputed"
            ));
        };
        // The distinct pairs present must recompute the batch: a duplicate is idempotent, and a
        // missing or foreign pair is not the batch.
        let pairs: BTreeSet<(String, String)> = rows
            .iter()
            .map(|&j| (out[j].legacy_intent.clone(), out[j].station.clone()))
            .collect();
        if batch_id(&pairs, clause, session) != *batch {
            return Some(format!(
                "incomplete batch {batch}: the {} distinct mapping(s) under clause {clause} and \
                 session {session} do not make up the batch",
                pairs.len()
            ));
        }
        let bad: Vec<&str> = rows
            .iter()
            .filter(|&&j| own[j].is_some() || out[j].conflicted)
            .map(|&j| out[j].note.as_str())
            .collect();
        (!bad.is_empty()).then(|| {
            format!(
                "incomplete batch {batch}: {} of its {} notes do not hold ({})",
                bad.len(),
                rows.len(),
                bad.join(", ")
            )
        })
    };
    let readings: Vec<(bool, String)> = (0..out.len())
        .map(|i| {
            let r = &out[i];
            if r.conflicted {
                let mut why = format!(
                    "conflict: {} is mapped to more than one station ({})",
                    r.legacy_intent,
                    notes_of
                        .get(&r.legacy_intent)
                        .map(|n| n.join("; "))
                        .unwrap_or_default()
                );
                if let Some(also) = &own[i] {
                    why.push_str(&format!("; this note also fails: {also}"));
                }
                return (false, format!("shown, not followed: {why}"));
            }
            if let Some(why) = &own[i] {
                return (false, format!("shown, not followed: {why}"));
            }
            match batch_issue(i) {
                Some(why) => (false, format!("shown, not followed: {why}")),
                None => (true, "reconstructed".into()),
            }
        })
        .collect();
    for (r, (followed, reading)) in out.iter_mut().zip(readings) {
        r.followed = followed;
        r.reading = reading;
    }

    // Reconstruction: the main ledger and every other store, read as ledgers, deduplicated by CID.
    if out.iter().any(|r| r.followed) {
        let mut union: Vec<(Cid, FlowRecord)> = Vec::new();
        let mut found: HashMap<Cid, BTreeSet<Provenance>> = HashMap::new();
        let mut take = |at: Provenance, rows: Vec<(Cid, FlowRecord)>, union: &mut Vec<_>| {
            for (cid, record) in rows {
                let seen = found.entry(cid).or_default();
                if seen.is_empty() {
                    union.push((cid, record));
                }
                seen.insert(at.clone());
            }
        };
        take(Provenance("main".into()), records.to_vec(), &mut union);
        for (at, rows) in others {
            take(at, rows, &mut union);
        }
        let mapping_cids: HashSet<Cid> = out.iter().filter_map(|r| r.note.parse().ok()).collect();
        let links = Links::new(&union, &mapping_cids);
        for r in out.iter_mut().filter(|r| r.followed) {
            if let Ok(target) = r.legacy_intent.parse::<Cid>() {
                r.records = linked(&links, &found, &target, mappers.get(&r.note), &book);
            }
        }
    }
    out.sort_by(|a, b| {
        (&a.station, &a.legacy_intent, &a.note).cmp(&(&b.station, &b.legacy_intent, &b.note))
    });
    out
}

/// The links between records, indexed once over the union of every store, so each followed
/// mapping walks only its own chain instead of re-reading every record.
struct Links<'a> {
    records: &'a [(Cid, FlowRecord)],
    /// An intent's CID → the positions of the commitments that satisfy it.
    satisfying: HashMap<Cid, Vec<usize>>,
    /// A record's CID → the positions of the events that fulfil it or are about it, mapping notes
    /// excluded (they are not history).
    events_on: HashMap<Cid, Vec<usize>>,
    /// A commitment's CID → the positions of the `produce` events that fulfil it.
    produced: HashMap<Cid, Vec<usize>>,
}

impl<'a> Links<'a> {
    fn new(records: &'a [(Cid, FlowRecord)], mapping_cids: &HashSet<Cid>) -> Self {
        let mut satisfying: HashMap<Cid, Vec<usize>> = HashMap::new();
        let mut events_on: HashMap<Cid, Vec<usize>> = HashMap::new();
        let mut produced: HashMap<Cid, Vec<usize>> = HashMap::new();
        for (at, (cid, record)) in records.iter().enumerate() {
            match record {
                FlowRecord::Commitment(c) => {
                    for intent in &c.satisfies {
                        satisfying.entry(*intent).or_default().push(at);
                    }
                }
                FlowRecord::Event(e) => {
                    if e.action == ReaVerb::Produce {
                        for commitment in &e.fulfills {
                            produced.entry(*commitment).or_default().push(at);
                        }
                    }
                    if mapping_cids.contains(cid) {
                        continue;
                    }
                    let mut parents: Vec<Cid> = e.fulfills.clone();
                    parents.push(e.resource);
                    parents.sort();
                    parents.dedup();
                    for parent in parents {
                        events_on.entry(parent).or_default().push(at);
                    }
                }
                _ => {}
            }
        }
        Self {
            records,
            satisfying,
            events_on,
            produced,
        }
    }
}

/// The records whose chain reaches `target` by links (§7.3): the intent, the commitments
/// satisfying it, the fulfilments of those, and the notes on any of them, in whichever store each
/// is held. The mapping notes themselves are not history.
fn linked(
    links: &Links<'_>,
    found: &HashMap<Cid, BTreeSet<Provenance>>,
    target: &Cid,
    mapper: Option<&Claimed>,
    book: &HashMap<Cid, Claimed>,
) -> Vec<ReconstructedRecord> {
    let records = links.records;
    let mut set: HashSet<Cid> = HashSet::from([*target]);
    let mut positions: BTreeSet<usize> = records
        .iter()
        .position(|(cid, _)| cid == target)
        .into_iter()
        .collect();
    let commitments: Vec<usize> = links.satisfying.get(target).cloned().unwrap_or_default();
    let mut frontier: Vec<Cid> = vec![*target];
    for &at in &commitments {
        if set.insert(records[at].0) {
            positions.insert(at);
            frontier.push(records[at].0);
        }
    }
    while let Some(parent) = frontier.pop() {
        for &at in links.events_on.get(&parent).map_or(&[][..], Vec::as_slice) {
            let cid = records[at].0;
            if set.insert(cid) {
                positions.insert(at);
                frontier.push(cid);
            }
        }
    }
    // The implementers: the fulfilments of a mapped commitment.
    let mut produced: BTreeSet<usize> = BTreeSet::new();
    for &at in &commitments {
        if let Some(events) = links.produced.get(&records[at].0) {
            produced.extend(events.iter().copied());
        }
    }
    let fulfilments: Vec<&FlowEvent> = produced
        .into_iter()
        .filter_map(|at| match &records[at].1 {
            FlowRecord::Event(e) => Some(e),
            _ => None,
        })
        .collect();
    let mut out = Vec::new();
    for at in positions {
        let (cid, record) = &records[at];
        let (kind, provider, independence) = match record {
            FlowRecord::Intent(i) => ("intent", i.raised_by.0.clone(), None),
            FlowRecord::Commitment(c) => ("commitment", c.provider.0.clone(), None),
            FlowRecord::Event(e) if e.action == ReaVerb::Produce => {
                ("fulfilment", e.provider.0.clone(), None)
            }
            FlowRecord::Event(e)
                if e.classified_as.first().map(String::as_str) == Some("run:verdict") =>
            {
                (
                    "verdict",
                    e.provider.0.clone(),
                    Some(independence(e, mapper, &fulfilments, book)),
                )
            }
            FlowRecord::Event(e) => ("note", e.provider.0.clone(), None),
            _ => continue,
        };
        out.push(ReconstructedRecord {
            record: cid.to_string(),
            kind,
            reading: "reconstructed",
            provider,
            found_in: found
                .get(cid)
                .map(|f| f.iter().cloned().collect())
                .unwrap_or_default(),
            independence,
        });
    }
    out
}

/// Whether a mapped review is independent (§7.2). A provider string is never registration: a
/// review reads `independent` only when the verdict and every fulfilment carry actor-claim pins
/// this reader resolves to registered claims, and the reviewer's claim and session differ from the
/// mapper's and from every implementer's. The same provider string, or the same claim or session,
/// reads `not independent`; anything not observed reads `unmeasured`.
fn independence(
    verdict: &FlowEvent,
    mapper: Option<&Claimed>,
    fulfilments: &[&FlowEvent],
    book: &HashMap<Cid, Claimed>,
) -> String {
    use crate::session_envelope::same_session;
    let reviewer = &verdict.provider.0;
    if mapper.is_some_and(|m| m.identity == *reviewer) {
        return "not independent: the reviewer is the mapper".into();
    }
    if fulfilments.iter().any(|f| f.provider.0 == *reviewer) {
        return "not independent: the reviewer is the implementer".into();
    }
    let claim = match pinned(book, verdict) {
        Ok(claim) => claim,
        Err(why) => return format!("unmeasured: the verdict's reviewer is not observed: {why}"),
    };
    let Some(mapper) = mapper else {
        return "unmeasured: the mapper is unmeasured".into();
    };
    let same = |other: &Claimed| {
        other.cid == claim.cid
            || other.identity == claim.identity
            || same_session(&other.session, &claim.session)
    };
    if same(mapper) {
        return "not independent: the reviewer is the mapper".into();
    }
    if fulfilments.is_empty() {
        return "unmeasured: no fulfilment of the mapped commitments is observed".into();
    }
    for fulfilment in fulfilments {
        match pinned(book, fulfilment) {
            Ok(implementer) if same(implementer) => {
                return "not independent: the reviewer is the implementer".into()
            }
            Ok(_) => {}
            Err(why) => {
                return format!("unmeasured: an implementer is not observed: {why}");
            }
        }
    }
    "independent".into()
}

/// Read every mapping and attach it to the declarations, so `legacy_records` and every reader of
/// station history see the followed mappings (§7.3). Cheap when no mapping note exists.
pub fn attach(root: &Path, records: &[(Cid, FlowRecord)], declared: &mut Declared) {
    if declared.read_issue.is_some() {
        return;
    }
    let readings = readings(root, records, declared);
    declared.mapped = readings
        .iter()
        .filter(|r| r.followed)
        .filter_map(|r| r.legacy_intent.parse::<Cid>().ok())
        .collect();
    declared.mappings = readings;
}

/// The station an old `<slug>#n` id resolves to through followed mappings, for `claim`, `note`
/// and `fulfill` (§7.3): `None` when no followed mapping names it (the id resolves as it always
/// did), the one station when they agree, a refusal naming each when they do not.
pub fn gap_id_station(
    root: &Path,
    records: &[(Cid, FlowRecord)],
    on: &str,
) -> FlowResult<Option<String>> {
    if on.parse::<Cid>().is_ok() {
        return Ok(None);
    }
    let named = mapping_notes(records).any(|(_, e)| slot(e, LEGACY_ID_SLOT) == Some(on));
    if !named {
        return Ok(None);
    }
    let mut declared = stations::declared(root);
    if declared.read_issue.is_some() {
        return Ok(None);
    }
    attach(root, records, &mut declared);
    // Every mapping of an intent labelled `on`, followed or not: a conflicted intent, or intents
    // mapped to different stations, make `on` ambiguous before anything is filtered.
    let all: Vec<&MappingReading> = declared
        .mappings
        .iter()
        .filter(|r| r.legacy_id.as_deref() == Some(on))
        .collect();
    let stations: BTreeSet<&str> = all.iter().map(|r| r.station.as_str()).collect();
    if stations.len() > 1 || all.iter().any(|r| r.conflicted) {
        return Err(FlowError::InvalidArguments(format!(
            "`{on}` is ambiguous: the intents it names are mapped to different stations or are \
             conflicted; pass the exact intent CID or the station address instead:\n{}",
            all.iter()
                .map(|r| format!(
                    "  {} → {} ({})",
                    r.legacy_intent,
                    r.station,
                    if r.followed {
                        "followed"
                    } else {
                        r.reading.as_str()
                    }
                ))
                .collect::<Vec<_>>()
                .join("\n")
        )));
    }
    Ok(all.iter().find(|r| r.followed).map(|r| r.station.clone()))
}

/// [`gap_id_station`] for a verb that has not read the ledger yet: a byte scan for the id's
/// `legacy-id:` slot first, so an id no mapping names costs one read and no decode.
pub fn gap_id_station_here(root: &Path, on: &str) -> FlowResult<Option<String>> {
    if on.parse::<Cid>().is_ok() || on.contains('/') || !on.contains('#') {
        return Ok(None);
    }
    let Ok(bytes) = std::fs::read(root.join(FLOW_LOG_REL)) else {
        return Ok(None);
    };
    let needle = serde_json::to_string(&format!("{LEGACY_ID_SLOT}{on}")).unwrap_or_default();
    if !contains(&bytes, needle.as_bytes()) {
        return Ok(None);
    }
    let records = super::station_crossing::local_records(SidecarFlowStore::open(root)?.records()?);
    gap_id_station(root, &records, on)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    thread_local! {
        /// Every other-store read on this thread, so a test can count them.
        pub(super) static STORE_READS: Cell<usize> = const { Cell::new(0) };
    }

    fn note_on(resource: Cid) -> (Cid, FlowRecord) {
        let record = FlowRecord::Event(FlowEvent {
            action: ReaVerb::Cite,
            provider: AgentRef("agent:test".into()),
            receiver: AgentRef("agent:test".into()),
            resource,
            quantity: Magnitude::Count {
                value: 1.0,
                unit: super::super::note::NOTE_UNIT.to_string(),
            },
            process: None,
            in_scope_of: resource,
            fulfills: Vec::new(),
            satisfies: Vec::new(),
            classified_as: vec![
                RULING_TAG.to_string(),
                "reason".to_string(),
                format!("{STATION_SLOT}habit/A"),
            ],
            occurred_at: "2026-12-11T00:00:00Z".into(),
        });
        let cid = record.cid().expect("a note has a CID");
        (cid, record)
    }

    /// The reads `readings` makes for `notes` mapping notes, each on its own intent, over a
    /// checkout holding three other stores.
    fn reads_for(notes: usize) -> usize {
        let root = tempfile::tempdir().expect("a scratch checkout");
        for archive in ["a", "b", "c"] {
            let dir = root.path().join(RETIRED_REL).join(archive);
            std::fs::create_dir_all(&dir).expect("an archive directory");
            std::fs::write(dir.join("flows.jsonl"), "").expect("an archived ledger");
        }
        let seed: Cid = "bafyreiejcpedf3bqtezhllb4h7vvibdzoah7dxf4mgimtp5cxtpszu3haq"
            .parse()
            .expect("a CID");
        let mut records = Vec::new();
        let mut resource = seed;
        for _ in 0..notes {
            let (cid, record) = note_on(resource);
            records.push((cid, record));
            resource = cid;
        }
        STORE_READS.with(|reads| reads.set(0));
        let _ = readings(root.path(), &records, &Declared::default());
        STORE_READS.with(Cell::get)
    }

    #[test]
    fn the_reader_reads_each_other_store_once_however_many_mappings_there_are() {
        assert_eq!(reads_for(1), 3);
        assert_eq!(reads_for(50), 3);
    }
}
