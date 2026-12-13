//! Station records cross between one steward's devices (design
//! `genesis/docs/superpowers/specs/2026-12-13-station-records-cross-design.md`).
//!
//! A station record (a claim, a fulfilment, a verdict, an appointment or an acceptance) stays a
//! local record. What crosses is a closed-schema envelope of measure `station-record@1` (§3),
//! derived only from immutable inputs: the record's own bytes, the store's earlier records and the
//! store's incarnation record (§5). Envelopes are never local evidence: every local reader reads
//! the ledger through [`local_records`], and only this module reads them.
//!
//! A crossed record binds when its sending device is admitted now, that device's signed serve
//! statement names this checkout's repository agent and lists the record's store, and the record's
//! station is declared here (§6). A bound record only informs (§13): it is counted nowhere, and at
//! most it leaves a station out of the unclaimed count and out of "next".

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use cid::Cid;
use elohim_epr_rea::{
    atom_cid, AgentRef, Commitment, FlowEvent, FlowRecord, FlowStore, Magnitude, ReaVerb,
    SidecarFlowStore,
};
use serde::{Deserialize, Serialize};

use super::stations::{self, intent_for, slot};
use super::{FlowError, FlowResult};

/// The crossing measure (§3).
pub const MEASURE: &str = "station-record@1";
/// Slot 0 of a crossing event.
pub const TAG: &str = "station:record";
/// Slot 0 of a store incarnation record (§5).
pub const INCARNATION_TAG: &str = "store:incarnation";
/// The crossing event's quantity unit.
pub const UNIT: &str = "station-record";
/// The incarnation record's quantity unit.
const INCARNATION_UNIT: &str = "store-incarnation";
/// The five kinds, in the order the shaped policy lists them.
pub const KINDS: [&str; 5] = ["claim", "fulfil", "verdict", "appoint", "accept"];
/// The largest crossing event, as JSON bytes.
pub const MAX_EVENT_BYTES: usize = 2048;
/// The longest `prose:` value, in characters.
pub const MAX_PROSE_CHARS: usize = 400;
/// Where a receiver caches the serve statements it verified (§6).
pub const BINDING_CACHE_REL: &str = ".eprfs/status/crossing-binding.json";
/// The serve statement's version tag.
pub const STATEMENT_VERSION: &str = "serve-statement@1";

const VIA: &str = "via:";
const DECLARED_AT: &str = "declared-at:";

/// Whether `event` is a crossing envelope or a store incarnation record: the one predicate every
/// local reader applies before it interprets a slot (§3).
pub fn is_crossing_envelope(event: &FlowEvent) -> bool {
    let first = event.classified_as.first().map(String::as_str);
    first == Some(TAG)
        || first == Some(INCARNATION_TAG)
        || event
            .classified_as
            .iter()
            .any(|slot| slot == &format!("measure:{MEASURE}"))
}

/// Whether `record` is an envelope (see [`is_crossing_envelope`]).
pub fn is_envelope_record(record: &FlowRecord) -> bool {
    matches!(record, FlowRecord::Event(event) if is_crossing_envelope(event))
}

/// The ledger with every envelope removed: what local readers read (§3).
pub fn local_records(records: Vec<(Cid, FlowRecord)>) -> Vec<(Cid, FlowRecord)> {
    records
        .into_iter()
        .filter(|(_, record)| !is_envelope_record(record))
        .collect()
}

/// Every record of the store at `root`, envelopes removed.
///
/// # Errors
///
/// When the store cannot be opened or read.
pub fn local_records_at(root: &Path) -> FlowResult<Vec<(Cid, FlowRecord)>> {
    Ok(local_records(SidecarFlowStore::open(root)?.records()?))
}

/// Whether an event was folded from another device.
pub fn is_folded(event: &FlowEvent) -> bool {
    event.classified_as.iter().any(|slot| slot.starts_with(VIA))
}

/// The device a folded event came from.
pub fn via(event: &FlowEvent) -> Option<&str> {
    slot(&event.classified_as, VIA)
}

// ---------------------------------------------------------------------------------------------
// The closed schema (§3) and its validator (§4).
// ---------------------------------------------------------------------------------------------

/// The slots a crossing event may carry after slots 0 and 1, by prefix, with whether each is
/// required on every kind.
const SLOTS: [(&str, bool); 12] = [
    ("measure:", true),
    ("reason:", true),
    ("store:", true),
    ("record:", true),
    ("commitment:", true),
    ("prev:", false),
    ("evidence:", false),
    ("verdict:", false),
    ("supersedes:", false),
    ("wording:", false),
    ("address:", false),
    ("prose:", false),
];

/// Check `event` against the closed schema of `station-record@1` (§3). A folded copy carries a
/// `via:` slot its receiver added; it is set aside before the check.
///
/// # Errors
///
/// The first way `event` departs from the schema.
pub fn validate(event: &FlowEvent) -> Result<(), String> {
    let bytes = serde_json::to_vec(event).map_err(|e| e.to_string())?;
    if bytes.len() > MAX_EVENT_BYTES {
        return Err(format!(
            "the event is {} bytes, over {MAX_EVENT_BYTES}",
            bytes.len()
        ));
    }
    if event.action != ReaVerb::Cite {
        return Err("the action is not Cite".into());
    }
    match &event.quantity {
        Magnitude::Count { value, unit } if (*value - 1.0).abs() < f64::EPSILON && unit == UNIT => {
        }
        _ => return Err(format!("the quantity is not Count 1 `{UNIT}`")),
    }
    if event.process.is_some() {
        return Err("the event names a process".into());
    }
    if !event.fulfills.is_empty() || !event.satisfies.is_empty() {
        return Err("the event carries links (`fulfills` or `satisfies`)".into());
    }
    let slots: Vec<&str> = event
        .classified_as
        .iter()
        .map(String::as_str)
        .filter(|slot| !slot.starts_with(VIA))
        .collect();
    let [tag, subject, rest @ ..] = slots.as_slice() else {
        return Err("the event has no tag and subject".into());
    };
    if *tag != TAG {
        return Err(format!("slot 0 is not `{TAG}`"));
    }
    subject
        .parse::<Cid>()
        .map_err(|_| "slot 1 is not a station intent CID".to_string())?;
    let mut seen: BTreeMap<&str, &str> = BTreeMap::new();
    for slot in rest {
        let Some((prefix, value)) = SLOTS
            .iter()
            .find_map(|(prefix, _)| slot.strip_prefix(prefix).map(|value| (*prefix, value)))
        else {
            return Err(format!("slot `{slot}` is not in the schema"));
        };
        if seen.insert(prefix, value).is_some() {
            return Err(format!("slot `{prefix}` appears twice"));
        }
    }
    for (prefix, required) in SLOTS {
        if required && !seen.contains_key(prefix) {
            return Err(format!("slot `{prefix}` is missing"));
        }
    }
    if seen.get("measure:") != Some(&MEASURE) {
        return Err(format!("the measure is not `{MEASURE}`"));
    }
    let kind = seen["reason:"];
    if !KINDS.contains(&kind) {
        return Err(format!("`{kind}` is not a station-record kind"));
    }
    for prefix in [
        "store:",
        "record:",
        "commitment:",
        "prev:",
        "evidence:",
        "supersedes:",
    ] {
        if let Some(value) = seen.get(prefix) {
            value
                .parse::<Cid>()
                .map_err(|_| format!("slot `{prefix}` is not a CID"))?;
        }
    }
    if seen["record:"] != event.resource.to_string() {
        return Err("the resource is not the `record:` CID".into());
    }
    match (kind, seen.get("verdict:")) {
        ("verdict" | "accept", Some(&"approved" | &"changes-requested")) => {}
        ("verdict" | "accept", _) => return Err("a verdict or acceptance needs `verdict:`".into()),
        (_, Some(_)) => return Err(format!("a `{kind}` carries no `verdict:`")),
        (_, None) => {}
    }
    if kind == "claim" {
        if seen["record:"] != seen["commitment:"] {
            return Err("a claim's `record:` and `commitment:` differ".into());
        }
    } else if seen.contains_key("wording:") {
        return Err("only a claim carries `wording:`".into());
    }
    if let Some(prose) = seen.get("prose:") {
        if prose.chars().count() > MAX_PROSE_CHARS {
            return Err(format!("`prose:` is over {MAX_PROSE_CHARS} characters"));
        }
    }
    Ok(())
}

/// The shape registry `epr` builds every crossing allow-list with (§4).
#[cfg(feature = "peer")]
pub fn shape_registry() -> eprfs_peer::ShapeRegistry {
    eprfs_peer::ShapeRegistry::none().with(MEASURE, validate)
}

// ---------------------------------------------------------------------------------------------
// Station records, read from a store's own (unfolded) records.
// ---------------------------------------------------------------------------------------------

/// One station record as its crossing event carries it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StationRecord {
    pub kind: &'static str,
    pub record: Cid,
    pub commitment: Cid,
    pub intent: Cid,
    pub address: String,
    pub evidence: Option<Cid>,
    pub verdict: Option<String>,
    pub supersedes: Option<Cid>,
    pub wording: Option<String>,
    pub prose: Option<String>,
    pub provider: AgentRef,
    pub receiver: AgentRef,
    pub in_scope_of: Cid,
    pub occurred_at: String,
}

/// The station a claim's own bytes name: its slot 1 is an address whose intent it satisfies. Read
/// from the commitment alone, so a later declaration edit cannot change it.
pub fn claim_station(commitment: &Commitment) -> Option<(String, Cid)> {
    let address = commitment.resource_spec.classified_as.get(1)?;
    let (habit, name) = address.rsplit_once('/')?;
    let (intent, _) = intent_for(habit, name).ok()?;
    commitment
        .satisfies
        .contains(&intent)
        .then(|| (address.clone(), intent))
}

/// A running read of a store's station records in ledger order: which commitments are station
/// claims, and the newest fulfilment of each so far.
#[derive(Default)]
struct Reader {
    claims: HashMap<Cid, (String, Cid)>,
    fulfilled: HashMap<Cid, Cid>,
}

impl Reader {
    /// The station record `(cid, record)` is, if it is one, given the records before it.
    fn read(&mut self, cid: &Cid, record: &FlowRecord) -> Option<StationRecord> {
        match record {
            FlowRecord::Commitment(c) => {
                let (address, intent) = claim_station(c)?;
                self.claims.insert(*cid, (address.clone(), intent));
                Some(StationRecord {
                    kind: "claim",
                    record: *cid,
                    commitment: *cid,
                    intent,
                    address,
                    evidence: None,
                    verdict: None,
                    supersedes: cid_slot(&c.resource_spec.classified_as, "supersedes:"),
                    wording: slot(&c.resource_spec.classified_as, stations::WORDING_SLOT)
                        .map(str::to_string),
                    prose: None,
                    provider: c.provider.clone(),
                    receiver: c.receiver.clone(),
                    in_scope_of: c.in_scope_of,
                    occurred_at: c.valid_from.clone().unwrap_or_default(),
                })
            }
            FlowRecord::Event(e) if !is_folded(e) && !is_crossing_envelope(e) => {
                self.read_event(cid, e)
            }
            _ => None,
        }
    }

    fn read_event(&mut self, cid: &Cid, e: &FlowEvent) -> Option<StationRecord> {
        let tag = e.classified_as.first().map(String::as_str);
        let (kind, commitment, evidence) = if e.action == ReaVerb::Produce {
            let commitment = *e.fulfills.iter().find(|c| self.claims.contains_key(c))?;
            self.fulfilled.insert(commitment, *cid);
            ("fulfil", commitment, Some(e.resource))
        } else if e.action == ReaVerb::Cite && self.claims.contains_key(&e.resource) {
            let purpose = slot(&e.classified_as, "purpose:");
            let fulfilment = self.fulfilled.get(&e.resource).copied();
            match (tag, purpose) {
                (Some("run:verdict"), Some("acceptance")) => {
                    ("accept", e.resource, cid_slot(&e.classified_as, "review:"))
                }
                (Some("run:verdict"), None) if slot(&e.classified_as, "verdict:").is_some() => {
                    ("verdict", e.resource, fulfilment)
                }
                (Some("run:ruling"), _) if slot(&e.classified_as, "appoint:").is_some() => {
                    ("appoint", e.resource, fulfilment)
                }
                _ => return None,
            }
        } else {
            return None;
        };
        let (address, intent) = self.claims.get(&commitment)?.clone();
        let verdict = matches!(kind, "verdict" | "accept")
            .then(|| slot(&e.classified_as, "verdict:").map(str::to_string))
            .flatten();
        if matches!(kind, "verdict" | "accept")
            && !matches!(verdict.as_deref(), Some("approved" | "changes-requested"))
        {
            return None;
        }
        let supersedes = (kind == "accept")
            .then(|| cid_slot(&e.classified_as, "supersedes:"))
            .flatten();
        let prose = matches!(kind, "verdict" | "appoint" | "accept")
            .then(|| slot(&e.classified_as, "reason:").map(clip_prose))
            .flatten();
        Some(StationRecord {
            kind,
            record: *cid,
            commitment,
            intent,
            address,
            evidence,
            verdict,
            supersedes,
            wording: None,
            prose,
            provider: e.provider.clone(),
            receiver: e.receiver.clone(),
            in_scope_of: e.in_scope_of,
            occurred_at: e.occurred_at.clone(),
        })
    }
}

fn cid_slot(classified_as: &[String], prefix: &str) -> Option<Cid> {
    slot(classified_as, prefix).and_then(|value| value.parse().ok())
}

fn clip_prose(text: &str) -> String {
    text.chars().take(MAX_PROSE_CHARS).collect()
}

/// The crossing event of `record` in store `store`, after `prev` on its station (§3). Every input
/// is immutable, so the same record always derives the same bytes.
pub fn crossing_event(record: &StationRecord, store: &Cid, prev: Option<&Cid>) -> FlowEvent {
    let build = |prose: Option<&String>| {
        let mut classified_as = vec![
            TAG.to_string(),
            record.intent.to_string(),
            format!("measure:{MEASURE}"),
            format!("reason:{}", record.kind),
            format!("store:{store}"),
            format!("record:{}", record.record),
            format!("commitment:{}", record.commitment),
        ];
        if let Some(prev) = prev {
            classified_as.push(format!("prev:{prev}"));
        }
        if let Some(evidence) = &record.evidence {
            classified_as.push(format!("evidence:{evidence}"));
        }
        if let Some(verdict) = &record.verdict {
            classified_as.push(format!("verdict:{verdict}"));
        }
        if let Some(supersedes) = &record.supersedes {
            classified_as.push(format!("supersedes:{supersedes}"));
        }
        if let Some(wording) = &record.wording {
            classified_as.push(format!("wording:{wording}"));
        }
        classified_as.push(format!("address:{}", record.address));
        if let Some(prose) = prose {
            classified_as.push(format!("prose:{prose}"));
        }
        FlowEvent {
            action: ReaVerb::Cite,
            provider: record.provider.clone(),
            receiver: record.receiver.clone(),
            resource: record.record,
            quantity: Magnitude::Count {
                value: 1.0,
                unit: UNIT.to_string(),
            },
            process: None,
            in_scope_of: record.in_scope_of,
            fulfills: Vec::new(),
            satisfies: Vec::new(),
            occurred_at: record.occurred_at.clone(),
            classified_as,
        }
    };
    let event = build(record.prose.as_ref());
    // Prose is the one slot that can push an event past its bound; past it, the event goes without.
    if serde_json::to_vec(&event).map_or(0, |bytes| bytes.len()) > MAX_EVENT_BYTES {
        return build(None);
    }
    event
}

// ---------------------------------------------------------------------------------------------
// The store incarnation (§5) and the one repair pass (§7).
// ---------------------------------------------------------------------------------------------

/// A store incarnation record: a random 128-bit nonce, the device, its time and the HEAD commit
/// the backfill is judged against.
pub fn incarnation_event(
    device: &str,
    receiver: AgentRef,
    in_scope_of: Cid,
    occurred_at: &str,
    declared_at: &str,
    nonce: [u8; 16],
) -> FlowResult<FlowEvent> {
    let nonce = to_hex(&nonce);
    Ok(FlowEvent {
        action: ReaVerb::Cite,
        provider: AgentRef(device.to_string()),
        receiver,
        resource: atom_cid(&format!("store-incarnation:{nonce}"))?,
        quantity: Magnitude::Count {
            value: 1.0,
            unit: INCARNATION_UNIT.to_string(),
        },
        process: None,
        in_scope_of,
        fulfills: Vec::new(),
        satisfies: Vec::new(),
        occurred_at: occurred_at.to_string(),
        classified_as: vec![
            INCARNATION_TAG.to_string(),
            format!("nonce:{nonce}"),
            format!("device:{device}"),
            format!("{DECLARED_AT}{declared_at}"),
        ],
    })
}

/// The first incarnation record in ledger order, and its index: the store's identity (§5).
pub fn incarnation_of(records: &[(Cid, FlowRecord)]) -> Option<(usize, Cid, String)> {
    records
        .iter()
        .enumerate()
        .find_map(|(at, (cid, record))| match record {
            FlowRecord::Event(e)
                if e.classified_as.first().map(String::as_str) == Some(INCARNATION_TAG)
                    && !is_folded(e) =>
            {
                Some((
                    at,
                    *cid,
                    slot(&e.classified_as, DECLARED_AT)
                        .unwrap_or_default()
                        .to_string(),
                ))
            }
            _ => None,
        })
}

/// What one repair pass found and did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Repair {
    /// The store incarnation, when the store has one (or the pass wrote it).
    pub incarnation: Option<String>,
    /// Whether this pass wrote the incarnation record (and so ran the backfill).
    pub incarnated: bool,
    /// Station records with a crossing event before this pass.
    pub crossed: usize,
    /// Station records owed a crossing event; appended unless the pass only checked.
    pub missing: usize,
    /// Pre-incarnation records in the backfill set.
    pub backfill: usize,
    /// Events appended.
    pub appended: usize,
    /// Station records whose envelope in this store differs from the one derived now.
    pub divergent: usize,
}

/// How a pass may write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Write the incarnation when there is none, then every missing event.
    Write,
    /// Write nothing; count what is missing.
    Check,
}

/// The station addresses declared in the tree of `commit` in `root`'s repository: the stations
/// files and the plan documents the recipe registry at that commit names (§5).
pub type DeclaredAt<'a> = dyn FnMut(&str) -> FlowResult<BTreeSet<String>> + 'a;

/// The one memoized repair pass over the store at `root` (§7). It reads the ledger once inside one
/// store transaction, derives every station record's event from a running `prev:` per station,
/// and appends the missing ones. Records after the incarnation record cross; records before it
/// cross only when the incarnation pass's `declared-at:` commit declares their station.
///
/// # Errors
///
/// When the store cannot be read or written, or the backfill set cannot be read.
pub fn ensure_crossings(
    root: &Path,
    device: &str,
    mode: Mode,
    declared_at: &mut DeclaredAt<'_>,
    nonce: impl FnOnce() -> [u8; 16],
) -> FlowResult<Repair> {
    // A check writes nothing: no log is created, and no coordination lock is taken.
    if mode == Mode::Check && !root.join(".eprfs/status/flows.jsonl").is_file() {
        return Ok(Repair::default());
    }
    let store = SidecarFlowStore::open(root)?;
    let mut tx = match mode {
        Mode::Write => Some(store.transaction()?),
        Mode::Check => None,
    };
    let mut records = match &tx {
        Some(tx) => tx.records()?,
        None => store.records()?,
    };
    let mut repair = Repair::default();
    let mut pending: Vec<FlowRecord> = Vec::new();
    let (at, incarnation, commit) = match incarnation_of(&records) {
        Some(found) => found,
        None if mode == Mode::Check => {
            // No incarnation yet: what the first write would back-fill is not counted here, only
            // that the store has not been incarnated.
            return Ok(repair);
        }
        None => {
            let commit = head_commit(root)?;
            let event = incarnation_event(
                device,
                super::repository_agent(root)?,
                super::repository_scope(root)?,
                &chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
                &commit,
                nonce(),
            )?;
            let record = FlowRecord::Event(event);
            let cid = record.cid()?;
            if let Some(tx) = tx.as_mut() {
                tx.append_batch(vec![record.clone()])?;
            }
            records.push((cid, record));
            repair.incarnated = true;
            (records.len() - 1, cid, commit)
        }
    };
    repair.incarnation = Some(incarnation.to_string());
    // This store's own envelopes, by the record they carry.
    let mut existing: HashMap<Cid, Cid> = HashMap::new();
    for (cid, record) in &records {
        if let FlowRecord::Event(e) = record {
            if !is_folded(e)
                && e.classified_as.first().map(String::as_str) == Some(TAG)
                && slot(&e.classified_as, "store:") == Some(incarnation.to_string().as_str())
            {
                if let Some(carried) = cid_slot(&e.classified_as, "record:") {
                    existing.entry(carried).or_insert(*cid);
                }
            }
        }
    }
    let mut declared: Option<BTreeSet<String>> = None;
    let mut reader = Reader::default();
    let mut prev: HashMap<Cid, Cid> = HashMap::new();
    for (index, (cid, record)) in records.iter().enumerate() {
        let Some(station) = reader.read(cid, record) else {
            continue;
        };
        if index < at {
            if declared.is_none() {
                declared = Some(declared_at(&commit)?);
            }
            if !declared
                .as_ref()
                .is_some_and(|set| set.contains(&station.address))
            {
                continue;
            }
            repair.backfill += 1;
        }
        let event = crossing_event(&station, &incarnation, prev.get(&station.intent));
        let envelope = FlowRecord::Event(event);
        let envelope_cid = envelope.cid()?;
        match existing.get(&station.record) {
            Some(found) if *found == envelope_cid => repair.crossed += 1,
            Some(_) => repair.divergent += 1,
            None => {
                repair.missing += 1;
                if mode == Mode::Write {
                    pending.push(envelope);
                }
            }
        }
        prev.insert(station.intent, envelope_cid);
    }
    if let (false, Some(tx)) = (pending.is_empty(), tx.as_mut()) {
        repair.appended = pending.len();
        tx.append_batch(pending)?;
    }
    Ok(repair)
}

/// Whether the store at `root` holds any crossing event of its own.
pub fn has_crossings(records: &[(Cid, FlowRecord)]) -> bool {
    records.iter().any(|(_, record)| {
        matches!(record, FlowRecord::Event(e)
            if !is_folded(e) && e.classified_as.first().map(String::as_str) == Some(TAG))
    })
}

fn head_commit(root: &Path) -> FlowResult<String> {
    let output =
        crate::process::build_command("git", &["rev-parse", "HEAD"], root, &[]).output()?;
    if !output.status.success() {
        return Err(FlowError::Unavailable(
            "the checkout's HEAD commit, which a store incarnation records".into(),
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// The station addresses declared in `commit`'s tree in `root`'s repository: every
/// `<habit>.stations.md` under an `.epr-meta` directory, parsed by its own parser, and every plan
/// document the recipe registry at that commit names, read by the plan walk (§5).
///
/// # Errors
///
/// When the commit's tree cannot be listed or read.
pub fn declared_at_commit(root: &Path, commit: &str) -> FlowResult<BTreeSet<String>> {
    let listing = crate::process::build_command(
        "git",
        &["ls-tree", "-r", "-z", "--full-tree", commit],
        root,
        &[],
    )
    .output()?;
    if !listing.status.success() {
        return Err(FlowError::Unavailable(format!(
            "the tree of {commit}, which the backfill is judged against"
        )));
    }
    let patterns: Vec<glob::Pattern> =
        super::habits::cat_file_batch(root, &[format!("{commit}:.claude/epr-meta/recipes.yaml")])?
            .into_iter()
            .next()
            .flatten()
            .and_then(|text| serde_yaml::from_str::<super::registry::Registry>(&text).ok())
            .map(|registry| {
                stations::station_patterns(&registry)
                    .iter()
                    .filter_map(|p| glob::Pattern::new(p).ok())
                    .collect()
            })
            .unwrap_or_default();
    let options = glob::MatchOptions {
        case_sensitive: true,
        require_literal_separator: true,
        require_literal_leading_dot: false,
    };
    let mut files: Vec<(String, String)> = Vec::new();
    let mut documents: Vec<(String, String)> = Vec::new();
    for entry in listing.stdout.split(|b| *b == 0) {
        let Ok(entry) = std::str::from_utf8(entry) else {
            continue;
        };
        let Some((meta, path)) = entry.split_once('\t') else {
            continue;
        };
        let mut meta = meta.split(' ');
        let (Some("blob"), Some(oid)) = (meta.nth(1), meta.next()) else {
            continue;
        };
        if path.ends_with(super::stations_file::FILE_SUFFIX) && path.contains(".epr-meta/") {
            files.push((path.to_string(), oid.to_string()));
        } else if patterns.iter().any(|p| p.matches_with(path, options)) {
            documents.push((path.to_string(), oid.to_string()));
        }
    }
    let mut addresses = BTreeSet::new();
    let texts = super::habits::cat_file_batch(
        root,
        &files.iter().map(|(_, oid)| oid.clone()).collect::<Vec<_>>(),
    )?;
    for ((path, _), text) in files.iter().zip(texts) {
        let name = path.rsplit('/').next().unwrap_or(path);
        let (Some(habit), Some(text)) = (super::stations_file::habit_of_file_name(name), text)
        else {
            continue;
        };
        if let Ok(file) = super::stations_file::parse(habit, &text) {
            for station in &file.stations {
                addresses.insert(stations::address(&file.habit, &station.name));
            }
        }
    }
    let texts = super::habits::cat_file_batch(
        root,
        &documents
            .iter()
            .map(|(_, oid)| oid.clone())
            .collect::<Vec<_>>(),
    )?;
    let captured: Vec<(String, String)> = documents
        .into_iter()
        .zip(texts)
        .filter_map(|((path, _), text)| text.map(|text| (path, text)))
        .collect();
    let declared = stations::declared_captured(&captured, &mut |_| Ok(()));
    addresses.extend(declared.stations.into_iter().map(|s| s.address));
    Ok(addresses)
}

// ---------------------------------------------------------------------------------------------
// Authority over the served store (§7).
// ---------------------------------------------------------------------------------------------

/// Whether a command at `root` holds authority over the served store: this device's peer
/// recorded a store, its canonical root is `root`, `root` is not a linked worktree, and its log
/// exists. Unlike `intend::served_store_guard`, no recorded store refuses (§7).
///
/// # Errors
///
/// [`FlowError::Unavailable`] naming the checkout that holds the authority, or why none does.
#[cfg(feature = "peer")]
pub fn served_store_authority(root: &Path) -> FlowResult<()> {
    let dir = crate::peer::peer_dir().map_err(|error| {
        FlowError::Unavailable(format!("this device's peer directory: {error}"))
    })?;
    served_store_authority_in(&dir, root)
}

/// [`served_store_authority`] against the head table in `dir`.
///
/// # Errors
///
/// As [`served_store_authority`].
#[cfg(feature = "peer")]
pub fn served_store_authority_in(dir: &Path, root: &Path) -> FlowResult<()> {
    let table = eprfs_peer::HeadTable::load(dir).map_err(|error| {
        FlowError::Unavailable(format!(
            "the head table in {} is unreadable ({error}); restart `epr peer serve`",
            dir.display()
        ))
    })?;
    let Some(served) = table.store else {
        return Err(FlowError::Unavailable(
            "this device's peer has recorded no served store; start `epr peer serve` on the \
             checkout whose station records should cross"
                .into(),
        ));
    };
    let requested = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let served_root = std::fs::canonicalize(&served.root).unwrap_or(served.root);
    if requested != served_root {
        return Err(FlowError::Unavailable(format!(
            "this device's peer serves the store at {}; station records in {} do not cross — \
             run the command with --root {}",
            served_root.display(),
            requested.display(),
            served_root.display()
        )));
    }
    if requested.join(".git").is_file() {
        return Err(FlowError::Unavailable(format!(
            "{} is a linked worktree; only the main checkout's store crosses",
            requested.display()
        )));
    }
    if !served.log.is_file() {
        return Err(FlowError::Unavailable(format!(
            "the served store's log `{}` is missing; restart `epr peer serve`",
            served.log.display()
        )));
    }
    Ok(())
}

/// Run the repair pass for the store at `root` when this command holds authority over it, after a
/// station verb. Silent without authority; a failure is a warning, never the verb's failure.
pub fn after_verb(root: &Path) {
    #[cfg(feature = "peer")]
    {
        if served_store_authority(root).is_err() {
            return;
        }
        let device = match crate::device_key::DeviceKey::open() {
            Ok(key) => key.did_key(),
            Err(_) => return,
        };
        if let Err(error) = repair_at(root, &device, Mode::Write) {
            eprintln!("warning: station records were not crossed: {error}");
        }
    }
    #[cfg(not(feature = "peer"))]
    let _ = root;
}

/// [`ensure_crossings`] with the commit-tree declaration reader and a random nonce.
///
/// # Errors
///
/// As [`ensure_crossings`].
pub fn repair_at(root: &Path, device: &str, mode: Mode) -> FlowResult<Repair> {
    let owned = root.to_path_buf();
    ensure_crossings(
        root,
        device,
        mode,
        &mut |commit| declared_at_commit(&owned, commit),
        random_nonce,
    )
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn from_hex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(text.get(at..at + 2)?, 16).ok())
        .collect()
}

fn random_nonce() -> [u8; 16] {
    let mut nonce = [0u8; 16];
    rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut nonce);
    nonce
}

// ---------------------------------------------------------------------------------------------
// The serve statement and the binding cache (§6).
// ---------------------------------------------------------------------------------------------

/// What `epr peer serve` signs with the device key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Statement {
    pub version: String,
    pub device: String,
    pub chain_root: String,
    pub repository: String,
    pub stores: Vec<String>,
}

/// A statement and its device-key signature: the bytes at `channel/binding`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SignedStatement {
    pub statement: Statement,
    /// Hex Ed25519 signature over the statement's JSON bytes.
    pub signature: String,
}

impl Statement {
    /// The bytes signed: the statement's JSON, its fields in declaration order.
    pub fn signed_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(self).unwrap_or_default()
    }

    /// Sign with `sign`, the device key's signer.
    pub fn sign(self, sign: impl Fn(&[u8]) -> Vec<u8>) -> SignedStatement {
        let signature = to_hex(&sign(&self.signed_bytes()));
        SignedStatement {
            statement: self,
            signature,
        }
    }
}

impl SignedStatement {
    /// The bytes placed at `channel/binding`.
    pub fn to_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(self).unwrap_or_default()
    }

    /// Parse and verify `bytes` as a statement signed by `device`.
    ///
    /// # Errors
    ///
    /// When the bytes do not parse, name another device, or the signature does not verify.
    pub fn verified(bytes: &[u8], device: &str) -> Result<SignedStatement, String> {
        let signed: SignedStatement =
            serde_json::from_slice(bytes).map_err(|e| format!("does not parse: {e}"))?;
        if signed.statement.version != STATEMENT_VERSION {
            return Err(format!("is not `{STATEMENT_VERSION}`"));
        }
        if signed.statement.device != device {
            return Err("names another device".into());
        }
        let signature = from_hex(&signed.signature).ok_or("signature is not hex")?;
        if !crate::device_key::verify(device, &signed.statement.signed_bytes(), &signature) {
            return Err("signature does not verify under the device key".into());
        }
        Ok(signed)
    }
}

/// One cached statement, with the accepted head it was read from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CachedStatement {
    pub seq: u64,
    pub root: String,
    pub statement: SignedStatement,
}

/// `.eprfs/status/crossing-binding.json`: each sending device's newest verified statement.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BindingCache {
    /// The roster the daemon admitted devices from, so a reader re-checks admission against it.
    #[serde(default)]
    pub roster: Option<PathBuf>,
    #[serde(default)]
    pub chain_root: Option<String>,
    #[serde(default)]
    pub devices: BTreeMap<String, CachedStatement>,
}

impl BindingCache {
    /// The cache at `root`, empty when absent or unreadable (nothing binds).
    pub fn load(root: &Path) -> BindingCache {
        std::fs::read(root.join(BINDING_CACHE_REL))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    /// Write the cache at `root` by a rename, so a reader never sees half of it.
    ///
    /// # Errors
    ///
    /// When the file cannot be written.
    pub fn save(&self, root: &Path) -> FlowResult<()> {
        let path = root.join(BINDING_CACHE_REL);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let staged = path.with_extension("json.tmp");
        std::fs::write(&staged, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(staged, path)?;
        Ok(())
    }
}

/// Take a statement read from `device`'s accepted head `(seq, root_cid)` into the cache at
/// `root`: only when it verifies under `device` and `seq` is above the cached one (§6). Whether
/// the cache changed.
///
/// # Errors
///
/// When the statement does not verify, or the cache cannot be written.
pub fn cache_statement(
    root: &Path,
    device: &str,
    seq: u64,
    root_cid: &str,
    bytes: &[u8],
    admission: Option<(&Path, &str)>,
) -> FlowResult<bool> {
    let statement = SignedStatement::verified(bytes, device)
        .map_err(|why| FlowError::InvalidArguments(format!("the serve statement {why}")))?;
    let mut cache = BindingCache::load(root);
    if cache
        .devices
        .get(device)
        .is_some_and(|held| held.seq >= seq)
    {
        return Ok(false);
    }
    if let Some((roster, chain_root)) = admission {
        cache.roster = Some(roster.to_path_buf());
        cache.chain_root = Some(chain_root.to_string());
    }
    cache.devices.insert(
        device.to_string(),
        CachedStatement {
            seq,
            root: root_cid.to_string(),
            statement,
        },
    );
    cache.save(root)?;
    Ok(true)
}

/// Which devices are admitted now: the check a consequential read makes once (§6, check 1).
pub trait AdmittedNow {
    fn admitted(&self, device: &str) -> bool;
}

impl<F: Fn(&str) -> bool> AdmittedNow for F {
    fn admitted(&self, device: &str) -> bool {
        self(device)
    }
}

/// The admission set as it stands now, read from the roster the cache names; with no roster
/// nothing is admitted.
#[cfg(feature = "peer")]
pub fn admission_now(cache: &BindingCache) -> Box<dyn Fn(&str) -> bool> {
    let (Some(roster), Some(chain_root)) = (&cache.roster, &cache.chain_root) else {
        return Box::new(|_| false);
    };
    match eprfs_peer::roster_rows_from_file(roster) {
        Ok(rows) => {
            let admission =
                eprfs_peer::Admission::from_roster(&rows, chain_root, &crate::peer::verifier());
            Box::new(move |device| admission.admits_device(device))
        }
        Err(_) => Box::new(|_| false),
    }
}

/// [`admission_now`] without the peer stack: nothing is admitted, so nothing binds.
#[cfg(not(feature = "peer"))]
pub fn admission_now(_cache: &BindingCache) -> Box<dyn Fn(&str) -> bool> {
    Box::new(|_| false)
}

// ---------------------------------------------------------------------------------------------
// Readings (§5, §8).
// ---------------------------------------------------------------------------------------------

/// One crossed envelope as a receiver reads it.
#[derive(Debug, Clone)]
struct Crossed {
    cid: Cid,
    device: String,
    store: Cid,
    intent: Cid,
    kind: String,
    record: Cid,
    commitment: Cid,
    prev: Option<Cid>,
    verdict: Option<String>,
    supersedes: Option<Cid>,
}

impl Crossed {
    /// The envelope as its origin wrote it: a fold appends a `via:` slot, which moves the CID,
    /// while `prev:` names the origin's CID.
    fn from(e: &FlowEvent) -> Option<Crossed> {
        let device = via(e)?.to_string();
        validate(e).ok()?;
        let mut origin = e.clone();
        origin.classified_as.retain(|slot| !slot.starts_with(VIA));
        let cid = FlowRecord::Event(origin).cid().ok()?;
        let s = &e.classified_as;
        Some(Crossed {
            cid,
            device,
            store: cid_slot(s, "store:")?,
            intent: s.get(1)?.parse().ok()?,
            kind: slot(s, "reason:")?.to_string(),
            record: cid_slot(s, "record:")?,
            commitment: cid_slot(s, "commitment:")?,
            prev: cid_slot(s, "prev:"),
            verdict: slot(s, "verdict:").map(str::to_string),
            supersedes: cid_slot(s, "supersedes:"),
        })
    }
}

/// How a crossed station reads on this device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CrossedReading {
    /// The station address as declared here, else as the envelope labels it.
    pub address: String,
    pub device: String,
    /// The lines this station reads, in the order §8 lists them.
    pub lines: Vec<String>,
    /// Bound, current and with a standing claim: the station is not actionable here (§8).
    pub claimed: bool,
    /// Whether the chain is bound (§6); an unbound chain only informs.
    pub bound: bool,
}

/// Every crossed station reading for the ledger `records` of the checkout at `root`.
pub fn readings(
    root: &Path,
    records: &[(Cid, FlowRecord)],
    declared: &stations::Declared,
) -> Vec<CrossedReading> {
    let cache = BindingCache::load(root);
    let admitted = admission_now(&cache);
    let repository = super::repository_agent(root).map(|a| a.0).ok();
    let addresses: BTreeSet<String> = declared
        .stations
        .iter()
        .map(|s| s.address.clone())
        .collect();
    readings_with(
        records,
        &addresses,
        &cache,
        &*admitted,
        repository.as_deref(),
    )
}

/// Whether a bound crossed standing claim covers `address` in the checkout at `root`, and the
/// device that holds it.
pub fn claimed_elsewhere_at(root: &Path, address: &str) -> Option<String> {
    let records = SidecarFlowStore::open(root).ok()?.records().ok()?;
    let declared = stations::declared(root);
    claimed_elsewhere(&readings(root, &records, &declared)).remove(address)
}

/// [`readings`] with the binding inputs named.
pub fn readings_with(
    records: &[(Cid, FlowRecord)],
    declared: &BTreeSet<String>,
    cache: &BindingCache,
    admitted: &dyn Fn(&str) -> bool,
    repository: Option<&str>,
) -> Vec<CrossedReading> {
    let mut chains: BTreeMap<(String, Cid, Cid), Vec<Crossed>> = BTreeMap::new();
    let mut labels: HashMap<Cid, String> = HashMap::new();
    for (_, record) in records {
        let FlowRecord::Event(e) = record else {
            continue;
        };
        if e.classified_as.first().map(String::as_str) != Some(TAG) {
            continue;
        }
        let Some(crossed) = Crossed::from(e) else {
            continue;
        };
        if let Some(address) = slot(&e.classified_as, "address:") {
            labels
                .entry(crossed.intent)
                .or_insert_with(|| address.to_string());
        }
        let key = (crossed.device.clone(), crossed.store, crossed.intent);
        let chain = chains.entry(key).or_default();
        // The join is on `record:` after `via:` is removed: a re-served copy is the same record.
        if !chain.iter().any(|held| held.cid == crossed.cid) {
            chain.push(crossed);
        }
    }
    let declared_here: HashMap<Cid, String> = declared
        .iter()
        .filter_map(|address| {
            let (habit, name) = address.rsplit_once('/')?;
            intent_for(habit, name)
                .ok()
                .map(|(cid, _)| (cid, address.clone()))
        })
        .collect();
    let mut out = Vec::new();
    for ((device, store, intent), chain) in chains {
        let label = short_device(&device);
        let here = declared_here.get(&intent);
        let address = here
            .cloned()
            .or_else(|| labels.get(&intent).cloned())
            .unwrap_or_else(|| intent.to_string());
        let bound = binding_of(&device, &store, cache, admitted, repository);
        let mut reading = CrossedReading {
            address,
            device: device.clone(),
            lines: Vec::new(),
            claimed: false,
            bound: false,
        };
        if let Err(why) = bound {
            reading.lines.push(format!("crossed, not bound ({why})"));
            out.push(reading);
            continue;
        }
        if here.is_none() {
            reading
                .lines
                .push(format!("not declared here (from {label})"));
            out.push(reading);
            continue;
        }
        match prefix(&chain) {
            Err(()) => reading.lines.push(format!("contested on {label}")),
            Ok((prefix, pending)) => {
                reading.bound = true;
                let state = replay(&prefix);
                reading.claimed = state.claimed;
                reading.lines.extend(state.lines(&label));
                if pending > 0 {
                    reading
                        .lines
                        .push(format!("pending from {label}: {pending}"));
                }
            }
        }
        out.push(reading);
    }
    out
}

/// Checks 1 to 3 of §6: the device is admitted now, its cached statement names this repository
/// agent, and it lists the store.
fn binding_of(
    device: &str,
    store: &Cid,
    cache: &BindingCache,
    admitted: &dyn Fn(&str) -> bool,
    repository: Option<&str>,
) -> Result<(), &'static str> {
    if !admitted(device) {
        return Err("its device is not admitted now");
    }
    let Some(cached) = cache.devices.get(device) else {
        return Err("no serve statement from its device");
    };
    let statement = SignedStatement::verified(&cached.statement.to_bytes(), device)
        .map_err(|_| "its device's statement does not verify")?;
    if Some(statement.statement.repository.as_str()) != repository {
        return Err("its device's statement names another repository");
    }
    if !statement
        .statement
        .stores
        .iter()
        .any(|listed| listed == &store.to_string())
    {
        return Err("its store is not in its device's statement");
    }
    Ok(())
}

/// The longest gap-free prefix of a chain from its single root, and how many events lie past it;
/// `Err` when the chain is contested (§5).
fn prefix(chain: &[Crossed]) -> Result<(Vec<Crossed>, usize), ()> {
    let roots: Vec<&Crossed> = chain.iter().filter(|c| c.prev.is_none()).collect();
    let mut by_prev: HashMap<Cid, Vec<&Crossed>> = HashMap::new();
    let mut by_record: HashMap<Cid, HashSet<Cid>> = HashMap::new();
    for crossed in chain {
        if let Some(prev) = crossed.prev {
            by_prev.entry(prev).or_default().push(crossed);
        }
        by_record
            .entry(crossed.record)
            .or_default()
            .insert(crossed.cid);
    }
    if roots.len() > 1
        || by_prev.values().any(|next| next.len() > 1)
        || by_record.values().any(|events| events.len() > 1)
    {
        return Err(());
    }
    let mut out = Vec::new();
    let mut at = roots.first().copied();
    while let Some(crossed) = at {
        out.push(crossed.clone());
        at = by_prev
            .get(&crossed.cid)
            .and_then(|next| next.first().copied());
    }
    let pending = chain.len() - out.len();
    Ok((out, pending))
}

/// The origin's current state over a prefix, replayed by the first slice's §6 rules.
#[derive(Debug, Default)]
struct State {
    claimed: bool,
    fulfilled: bool,
    verdicts: Vec<String>,
    appointed: bool,
    acceptance: Option<String>,
    history: usize,
    unjoined: usize,
}

impl State {
    fn lines(&self, device: &str) -> Vec<String> {
        let mut lines = Vec::new();
        if self.claimed {
            lines.push(format!("claimed on {device}"));
        }
        if self.fulfilled {
            lines.push(format!("fulfilled on {device}"));
        }
        for verdict in &self.verdicts {
            lines.push(format!("reviewed on {device}: {verdict}"));
        }
        if self.appointed {
            lines.push(format!("appointed on {device}"));
        }
        match self.acceptance.as_deref() {
            Some("approved") => lines.push(format!("accepted on {device}")),
            Some(_) => lines.push(format!("acceptance refused on {device}: changes requested")),
            None => {}
        }
        if self.history > 0 {
            lines.push(format!(
                "history on {device}: {} superseded acceptance(s)",
                self.history
            ));
        }
        if self.unjoined > 0 {
            lines.push(format!(
                "unjoined from {device}: {} record(s) on a claim that did not cross",
                self.unjoined
            ));
        }
        lines
    }
}

fn replay(prefix: &[Crossed]) -> State {
    let superseded: HashSet<Cid> = prefix.iter().filter_map(|c| c.supersedes).collect();
    let claims: HashSet<Cid> = prefix
        .iter()
        .filter(|c| c.kind == "claim")
        .map(|c| c.commitment)
        .collect();
    // The newest commitment decides; a claim a later `supersedes:` names is history.
    let current = prefix
        .iter()
        .rev()
        .find(|c| c.kind == "claim" && !superseded.contains(&c.record))
        .map(|c| c.commitment);
    let mut state = State::default();
    let mut accepts: Vec<&Crossed> = Vec::new();
    for crossed in prefix {
        if crossed.kind == "claim" {
            continue;
        }
        if !claims.contains(&crossed.commitment) {
            state.unjoined += 1;
            continue;
        }
        if Some(crossed.commitment) != current {
            continue;
        }
        match crossed.kind.as_str() {
            "fulfil" => state.fulfilled = true,
            "verdict" => state
                .verdicts
                .push(crossed.verdict.clone().unwrap_or_default()),
            "appoint" => state.appointed = true,
            "accept" => accepts.push(crossed),
            _ => {}
        }
    }
    let newest = accepts
        .iter()
        .rev()
        .find(|a| !superseded.contains(&a.record));
    state.acceptance = newest.and_then(|a| a.verdict.clone());
    state.history = accepts.len().saturating_sub(usize::from(newest.is_some()));
    // A standing claim: current, and no fulfilment discharged it yet.
    state.claimed = current.is_some() && !state.fulfilled;
    state
}

/// The roster's label is not read here; a device reads as its short did:key.
pub fn short_device(device: &str) -> String {
    let key = device.strip_prefix("did:key:").unwrap_or(device);
    if key.len() > 12 {
        format!("{}…{}", &key[..8], &key[key.len() - 4..])
    } else {
        key.to_string()
    }
}

/// The station addresses a bound crossed standing claim covers, with the device that holds each.
pub fn claimed_elsewhere(readings: &[CrossedReading]) -> BTreeMap<String, String> {
    readings
        .iter()
        .filter(|r| r.bound && r.claimed)
        .map(|r| (r.address.clone(), short_device(&r.device)))
        .collect()
}

#[cfg(test)]
mod tests;
