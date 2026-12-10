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

/// The complete lines of `bytes` that contain `needle`, decoded and CID-verified; an unterminated
/// last line (an append in progress) and a line that does not verify are not read.
fn matching_rows(bytes: &[u8], needle: &[u8]) -> Vec<(Cid, FlowRecord)> {
    let mut rows = Vec::new();
    let mut start = 0;
    while start < bytes.len() {
        let Some(end) = bytes[start..].iter().position(|&b| b == b'\n') else {
            break;
        };
        let line = &bytes[start..start + end + 1];
        start += end + 1;
        if !contains(line, needle) {
            continue;
        }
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

/// Every positional intent `on` names, across the main ledger (`records`) and every other store:
/// by exact CID, or by its slot-1 id (`<slug>#n`).
fn legacy_candidates(
    main: &Path,
    records: &[(Cid, FlowRecord)],
    on: &str,
) -> BTreeMap<Cid, LegacyTarget> {
    let exact = on.parse::<Cid>().ok();
    let matches = |cid: &Cid, intent: &Intent| match exact {
        Some(wanted) => *cid == wanted,
        None => {
            intent
                .resource_spec
                .classified_as
                .get(1)
                .map(String::as_str)
                == Some(on)
        }
    };
    let mut found: BTreeMap<Cid, LegacyTarget> = BTreeMap::new();
    let mut add = |cid: Cid, intent: &Intent, at: Provenance| {
        found
            .entry(cid)
            .or_insert_with(|| LegacyTarget {
                cid,
                intent: intent.clone(),
                found_in: BTreeSet::new(),
            })
            .found_in
            .insert(at);
    };
    for (cid, record) in records {
        if let FlowRecord::Intent(intent) = record {
            if matches(cid, intent) {
                add(*cid, intent, Provenance("main".into()));
            }
        }
    }
    let needle = match exact {
        Some(cid) => format!("\"cid\":\"{cid}\""),
        None => serde_json::to_string(on).unwrap_or_default(),
    };
    for (at, path) in other_stores(main) {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        for (cid, record) in matching_rows(&bytes, needle.as_bytes()) {
            if let FlowRecord::Intent(intent) = &record {
                if matches(&cid, intent) {
                    add(cid, intent, at.clone());
                }
            }
        }
    }
    found
}

/// The legacy intent with exactly this CID, wherever it is held, when it is the old positional
/// shape.
fn legacy_at(main: &Path, records: &[(Cid, FlowRecord)], cid: &Cid) -> Option<LegacyTarget> {
    legacy_candidates(main, records, &cid.to_string())
        .remove(cid)
        .filter(|t| stations::is_positional_intent(&t.intent))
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
    let (pin, identity) = match crate::actor::current_claim(root, session) {
        Ok(Some((cid, claim))) => (cid, claim.claimed.0),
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
    let snapshot = SidecarFlowStore::open(root)?.records()?;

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
        let mut candidates = legacy_candidates(root, &snapshot, &row.on);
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
    let records = store.records()?;
    let mut outcomes = Vec::new();
    let mut appends = Vec::new();
    for row in &admitted {
        let existing: Vec<(Cid, String)> = mapping_notes(&records)
            .filter(|(_, e)| e.resource == row.target.cid)
            .filter_map(|(cid, e)| slot(e, STATION_SLOT).map(|s| (*cid, s.to_string())))
            .collect();
        if let Some((note, other)) = existing.iter().find(|(_, s)| *s != row.station.address) {
            return Err(refuse(format!(
                "{} is already mapped to `{other}` by note {note}; a second mapping to a different \
                 station is refused",
                row.target.cid
            )));
        }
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
        if let Some((note, _)) = existing.first() {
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
        let appended = !records.iter().any(|(cid, _)| *cid == record_cid)
            && !appends.iter().any(|(cid, _)| *cid == record_cid);
        if appended {
            appends.push((record_cid, record));
        }
        outcomes.push(outcome(record_cid.to_string(), appended));
    }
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

/// One record a followed mapping lists under its station.
#[derive(Debug, Clone, Serialize)]
pub struct ReconstructedRecord {
    pub record: String,
    /// `intent`, `commitment`, `fulfilment`, `verdict` or `note`.
    pub kind: &'static str,
    /// Always `reconstructed`: a mapped record keeps its own standing, never more (§7.5).
    pub reading: &'static str,
    pub provider: String,
    /// For a verdict: `independent`, `not independent: <why>` or `unmeasured: <why>`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub independence: Option<String>,
}

/// How one mapping reads now.
#[derive(Debug, Clone, Serialize)]
pub struct MappingReading {
    pub note: String,
    pub legacy_intent: String,
    pub legacy_id: Option<String>,
    /// The destination the note records.
    pub station: String,
    pub followed: bool,
    /// `reconstructed` when followed; otherwise `shown, not followed: <why>`.
    pub reading: String,
    pub authority: String,
    pub mapper: Option<String>,
    pub found_in: Vec<Provenance>,
    pub records: Vec<ReconstructedRecord>,
}

/// The mapper session and identity behind a note's `actor-claim:` pin, read from the actor log.
fn mapper_of(root: &Path, event: &FlowEvent) -> Result<(String, String), String> {
    let pin = slot(event, "actor-claim:")
        .ok_or("the note pins no registered actor claim, so its mapper is unmeasured")?;
    let pin: Cid = pin
        .parse()
        .map_err(|_| format!("its actor-claim pin `{pin}` is not a CID"))?;
    let text = std::fs::read_to_string(root.join(ACTOR_LOG_REL)).map_err(|e| {
        format!("the actor log could not be read ({e}), so its mapper is unmeasured")
    })?;
    let end = text.rfind('\n').map_or(0, |at| at + 1);
    let rows = elohim_epr_rea::decode_actor_records(&text[..end])
        .map_err(|e| format!("the actor log could not be decoded ({e})"))?;
    rows.into_iter()
        .find_map(|(cid, record)| match record {
            elohim_epr_rea::ActorRecord::Claim(claim) if cid == pin => {
                Some((claim.session, claim.claimed.0))
            }
            _ => None,
        })
        .ok_or_else(|| format!("its pinned claim {pin} is not in the actor log"))
}

/// Re-check every mapping note against the declarations, the stores and its clause, and join the
/// followed ones to the station they continue (§7.2 "On read"). Returns nothing, cheaply, when no
/// mapping note exists.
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
    let now = Utc::now();
    let mut clauses: HashMap<String, MappingClauseStatus> = HashMap::new();
    let mut targets: HashMap<Cid, Option<LegacyTarget>> = HashMap::new();
    let mut out: Vec<MappingReading> = Vec::new();
    for (note, event) in notes {
        let station = slot(event, STATION_SLOT).unwrap_or_default().to_string();
        let mut reading = MappingReading {
            note: note.to_string(),
            legacy_intent: event.resource.to_string(),
            legacy_id: slot(event, LEGACY_ID_SLOT).map(str::to_string),
            station: station.clone(),
            followed: false,
            reading: String::new(),
            authority: "unmeasured".into(),
            mapper: None,
            found_in: Vec::new(),
            records: Vec::new(),
        };
        let verdict = (|| -> Result<String, String> {
            let target = targets
                .entry(event.resource)
                .or_insert_with(|| legacy_at(&main, records, &event.resource))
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
            let destination = station_now(declared, &station)
                .ok_or_else(|| format!("station `{station}` is not declared now"))?;
            let recorded = slot(event, STATION_INTENT_SLOT).unwrap_or_default();
            if recorded != destination.intent {
                return Err(format!(
                    "its destination CID `{recorded}` is not station `{station}`'s intent {}",
                    destination.intent
                ));
            }
            let (session, identity) = mapper_of(root, event)?;
            reading.mapper = Some(identity);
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
            match clause.judge(&session, &destination.path, at, now) {
                Authority::Valid(why) => Ok(format!("clause {covenant}: {why}")),
                Authority::UnmeasuredAfter(until) => Ok(format!("unmeasured after {until}")),
                Authority::Refused(why) => Err(why),
            }
        })();
        match verdict {
            Ok(authority) => {
                reading.followed = true;
                reading.authority = authority;
                reading.reading = "reconstructed".into();
            }
            Err(why) => {
                if why.contains("authority revoked") {
                    reading.authority = "authority revoked".into();
                }
                reading.reading = format!("shown, not followed: {why}");
            }
        }
        out.push(reading);
    }
    // Two followed mappings of one intent to different stations are a conflict: neither is
    // followed, and each names the other.
    let mut stations_of: HashMap<String, BTreeSet<String>> = HashMap::new();
    for r in out.iter().filter(|r| r.followed) {
        stations_of
            .entry(r.legacy_intent.clone())
            .or_default()
            .insert(r.station.clone());
    }
    let notes_of: HashMap<String, Vec<String>> =
        out.iter()
            .filter(|r| r.followed)
            .fold(HashMap::new(), |mut acc, r| {
                acc.entry(r.legacy_intent.clone())
                    .or_default()
                    .push(format!("{} → {}", r.note, r.station));
                acc
            });
    for r in &mut out {
        if r.followed
            && stations_of
                .get(&r.legacy_intent)
                .is_some_and(|s| s.len() > 1)
        {
            r.followed = false;
            r.reading = format!(
                "shown, not followed: conflict: {} is mapped to more than one station ({})",
                r.legacy_intent,
                notes_of
                    .get(&r.legacy_intent)
                    .map(|n| n.join("; "))
                    .unwrap_or_default()
            );
        }
    }
    let mapping_cids: HashSet<String> = out.iter().map(|r| r.note.clone()).collect();
    for r in out.iter_mut().filter(|r| r.followed) {
        if let Ok(target) = r.legacy_intent.parse::<Cid>() {
            r.records = linked(records, &target, r.mapper.as_deref(), &mapping_cids);
        }
    }
    out.sort_by(|a, b| {
        (&a.station, &a.legacy_intent, &a.note).cmp(&(&b.station, &b.legacy_intent, &b.note))
    });
    out
}

/// The records in `records` whose chain reaches `target` by links (§7.3): the intent, the
/// commitments satisfying it, the fulfilments of those, and the notes on any of them. The mapping
/// notes themselves are not history.
fn linked(
    records: &[(Cid, FlowRecord)],
    target: &Cid,
    mapper: Option<&str>,
    mapping_cids: &HashSet<String>,
) -> Vec<ReconstructedRecord> {
    let mut set: HashSet<Cid> = HashSet::from([*target]);
    let mut commitments: HashSet<Cid> = HashSet::new();
    for (cid, record) in records {
        if let FlowRecord::Commitment(c) = record {
            if c.satisfies.contains(target) {
                set.insert(*cid);
                commitments.insert(*cid);
            }
        }
    }
    loop {
        let mut grew = false;
        for (cid, record) in records {
            if let FlowRecord::Event(e) = record {
                if !set.contains(cid)
                    && !mapping_cids.contains(&cid.to_string())
                    && (e.fulfills.iter().any(|c| set.contains(c)) || set.contains(&e.resource))
                {
                    set.insert(*cid);
                    grew = true;
                }
            }
        }
        if !grew {
            break;
        }
    }
    // The implementers: whoever produced a fulfilment of a mapped commitment.
    let implementers: HashSet<String> = records
        .iter()
        .filter_map(|(_, record)| match record {
            FlowRecord::Event(e)
                if e.action == ReaVerb::Produce
                    && e.fulfills.iter().any(|c| commitments.contains(c)) =>
            {
                Some(e.provider.0.clone())
            }
            _ => None,
        })
        .collect();
    let mut out = Vec::new();
    for (cid, record) in records {
        if !set.contains(cid) {
            continue;
        }
        let (kind, provider, independence) = match record {
            FlowRecord::Intent(i) => ("intent", i.raised_by.0.clone(), None),
            FlowRecord::Commitment(c) => ("commitment", c.provider.0.clone(), None),
            FlowRecord::Event(e) if e.action == ReaVerb::Produce => {
                ("fulfilment", e.provider.0.clone(), None)
            }
            FlowRecord::Event(e)
                if e.classified_as.first().map(String::as_str) == Some("run:verdict") =>
            {
                let reviewer = e.provider.0.clone();
                (
                    "verdict",
                    reviewer.clone(),
                    Some(independence(&reviewer, mapper, &implementers)),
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
            independence,
        });
    }
    out
}

/// Whether a mapped review is independent: its reviewer is neither the mapper nor an implementer
/// (§7.2). An identity that is not a registered participant shape cannot be compared, and reads
/// unmeasured.
fn independence(reviewer: &str, mapper: Option<&str>, implementers: &HashSet<String>) -> String {
    let registered = |who: &str| who.starts_with("agent:") || who.starts_with("human:");
    if !registered(reviewer) {
        return format!("unmeasured: reviewer `{reviewer}` is not a registered participant");
    }
    let Some(mapper) = mapper else {
        return "unmeasured: the mapper is unmeasured".into();
    };
    if reviewer == mapper {
        return "not independent: the reviewer is the mapper".into();
    }
    if implementers.contains(reviewer) {
        return "not independent: the reviewer is the implementer".into();
    }
    if implementers.is_empty() || implementers.iter().any(|i| !registered(i)) {
        return "unmeasured: the implementer is not observed as a registered participant".into();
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
    let followed: Vec<&MappingReading> = declared
        .mappings
        .iter()
        .filter(|r| r.followed && r.legacy_id.as_deref() == Some(on))
        .collect();
    let stations: BTreeSet<&str> = followed.iter().map(|r| r.station.as_str()).collect();
    match stations.len() {
        0 => Ok(None),
        1 => Ok(stations.into_iter().next().map(str::to_string)),
        _ => Err(FlowError::InvalidArguments(format!(
            "`{on}` is ambiguous: it names legacy intents mapped to different stations; pass the \
             intent CID or the station address instead:\n{}",
            followed
                .iter()
                .map(|r| format!("  {} → {}", r.legacy_intent, r.station))
                .collect::<Vec<_>>()
                .join("\n")
        ))),
    }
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
    let records = SidecarFlowStore::open(root)?.records()?;
    gap_id_station(root, &records, on)
}
