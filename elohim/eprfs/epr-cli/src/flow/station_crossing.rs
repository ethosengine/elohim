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
//! station is declared here (§6).
//! Fresh complete claims affect suggestions only. A local claim and edits remain available.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use cid::Cid;
use elohim_epr_rea::{
    atom_cid, AgentRef, Commitment, FlowEvent, FlowRecord, FlowStore, Magnitude, ReaVerb,
};
use serde::{Deserialize, Serialize};

use super::stations::{self, intent_for, slot};
use super::{FlowError, FlowResult};

pub mod household;

pub(super) mod posting;

/// The crossing measure (§3).
pub const MEASURE: &str = "station-record@1";
/// The attributed crossing measure (§13 as ruled again on 2026-12-21): a verdict, an appointment
/// or an acceptance that one device's seat recorded across devices, carrying who recorded it, in
/// which session, under which independence criterion. Every record `station-record@1` carried
/// keeps its bytes: only a record whose note states an `independence:` criterion crosses as @2.
pub const MEASURE_V2: &str = "station-record@2";
/// The three kinds the attributed measure carries.
pub const KINDS_V2: [&str; 3] = ["verdict", "appoint", "accept"];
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
        || event.classified_as.iter().any(|slot| {
            slot == &format!("measure:{MEASURE}")
                || slot == &format!("measure:{MEASURE_V2}")
                || slot == "measure:feedback-claim@1"
                || slot == "measure:meaning@1"
        })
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
    Ok(super::ledger_view::LocalFlowStore::open(root)?.records()?)
}

/// Whether an event was folded from another device.
pub fn is_folded(event: &FlowEvent) -> bool {
    via(event).is_some()
}

/// The device a folded event came from.
pub fn via(event: &FlowEvent) -> Option<&str> {
    super::via_device(event)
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

/// The attribution slots `station-record@2` adds to [`SLOTS`], with whether each is required on
/// every @2 kind. Which of the optional ones a kind carries is checked by kind.
const SLOTS_V2: [(&str, bool); 11] = [
    ("actor-claim:", true),
    ("session:", true),
    ("independence:", true),
    ("appoint:", false),
    ("appointment:", false),
    ("fulfillment:", false),
    ("review:", false),
    ("report-path:", false),
    ("report-cid:", false),
    ("scope-cid:", false),
    ("steward:", false),
];

/// The note slot a seat's verdict or appointment on another device's commitment is recorded with:
/// the home device's current fulfilment it judged, fixed when the note is written from the bound,
/// chain-ordered prefix of that device's crossed records. It crosses as the envelope's
/// `evidence:`; the note keeps it, so every later repair derives the same pin.
pub const JUDGED_SLOT: &str = "judged:";

/// The @2 slots only an acceptance carries, all required on it.
const ACCEPT_SLOTS: [&str; 6] = [
    "appointment:",
    "fulfillment:",
    "review:",
    "report-path:",
    "report-cid:",
    "scope-cid:",
];

/// Check `event` against the closed schema of `station-record@1`, or of `station-record@2` when
/// its measure says so (§3). A folded copy carries a `via:` slot its receiver added; it is set
/// aside before the check.
///
/// # Errors
///
/// The first way `event` departs from the schema.
pub fn validate(event: &FlowEvent) -> Result<(), String> {
    // The bound is on the origin's bytes: a receiver's `via:` is not counted (review of
    // 592cddbc25, finding 10), so what passed the wire still reads after it folds.
    let mut origin = event.clone();
    origin.classified_as.retain(|slot| !slot.starts_with(VIA));
    let bytes = serde_json::to_vec(&origin).map_err(|e| e.to_string())?;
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
    let attributed = rest
        .iter()
        .any(|slot| *slot == format!("measure:{MEASURE_V2}"));
    let schema: Vec<(&str, bool)> = if attributed {
        SLOTS.iter().chain(SLOTS_V2.iter()).copied().collect()
    } else {
        SLOTS.to_vec()
    };
    let mut seen: BTreeMap<&str, &str> = BTreeMap::new();
    for slot in rest {
        let Some((prefix, value)) = schema
            .iter()
            .find_map(|(prefix, _)| slot.strip_prefix(prefix).map(|value| (*prefix, value)))
        else {
            return Err(format!("slot `{slot}` is not in the schema"));
        };
        if seen.insert(prefix, value).is_some() {
            return Err(format!("slot `{prefix}` appears twice"));
        }
    }
    for (prefix, required) in &schema {
        if *required && !seen.contains_key(prefix) {
            return Err(format!("slot `{prefix}` is missing"));
        }
    }
    let measure = if attributed { MEASURE_V2 } else { MEASURE };
    if seen.get("measure:") != Some(&measure) {
        return Err(format!("the measure is not `{measure}`"));
    }
    let kind = seen["reason:"];
    if !KINDS.contains(&kind) {
        return Err(format!("`{kind}` is not a station-record kind"));
    }
    if attributed {
        validate_attribution(kind, &seen)?;
    }
    for prefix in [
        "store:",
        "record:",
        "commitment:",
        "prev:",
        "evidence:",
        "supersedes:",
        "actor-claim:",
        "appoint:",
        "appointment:",
        "fulfillment:",
        "review:",
        "report-cid:",
        "scope-cid:",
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

/// The by-kind rules of `station-record@2`: only a verdict, an appointment or an acceptance is
/// attributed; an appointment names whom it appoints; an acceptance carries every link the home
/// device replays; nothing carries a slot its kind does not use; no attribution value is empty.
fn validate_attribution(kind: &str, seen: &BTreeMap<&str, &str>) -> Result<(), String> {
    if !KINDS_V2.contains(&kind) {
        return Err(format!("a `{kind}` is never attributed ({MEASURE_V2})"));
    }
    for (prefix, _) in SLOTS_V2 {
        if seen
            .get(prefix)
            .is_some_and(|value| value.trim().is_empty())
        {
            return Err(format!("slot `{prefix}` is empty"));
        }
    }
    match (kind, seen.contains_key("appoint:")) {
        ("appoint", false) => return Err("an appointment needs `appoint:`".into()),
        ("verdict" | "accept", true) => return Err(format!("a `{kind}` carries no `appoint:`")),
        _ => {}
    }
    for prefix in ACCEPT_SLOTS {
        match (kind == "accept", seen.contains_key(prefix)) {
            (true, false) => return Err(format!("an acceptance needs `{prefix}`")),
            (false, true) => return Err(format!("a `{kind}` carries no `{prefix}`")),
            _ => {}
        }
    }
    Ok(())
}

/// The shape registry `epr` builds every crossing allow-list with (§4).
#[cfg(feature = "peer")]
pub fn shape_registry() -> eprfs_peer::ShapeRegistry {
    let registry = eprfs_peer::ShapeRegistry::none()
        .with("meaning@1", super::meaning::crossing::validate)
        .with(MEASURE, validate)
        .with(MEASURE_V2, validate);
    #[cfg(feature = "feedback-readings")]
    let registry = registry.with("feedback-claim@1", crate::feedback::summary::validate);
    registry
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
    /// The `station-record@2` attribution slots, whole (`actor-claim:<cid>`, …), in the order
    /// [`SLOTS_V2`] lists them. Empty for every record that crosses as `station-record@1`.
    pub attribution: Vec<String>,
}

/// The attribution a note carries for `station-record@2`: present only when the note states an
/// `independence:` criterion (a seat acting across devices wrote it), and then every slot of
/// [`SLOTS_V2`] the note holds, in that order. `None` when the note states no criterion, or states
/// one without the claim and session it must name (such a note never crosses attributed).
fn attribution_of(classified_as: &[String]) -> Option<Vec<String>> {
    slot(classified_as, "independence:")?;
    let slots: Vec<String> = SLOTS_V2
        .iter()
        .filter_map(|(prefix, _)| slot(classified_as, prefix).map(|v| format!("{prefix}{v}")))
        .collect();
    let has = |prefix: &str| slots.iter().any(|s| s.starts_with(prefix));
    (has("actor-claim:") && has("session:")).then_some(slots)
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
pub(super) struct Reader {
    claims: HashMap<Cid, (String, Cid)>,
    fulfilled: HashMap<Cid, Cid>,
    /// Claims another device's store crossed here, by commitment: the station each names, as its
    /// envelope labels it. Read from folded envelopes earlier in this store, so a seat's verdict,
    /// appointment or acceptance on one crosses back attributed; never local evidence.
    crossed: HashMap<Cid, (String, Cid)>,
}

impl Reader {
    /// The station record `(cid, record)` is, if it is one, given the records before it.
    pub(super) fn read(&mut self, cid: &Cid, record: &FlowRecord) -> Option<StationRecord> {
        if let FlowRecord::Event(e) = record {
            if is_folded(e) && e.classified_as.first().map(String::as_str) == Some(TAG) {
                self.learn_crossed(e);
                return None;
            }
        }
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
                    attribution: Vec::new(),
                })
            }
            FlowRecord::Event(e) if !is_folded(e) && !is_crossing_envelope(e) => {
                self.read_event(cid, e)
            }
            _ => None,
        }
    }

    /// Note a claim another device's store crossed here (its first copy wins; copies of one
    /// origin envelope carry the same station).
    fn learn_crossed(&mut self, e: &FlowEvent) {
        let s = &e.classified_as;
        if slot(s, "reason:") != Some("claim") || validate(e).is_err() {
            return;
        }
        let (Some(commitment), Some(intent), Some(address)) = (
            cid_slot(s, "commitment:"),
            s.get(1).and_then(|v| v.parse::<Cid>().ok()),
            slot(s, "address:"),
        ) else {
            return;
        };
        self.crossed
            .entry(commitment)
            .or_insert_with(|| (address.to_string(), intent));
    }

    fn read_event(&mut self, cid: &Cid, e: &FlowEvent) -> Option<StationRecord> {
        let tag = e.classified_as.first().map(String::as_str);
        // A note that states an independence criterion is a seat's act across devices: it crosses
        // attributed (`station-record@2`), on a claim of this store or on one crossed here.
        let attribution = (e.action == ReaVerb::Cite)
            .then(|| attribution_of(&e.classified_as))
            .flatten();
        if attribution.is_none()
            && e.action == ReaVerb::Cite
            && slot(&e.classified_as, "independence:").is_some()
        {
            return None;
        }
        let foreign = e.action == ReaVerb::Cite
            && !self.claims.contains_key(&e.resource)
            && attribution.is_some()
            && self.crossed.contains_key(&e.resource);
        if foreign {
            return self.read_foreign(cid, e, tag, attribution.unwrap_or_default());
        }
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
            attribution: if kind == "fulfil" {
                Vec::new()
            } else {
                attribution.unwrap_or_default()
            },
        })
    }

    /// A seat's verdict, appointment or acceptance on a claim another device's store crossed here.
    /// It always crosses attributed. A verdict or an appointment names as its `evidence:` the home
    /// device's fulfilment it judged: the [`JUDGED_SLOT`] pin its note was recorded with, which
    /// `epr flow note` takes from the bound, chain-ordered prefix it resolved the target from. It
    /// is carried, never re-derived here, so neither the order envelopes arrived in nor a later
    /// repair can move it (review of 627ffe224a07, E2); a note without the pin crosses with none.
    /// An acceptance names its review, as a local one does, and its `fulfillment:` pin.
    fn read_foreign(
        &self,
        cid: &Cid,
        e: &FlowEvent,
        tag: Option<&str>,
        attribution: Vec<String>,
    ) -> Option<StationRecord> {
        let purpose = slot(&e.classified_as, "purpose:");
        let judged = cid_slot(&e.classified_as, JUDGED_SLOT);
        let (kind, evidence) = match (tag, purpose) {
            (Some("run:verdict"), Some("acceptance")) => {
                ("accept", cid_slot(&e.classified_as, "review:"))
            }
            (Some("run:verdict"), None) => ("verdict", judged),
            (Some("run:ruling"), _) if slot(&e.classified_as, "appoint:").is_some() => {
                ("appoint", judged)
            }
            _ => return None,
        };
        let verdict = matches!(kind, "verdict" | "accept")
            .then(|| slot(&e.classified_as, "verdict:").map(str::to_string))
            .flatten();
        if matches!(kind, "verdict" | "accept")
            && !matches!(verdict.as_deref(), Some("approved" | "changes-requested"))
        {
            return None;
        }
        let (address, intent) = self.crossed.get(&e.resource)?.clone();
        Some(StationRecord {
            kind,
            record: *cid,
            commitment: e.resource,
            intent,
            address,
            evidence,
            verdict,
            supersedes: (kind == "accept")
                .then(|| cid_slot(&e.classified_as, "supersedes:"))
                .flatten(),
            wording: None,
            prose: slot(&e.classified_as, "reason:").map(clip_prose),
            provider: e.provider.clone(),
            receiver: e.receiver.clone(),
            in_scope_of: e.in_scope_of,
            occurred_at: e.occurred_at.clone(),
            attribution,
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
        let measure = if record.attribution.is_empty() {
            MEASURE
        } else {
            MEASURE_V2
        };
        let mut classified_as = vec![
            TAG.to_string(),
            record.intent.to_string(),
            format!("measure:{measure}"),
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
        classified_as.extend(record.attribution.iter().cloned());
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

/// Whether an incarnation record carries the fields [`incarnation_event`] writes: a 128-bit hex
/// nonce, a device and a full commit id.
fn marker_is_sound(record: &FlowRecord) -> bool {
    let FlowRecord::Event(event) = record else {
        return false;
    };
    let hex = |text: &str, lengths: &[usize]| {
        lengths.contains(&text.len()) && text.bytes().all(|b| b.is_ascii_hexdigit())
    };
    slot(&event.classified_as, "nonce:").is_some_and(|nonce| hex(nonce, &[32]))
        && slot(&event.classified_as, "device:").is_some_and(|device| !device.is_empty())
        && slot(&event.classified_as, DECLARED_AT).is_some_and(|commit| hex(commit, &[40, 64]))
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
    /// Station records whose envelope would break the closed schema (over its byte bound even
    /// without prose): not crossed, and their station stops there (review of 592cddbc25,
    /// finding 10).
    pub unencodable: usize,
    /// A check of a store with no incarnation yet: what its first write would back-fill was not
    /// assessed, so `missing` does not count it.
    pub unassessed: bool,
}

/// How a pass may write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Write the incarnation when there is none, then every missing event.
    Write,
    /// Write nothing; count what is missing.
    Check,
    /// [`Mode::Write`], refused under the store's lock when the store already holds crossing
    /// events of its own: the backfill runs once, in the incarnation pass (§5).
    Backfill,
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
    if mode == Mode::Check && !crate::flow::plane::flows_present(root) {
        return Ok(Repair {
            unassessed: true,
            ..Repair::default()
        });
    }
    let store = super::ledger_view::open_raw_for_crossing(root)?;
    let mut tx = match mode {
        Mode::Write | Mode::Backfill => Some(store.transaction()?),
        Mode::Check => None,
    };
    let mut records = match &tx {
        Some(tx) => tx.records()?,
        None => store.records()?,
    };
    if mode == Mode::Backfill && has_crossings(&records) {
        return Err(FlowError::InvalidArguments(
            "--backfill is refused: this store already holds crossing events, and its backfill \
             ran in its incarnation pass; use --repair"
                .into(),
        ));
    }
    let mut repair = Repair::default();
    let mut pending: Vec<FlowRecord> = Vec::new();
    let (at, incarnation, commit) = match incarnation_of(&records) {
        Some(found) => found,
        None if mode == Mode::Check => {
            // No incarnation yet: what the first write would back-fill is not counted here, and
            // the result says so.
            repair.unassessed = true;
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
    if !repair.incarnated && !marker_is_sound(&records[at].1) {
        return Err(FlowError::Unavailable(format!(
            "the store's incarnation record {incarnation} lacks its nonce or its declared-at \
             commit; its crossings need review before any repair"
        )));
    }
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
    // Review of 592cddbc25, finding 7: a source record a restored ledger repeats crosses once, and
    // a station whose held envelope differs from the one derived now stops there: no later record
    // of it is chained to an envelope this pass did not hold or stage.
    let mut seen: HashSet<Cid> = HashSet::new();
    let mut stopped: HashSet<Cid> = HashSet::new();
    for (index, (cid, record)) in records.iter().enumerate() {
        let Some(station) = reader.read(cid, record) else {
            continue;
        };
        if !seen.insert(station.record) || stopped.contains(&station.intent) {
            continue;
        }
        if index < at {
            // A pre-incarnation record already carried crossed in the backfill; only one without
            // its envelope asks the declared-at tree.
            if !existing.contains_key(&station.record) {
                if declared.is_none() {
                    declared = Some(declared_at(&commit)?);
                }
                if !declared
                    .as_ref()
                    .is_some_and(|set| set.contains(&station.address))
                {
                    continue;
                }
            }
            repair.backfill += 1;
        }
        let event = crossing_event(&station, &incarnation, prev.get(&station.intent));
        if validate(&event).is_err() {
            repair.unencodable += 1;
            stopped.insert(station.intent);
            continue;
        }
        let envelope = FlowRecord::Event(event);
        let envelope_cid = envelope.cid()?;
        match existing.get(&station.record) {
            Some(found) if *found == envelope_cid => repair.crossed += 1,
            Some(_) => {
                repair.divergent += 1;
                stopped.insert(station.intent);
                continue;
            }
            None => {
                repair.missing += 1;
                if mode != Mode::Check {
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

/// Whether a command at `root` holds authority over the served store: the command runs in the
/// checkout `root` names, this device's peer recorded a store, its canonical root is `root`,
/// `root` is not a linked worktree, and the recorded log is exactly `root`'s own log and exists.
/// Unlike `intend::served_store_guard`, no recorded store refuses (§7). Every writing entry point
/// (serve, repair, backfill, check) asks this before it opens the store.
///
/// # Errors
///
/// [`FlowError::Unavailable`] naming the checkout that holds the authority, or why none does.
#[cfg(feature = "peer")]
pub fn served_store_authority(root: &Path) -> FlowResult<()> {
    let dir = crate::peer::peer_dir().map_err(|error| {
        FlowError::Unavailable(format!("this device's peer directory: {error}"))
    })?;
    served_store_authority_in(&dir, invoking_checkout().as_deref(), root)
}

/// The checkout this process was invoked in: the top level of the repository holding the current
/// directory, canonical. `None` outside a repository.
pub fn invoking_checkout() -> Option<PathBuf> {
    let dir = std::env::current_dir().ok()?;
    let output = crate::process::build_command("git", &["rev-parse", "--show-toplevel"], &dir, &[])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    std::fs::canonicalize(String::from_utf8_lossy(&output.stdout).trim()).ok()
}

/// [`served_store_authority`] against the head table in `dir`, for a command invoked in
/// `invoking` (review of 592cddbc25, finding 3: `--root` never carries authority to another
/// checkout).
///
/// # Errors
///
/// As [`served_store_authority`].
#[cfg(feature = "peer")]
pub fn served_store_authority_in(
    dir: &Path,
    invoking: Option<&Path>,
    root: &Path,
) -> FlowResult<()> {
    let requested = std::fs::canonicalize(root).map_err(|error| {
        FlowError::Unavailable(format!("{} cannot be resolved ({error})", root.display()))
    })?;
    match invoking {
        Some(here) if here == requested => {}
        Some(here) => {
            return Err(FlowError::Unavailable(format!(
                "this command runs in {}; --root {} names another checkout, and only a command \
                 run in that checkout crosses its station records",
                here.display(),
                requested.display()
            )))
        }
        None => {
            return Err(FlowError::Unavailable(format!(
                "this command runs outside any checkout; only a command run in {} crosses its \
                 station records",
                requested.display()
            )))
        }
    }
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
    let served_root = std::fs::canonicalize(&served.root).unwrap_or(served.root);
    if requested != served_root {
        return Err(FlowError::Unavailable(format!(
            "this device's peer serves the store at {}; station records in {} do not cross — \
             run the command in {}",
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
    let own_log = super::plane::flows_path(&requested)?;
    let recorded = std::fs::canonicalize(&served.log).ok();
    if recorded.is_none() || recorded != std::fs::canonicalize(&own_log).ok() {
        return Err(FlowError::Unavailable(format!(
            "the served store's log `{}` is missing or is not {}; restart `epr peer serve`",
            served.log.display(),
            own_log.display()
        )));
    }
    Ok(())
}

/// The flow log's length in bytes; 0 when it is absent.
pub fn ledger_len(root: &Path) -> u64 {
    super::plane::flows_path(root)
        .and_then(std::fs::metadata)
        .map_or(0, |m| m.len())
}

/// Whether a station record was appended at or after byte `before` of the store at `root`. When the
/// store cannot be read, the answer is yes: the repair pass then says why.
///
/// The read is the raw ledger, envelopes included, exactly as the repair pass reads it: the
/// [`Reader`] learns another device's claims only from the envelopes folded here, so a seat's
/// verdict, appointment or acceptance on a crossed commitment is a station record only in that
/// view (review of eaaa1163b570, finding E1).
#[cfg(feature = "peer")]
fn appended_station_record(root: &Path, before: u64) -> bool {
    let Ok(prefix) = super::ledger_view::open_raw_for_crossing(root)
        .and_then(|store| store.records_with_offsets())
    else {
        return true;
    };
    let mut reader = Reader::default();
    prefix
        .records
        .iter()
        .any(|(offset, cid, record)| reader.read(cid, record).is_some() && *offset >= before)
}

/// Run the repair pass for the store at `root` when this command holds authority over it, after a
/// station verb that appended a station record at or after byte `before` (review of 592cddbc25,
/// finding 6: a no-op or a non-station note crosses nothing). Silent without authority; a failure
/// is a warning, never the verb's failure.
pub fn after_verb(root: &Path, before: u64) {
    #[cfg(feature = "peer")]
    {
        if ledger_len(root) == before || served_store_authority(root).is_err() {
            return;
        }
        if !appended_station_record(root, before) {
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
    let _ = (root, before);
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

/// Where `epr peer serve` keeps, in its peer directory, the incarnations it has served.
pub const SERVED_STORES: &str = "served-stores.json";

/// One repository's served incarnations under one steward chain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ServedSet {
    repository: String,
    chain_root: String,
    stores: Vec<String>,
}

/// Every served set a peer directory holds (review of 592cddbc25, finding 5): a statement names one
/// repository and lists only the stores served for it under its chain, so switching the checkout
/// a device serves never signs one repository's stores into another's statement.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ServedStores {
    sets: Vec<ServedSet>,
}

/// A served-store file with every field set, for the stored sample.
#[cfg(test)]
pub(crate) fn maximal_served_stores(
    repository: &str,
    chain_root: &str,
    incarnation: &str,
) -> serde_json::Result<Vec<u8>> {
    serde_json::to_vec_pretty(&ServedStores {
        sets: vec![ServedSet {
            repository: repository.into(),
            chain_root: chain_root.into(),
            stores: vec![incarnation.into()],
        }],
    })
}

/// Add `incarnation` to the set served for `repository` under `chain_root` in `dir`, replacing the
/// file atomically, and return that set (grow-only, in the order served).
///
/// # Errors
///
/// When an existing file cannot be read or parsed (it is never treated as empty), or the new set
/// cannot be saved. A caller signs no statement after an error.
pub fn record_served_store(
    dir: &Path,
    repository: &str,
    chain_root: &str,
    incarnation: &str,
) -> FlowResult<Vec<String>> {
    let path = dir.join(SERVED_STORES);
    let mut served: ServedStores = match std::fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|error| {
            FlowError::Unavailable(format!(
                "the served-store set {} does not parse ({error}); no statement is signed",
                path.display()
            ))
        })?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => ServedStores::default(),
        Err(error) => {
            return Err(FlowError::Unavailable(format!(
                "the served-store set {} is unreadable ({error}); no statement is signed",
                path.display()
            )))
        }
    };
    let at = match served
        .sets
        .iter()
        .position(|set| set.repository == repository && set.chain_root == chain_root)
    {
        Some(at) => at,
        None => {
            served.sets.push(ServedSet {
                repository: repository.to_string(),
                chain_root: chain_root.to_string(),
                stores: Vec::new(),
            });
            served.sets.len() - 1
        }
    };
    if served.sets[at].stores.iter().any(|s| s == incarnation) {
        // Already listed, perhaps by an earlier attempt whose directory sync failed after its
        // rename: the file and its directory are synced again before any statement is signed
        // (final review of 92d865561d).
        sync_saved(&path).map_err(|error| {
            FlowError::Unavailable(format!(
                "the served-store set {} is not durable ({error}); no statement is signed",
                path.display()
            ))
        })?;
    } else {
        served.sets[at].stores.push(incarnation.to_string());
        let bytes = serde_json::to_vec_pretty(&served)?;
        write_atomically(&path, &bytes).map_err(|error| {
            FlowError::Unavailable(format!(
                "the served-store set {} was not saved ({error}); no statement is signed",
                path.display()
            ))
        })?;
    }
    Ok(served.sets.swap_remove(at).stores)
}

#[cfg(test)]
thread_local! {
    /// Test seam: make the next directory syncs on this thread fail, as a full or failing disk
    /// would.
    pub(crate) static FAIL_DIRECTORY_SYNC: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
fn directory_sync_fails() -> bool {
    FAIL_DIRECTORY_SYNC.with(std::cell::Cell::get)
}

#[cfg(not(test))]
fn directory_sync_fails() -> bool {
    false
}

/// Sync `dir`, so that a rename inside it is durable.
fn sync_directory(dir: &Path) -> std::io::Result<()> {
    if directory_sync_fails() {
        return Err(std::io::Error::other("directory sync failed (test seam)"));
    }
    std::fs::File::open(dir)?.sync_all()
}

/// Sync a file already saved at `path` and its directory.
fn sync_saved(path: &Path) -> std::io::Result<()> {
    std::fs::File::open(path)?.sync_all()?;
    sync_directory(path.parent().unwrap_or(Path::new(".")))
}

/// Replace `path` with `bytes`: written and synced beside it, then renamed over it.
fn write_atomically(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    let dir = path.parent().unwrap_or(Path::new("."));
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let temporary = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    let result = (|| {
        let mut file = std::fs::File::create(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        std::fs::rename(&temporary, path)?;
        // The rename is durable only once its directory is: a failed sync is returned, not
        // discarded (confirm review of the Phase B fixes).
        sync_directory(dir)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}

/// What `epr peer serve` signs with the device key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Statement {
    pub version: String,
    pub device: String,
    pub chain_root: String,
    pub repository: String,
    pub stores: Vec<String>,
    /// The latest durable role acknowledgement. Unversioned v1 records remain detectable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lane_v1: Option<LaneFreeze>,
    /// Readiness is reversible and cannot substitute for a durable freeze.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lane_ready_v1: Option<LaneStage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub awareness_v1: Option<super::presence::Disclosure>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LaneRevision {
    /// The preceding agreement hash, or "legacy" at the first transition.
    pub predecessor: String,
    /// Digest of the scope, role assignment, settlement bounds and predecessor.
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LaneStage {
    pub members: BTreeSet<String>,
    pub always_on: BTreeSet<String>,
    pub staged_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<LaneRevision>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LaneFreeze {
    pub members: BTreeSet<String>,
    pub always_on: BTreeSet<String>,
    pub frozen_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<LaneRevision>,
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
    provider: String,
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
    wording: Option<String>,
    /// The station address as the envelope labels it.
    address: String,
    evidence: Option<Cid>,
    receiver: String,
    in_scope_of: Cid,
    occurred_at: String,
    /// The `station-record@2` slots, whole; empty for `station-record@1`.
    attribution: Vec<String>,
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
        let attribution = if slot(s, "measure:") == Some(MEASURE_V2) {
            SLOTS_V2
                .iter()
                .filter_map(|(prefix, _)| slot(s, prefix).map(|v| format!("{prefix}{v}")))
                .collect()
        } else {
            Vec::new()
        };
        Some(Crossed {
            address: slot(s, "address:").unwrap_or_default().to_string(),
            evidence: cid_slot(s, "evidence:"),
            receiver: e.receiver.0.clone(),
            in_scope_of: e.in_scope_of,
            occurred_at: e.occurred_at.clone(),
            attribution,
            provider: e.provider.0.clone(),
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
            wording: slot(s, "wording:").map(str::to_string),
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
    /// Admitted senders of these copies whose verified statements list this store.
    pub served_by: Vec<String>,
    /// Current bound prefix, as recorded there. Never input to local evidence or choices.
    pub recorded_state: Option<&'static str>,
    /// The lines this station reads, in the order §8 lists them.
    pub lines: Vec<String>,
    /// Bound standing claim. A local claim always remains possible.
    pub claimed: bool,
    /// Exact wording and no pending suffix. Freshness is rechecked separately.
    pub complete_claim: bool,
    /// The provider named on the claim, never a verified session identity.
    pub provider: Option<String>,
    /// Whether the chain is bound (§6); an unbound chain only informs.
    pub bound: bool,
    /// The sending store's incarnation.
    pub store: String,
}

/// Every crossed station reading for the ledger `records` of the checkout at `root`.
pub fn readings(
    root: &Path,
    records: &[(Cid, FlowRecord)],
    declared: &stations::Declared,
) -> Vec<CrossedReading> {
    read_chains(root, records, declared, &mut |_, _| {})
}

/// Resolve history only through the same admitted, bound replay as station presence.
#[cfg(feature = "peer")]
pub(crate) struct RequestSnapshot {
    pub(crate) records: Vec<(Cid, FlowRecord)>,
    envelopes: Vec<(Cid, FlowRecord)>,
}

#[cfg(feature = "peer")]
impl RequestSnapshot {
    pub(crate) fn read(root: &Path) -> elohim_epr_rea::Result<Self> {
        let raw = super::ledger_view::open_raw_for_crossing(root)?.records()?;
        let (envelopes, records) = raw
            .into_iter()
            .partition(|(_, record)| is_envelope_record(record));
        Ok(Self { records, envelopes })
    }

    pub(crate) fn links(&self, root: &Path) -> super::misses::RequestLinks {
        super::misses::RequestLinks::build(&self.records, || {
            let declared = stations::declared(root);
            if stations::require_complete(&declared).is_err() {
                return super::misses::Reports::default();
            }
            readings_and_reports(root, &self.envelopes, &declared).1
        })
    }
}

pub(super) fn posted_reports(root: &Path) -> Option<super::misses::Reports> {
    let ledger = super::sprint::ledger_root(root).ok()?;
    let records = super::ledger_view::open_raw_for_crossing(&ledger)
        .ok()?
        .records()
        .ok()?;
    let declared = stations::declared(root);
    stations::require_complete(&declared).ok()?;
    Some(readings_and_reports(&ledger, &records, &declared).1)
}

pub(super) fn readings_and_reports(
    root: &Path,
    records: &[(Cid, FlowRecord)],
    declared: &stations::Declared,
) -> (Vec<CrossedReading>, super::misses::Reports) {
    sprint_reports(root, records, declared, &mut BTreeMap::new())
}

// The callback only sees complete, joined, single-device prefixes. Historical
// reports remain available for request links, but never wake a reviewer.
pub(super) fn sprint_reports(
    root: &Path,
    records: &[(Cid, FlowRecord)],
    declared: &stations::Declared,
    ready: &mut BTreeMap<String, Vec<String>>,
) -> (Vec<CrossedReading>, super::misses::Reports) {
    let mut reports = super::misses::Reports::default();
    let readings = read_chains(root, records, declared, &mut |address, chain| {
        let state = replay(chain);
        if state.verdicts.is_empty()
            && state.acceptance.is_none()
            && declared.stations.iter().any(|s| {
                s.address == address
                    && !s.wording.is_empty()
                    && state.wording.as_ref() == Some(&s.wording)
            })
        {
            if let Some(id) = state.review_receipt {
                ready
                    .entry(address.to_owned())
                    .or_default()
                    .push(id.to_string());
            }
        }
        collect_reports(&mut reports, address, chain);
    });
    (readings, reports)
}

fn collect_reports(reports: &mut super::misses::Reports, address: &str, chain: &[Crossed]) {
    let mut claims = HashSet::new();
    for entry in chain {
        if entry.kind == "claim" {
            claims.insert(entry.commitment);
        } else if entry.kind == "fulfil" && claims.contains(&entry.commitment) {
            reports.record(
                &entry.device,
                super::misses::StationEvidence {
                    commit_basis: "announcer",
                    address: address.to_owned(),
                    commitment: entry.commitment.to_string(),
                    fulfillment: entry.record.to_string(),
                },
            );
        }
    }
}

fn read_chains(
    root: &Path,
    records: &[(Cid, FlowRecord)],
    declared: &stations::Declared,
    visit: &mut dyn FnMut(&str, &[Crossed]),
) -> Vec<CrossedReading> {
    let _leg = super::timing::leg("crossed");
    let inputs = super::timing::leg("crossed.binding-inputs");
    let cache = BindingCache::load(root);
    let admitted = admission_now(&cache);
    let repository = super::repository_agent(root).map(|a| a.0).ok();
    drop(inputs);
    let addresses: BTreeMap<String, String> = declared
        .stations
        .iter()
        .map(|s| (s.address.clone(), s.wording.clone()))
        .collect();
    visit_chains(
        records,
        &addresses,
        &cache,
        &*admitted,
        repository.as_deref(),
        visit,
    )
}

/// Whether a bound crossed standing claim covers `address` in the checkout at `root`, and the
/// device that holds it.
pub fn claimed_elsewhere_at(root: &Path, address: &str) -> Option<String> {
    let records = super::ledger_view::open_raw_for_crossing(root)
        .ok()?
        .records()
        .ok()?;
    let declared = stations::declared(root);
    claimed_elsewhere(&readings(root, &records, &declared)).remove(address)
}

/// [`readings`] with the binding inputs named. `declared` maps each station address declared
/// here to its current wording digest (empty when unknown).
///
/// One reading per (store, station) lineage, whichever admitted devices served it (review of
/// 592cddbc25, finding 8): each envelope binds through its own sender, copies of one origin
/// envelope are one record, and two different successors of one record read contested.
pub fn readings_with(
    records: &[(Cid, FlowRecord)],
    declared: &BTreeMap<String, String>,
    cache: &BindingCache,
    admitted: &dyn Fn(&str) -> bool,
    repository: Option<&str>,
) -> Vec<CrossedReading> {
    visit_chains(
        records,
        declared,
        cache,
        admitted,
        repository,
        &mut |_, _| {},
    )
}

fn visit_chains(
    records: &[(Cid, FlowRecord)],
    declared: &BTreeMap<String, String>,
    cache: &BindingCache,
    admitted: &dyn Fn(&str) -> bool,
    repository: Option<&str>,
    visit: &mut dyn FnMut(&str, &[Crossed]),
) -> Vec<CrossedReading> {
    let collect = super::timing::leg("crossed.collect");
    let mut chains: BTreeMap<(Cid, Cid), Vec<Crossed>> = BTreeMap::new();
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
        chains
            .entry((crossed.store, crossed.intent))
            .or_default()
            .push(crossed);
    }
    let declared_here: HashMap<Cid, (String, String)> = declared
        .iter()
        .filter_map(|(address, wording)| {
            let (habit, name) = address.rsplit_once('/')?;
            intent_for(habit, name)
                .ok()
                .map(|(cid, _)| (cid, (address.clone(), wording.clone())))
        })
        .collect();
    drop(collect);
    let mut out = Vec::new();
    for ((store, intent), chain) in chains {
        let here = declared_here.get(&intent);
        let address = here
            .map(|(address, _)| address.clone())
            .or_else(|| labels.get(&intent).cloned())
            .unwrap_or_else(|| intent.to_string());
        let devices: BTreeSet<String> = chain.iter().map(|c| c.device.clone()).collect();
        let mut why = None;
        let bound_devices: BTreeSet<String> = devices
            .iter()
            .filter(
                |device| match binding_of(device, &store, cache, admitted, repository) {
                    Ok(()) => true,
                    Err(reason) => {
                        why.get_or_insert(reason);
                        false
                    }
                },
            )
            .cloned()
            .collect();
        let shown = bound_devices
            .iter()
            .next()
            .or_else(|| devices.iter().next())
            .cloned()
            .unwrap_or_default();
        let label = short_device(&shown);
        let mut reading = CrossedReading {
            address,
            device: shown,
            served_by: bound_devices.iter().cloned().collect(),
            recorded_state: None,
            lines: Vec::new(),
            claimed: false,
            complete_claim: false,
            provider: None,
            bound: false,
            store: store.to_string(),
        };
        if bound_devices.is_empty() {
            reading.lines.push(format!(
                "crossed, not bound ({})",
                why.unwrap_or("no device of it binds")
            ));
            out.push(reading);
            continue;
        }
        let Some((_, wording)) = here else {
            reading
                .lines
                .push(format!("not declared here (from {label})"));
            out.push(reading);
            continue;
        };
        let _replay = super::timing::leg("crossed.replay");
        // Only bound senders' envelopes read; a copy of one origin envelope is one record.
        let mut lineage: Vec<Crossed> = Vec::new();
        for crossed in chain {
            if bound_devices.contains(&crossed.device)
                && !lineage.iter().any(|held| held.cid == crossed.cid)
            {
                lineage.push(crossed);
            }
        }
        if bound_devices.len() > 1 {
            reading.lines.push(format!(
                "served by {} devices: {}",
                bound_devices.len(),
                bound_devices
                    .iter()
                    .map(|d| short_device(d))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        match prefix(&lineage) {
            Err(()) => reading.lines.push(format!("contested on {label}")),
            Ok((prefix, pending)) => {
                reading.bound = true;
                let state = replay(&prefix);
                if pending == 0 && state.unjoined == 0 && bound_devices.len() == 1 {
                    visit(&reading.address, &prefix);
                }
                reading.claimed = state.claimed;
                if state.claimed {
                    reading.provider.clone_from(&state.provider);
                }
                reading.complete_claim = state.claimed
                    && pending == 0
                    && state.unjoined == 0
                    && !wording.is_empty()
                    && state.wording.as_deref() == Some(wording.as_str())
                    && bound_devices.len() == 1;
                reading.lines.extend(state.lines(&label));
                // Review of 592cddbc25, finding 10: a claim made against other wording of the
                // station does not take it off this device's work.
                if !wording.is_empty() && state.wording.as_ref().is_some_and(|w| w != wording) {
                    reading.claimed = false;
                    reading.lines.push(format!(
                        "claimed on {label} against other wording; actionable here"
                    ));
                } else {
                    reading.recorded_state = state.recorded_state();
                }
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

/// Whether `device`'s records of `store` bind now in the checkout at `root` (§6): the device is
/// admitted, its cached statement verifies, names this repository and lists the store.
pub fn bound_now(root: &Path, device: &str, store: &str) -> bool {
    let Ok(store) = store.parse::<Cid>() else {
        return false;
    };
    let cache = BindingCache::load(root);
    let admitted = admission_now(&cache);
    let repository = super::repository_agent(root).map(|a| a.0).ok();
    binding_of(device, &store, &cache, &*admitted, repository.as_deref()).is_ok()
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
    let _leg = super::timing::leg("crossed.binding");
    if !admitted(device) {
        return Err("its device is not admitted now");
    }
    let Some(cached) = cache.devices.get(device) else {
        return Err("no serve statement from its device");
    };
    let statement = super::timing::time("crossed.binding.verify", || {
        SignedStatement::verified(&cached.statement.to_bytes(), device)
    })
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
    provider: Option<String>,
    claimed: bool,
    fulfilled: bool,
    review_receipt: Option<Cid>,
    verdicts: Vec<String>,
    appointed: bool,
    acceptance: Option<String>,
    history: usize,
    unjoined: usize,
    /// The standing claim's sealed wording digest, when it carries one.
    wording: Option<String>,
}

impl State {
    /// Replay already joins each event to the current claim. Neither a technical review
    /// nor an appointment is an acceptance, and a refused acceptance leaves delivery intact.
    fn recorded_state(&self) -> Option<&'static str> {
        if self.acceptance.as_deref() == Some("approved") {
            Some("accepted")
        } else if self.fulfilled {
            Some("fulfilled")
        } else if self.claimed {
            Some("claimed")
        } else {
            None
        }
    }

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
    let current_claim = prefix
        .iter()
        .rev()
        .find(|c| c.kind == "claim" && !superseded.contains(&c.record));
    let current = current_claim.map(|c| c.commitment);
    let mut state = State {
        provider: current_claim.map(|c| c.provider.clone()),
        wording: current_claim.and_then(|c| c.wording.clone()),
        ..State::default()
    };
    let mut accepts: Vec<&Crossed> = Vec::new();
    for crossed in prefix {
        if crossed.kind == "claim" {
            continue;
        }
        if !claims.contains(&crossed.commitment) {
            // An attributed record on another store's claim is that claim's home device's to
            // judge (Review-crosses): it neither joins this chain's state nor reads as unjoined.
            if crossed.attribution.is_empty() {
                state.unjoined += 1;
            }
            continue;
        }
        if Some(crossed.commitment) != current {
            continue;
        }
        match crossed.kind.as_str() {
            "fulfil" => {
                state.fulfilled = true;
                state.review_receipt = Some(crossed.record);
            }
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

/// Presence is a read of the already authenticated fold, never a lease or network lookup.
pub fn fresh_claims(
    root: &Path,
    rows: &[CrossedReading],
    ledger_end: u64,
    now: u64,
) -> BTreeSet<String> {
    let _leg = super::timing::leg("fresh-claims");
    #[cfg(not(feature = "peer"))]
    {
        let _ = (root, rows, ledger_end, now);
        BTreeSet::new()
    }
    #[cfg(feature = "peer")]
    {
        if !rows.iter().any(|r| r.complete_claim) || ledger_end == 0 {
            return BTreeSet::new();
        }
        let fold = super::timing::time("device-fold.read", || super::carry::DeviceFold::read(root));
        let cache = BindingCache::load(root);
        if !matches!((fold.root.canonicalize(), root.canonicalize()), (Ok(a), Ok(b)) if a == b)
            || ledger_len(root) != ledger_end
        {
            return BTreeSet::new();
        }
        rows.iter()
            .filter(|r| {
                if !(r.claimed && r.bound && r.complete_claim && fold.admits(&r.device)) {
                    return false;
                }
                let (Some(head), Some(binding), Some(ttl)) = (
                    fold.station_head(&r.device),
                    cache.devices.get(&r.device),
                    fold.freshness_s,
                ) else {
                    return false;
                };
                binding.seq <= head.seq
                    && binding.root == head.root.to_string()
                    && head.coverage.is_some_and(|c| {
                        c.events > 0 && c.log_offset > 0 && c.log_offset <= ledger_end
                    })
                    && observed_recently(now, head.folded_at, ttl)
            })
            .map(|r| r.address.clone())
            .collect()
    }
}

#[cfg(any(feature = "peer", test))]
fn observed_recently(now_s: u64, folded_ms: u64, ttl_s: u64) -> bool {
    let Some(observed) = now_s.checked_sub(folded_ms / 1000) else {
        return false;
    };
    folded_ms > 0 && observed < ttl_s
}

/// The station addresses a bound crossed standing claim covers, with the device that holds each.
pub fn claimed_elsewhere(readings: &[CrossedReading]) -> BTreeMap<String, String> {
    let mut contacts = BTreeMap::<String, BTreeSet<String>>::new();
    for r in readings.iter().filter(|r| r.bound && r.claimed) {
        contacts
            .entry(r.address.clone())
            .or_default()
            .insert(short_device(&r.device));
    }
    contacts
        .into_iter()
        .map(|(station, devices)| (station, devices.into_iter().collect::<Vec<_>>().join(", ")))
        .collect()
}

#[cfg(test)]
mod tests;
