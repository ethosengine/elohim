//! The head table: what this device knows of every device's channel head, persisted as JSON under
//! the peer state dir (`<dir>/heads.json`) so `epr peer status` and the steward lease view (T6)
//! read what the daemon folded.
//!
//! Field names are stable; T6 reads them:
//!
//! ```json
//! {
//!   "version": 1,
//!   "own": { "device", "root", "seq", "at", "folded": {"<did>": seq}, "signature" },
//!   "own_log": [ { "seq", "root", "at", "events", "last", "digest" } ],
//!   "store": { "root", "log" },
//!   "rules": { "digest", "policy", "loadedAt", "pending" },
//!   "devices": {
//!     "<did>": { "seq", "root", "at", "folded": {"<did>": seq}, "folded_at", "events_folded", "nack" }
//!   },
//!   "nacks": { "<author-did>": { "refused", "quarantined" } },
//!   "dropped": { "unadmitted", "forged", "rollback", "replayed", "malformed" },
//!   "crossing_drop_groups": {
//!     "<rules-digest>": {
//!       "<author-did>": { "<measure>": { "<kind>": { "count", "first_seen", "last_seen" } } }
//!     }
//!   },
//!   "crossing_drop_overflows": {
//!     "<rules-digest>": { "count", "first_seen", "last_seen", "devices": { "<author-did>": { "count", "first_seen", "last_seen" } } }
//!   },
//!   "evicted_totals": { "<author-did>": { "count", "last_seen" } },
//!   "channel": { "advertised": {"<did>": seq}, "unsettled": ["<did>"], "parts_unread": ["<did>"],
//!                "projection_failures", "last_projection_error", "fold_failures",
//!                "fold_failures_ours", "fold_failures_invalid", "last_fold_failure",
//!                "oversized_events", "over_budget_folds",
//!                "event_lists": { "<did>": { "events", "bytes", "limit", "at", "pace" } },
//!                "run", "doubts": {"<did>": count}, "another_root": {"<did>": root},
//!                "accepted": { "<did>": { "event" } }, "to_list_whole": ["<did>"] }
//! }
//! ```
//!
//! `own` is this device's last announced head (so `seq` keeps increasing across restarts).
//! `own_log` holds the own heads that announced a new root — the last [`OWN_LOG_LEN`], oldest
//! first; a periodic re-announce of an unchanged root adds none — each with `events`, how many
//! flow events of the channel store the root was projected from, and `last`, the CID of the last
//! of them. The steward lease view (T6) reads it to find the first own head that carried a
//! claim: a claim written as the store's `n`th event is in every head whose `events` is at least
//! `n`, but only while the store holds `last` at position `events` — an entry counted over a
//! store since reset or replaced confirms nothing. `store` names that channel store: the one
//! flow store `epr peer serve` projects, recorded when it starts, which every reader of the
//! steward channel reads (and berth writes its steward records to). A file written before these
//! fields existed loads with an empty log and no store.
//! `devices` holds, per other device, the last head folded: its `seq`, `root`, `at` (that
//! device's clock, compared only with itself; `highest_at` when an earlier one was higher) and
//! `folded` (its acknowledgement vector), with `folded_at` (this device's clock, unix
//! milliseconds) and the running count of events appended from it.
//! A device's optional `coverage` is in that SAME JSON object and atomic file replacement as its
//! head. It names the complete fold's flow-log prefix: a sender event whose JSONL line starts below
//! `log_offset` is covered. Older epr builds ignore this unknown head-table field; no new flow
//! record or field is written to `flows.jsonl`.
//! `channel.unsettled` names the devices of which this one may lack a record: each that named a root
//! other than its recorded one, was folded whole since, or was forgotten when the roster dropped it.
//! The daemon takes a device out only when it answers a direct question that the recorded root is
//! its latest, or when a person accepts the doubt (`epr flow accept-doubt`). A table without the
//! field was written by a daemon that does not know this rule, and says nothing about any device. An
//! older epr ignores the field and drops it when it saves. The same holds for five more fields: `run`
//! and `doubts` say which doubt a person was shown, `another_root` which root is missing here, and
//! `accepted` where a person's word stands in for a device's. `to_list_whole` names the devices of
//! which a person accepted records: each is listed whole once more, also after a restart. Without `run`
//! no doubt can be accepted, and none of the five takes a mark away. An older epr that saves the table
//! drops `parts_unread` too, so the next newer daemon marks every recorded device and lists it whole.
//! `dropped` counts heads refused: from a device not admitted, failing their signature, with a
//! lower `seq` than the last folded (rollback), the same `seq` again (replay), or not decoding.
//! `channel.parts_unread` names the devices whose recorded root an epr that reads no `channel/parts`
//! may have folded, so that parts of it may be missing here. Each is listed whole at its next head,
//! and goes when that fold is whole, never because a person accepted the doubt. A table without the
//! field was last saved by such an epr, which drops it: also one that was put back for a while.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use cid::Cid;
use eprfs_core::BlobCid;
use serde::{Deserialize, Serialize};
use sha2::digest::Output;
use sha2::{Digest, Sha256};

use crate::error::PeerError;
use crate::event_list::EventList;
use crate::head::ChannelHead;
use crate::rules::RulesState;

/// The table's format version.
pub const HEAD_TABLE_VERSION: u32 = 1;

/// How many of this device's own announces [`HeadTable::own_log`] keeps.
pub const OWN_LOG_LEN: usize = 1024;

/// The most refused CIDs one nack leaf lists. The total remains exact when the list overflows.
pub const MAX_NACK_CIDS: usize = 64;

/// The most rules generations whose receiver-side crossing refusals remain in the head table.
pub const MAX_CROSSING_DROP_RULE_GROUPS: usize = 3;

/// The most distinct device/measure/kind refusal rows persisted for one rules digest.
pub const MAX_CROSSING_DROP_ROWS_PER_RULE_GROUP: usize = 32;

/// The most bytes persisted from one fold error's display. Enough for diagnosis without letting
/// a remote error make the device-private head table grow without bound.
pub const MAX_FOLD_FAILURE_REASON_BYTES: usize = 320;

/// One nack leaf as it crosses at `channel/nacks/<author>`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NackLeaf {
    #[serde(default)]
    pub refused: Vec<String>,
    #[serde(default)]
    pub quarantined: Vec<String>,
    #[serde(default)]
    pub refused_total: u64,
    /// Authenticated with this leaf. None for older senders and untruncated leaves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lease_v1: Option<LeaseRefusals>,
}

/// Refusals not positively identified as unrelated to leases, including quarantine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeaseRefusals {
    pub total: u64,
    pub cids: Vec<String>,
}

impl NackLeaf {
    pub fn contains(&self, cid: &str) -> bool {
        self.refused.iter().any(|listed| listed == cid)
            || self.quarantined.iter().any(|listed| listed == cid)
    }

    pub fn refuses_lease(&self, cid: &str) -> bool {
        self.contains(cid)
            || self
                .lease_v1
                .as_ref()
                .is_some_and(|s| s.cids.iter().any(|c| c == cid))
    }

    pub fn lease_incomplete(&self) -> bool {
        self.overflowed()
            && !self.lease_v1.as_ref().is_some_and(|s| {
                s.total <= self.refused_total
                    && s.cids.len() <= MAX_NACK_CIDS
                    && usize::try_from(s.total) == Ok(s.cids.len())
                    && s.cids.windows(2).all(|pair| pair[0] < pair[1])
                    && s.cids.iter().all(|value| {
                        value
                            .parse::<cid::Cid>()
                            .is_ok_and(|cid| cid.to_string() == *value)
                    })
                    && self.quarantined.iter().all(|cid| s.cids.contains(cid))
            })
    }

    pub fn overflowed(&self) -> bool {
        self.refused_total
            > u64::try_from(self.refused.len().saturating_add(self.quarantined.len()))
                .unwrap_or(u64::MAX)
    }
}

/// This device's complete, private nack sets. Projection caps their public leaf.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NackState {
    #[serde(default)]
    pub refused: BTreeSet<String>,
    /// Only known non-lease events. Missing legacy classifications remain relevant.
    #[serde(default)]
    pub unrelated: BTreeSet<String>,
    #[serde(default)]
    pub quarantined: BTreeSet<String>,
}

/// What is in doubt about one device and a person at this one may accept: the mark, and the refused
/// and quarantined records of it that could be a stop on peer landing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InDoubt {
    /// The root recorded of the device, if any.
    pub root: Option<BlobCid>,
    /// Whether the device has yet to say that this root is its latest
    /// ([`ChannelCounters::unsettled`]).
    pub unsettled: bool,
    /// Without the records known to be unrelated: none of those can be a stop.
    pub refused: BTreeSet<String>,
    pub quarantined: BTreeSet<String>,
    /// While it is unsettled, the last root the device named that this one has not folded whole
    /// ([`ChannelCounters::another_root`]).
    pub another_root: Option<BlobCid>,
    /// Whether parts of its event list may not have been read here ([`ChannelCounters::parts_unread`]).
    /// That is no doubt by itself: it is said beside one, and stays so when the doubt is accepted.
    pub parts_unread: bool,
}

/// One doubt as a person was shown it. The same device can give a new reason for doubt that leaves
/// the rest as it was, so this names the reason too, by its number in one run of the daemon. No clock
/// is compared.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShownDoubt {
    pub device: String,
    pub doubt: InDoubt,
    /// [`ChannelCounters::run`].
    pub run: String,
    /// How many reasons for doubt the device had given by then ([`ChannelCounters::doubts`]).
    pub doubts: u64,
}

impl ShownDoubt {
    /// The slots that say this in the record of who asked to accept it.
    pub fn slots(&self) -> Vec<String> {
        let root = |root: &Option<BlobCid>| root.as_ref().map_or("none".into(), BlobCid::to_string);
        let joined = |cids: &BTreeSet<String>| cids.iter().cloned().collect::<Vec<_>>().join(",");
        [
            ("doubted", self.device.clone()),
            ("root", root(&self.doubt.root)),
            ("unsettled", self.doubt.unsettled.to_string()),
            ("another_root", root(&self.doubt.another_root)),
            ("parts_unread", self.doubt.parts_unread.to_string()),
            ("refused", joined(&self.doubt.refused)),
            ("quarantined", joined(&self.doubt.quarantined)),
            ("run", self.run.clone()),
            ("doubts", self.doubts.to_string()),
        ]
        .map(|(key, value)| format!("env:{key}={value}"))
        .to_vec()
    }
}

impl InDoubt {
    /// Whether a record is among it.
    pub fn has_records(&self) -> bool {
        !self.refused.is_empty() || !self.quarantined.is_empty()
    }
}

impl NackState {
    pub fn leaf(&self) -> NackLeaf {
        let mut left = MAX_NACK_CIDS;
        let refused: Vec<String> = self.refused.iter().take(left).cloned().collect();
        left = left.saturating_sub(refused.len());
        let quarantined = self.quarantined.iter().take(left).cloned().collect();
        let lease_v1 = (self.refused.len().saturating_add(self.quarantined.len()) > MAX_NACK_CIDS)
            .then(|| {
                let relevant: BTreeSet<_> = self
                    .refused
                    .difference(&self.unrelated)
                    .chain(&self.quarantined)
                    .collect();
                LeaseRefusals {
                    total: u64::try_from(relevant.len()).unwrap_or(u64::MAX),
                    cids: relevant.into_iter().take(MAX_NACK_CIDS).cloned().collect(),
                }
            });
        NackLeaf {
            lease_v1,
            refused,
            quarantined,
            refused_total: u64::try_from(self.refused.len().saturating_add(self.quarantined.len()))
                .unwrap_or(u64::MAX),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeadTable {
    pub version: u32,
    /// This device's last announced head.
    pub own: Option<ChannelHead>,
    /// The own heads that announced a new root, the last [`OWN_LOG_LEN`], oldest first.
    #[serde(default)]
    pub own_log: Vec<OwnAnnounce>,
    /// The flow store this device's channel is projected from, once `epr peer serve` has run.
    #[serde(default)]
    pub store: Option<StorePlace>,
    /// The rules the daemon loaded, so `epr peer status` and berth read them from the daemon,
    /// never from a session's worktree.
    #[serde(default)]
    pub rules: Option<RulesState>,
    /// The last head folded from each other device, by did:key.
    pub devices: BTreeMap<String, DeviceHead>,
    /// CIDs this device refused from each author, projected into this device's channel tree.
    #[serde(default)]
    pub nacks: BTreeMap<String, NackState>,
    pub dropped: DroppedHeads,
    /// Receiver-side event refusals, by loaded rules digest, sending device, measure and kind.
    #[serde(default)]
    pub crossing_drop_groups: CrossingDropGroups,
    /// Refusals whose distinct row would exceed the per-rules row bound. The aggregate feeds
    /// status; the per-device counters preserve exact attribution if the rules group is evicted.
    #[serde(default)]
    pub crossing_drop_overflows: BTreeMap<String, CrossingDropOverflow>,
    /// Running refusal totals from rules groups no longer retained, by sending device.
    #[serde(default)]
    pub evicted_totals: BTreeMap<String, EvictedCrossingDropTotal>,
    /// The ungrouped field written before refusals carried the loaded rules digest. Loading folds
    /// it into the `unknown` history group; saving never writes this field again.
    #[serde(default, rename = "crossing_drops", skip_serializing)]
    pub legacy_crossing_drops: CrossingDrops,
    /// The daemon's own channel health: projection and fold failures.
    #[serde(default)]
    pub channel: ChannelCounters,
}

/// What went wrong on this device's side of the channel, so `epr peer status` can say it rather
/// than only the daemon's log.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelCounters {
    /// Highest verified announcement per admitted peer. An older fold may still be in flight. One
    /// above the last folded where the peer announced again from a lower one.
    #[serde(default)]
    pub advertised: BTreeMap<String, u64>,
    /// The devices that have not said that their recorded root is their latest, since this device
    /// heard another root, folded them whole or forgot them. `None` in a table written by a daemon
    /// that does not know this rule. It is then not written, as in the shared sample.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unsettled: Option<BTreeSet<String>>,
    /// The devices that this device has not folded whole since it reads the parts of an event list
    /// ([`crate::CHANNEL_PARTS`]). `None` in a table that an epr which reads none saved last. It is
    /// then not written, as in the shared sample.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parts_unread: Option<BTreeSet<String>>,
    /// An id of the daemon run that wrote this table, new at each start. `None` in a table that an
    /// older epr wrote.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
    /// How many reasons each device gave in that run to doubt it, also while it was marked already.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub doubts: BTreeMap<String, u64>,
    /// The last root that each device named beside the recorded one, until that root is folded whole
    /// or the mark is taken away. An older epr drops it, and then only the mark says that records may
    /// be missing.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub another_root: BTreeMap<String, BlobCid>,
    /// The last accepted doubt about each device, until the device gives a new reason for doubt, is
    /// folded whole, or says itself that its recorded root is its latest.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub accepted: BTreeMap<String, AcceptedDoubt>,
    /// The devices of which a person accepted refused or quarantined records. What each offers is
    /// listed whole at its next head, so that a record that is still refused comes back. Only a whole
    /// fold that did so takes the device out: no answer, no new doubt and no fold that failed does.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub to_list_whole: BTreeSet<String>,
    /// Projections of the channel tree that failed. While failing, the last good root is still
    /// announced and nothing new crosses.
    pub projection_failures: u64,
    /// Why the latest projection failed; cleared by the next one that succeeds.
    pub last_projection_error: Option<String>,
    /// Folds that failed (unreachable, unanswered, or a tree that does not hold its events at
    /// their CIDs); each is retried on the device's next head.
    pub fold_failures: u64,
    /// Fold failures caused by this device's transport, timeout, unanswered request, or local I/O.
    #[serde(default)]
    pub fold_failures_ours: u64,
    /// Fold failures caused by content from the sender that did not verify.
    #[serde(default)]
    pub fold_failures_invalid: u64,
    /// The latest fold failure, cleared when a later fold of that same device completes.
    #[serde(default)]
    pub last_fold_failure: Option<LastFoldFailure>,
    /// Events refused for exceeding the per-event cap.
    pub oversized_events: u64,
    /// Folds stopped at their byte budget.
    pub over_budget_folds: u64,
    /// Connections refused per node id (64 lowercase hex) the roster names: a contested device's
    /// new ones, and the open ones a reload closed.
    #[serde(default)]
    pub refused_connections: BTreeMap<String, u64>,
    /// Connections refused from node ids the roster does not name, in one total.
    #[serde(default)]
    pub refused_strangers: u64,
    /// How full the event list of each device is, this one's included, by did:key. An older epr
    /// ignores this field.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub event_lists: BTreeMap<String, EventList>,
}

/// A doubt that a person accepted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcceptedDoubt {
    /// The CID of the record of it in this device's flow log ([`crate::DOUBT_ACCEPTED`]).
    pub event: String,
}

/// Which side of the fold boundary caused a failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FoldFailureClass {
    /// This device's transport, timeout, unanswered request, or local I/O failed.
    Ours,
    /// The sender supplied content that failed verification.
    Invalid,
}

impl FoldFailureClass {
    /// Whose fault `error` is, when it ended or shortened a fold.
    pub(crate) fn of(error: &PeerError) -> FoldFailureClass {
        if matches!(
            error,
            PeerError::FoldIntegrity { .. }
                | PeerError::TierLeafIntegrity { .. }
                | PeerError::TierFrame { .. }
                | PeerError::TierFrameTooLarge { .. }
        ) {
            FoldFailureClass::Invalid
        } else {
            FoldFailureClass::Ours
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Ours => "ours",
            Self::Invalid => "invalid",
        }
    }
}

/// The latest failed fold, retained only until that same device next folds successfully.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastFoldFailure {
    pub device: String,
    pub seq: u64,
    /// This device's clock when the failure was recorded, unix milliseconds.
    pub at: u64,
    pub reason: String,
    pub class: FoldFailureClass,
}

impl ChannelCounters {
    pub(crate) fn record_fold_failure(
        &mut self,
        device: &str,
        seq: u64,
        at: u64,
        class: FoldFailureClass,
        reason: &str,
    ) {
        self.fold_failures = self.fold_failures.saturating_add(1);
        match class {
            FoldFailureClass::Ours => {
                self.fold_failures_ours = self.fold_failures_ours.saturating_add(1);
            }
            FoldFailureClass::Invalid => {
                self.fold_failures_invalid = self.fold_failures_invalid.saturating_add(1);
            }
        }
        self.last_fold_failure = Some(LastFoldFailure {
            device: device.to_string(),
            seq,
            at,
            reason: bounded_one_line(reason, MAX_FOLD_FAILURE_REASON_BYTES),
            class,
        });
    }

    pub(crate) fn clear_fold_failure(&mut self, device: &str) {
        if self
            .last_fold_failure
            .as_ref()
            .is_some_and(|failure| failure.device == device)
        {
            self.last_fold_failure = None;
        }
    }

    /// The latest failure's device, sequence, time, class, and bounded one-line reason.
    pub fn last_fold_failure_parts(&self) -> Option<(&str, u64, u64, &'static str, &str)> {
        self.last_fold_failure.as_ref().map(|failure| {
            (
                failure.device.as_str(),
                failure.seq,
                failure.at,
                failure.class.as_str(),
                failure.reason.as_str(),
            )
        })
    }
}

fn bounded_one_line(reason: &str, cap: usize) -> String {
    let one_line = reason.split_whitespace().collect::<Vec<_>>().join(" ");
    if one_line.len() <= cap {
        return one_line;
    }
    let mut end = cap.saturating_sub('…'.len_utf8());
    while !one_line.is_char_boundary(end) {
        end = end.saturating_sub(1);
    }
    format!("{}…", &one_line[..end])
}

impl Default for HeadTable {
    fn default() -> HeadTable {
        HeadTable {
            version: HEAD_TABLE_VERSION,
            own: None,
            own_log: Vec::new(),
            store: None,
            rules: None,
            devices: BTreeMap::new(),
            nacks: BTreeMap::new(),
            dropped: DroppedHeads::default(),
            crossing_drop_groups: BTreeMap::new(),
            crossing_drop_overflows: BTreeMap::new(),
            evicted_totals: BTreeMap::new(),
            legacy_crossing_drops: BTreeMap::new(),
            channel: ChannelCounters::default(),
        }
    }
}

/// One of this device's own announces, as the steward lease view needs it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnAnnounce {
    pub seq: u64,
    pub root: BlobCid,
    /// This device's clock when it announced, unix milliseconds.
    pub at: u64,
    /// How many flow events of the channel store `root` was projected from. The store is
    /// append-only, so the head covers exactly its first `events` events.
    pub events: u64,
    /// The CID of the last of them (`None` when `events` is 0): the store's identity at that
    /// position. An entry whose `last` is not the store's `events`th event counted another store.
    #[serde(default)]
    pub last: Option<String>,
    /// The [`EventChain`] digest over all of them, in hex: `last` alone does not say what came
    /// before it. `None` when `events` is 0, and in an entry from before this field. An explicit
    /// `null`, which nothing here writes, reads as the digest of no log, so as a lost one.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_digest"
    )]
    pub digest: Option<String>,
}

/// Runs only when the field is there.
fn deserialize_digest<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Some(Option::deserialize(deserializer)?.unwrap_or_default()))
}

/// A store's flow events in append order, with a running digest over every one up to each position.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct EventChain {
    events: Vec<Cid>,
    digests: Vec<Output<Sha256>>,
}

impl EventChain {
    pub(crate) fn push(&mut self, cid: Cid) {
        let mut next = Sha256::new();
        if let Some(before) = self.digests.last() {
            next.update(before);
        }
        next.update(cid.to_bytes());
        self.digests.push(next.finalize());
        self.events.push(cid);
    }

    pub(crate) fn events(&self) -> &[Cid] {
        &self.events
    }

    /// Every running digest, one after the other.
    pub(crate) fn digest_bytes(&self) -> Vec<u8> {
        self.digests.iter().flatten().copied().collect()
    }

    /// The chain that [`EventChain::events`] and [`EventChain::digest_bytes`] gave; `None` unless
    /// there is one digest for each event.
    pub(crate) fn from_kept(events: Vec<Cid>, digests: &[u8]) -> Option<EventChain> {
        let digests = digests.chunks_exact(Sha256::output_size());
        if !digests.remainder().is_empty() || digests.len() != events.len() {
            return None;
        }
        Some(EventChain {
            digests: digests.map(Output::<Sha256>::clone_from_slice).collect(),
            events,
        })
    }

    /// The digest over all of them, in hex.
    pub(crate) fn digest(&self) -> Option<String> {
        self.digests.last().map(|digest| format!("{digest:x}"))
    }

    /// Whether `logged` counted this store: the first `logged.events` events here are the ones it
    /// counted. An entry without a digest vouches only for the last of them.
    pub(crate) fn counted(&self, logged: &OwnAnnounce) -> bool {
        let Some(last) = logged.events.checked_sub(1) else {
            return true;
        };
        let Ok(last) = usize::try_from(last) else {
            return false;
        };
        let same = |here: Option<String>, there: &Option<String>| here.is_some() && here == *there;
        same(self.events.get(last).map(ToString::to_string), &logged.last)
            && (logged.digest.is_none()
                || same(
                    self.digests.get(last).map(|digest| format!("{digest:x}")),
                    &logged.digest,
                ))
    }
}

/// Where this device's channel store is: the checkout `epr peer serve` projects, and its flow
/// log, both canonical paths.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorePlace {
    pub root: PathBuf,
    pub log: PathBuf,
}

/// The last head folded from one device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceHead {
    pub seq: u64,
    pub root: BlobCid,
    /// The device's own clock when it announced, unix milliseconds. Compared only with the same
    /// device's.
    pub at: u64,
    /// The highest `at` of any head folded from it, when that is above this head's: its clock was
    /// set back since. Absent in a table written before this field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highest_at: Option<u64>,
    /// Its acknowledgement vector: for each device, the highest seq it has folded from it.
    pub folded: BTreeMap<String, u64>,
    /// This device's clock when the head was folded, unix milliseconds.
    pub folded_at: u64,
    /// Events appended from this device so far.
    pub events_folded: u64,
    /// This peer's nack leaf for this device, read from the same signed channel root.
    #[serde(default)]
    pub nack: NackLeaf,
    /// The complete prefix this head covered. Missing or malformed coverage deliberately reads as
    /// `None`, preserving the pre-coverage reader behavior instead of refusing the head table.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_coverage"
    )]
    pub coverage: Option<FoldCoverage>,
}

/// The sender events covered by one completed [`DeviceHead`] fold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoldCoverage {
    /// Accepted events from this sender below [`Self::log_offset`].
    pub events: u64,
    /// The byte offset immediately after the captured `flows.jsonl` prefix. A record belongs to
    /// the prefix when its line-start offset is strictly less than this value.
    pub log_offset: u64,
}

fn deserialize_coverage<'de, D>(deserializer: D) -> Result<Option<FoldCoverage>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).ok())
}

/// Heads refused, by reason. Refused heads are never folded and never re-announced.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DroppedHeads {
    pub unadmitted: u64,
    pub forged: u64,
    pub rollback: u64,
    pub replayed: u64,
    pub malformed: u64,
}

/// Receiver-side allow-list refusals, grouped as device -> measure -> kind -> count and times.
pub type CrossingDrops = BTreeMap<String, BTreeMap<String, BTreeMap<String, CrossingDrop>>>;

/// Receiver-side allow-list refusals grouped first by the digest of the rules that refused them.
pub type CrossingDropGroups = BTreeMap<String, CrossingDrops>;

/// One receiver-side allow-list refusal counter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrossingDrop {
    pub count: u64,
    /// This device's clock at the first refusal, unix milliseconds.
    pub first_seen: u64,
    /// This device's clock at the latest refusal, unix milliseconds.
    pub last_seen: u64,
}

/// Refusals that could not receive their own persisted row in one rules-digest group.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrossingDropOverflow {
    pub count: u64,
    /// This device's clock at the first overflowed refusal, unix milliseconds.
    pub first_seen: u64,
    /// This device's clock at the latest overflowed refusal, unix milliseconds.
    pub last_seen: u64,
    /// Exact sender accounting retained without persisting another measure/kind row.
    pub devices: BTreeMap<String, CrossingDrop>,
}

/// Refusals retained after their rules-digest group has been evicted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvictedCrossingDropTotal {
    pub count: u64,
    /// This device's clock at the latest refusal in an evicted group, unix milliseconds.
    pub last_seen: u64,
}

impl HeadTable {
    /// The table's file name inside the peer state dir.
    pub const FILE_NAME: &'static str = "heads.json";

    /// Begin the list of unsettled devices in a table that has none, with every device it knows: the
    /// numbers of an older table can agree and hide a doubt. Each answer then takes one out.
    pub(crate) fn begin_unsettled(&mut self) {
        if self.channel.unsettled.is_none() {
            let known = self.devices.keys().chain(self.channel.advertised.keys());
            self.channel.unsettled = Some(known.cloned().collect());
        }
    }

    /// What is in doubt about `device`. A table without the list of unsettled devices names none.
    pub fn in_doubt(&self, device: &str) -> InDoubt {
        let nacks = self.nacks.get(device).cloned().unwrap_or_default();
        let unsettled = self.channel.unsettled.as_ref();
        InDoubt {
            root: self.devices.get(device).map(|head| head.root.clone()),
            unsettled: unsettled.is_some_and(|list| list.contains(device)),
            refused: &nacks.refused - &nacks.unrelated,
            quarantined: nacks.quarantined,
            another_root: unsettled
                .filter(|list| list.contains(device))
                .and_then(|_| self.channel.another_root.get(device).cloned()),
            parts_unread: self.has_parts_unread(device),
        }
    }

    /// What a person is shown of the doubt about `device`. `None` when no daemon that knows the rule
    /// wrote this table last: then nothing tells an old reason for doubt from a new one.
    pub fn shown_doubt(&self, device: &str) -> Option<ShownDoubt> {
        Some(ShownDoubt {
            device: device.to_string(),
            doubt: self.in_doubt(device),
            run: self.channel.run.clone()?,
            doubts: self.channel.doubts.get(device).copied().unwrap_or(0),
        })
    }

    /// Begin a run of the daemon: what a person was shown in an earlier one is not accepted.
    pub(crate) fn begin_run(&mut self) {
        self.channel.run = Some(crate::FetchRequest::fresh_nonce());
        self.channel.doubts.clear();
    }

    /// Forget the last head of every device `admitted` does not admit and mark it, returning their
    /// did:keys. `own` is this device ([`crate::Channel::forget_unadmitted`]).
    pub(crate) fn forget_unadmitted(
        &mut self,
        own: &str,
        admitted: impl Fn(&str) -> bool,
    ) -> Vec<String> {
        let forgotten: Vec<String> = self
            .devices
            .keys()
            .filter(|device| !admitted(device))
            .cloned()
            .collect();
        self.channel
            .event_lists
            .retain(|device, _| device == own || admitted(device));
        for device in &forgotten {
            self.devices.remove(device);
            self.doubt(device);
        }
        forgotten
    }

    /// Mark `device`: this device may lack a record of its until it is asked. Each call is one more
    /// reason for doubt, and ends what a person accepted before.
    pub(crate) fn doubt(&mut self, device: &str) {
        self.begin_unsettled();
        if let Some(unsettled) = &mut self.channel.unsettled {
            unsettled.insert(device.to_string());
        }
        *self.channel.doubts.entry(device.to_string()).or_default() += 1;
        self.channel.accepted.remove(device);
    }

    /// Begin the list of devices whose parts may not have been read, in a table that has none, with
    /// every recorded device, and mark each. Only then: a mark that a person took away stays away.
    pub(crate) fn begin_parts_unread(&mut self) {
        if self.channel.parts_unread.is_none() {
            let recorded: BTreeSet<String> = self.devices.keys().cloned().collect();
            for device in &recorded {
                self.doubt(device);
            }
            self.channel.parts_unread = Some(recorded);
        }
    }

    /// Whether parts of `device`'s recorded root may not have been read.
    pub(crate) fn has_parts_unread(&self, device: &str) -> bool {
        let unread = self.channel.parts_unread.as_ref();
        unread.is_some_and(|devices| devices.contains(device))
    }

    /// Count one distinct event refused by this device's crossing allow-list.
    pub fn record_crossing_drop(
        &mut self,
        rules_digest: &str,
        device: &str,
        measure: &str,
        kind: &str,
        at: u64,
    ) {
        let rows = self
            .crossing_drop_groups
            .entry(rules_digest.to_owned())
            .or_default();
        if let Some(drop) = rows
            .get_mut(device)
            .and_then(|measures| measures.get_mut(measure))
            .and_then(|kinds| kinds.get_mut(kind))
        {
            count_crossing_drop(drop, 1, at, at);
        } else if crossing_drop_row_count(rows) < MAX_CROSSING_DROP_ROWS_PER_RULE_GROUP {
            rows.entry(device.to_owned())
                .or_default()
                .entry(measure.to_owned())
                .or_default()
                .insert(
                    kind.to_owned(),
                    CrossingDrop {
                        count: 1,
                        first_seen: at,
                        last_seen: at,
                    },
                );
        } else {
            let overflow = self
                .crossing_drop_overflows
                .entry(rules_digest.to_owned())
                .or_default();
            count_overflow(overflow, device, 1, at, at);
        }
        self.trim_crossing_drop_groups();
    }

    /// The persisted receiver-side refusal rows for one rules digest, in deterministic order.
    pub fn crossing_drop_entries(
        &self,
        rules_digest: &str,
    ) -> impl Iterator<Item = (&str, &str, &str, &CrossingDrop)> {
        self.crossing_drop_groups
            .get(rules_digest)
            .into_iter()
            .flat_map(|rows| {
                rows.iter().flat_map(|(device, measures)| {
                    measures.iter().flat_map(move |(measure, kinds)| {
                        kinds.iter().map(move |(kind, drop)| {
                            (device.as_str(), measure.as_str(), kind.as_str(), drop)
                        })
                    })
                })
            })
    }

    /// The bounded rules groups in deterministic digest order.
    pub fn crossing_drop_rule_groups(&self) -> impl Iterator<Item = (&str, &CrossingDrops)> {
        self.crossing_drop_groups
            .iter()
            .map(|(digest, rows)| (digest.as_str(), rows))
    }

    /// The aggregate for distinct rows suppressed by one rules digest's persisted-row bound.
    pub fn crossing_drop_overflow(&self, rules_digest: &str) -> Option<&CrossingDropOverflow> {
        self.crossing_drop_overflows.get(rules_digest)
    }

    /// Running refusal totals from evicted rules generations, in sending-device order.
    pub fn evicted_crossing_drop_totals(
        &self,
    ) -> impl Iterator<Item = (&str, &EvictedCrossingDropTotal)> {
        self.evicted_totals
            .iter()
            .map(|(device, total)| (device.as_str(), total))
    }

    fn trim_crossing_drop_groups(&mut self) {
        while self.crossing_drop_groups.len() > MAX_CROSSING_DROP_RULE_GROUPS {
            let Some(oldest) = self
                .crossing_drop_groups
                .iter()
                .min_by_key(|(digest, rows)| {
                    (
                        crossing_drop_latest(rows).max(
                            self.crossing_drop_overflows
                                .get(*digest)
                                .map_or(0, |overflow| overflow.last_seen),
                        ),
                        digest.as_str(),
                    )
                })
                .map(|(digest, _)| digest.clone())
            else {
                break;
            };
            if let Some(rows) = self.crossing_drop_groups.remove(&oldest) {
                self.remember_evicted_rows(rows);
            }
            if let Some(overflow) = self.crossing_drop_overflows.remove(&oldest) {
                self.remember_evicted_overflow(overflow);
            }
        }
    }

    fn normalize_crossing_drop_rows(&mut self) {
        for (digest, rows) in &mut self.crossing_drop_groups {
            let overflow = self
                .crossing_drop_overflows
                .entry(digest.clone())
                .or_default();
            while crossing_drop_row_count(rows) > MAX_CROSSING_DROP_ROWS_PER_RULE_GROUP {
                let Some((device, measure, kind, drop)) = pop_last_crossing_drop(rows) else {
                    break;
                };
                count_overflow(
                    overflow,
                    &device,
                    drop.count,
                    drop.first_seen,
                    drop.last_seen,
                );
                remove_empty_crossing_drop_maps(rows, &device, &measure, &kind);
            }
        }
        self.crossing_drop_overflows.retain(|digest, overflow| {
            self.crossing_drop_groups.contains_key(digest) && overflow.count > 0
        });
    }

    fn remember_evicted_rows(&mut self, rows: CrossingDrops) {
        for (device, measures) in rows {
            for kinds in measures.into_values() {
                for drop in kinds.into_values() {
                    self.remember_evicted(&device, drop.count, drop.last_seen);
                }
            }
        }
    }

    fn remember_evicted_overflow(&mut self, overflow: CrossingDropOverflow) {
        for (device, drop) in overflow.devices {
            self.remember_evicted(&device, drop.count, drop.last_seen);
        }
    }

    fn remember_evicted(&mut self, device: &str, count: u64, last_seen: u64) {
        let total = self.evicted_totals.entry(device.to_owned()).or_default();
        total.count = total.count.saturating_add(count);
        total.last_seen = total.last_seen.max(last_seen);
    }

    fn migrate_legacy_crossing_drops(&mut self) {
        let legacy = std::mem::take(&mut self.legacy_crossing_drops);
        if legacy.is_empty() {
            return;
        }
        let unknown = self
            .crossing_drop_groups
            .entry("unknown".to_owned())
            .or_default();
        merge_crossing_drops(unknown, legacy);
        self.normalize_crossing_drop_rows();
        self.trim_crossing_drop_groups();
    }

    /// The table persisted in `dir`, or an empty one when there is none yet.
    ///
    /// # Errors
    ///
    /// [`PeerError::HeadTableIo`] when it cannot be read; [`PeerError::HeadTableInvalid`] when it
    /// does not parse. A table that does not parse is never reset: its own `seq` is what keeps
    /// this device's heads increasing.
    pub fn load(dir: &Path) -> Result<HeadTable, PeerError> {
        let path = dir.join(Self::FILE_NAME);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(HeadTable::default()),
            Err(source) => return Err(PeerError::HeadTableIo { path, source }),
        };
        let mut table: HeadTable =
            serde_json::from_str(&text).map_err(|e| PeerError::HeadTableInvalid {
                path,
                reason: e.to_string(),
            })?;
        table.migrate_legacy_crossing_drops();
        table.normalize_crossing_drop_rows();
        table.trim_crossing_drop_groups();
        Ok(table)
    }

    /// Persist the table in `dir`, replacing the previous one atomically (a reader sees the old
    /// table or the new one, never half of either).
    ///
    /// # Errors
    ///
    /// [`PeerError::HeadTableIo`] when the directory or the file cannot be written.
    pub fn save(&self, dir: &Path) -> Result<(), PeerError> {
        let path = dir.join(Self::FILE_NAME);
        let io_error = |path: &Path| {
            let path = path.to_path_buf();
            move |source| PeerError::HeadTableIo { path, source }
        };
        fs::create_dir_all(dir).map_err(io_error(dir))?;
        let mut persisted = self.clone();
        persisted.normalize_crossing_drop_rows();
        persisted.trim_crossing_drop_groups();
        let text =
            serde_json::to_string_pretty(&persisted).map_err(|e| PeerError::HeadTableInvalid {
                path: path.clone(),
                reason: e.to_string(),
            })?;
        let tmp = dir.join(format!(".{}.{}.tmp", Self::FILE_NAME, std::process::id()));
        let written = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&tmp)
            .and_then(|mut file| {
                file.write_all(text.as_bytes())?;
                file.write_all(b"\n")?;
                file.sync_all()
            })
            .and_then(|()| fs::rename(&tmp, &path))
            .and_then(|()| File::open(dir)?.sync_all());
        if written.is_err() {
            // Best effort: the write error is the one worth reporting.
            let _ = fs::remove_file(&tmp);
        }
        written.map_err(io_error(&path))
    }
}

fn crossing_drop_row_count(rows: &CrossingDrops) -> usize {
    rows.values()
        .flat_map(BTreeMap::values)
        .map(BTreeMap::len)
        .sum()
}

fn count_crossing_drop(drop: &mut CrossingDrop, count: u64, first_seen: u64, last_seen: u64) {
    drop.count = drop.count.saturating_add(count);
    drop.first_seen = drop.first_seen.min(first_seen);
    drop.last_seen = drop.last_seen.max(last_seen);
}

fn count_overflow(
    overflow: &mut CrossingDropOverflow,
    device: &str,
    count: u64,
    first_seen: u64,
    last_seen: u64,
) {
    if overflow.count == 0 {
        overflow.first_seen = first_seen;
    } else {
        overflow.first_seen = overflow.first_seen.min(first_seen);
    }
    overflow.count = overflow.count.saturating_add(count);
    overflow.last_seen = overflow.last_seen.max(last_seen);
    let device_total = overflow
        .devices
        .entry(device.to_owned())
        .or_insert(CrossingDrop {
            count: 0,
            first_seen,
            last_seen,
        });
    count_crossing_drop(device_total, count, first_seen, last_seen);
}

fn pop_last_crossing_drop(
    rows: &mut CrossingDrops,
) -> Option<(String, String, String, CrossingDrop)> {
    let (device, measures) = rows.last_key_value()?;
    let (measure, kinds) = measures.last_key_value()?;
    let (kind, drop) = kinds.last_key_value()?;
    Some((device.clone(), measure.clone(), kind.clone(), *drop))
}

fn remove_empty_crossing_drop_maps(
    rows: &mut CrossingDrops,
    device: &str,
    measure: &str,
    kind: &str,
) {
    let remove_measure = rows
        .get_mut(device)
        .and_then(|measures| measures.get_mut(measure))
        .is_some_and(|kinds| {
            kinds.remove(kind);
            kinds.is_empty()
        });
    let remove_device = if remove_measure {
        rows.get_mut(device).is_some_and(|measures| {
            measures.remove(measure);
            measures.is_empty()
        })
    } else {
        false
    };
    if remove_device {
        rows.remove(device);
    }
}

fn crossing_drop_latest(rows: &CrossingDrops) -> u64 {
    rows.values()
        .flat_map(BTreeMap::values)
        .flat_map(BTreeMap::values)
        .map(|drop| drop.last_seen)
        .max()
        .unwrap_or(0)
}

fn merge_crossing_drops(target: &mut CrossingDrops, source: CrossingDrops) {
    for (device, measures) in source {
        for (measure, kinds) in measures {
            for (kind, incoming) in kinds {
                let drop = target
                    .entry(device.clone())
                    .or_default()
                    .entry(measure.clone())
                    .or_default()
                    .entry(kind)
                    .or_insert(CrossingDrop {
                        count: 0,
                        first_seen: incoming.first_seen,
                        last_seen: incoming.last_seen,
                    });
                drop.count = drop.count.saturating_add(incoming.count);
                drop.first_seen = drop.first_seen.min(incoming.first_seen);
                drop.last_seen = drop.last_seen.max(incoming.last_seen);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbers(rows: &[(&str, u64)], advertised: &[(&str, u64)]) -> HeadTable {
        let mut table = HeadTable::default();
        for (device, seq) in rows {
            table.devices.insert(
                device.to_string(),
                DeviceHead {
                    seq: *seq,
                    root: BlobCid::compute(b"a root"),
                    at: 1,
                    highest_at: None,
                    folded: BTreeMap::new(),
                    folded_at: 1,
                    events_folded: 0,
                    nack: NackLeaf::default(),
                    coverage: None,
                },
            );
        }
        for (device, seq) in advertised {
            table.channel.advertised.insert(device.to_string(), *seq);
        }
        table
    }

    #[test]
    fn a_table_without_the_list_begins_it_with_every_device_and_only_once() {
        let mut table = numbers(
            &[("same", 7), ("ahead", 7), ("unsaid", 7)],
            &[("same", 7), ("ahead", 8), ("never folded", 3)],
        );
        let dir = tempfile::tempdir().expect("dir");
        table.save(dir.path()).expect("saves");
        let text = std::fs::read_to_string(dir.path().join(HeadTable::FILE_NAME)).expect("text");
        assert!(!text.contains("unsettled"), "{text}");
        assert_eq!(HeadTable::load(dir.path()).expect("loads"), table);

        table.begin_unsettled();
        let marked = ["ahead", "never folded", "same", "unsaid"].map(str::to_string);
        assert_eq!(table.channel.unsettled, Some(BTreeSet::from(marked)));
        table.save(dir.path()).expect("saves");
        let mut table = HeadTable::load(dir.path()).expect("loads");
        // A person took one out by hand, and it stays out.
        let list = table.channel.unsettled.as_mut().expect("a list");
        assert!(list.remove("ahead"));
        table.save(dir.path()).expect("saves");
        let mut table = HeadTable::load(dir.path()).expect("loads");
        table.begin_unsettled();
        let marked = ["never folded", "same", "unsaid"].map(str::to_string);
        assert_eq!(table.channel.unsettled, Some(BTreeSet::from(marked)));
    }

    /// An older epr drops the list when it saves, so a second upgrade begins it again.
    #[test]
    fn each_upgrade_marks_every_recorded_device_once() {
        let mut table = numbers(&[("one", 7), ("two", 7)], &[("only heard", 3)]);
        table.channel.unsettled = Some(BTreeSet::new());
        let recorded = Some(BTreeSet::from(["one", "two"].map(str::to_string)));
        for upgrade in 1..=2 {
            table.begin_parts_unread();
            assert_eq!(table.channel.unsettled, recorded, "upgrade {upgrade}");
            assert_eq!(table.channel.parts_unread, recorded, "upgrade {upgrade}");
            // A restart keeps the list and marks nobody again.
            table.channel.unsettled = Some(BTreeSet::new());
            let dir = tempfile::tempdir().expect("dir");
            table.save(dir.path()).expect("saves");
            table = HeadTable::load(dir.path()).expect("loads");
            table.begin_parts_unread();
            assert_eq!(table.channel.unsettled, Some(BTreeSet::new()));
            assert_eq!(table.channel.parts_unread, recorded);
            table.channel.parts_unread = None;
        }
    }

    /// One mark in a table without the list does not hide that nobody else has confirmed.
    #[test]
    fn a_first_mark_marks_every_known_device() {
        let mut table = numbers(&[("same", 7)], &[("same", 7)]);
        table.doubt("another");
        let marked = ["another", "same"].map(str::to_string);
        assert_eq!(table.channel.unsettled, Some(BTreeSet::from(marked)));
    }
}

#[cfg(test)]
mod event_chain_tests {
    use super::*;

    fn chain(events: &[&str]) -> EventChain {
        let mut chain = EventChain::default();
        for event in events {
            chain.push(*BlobCid::compute(event.as_bytes()).as_cid());
        }
        chain
    }

    fn announced(chain: &EventChain) -> OwnAnnounce {
        OwnAnnounce {
            seq: 1,
            root: BlobCid::compute(b"a root"),
            at: 1,
            events: chain.events().len() as u64,
            last: chain.events().last().map(ToString::to_string),
            digest: chain.digest(),
        }
    }

    /// A halt and a record folded from a sibling were announced together. The log came back from a
    /// copy without the halt, another record was written, and the sibling's was folded again.
    #[test]
    fn a_record_lost_before_the_last_one_is_noticed() {
        let whole = announced(&chain(&["claim", "halt", "folded"]));
        assert!(chain(&["claim", "halt", "folded"]).counted(&whole));
        assert!(chain(&["claim", "halt", "folded", "later"]).counted(&whole));
        assert!(!chain(&["claim", "halt"]).counted(&whole));
        assert!(!chain(&["claim", "other", "folded"]).counted(&whole));
        assert!(!chain(&["other", "halt", "folded"]).counted(&whole));
        // An entry from before the digest vouches only for the last one.
        let older = OwnAnnounce {
            digest: None,
            ..whole
        };
        assert!(chain(&["claim", "other", "folded"]).counted(&older));
        let mut written = serde_json::to_value(&older).unwrap();
        assert_eq!(written.get("digest"), None);
        let read = |entry: &serde_json::Value| -> OwnAnnounce {
            serde_json::from_value(entry.clone()).unwrap()
        };
        assert_eq!(read(&written), older);
        // A digest that says nothing vouches for no log.
        written["digest"] = serde_json::Value::Null;
        assert!(!chain(&["claim", "halt", "folded"]).counted(&read(&written)));
        assert!(!chain(&["claim", "halt", "other"]).counted(&older));
        assert!(chain(&["any"]).counted(&announced(&chain(&[]))));
    }
}
