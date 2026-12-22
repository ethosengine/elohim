//! Review crosses devices (station `agents-arrive-briefed/Review-crosses`; the steward's ruling of
//! 2026-12-21, which reopens §13 for review, appointment and acceptance of stations).
//!
//! Records stay in their author's ledger. A commitment's home device judges its acceptance from
//! its own records plus the attributed envelopes (`station-record@2`) admitted siblings crossed
//! for it, each read here as the note its author recorded and replayed by the same acceptance
//! rules a local note meets. Nothing here writes, and nothing here is local evidence until the
//! home device's own replay admits it.
//!
//! A sibling's record counts only when every check holds at this read:
//! - its sending device is admitted now, its verified serve statement names this repository and
//!   lists the record's store (§6, checks 1 to 3), so a revoked device's records stop counting;
//! - the record lies in the gap-free, uncontested prefix of its store's chain for the station (§5);
//!   a record past a gap is unknown, never refused as absent and never counted;
//! - no device serving that chain also lists this device's store (independence by store);
//! - the independence criterion it states is the one in force ([`CRITERION_IN_FORCE`]);
//! - its station is the commitment's own station and is declared here;
//! - the commitment is this device's current commitment for that station, and is fulfilled here.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use cid::Cid;
use elohim_epr_rea::{AgentRef, FlowEvent, FlowRecord, Magnitude, ReaVerb};

use super::{
    binding_of, claim_station, incarnation_of, intent_for, is_envelope_record, is_folded, prefix,
    short_device, BindingCache, Crossed, TAG,
};

/// The independence criterion a record from another device meets today: it was recorded on
/// another admitted device of the same steward, one whose serve statement does not list the home
/// device's store. The one place the criterion is named. A later tightening (a device of another
/// steward) names a new value here, and an acceptance stating the old one stops counting at the
/// next read: each record states the criterion it met, so old acceptances are re-read honestly.
pub const CRITERION_IN_FORCE: &str = "device@1";

/// What a criterion means, in words, for a reading to say which one an acceptance met.
pub fn criterion_text(criterion: &str) -> &'static str {
    match criterion {
        "device@1" => {
            "recorded on another admitted device of the same steward, whose serve statement does \
             not list this device's store"
        }
        _ => "not a criterion this device knows",
    }
}

/// A registered actor claim another device's attributed record names: who, in which session, on
/// which device. Asserted under that device's signature; never verified here beyond it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrossedActor {
    pub identity: String,
    pub session: String,
    pub device: String,
}

/// Another device's commitment a seat here may review, appoint for or accept: bound, the current
/// claim of its uncontested chain, fulfilled there, and on a station declared here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrossedCommitment {
    pub commitment: Cid,
    pub address: String,
    pub device: String,
    /// The claim's scope, as its envelope carries it.
    pub in_scope_of: Cid,
    /// The current fulfilment record on that device, and the resource it produced.
    pub fulfilment: Cid,
    pub evidence: Option<Cid>,
}

/// One attributed record as this device reads it, counted or not.
#[derive(Debug, Clone)]
pub struct Attributed {
    pub kind: String,
    pub record: Cid,
    pub commitment: Cid,
    pub device: String,
    pub provider: String,
    pub verdict: Option<String>,
    /// `appoint:` on an appointment.
    pub appoint: Option<Cid>,
    /// `actor-claim:` of its author.
    pub actor_claim: Option<Cid>,
}

/// Where one counted sibling record stands, for the home device to order it against its own
/// records (review of eaaa1163b570, finding E2). A sibling's ledger is not interleaved with this
/// one, so only two orders are known: its place in its own store's chain, and the home device's
/// fulfilment it judged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placed {
    /// The store whose chain carries it.
    pub store: Cid,
    /// Its position in that chain's counted prefix.
    pub order: usize,
    /// The fulfilment of this device it judged: an acceptance's `fulfillment:` pin, or the
    /// `evidence:` a verdict or an appointment crossed with (the pin its note was recorded with,
    /// from its author's chain-ordered reading of this device's records). `None` when it names
    /// none, and then nothing orders it before any of this device's records.
    pub judged: Option<Cid>,
}

/// What this device reads from its siblings' attributed records.
#[derive(Debug, Default)]
pub struct Household {
    /// Counted records on this device's commitments, as the notes their authors recorded, keyed
    /// by the origin record's CID.
    events: HashMap<Cid, Vec<(Cid, FlowRecord)>>,
    /// Where each counted record of `events` stands, by its origin CID.
    placed: HashMap<Cid, Placed>,
    /// Why the household could not be read at all, when it could not: then nothing crossed is
    /// known here, which is not the same as nothing having crossed (review of eaaa1163b570, T2).
    unreadable: Option<String>,
    /// One line per attributed record on this device's commitments: counted, or why not.
    lines: HashMap<Cid, Vec<String>>,
    /// Actor claims bound attributed records name.
    actors: HashMap<Cid, CrossedActor>,
    /// Another device's commitments a seat here may act on.
    commitments: HashMap<Cid, CrossedCommitment>,
    /// Bound attributed records in their chain's prefix, on any commitment.
    attributed: Vec<Attributed>,
}

impl Household {
    /// Records from siblings counted on `commitment`, a commitment of this device.
    pub fn events(&self, commitment: &Cid) -> &[(Cid, FlowRecord)] {
        self.events.get(commitment).map_or(&[], Vec::as_slice)
    }

    /// One line per attributed record on `commitment`: what counted, and why the rest did not.
    pub fn lines(&self, commitment: &Cid) -> &[String] {
        self.lines.get(commitment).map_or(&[], Vec::as_slice)
    }

    /// The bound attributed record in its chain's prefix whose origin record is `record`, on any
    /// commitment.
    pub fn attributed_record(&self, record: &Cid) -> Option<&Attributed> {
        self.attributed.iter().find(|a| a.record == *record)
    }

    /// Where a counted sibling record stands (see [`Placed`]).
    pub fn placed(&self, record: &Cid) -> Option<&Placed> {
        self.placed.get(record)
    }

    /// Why the household could not be read, when it could not.
    pub fn unreadable(&self) -> Option<&str> {
        self.unreadable.as_deref()
    }

    /// A household that could not be read, and why: nothing crossed is known.
    pub fn unreadable_because(why: String) -> Household {
        Household {
            unreadable: Some(why),
            ..Household::default()
        }
    }

    /// The actor a bound attributed record names by `claim`.
    pub fn actor(&self, claim: &Cid) -> Option<&CrossedActor> {
        self.actors.get(claim)
    }

    /// Another device's commitment a seat here may act on.
    pub fn commitment(&self, commitment: &Cid) -> Option<&CrossedCommitment> {
        self.commitments.get(commitment)
    }

    /// Bound attributed records in their chain's prefix, on `commitment`.
    pub fn attributed_on<'a>(
        &'a self,
        commitment: &'a Cid,
    ) -> impl Iterator<Item = &'a Attributed> {
        self.attributed
            .iter()
            .filter(move |a| a.commitment == *commitment)
    }

    /// The household as the checkout at `root` reads it now: its raw ledger, its binding cache,
    /// admission as the cache's roster states it now, its repository and its declared stations.
    /// Read once per command per ledger state (see [`read`]).
    fn at(root: &Path) -> Household {
        let ledger = super::super::sprint::ledger_root(root).unwrap_or_else(|_| root.to_path_buf());
        let raw = match super::super::ledger_view::open_raw_for_crossing(&ledger)
            .and_then(|store| elohim_epr_rea::FlowStore::records(&store))
        {
            Ok(raw) => raw,
            Err(error) => return Household::unreadable_because(error.to_string()),
        };
        if !raw.iter().any(|(_, r)| is_folded_crossing(r)) {
            return Household::default();
        }
        let cache = BindingCache::load(&ledger);
        let admitted = super::admission_now(&cache);
        let repository = super::super::repository_agent(root).map(|a| a.0).ok();
        let declared = OnceCell::new();
        let declared_here = |intent: &Cid| -> bool {
            declared
                .get_or_init(|| {
                    super::super::stations::declared(root)
                        .stations
                        .iter()
                        .filter_map(|s| {
                            let (habit, name) = s.address.rsplit_once('/')?;
                            intent_for(habit, name).ok().map(|(cid, _)| cid)
                        })
                        .collect::<HashSet<Cid>>()
                })
                .contains(intent)
        };
        Household::from_records(
            &raw,
            &cache,
            &*admitted,
            repository.as_deref(),
            &declared_here,
        )
    }

    /// [`Household::at`] with every input named: `raw` is the whole ledger, envelopes included.
    pub fn from_records(
        raw: &[(Cid, FlowRecord)],
        cache: &BindingCache,
        admitted: &dyn Fn(&str) -> bool,
        repository: Option<&str>,
        declared_here: &dyn Fn(&Cid) -> bool,
    ) -> Household {
        let mut household = Household::default();
        let home = incarnation_of(raw).map(|(_, store, _)| store);
        let local = Local::read(raw);
        // Chains by (store, station), as a receiver reads them (§5, §8).
        let mut chains: BTreeMap<(Cid, Cid), Vec<Crossed>> = BTreeMap::new();
        for (_, record) in raw {
            let FlowRecord::Event(e) = record else {
                continue;
            };
            if e.classified_as.first().map(String::as_str) != Some(TAG) {
                continue;
            }
            if let Some(crossed) = Crossed::from(e) {
                chains
                    .entry((crossed.store, crossed.intent))
                    .or_default()
                    .push(crossed);
            }
        }
        let mut conflicted: HashSet<Cid> = HashSet::new();
        for ((store, intent), chain) in chains {
            let devices: BTreeSet<String> = chain.iter().map(|c| c.device.clone()).collect();
            let mut why_unbound = None;
            let bound: BTreeSet<String> = devices
                .iter()
                .filter(
                    |device| match binding_of(device, &store, cache, admitted, repository) {
                        Ok(()) => true,
                        Err(reason) => {
                            why_unbound.get_or_insert(reason);
                            false
                        }
                    },
                )
                .cloned()
                .collect();
            let label = short_device(
                bound
                    .iter()
                    .next()
                    .or_else(|| devices.iter().next())
                    .map_or("", String::as_str),
            );
            let on_home =
                |c: &Crossed| !c.attribution.is_empty() && local.claims.contains_key(&c.commitment);
            if bound.is_empty() {
                let why = why_unbound.unwrap_or("no device of it binds");
                for c in chain.iter().filter(|c| on_home(c)) {
                    household.refuse(c, &label, why);
                }
                continue;
            }
            let mut lineage: Vec<Crossed> = Vec::new();
            for crossed in chain {
                if bound.contains(&crossed.device)
                    && !lineage.iter().any(|held| held.cid == crossed.cid)
                {
                    lineage.push(crossed);
                }
            }
            let Ok((counted, _pending)) = prefix(&lineage) else {
                for c in lineage.iter().filter(|c| on_home(c)) {
                    household.refuse(c, &label, "its chain is contested");
                }
                continue;
            };
            let in_prefix: HashSet<Cid> = counted.iter().map(|c| c.cid).collect();
            for c in lineage
                .iter()
                .filter(|c| on_home(c) && !in_prefix.contains(&c.cid))
            {
                household.refuse(
                    c,
                    &label,
                    "unknown: it lies past a gap in its chain (a record before it has not crossed)",
                );
            }
            // Another device's current, fulfilled claim on a station declared here: the newest
            // claim no later claim supersedes, as the chain's own replay reads it.
            if declared_here(&intent) {
                let superseded: HashSet<Cid> =
                    counted.iter().filter_map(|c| c.supersedes).collect();
                if let Some(claim) = counted
                    .iter()
                    .rev()
                    .find(|c| c.kind == "claim" && !superseded.contains(&c.record))
                {
                    if let Some(fulfil) = counted
                        .iter()
                        .rev()
                        .find(|c| c.kind == "fulfil" && c.commitment == claim.commitment)
                    {
                        household.commitments.insert(
                            claim.commitment,
                            CrossedCommitment {
                                commitment: claim.commitment,
                                address: claim.address.clone(),
                                device: claim.device.clone(),
                                in_scope_of: claim.in_scope_of,
                                fulfilment: fulfil.record,
                                evidence: fulfil.evidence,
                            },
                        );
                    }
                }
            }
            let lists_home = home.is_some_and(|home| {
                bound.iter().any(|device| {
                    cache.devices.get(device).is_some_and(|held| {
                        held.statement
                            .statement
                            .stores
                            .iter()
                            .any(|s| *s == home.to_string())
                    })
                })
            });
            for (order, c) in counted
                .iter()
                .enumerate()
                .filter(|(_, c)| !c.attribution.is_empty())
            {
                let actor = CrossedActor {
                    identity: c.provider.clone(),
                    session: attribution(c, "session:").unwrap_or_default().to_string(),
                    device: c.device.clone(),
                };
                if let Some(claim) = attribution(c, "actor-claim:").and_then(|v| v.parse().ok()) {
                    match household.actors.get(&claim) {
                        Some(held) if *held != actor => {
                            conflicted.insert(claim);
                        }
                        _ => {
                            household.actors.insert(claim, actor);
                        }
                    }
                }
                household.attributed.push(Attributed {
                    kind: c.kind.clone(),
                    record: c.record,
                    commitment: c.commitment,
                    device: c.device.clone(),
                    provider: c.provider.clone(),
                    verdict: c.verdict.clone(),
                    appoint: attribution(c, "appoint:").and_then(|v| v.parse().ok()),
                    actor_claim: attribution(c, "actor-claim:").and_then(|v| v.parse().ok()),
                });
                if !local.claims.contains_key(&c.commitment) {
                    continue;
                }
                let refusal = if home.is_none() {
                    Some("this device's store has no incarnation".to_string())
                } else if Some(store) == home {
                    Some("it names this device's own store".to_string())
                } else if lists_home {
                    Some(
                        "a device serving it also lists this device's store, so it is not \
                         another device's record"
                            .to_string(),
                    )
                } else if attribution(c, "independence:") != Some(CRITERION_IN_FORCE) {
                    Some(format!(
                        "it states independence `{}`; the criterion in force is `{CRITERION_IN_FORCE}`",
                        attribution(c, "independence:").unwrap_or_default()
                    ))
                } else if local.claims.get(&c.commitment) != Some(&c.intent) {
                    Some("its station is not the commitment's station".to_string())
                } else if !declared_here(&c.intent) {
                    Some("its station is not declared here".to_string())
                } else if local.current.get(&c.intent) != Some(&c.commitment) {
                    Some("its commitment is superseded here".to_string())
                } else if !local.fulfilled.contains(&c.commitment) {
                    Some("its commitment is not fulfilled here".to_string())
                } else {
                    None
                };
                match refusal {
                    Some(why) => household.refuse(c, &label, &why),
                    None => {
                        household
                            .lines
                            .entry(c.commitment)
                            .or_default()
                            .push(format!(
                                "{} {} from {label}: counted (independence {CRITERION_IN_FORCE})",
                                c.kind, c.record
                            ));
                        let judged = if c.kind == "accept" {
                            attribution(c, "fulfillment:").and_then(|v| v.parse().ok())
                        } else {
                            c.evidence
                        };
                        household.placed.insert(
                            c.record,
                            Placed {
                                store,
                                order,
                                judged,
                            },
                        );
                        household
                            .events
                            .entry(c.commitment)
                            .or_default()
                            .push((c.record, FlowRecord::Event(note_of(c))));
                    }
                }
            }
        }
        for claim in conflicted {
            household.actors.remove(&claim);
        }
        household
    }

    fn refuse(&mut self, c: &Crossed, label: &str, why: &str) {
        self.lines.entry(c.commitment).or_default().push(format!(
            "{} {} from {label}: not counted: {why}",
            c.kind, c.record
        ));
    }
}

/// Whether `record` is a station envelope another device crossed here: the cheap test that keeps
/// a household read from doing anything on a ledger that holds none.
fn is_folded_crossing(record: &FlowRecord) -> bool {
    matches!(record, FlowRecord::Event(e)
        if is_folded(e) && e.classified_as.first().map(String::as_str) == Some(TAG))
}

fn attribution<'a>(c: &'a Crossed, prefix: &str) -> Option<&'a str> {
    c.attribution.iter().find_map(|s| s.strip_prefix(prefix))
}

/// The note a crossed attributed record stands for, as its author's ledger holds it in every slot
/// the acceptance replay reads: its tag, its commitment, its verdict and purpose, its attribution,
/// its supersession, and `via:` naming the device it came from.
fn note_of(c: &Crossed) -> FlowEvent {
    let tag = if c.kind == "appoint" {
        "run:ruling"
    } else {
        "run:verdict"
    };
    let mut classified_as = vec![tag.to_string(), c.commitment.to_string()];
    if c.kind == "accept" {
        classified_as.push("purpose:acceptance".into());
    }
    if let Some(verdict) = &c.verdict {
        classified_as.push(format!("verdict:{verdict}"));
    }
    if let Some(supersedes) = c.supersedes {
        classified_as.push(format!("supersedes:{supersedes}"));
    }
    classified_as.extend(c.attribution.iter().cloned());
    classified_as.push(format!("via:{}", c.device));
    FlowEvent {
        action: ReaVerb::Cite,
        provider: AgentRef(c.provider.clone()),
        receiver: AgentRef(c.receiver.clone()),
        resource: c.commitment,
        quantity: Magnitude::Count {
            value: 1.0,
            unit: "run-note".into(),
        },
        process: None,
        in_scope_of: c.in_scope_of,
        fulfills: Vec::new(),
        satisfies: Vec::new(),
        occurred_at: c.occurred_at.clone(),
        classified_as,
    }
}

/// This device's own station claims: each one's station, the newest claim per station, and which
/// are fulfilled.
#[derive(Default)]
struct Local {
    claims: HashMap<Cid, Cid>,
    current: HashMap<Cid, Cid>,
    fulfilled: HashSet<Cid>,
}

impl Local {
    fn read(raw: &[(Cid, FlowRecord)]) -> Local {
        let mut local = Local::default();
        for (cid, record) in raw {
            if is_envelope_record(record) {
                continue;
            }
            match record {
                FlowRecord::Commitment(c) => {
                    if let Some((_, intent)) = claim_station(c) {
                        local.claims.insert(*cid, intent);
                        local.current.insert(intent, *cid);
                    }
                }
                FlowRecord::Event(e) if !is_folded(e) && e.action == ReaVerb::Produce => {
                    local
                        .fulfilled
                        .extend(e.fulfills.iter().filter(|c| local.claims.contains_key(c)));
                }
                _ => {}
            }
        }
        local
    }
}

thread_local! {
    /// One household read per checkout per ledger and binding state, within one process.
    static READ: std::cell::RefCell<HashMap<PathBuf, (Key, Rc<Household>)>> =
        std::cell::RefCell::new(HashMap::new());
}

/// What a memoized read is keyed on: the ledger's length, and the binding cache's and its
/// roster's modification times and lengths (a revocation changes the roster).
type Key = (
    u64,
    Option<(std::time::SystemTime, u64)>,
    Option<(std::time::SystemTime, u64)>,
);

fn stamp(path: &Path) -> Option<(std::time::SystemTime, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

/// The household as the checkout at `root` reads it now, read once per ledger and binding state.
pub fn read(root: &Path) -> Rc<Household> {
    let canonical = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let cache_path = canonical.join(super::BINDING_CACHE_REL);
    let roster = BindingCache::load(&canonical).roster;
    let key: Key = (
        super::ledger_len(&canonical),
        stamp(&cache_path),
        roster.as_deref().and_then(stamp),
    );
    if let Some(held) = READ.with(|memo| {
        memo.borrow()
            .get(&canonical)
            .filter(|(k, _)| *k == key)
            .map(|(_, h)| Rc::clone(h))
    }) {
        return held;
    }
    let household = Rc::new(Household::at(&canonical));
    READ.with(|memo| {
        memo.borrow_mut()
            .insert(canonical, (key, Rc::clone(&household)));
    });
    household
}

/// Whether this thread has read the household of the checkout at `root`.
#[cfg(test)]
pub(crate) fn was_read(root: &Path) -> bool {
    let canonical = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    READ.with(|memo| memo.borrow().contains_key(&canonical))
}
