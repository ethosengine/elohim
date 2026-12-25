//! The channel's announce rhythm and how a device judges the heads it hears (spec §3.2–§3.3).
//!
//! A device announces after each change of its own channel root (debounced, [`ANNOUNCE_DEBOUNCE`])
//! and every [`REANNOUNCE_EVERY`] regardless, each time with a fresh `seq`. Folding another
//! device's head whose root moved schedules a re-announce, so its acknowledgement (`folded`)
//! reaches the sender within a couple of seconds. A head whose root did not move (a periodic
//! re-announce, or the other device acknowledging us) is recorded but not answered at once:
//! acknowledging an acknowledgement would have two devices re-announce to each other forever.
//! The periodic re-announce carries it.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use elohim_epr_rea::SignatureVerifier;
use eprfs_core::BlobCid;
use iroh_gossip::TopicId;

use crate::admission::Admission;
use crate::error::PeerError;
use crate::fold::RefusedCrossing;
use crate::head::{ChannelHead, HeadSigner};
use crate::head_table::{
    AcceptedDoubt, ChannelCounters, DeviceHead, FoldCoverage, HeadTable, NackLeaf, OwnAnnounce,
    ShownDoubt, OWN_LOG_LEN,
};

/// How long a change waits for others before it is announced.
pub const ANNOUNCE_DEBOUNCE: Duration = Duration::from_secs(1);

/// How often a device announces with nothing changed: its liveness for the others' freshness.
pub const REANNOUNCE_EVERY: Duration = Duration::from_secs(30);

/// The topic prefix the steward channel's topic id is derived from.
pub const TOPIC_PREFIX: &str = "elohim/steward-channel/1/";

/// The gossip topic of one person's devices: `blake3("elohim/steward-channel/1/" ‖ chain_root)`.
pub fn topic_for(chain_root: &str) -> TopicId {
    let mut hasher = blake3::Hasher::new();
    hasher.update(TOPIC_PREFIX.as_bytes());
    hasher.update(chain_root.as_bytes());
    TopicId::from_bytes(*hasher.finalize().as_bytes())
}

/// What a device does with a head it heard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeadVerdict {
    /// From an admitted device, signed by it, newer than the last folded: fold it.
    Fold,
    /// This device's own head heard back: ignored, not counted.
    Own,
    /// From a device admission does not admit now (unknown, superseded or contested): dropped
    /// and counted.
    Unadmitted,
    /// Its signature does not verify against the device it names: dropped and counted.
    Forged,
    /// A lower `seq` than the last folded from that device: dropped and counted. Not a replay when
    /// it is newer by that device's own clock: see [`Channel::judge`].
    Rollback,
    /// The same `seq` as the last folded: dropped and counted, on the same condition.
    Replayed,
}

/// One device's side of the channel: its own head's rhythm and what it has folded from the others.
#[derive(Debug, Clone)]
pub struct Channel {
    device: String,
    table: HeadTable,
    /// This device's current channel root, once projected.
    root: Option<BlobCid>,
    /// How many flow events the current root was projected from, and the CID of the last.
    covers: u64,
    covers_last: Option<String>,
    covers_digest: Option<String>,
    /// When a change first waited to be announced.
    pending_since: Option<Instant>,
    last_announced: Option<Instant>,
    /// The highest of this device's seqs another admitted device has acknowledged folding. A
    /// device whose head table was lost resumes above it, so its next head is not refused as a
    /// rollback; no clock is compared.
    acked_floor: u64,
}

impl Channel {
    /// The channel of `device` (its did:key), resuming from a persisted `table`.
    pub fn new(device: String, table: HeadTable) -> Channel {
        Channel {
            device,
            table,
            root: None,
            covers: 0,
            covers_last: None,
            covers_digest: None,
            pending_since: None,
            last_announced: None,
            acked_floor: 0,
        }
    }

    pub fn table(&self) -> &HeadTable {
        &self.table
    }

    /// The persisted rules state for daemon reload bookkeeping.
    pub(crate) fn rules_state_mut(&mut self) -> &mut Option<crate::rules::RulesState> {
        &mut self.table.rules
    }

    /// Add refusals for `author` and count each newly refused crossing once. True only when the
    /// projected nack set changed.
    /// Take out of `author`'s refusal set every CID now held from it: a leaf refused under older
    /// rules and admitted under the current ones is no longer nacked (design §9). Whether the
    /// set changed, so the nack leaf is reprojected.
    pub fn unnack(&mut self, author: &str, held: &[cid::Cid]) -> bool {
        let Some(state) = self.table.nacks.get_mut(author) else {
            return false;
        };
        let mut changed = false;
        for cid in held {
            state.unrelated.remove(&cid.to_string());
            changed |= state.refused.remove(&cid.to_string());
        }
        changed
    }

    pub fn nack(
        &mut self,
        rules_digest: &str,
        author: &str,
        refused_cids: &[cid::Cid],
        refused_crossings: &[RefusedCrossing],
        quarantined: impl IntoIterator<Item = String>,
        at: u64,
    ) -> bool {
        let mut fresh = Vec::new();
        let changed = {
            let state = self.table.nacks.entry(author.to_string()).or_default();
            let mut changed = false;
            for cid in refused_cids {
                // Only the designated closed-schema validator can exclude a refusal.
                // A relabelled or malformed event remains relevant, even on reclassification.
                if refused_crossings
                    .iter()
                    .any(|row| row.cid == *cid && row.validated_station)
                {
                    changed |= state.unrelated.insert(cid.to_string());
                } else {
                    changed |= state.unrelated.remove(&cid.to_string());
                }
                if state.refused.insert(cid.to_string()) {
                    if let Some(crossing) = refused_crossings.iter().find(|row| row.cid == *cid) {
                        fresh.push(crossing);
                    }
                    changed = true;
                }
            }
            for cid in quarantined {
                changed |= state.quarantined.insert(cid);
            }
            changed
        };
        for crossing in fresh {
            self.table.record_crossing_drop(
                rules_digest,
                author,
                &crossing.measure,
                &crossing.kind,
                at,
            );
        }
        changed
    }

    /// The channel-health counters, for the daemon to record projection and fold failures in.
    pub fn counters_mut(&mut self) -> &mut ChannelCounters {
        &mut self.table.channel
    }

    /// The last folded `(seq, root)` from `device`.
    pub fn last_folded(&self, device: &str) -> Option<(u64, &BlobCid)> {
        self.table
            .devices
            .get(device)
            .map(|head| (head.seq, &head.root))
    }

    /// The nack leaf read from `device`'s last folded head. An unchanged root carries the same
    /// leaf, so a periodic head can advance its acknowledgement without reading the tier again.
    pub fn last_peer_nack(&self, device: &str) -> Option<&NackLeaf> {
        self.table.devices.get(device).map(|head| &head.nack)
    }

    /// Judge a head heard on the topic, counting every refusal in the table. The signature is
    /// checked before the order, so a forged head with a high `seq` counts as forged.
    ///
    /// Each verified head that names another root than the recorded one marks its device as
    /// unsettled ([`ChannelCounters::unsettled`]), whatever its `seq`, its `at` and the verdict: a
    /// number cannot say which root is in doubt. Only [`Channel::settle`] and a person
    /// ([`Channel::accept_doubt`]) take the mark away. A device that is not admitted but still
    /// recorded gets that mark and nothing else: while the roster cannot be read nobody is admitted,
    /// and its news would be dropped without a trace. The rest of this text is about `advertised`,
    /// which readers other than the stop's compare.
    ///
    /// A device whose head table was lost counts from 1 again, and what it announces then is news
    /// though its `seq` is not above the last folded. Such a head names another root and an `at`
    /// above every one folded from that device, and it leaves that device's last fold incomplete
    /// until a head of its is folded. `at` is signed and is compared only with the same device's
    /// `at`, never with this clock.
    ///
    /// Whoever resends a head cannot change it, and one folded here before is never above the
    /// highest `at`, so resending it changes nothing. A head never folded here can count after that
    /// device's clock was set back, if it was signed before that with a higher `at`. Each time it is
    /// resent it counts until the next fold, and that ends when a head with a higher `at` is folded.
    /// A device that counts again with a clock below the highest `at` is not noticed until its
    /// `seq` or its clock has climbed past, by `advertised`. One that counts again while an older
    /// head of its with a higher `seq` is being folded leaves no trace there once that fold ends,
    /// until it announces again. The mark notices both.
    pub fn judge(
        &mut self,
        head: &ChannelHead,
        admission: &Admission,
        verifier: &dyn SignatureVerifier,
    ) -> HeadVerdict {
        let verdict = if head.device == self.device {
            HeadVerdict::Own
        } else if !admission.admits_device(&head.device) {
            if self.last_folded(&head.device).is_some()
                && self.names_another_root(head)
                && head.verify(&head.device, verifier).is_ok()
            {
                self.doubt_for(head);
            }
            HeadVerdict::Unadmitted
        } else if head.verify(&head.device, verifier).is_err() {
            HeadVerdict::Forged
        } else {
            match self.last_folded(&head.device) {
                Some((last, _)) if head.seq < last => HeadVerdict::Rollback,
                Some((last, _)) if head.seq == last => HeadVerdict::Replayed,
                _ => HeadVerdict::Fold,
            }
        };
        if matches!(
            verdict,
            HeadVerdict::Fold | HeadVerdict::Rollback | HeadVerdict::Replayed
        ) {
            self.acknowledged(head);
            if self.names_another_root(head) {
                self.doubt_for(head);
            }
            let advertised = self
                .table
                .channel
                .advertised
                .entry(head.device.clone())
                .or_default();
            *advertised = (*advertised).max(head.seq);
            if let Some(last) = self.table.devices.get(&head.device) {
                let highest_at = last.highest_at.unwrap_or(last.at);
                if head.root != last.root && head.at > highest_at {
                    // One past the last folded, which only a fold can reach.
                    *advertised = (*advertised).max(last.seq.saturating_add(1));
                }
            }
        }
        let dropped = &mut self.table.dropped;
        match verdict {
            HeadVerdict::Unadmitted => dropped.unadmitted += 1,
            HeadVerdict::Forged => dropped.forged += 1,
            HeadVerdict::Rollback => dropped.rollback += 1,
            HeadVerdict::Replayed => dropped.replayed += 1,
            HeadVerdict::Fold | HeadVerdict::Own => {}
        }
        verdict
    }

    /// Whether `head` names another root than the one recorded of its device, or none is recorded.
    pub(crate) fn names_another_root(&self, head: &ChannelHead) -> bool {
        self.last_folded(&head.device)
            .is_none_or(|(_, root)| *root != head.root)
    }

    /// Whether `device` has yet to say that its recorded root is its latest.
    pub(crate) fn is_unsettled(&self, device: &str) -> bool {
        self.table
            .channel
            .unsettled
            .as_ref()
            .is_none_or(|unsettled| unsettled.contains(device))
    }

    /// Mark `device` as unsettled: this device may lack a record of its.
    pub fn doubt(&mut self, device: &str) {
        self.table.doubt(device);
    }

    /// Mark the device of `head`, a verified one that names another root than the recorded one, and
    /// keep that root: a person is told that this device does not have it.
    pub(crate) fn doubt_for(&mut self, head: &ChannelHead) {
        self.doubt(&head.device);
        let named = &mut self.table.channel.another_root;
        named.insert(head.device.clone(), head.root.clone());
    }

    /// Whether a person may still accept `shown`.
    ///
    /// # Errors
    ///
    /// Why not: more was heard since, or the table no longer says the same.
    pub(crate) fn still_shows(&self, shown: &ShownDoubt) -> Result<(), &'static str> {
        let now = self.table.shown_doubt(&shown.device);
        let Some(now) = now.filter(|now| now.run == shown.run) else {
            return Err("`epr peer serve` was started after the doubt was shown");
        };
        if now.doubts != shown.doubts {
            return Err("that device gave a new reason for doubt after this one was shown");
        }
        if now.doubt != shown.doubt {
            return Err("what is recorded of that device has changed since it was shown");
        }
        Ok(())
    }

    /// A person took what was `shown` upon themselves, as `event` in this device's flow log says.
    /// Take away the device's mark and the records named there, and nothing else. What brings a doubt
    /// back is as it was, and parts that were not read here stay to be read. The caller has asked [`Channel::still_shows`].
    pub(crate) fn accept_doubt(&mut self, shown: &ShownDoubt, event: String) {
        let ShownDoubt { device, doubt, .. } = shown;
        self.unmark(device);
        let channel = &mut self.table.channel;
        let accepted = &mut channel.accepted;
        accepted.insert(device.clone(), AcceptedDoubt { event });
        if doubt.has_records() {
            channel.to_list_whole.insert(device.clone());
        }
        if let Some(nacks) = self.table.nacks.get_mut(device) {
            nacks.refused.retain(|cid| !doubt.refused.contains(cid));
            nacks
                .quarantined
                .retain(|cid| !doubt.quarantined.contains(cid));
        }
    }

    /// A fold that listed all that `device` offers ended well.
    pub(crate) fn listed_whole(&mut self, device: &str) {
        self.table.channel.to_list_whole.remove(device);
    }

    /// Take away `device`'s mark, and the root that is missing here with it.
    fn unmark(&mut self, device: &str) {
        if let Some(unsettled) = &mut self.table.channel.unsettled {
            unsettled.remove(device);
        }
        self.table.channel.another_root.remove(device);
    }

    /// `device` answered that its recorded root is its latest, and no head with another root was
    /// heard since it was asked: take its mark away. The highest number heard becomes the recorded
    /// one, so that a device that counts again from 1 is not in doubt until it passes its old
    /// number.
    pub fn settle(&mut self, device: &str) {
        let Some(seq) = self.table.devices.get(device).map(|head| head.seq) else {
            return;
        };
        self.unmark(device);
        self.table.channel.accepted.remove(device);
        self.table
            .channel
            .advertised
            .insert(device.to_string(), seq);
    }

    /// A verified head from another device acknowledges this device up to `folded[me]`. When that
    /// is at or past this device's next seq (its head table was lost), the next head goes above it,
    /// soon.
    fn acknowledged(&mut self, head: &ChannelHead) {
        let Some(&acked) = head.folded.get(&self.device) else {
            return;
        };
        if acked > self.own_seq() && acked > self.acked_floor {
            self.acked_floor = acked;
            self.schedule(Instant::now());
        }
    }

    fn own_seq(&self) -> u64 {
        self.table.own.as_ref().map_or(0, |own| own.seq)
    }

    /// Count a message on the topic that is not a head.
    pub fn malformed(&mut self) {
        self.table.dropped.malformed += 1;
    }

    /// Record that `head` (judged [`HeadVerdict::Fold`]) was folded, appending `appended` events,
    /// at `folded_at` (this device's clock, unix milliseconds). When its root moved, a
    /// re-announce is scheduled so the acknowledgement reaches its device.
    ///
    /// A new `coverage` counts every record held from the device, also one that an unfinished fold
    /// of another root left, so it marks the device as unsettled until that is asked.
    pub fn folded(
        &mut self,
        head: &ChannelHead,
        appended: u64,
        coverage: Option<FoldCoverage>,
        nack: NackLeaf,
        folded_at: u64,
        now: Instant,
    ) {
        if coverage.is_some() {
            self.doubt(&head.device);
            if let Some(unread) = &mut self.table.channel.parts_unread {
                unread.remove(&head.device);
            }
            let named = &mut self.table.channel.another_root;
            if named.get(&head.device) == Some(&head.root) {
                named.remove(&head.device);
            }
        }
        let previous = self.table.devices.get(&head.device);
        let moved = previous.is_none_or(|previous| previous.root != head.root);
        let events_folded = previous.map_or(0, |previous| previous.events_folded) + appended;
        let highest_at = previous
            .map(|previous| previous.highest_at.unwrap_or(previous.at))
            .filter(|highest| *highest > head.at);
        // An unchanged-root announcement names the same complete event set, so retain its prefix.
        // A moved root receives coverage only from the successful fold that verified it.
        let coverage = coverage.or_else(|| {
            previous
                .filter(|previous| previous.root == head.root)
                .and_then(|previous| previous.coverage)
        });
        self.table.devices.insert(
            head.device.clone(),
            DeviceHead {
                seq: head.seq,
                root: head.root.clone(),
                at: head.at,
                highest_at,
                folded: head.folded.clone(),
                folded_at,
                events_folded,
                nack,
                coverage,
            },
        );
        if moved {
            self.schedule(now);
        }
    }

    /// Forget the last head of every device `admitted` no longer admits, returning their
    /// did:keys: a contested device's seq is no longer recorded or carried in this device's
    /// heads. Done after a roster reload that read the roster (an unreadable roster admits
    /// nobody, and forgetting every device on it would cost every acknowledgement), and at the
    /// start, for a roster that changed while the daemon was down.
    ///
    /// Each device forgotten is marked: with no recorded root, what it announces while it is off
    /// the roster leaves no trace. If it is admitted again it stays in doubt until it is folded and
    /// asked.
    pub fn forget_unadmitted(&mut self, admitted: impl Fn(&str) -> bool) -> Vec<String> {
        self.table.forget_unadmitted(&self.device, admitted)
    }

    /// This device's channel root is now `root`; a change is announced after the debounce.
    pub fn changed(&mut self, root: BlobCid, now: Instant) {
        if self.root.as_ref() != Some(&root) {
            self.root = Some(root);
            self.schedule(now);
        }
    }

    /// The current root was projected from the store's first `events` flow events, the last of
    /// them `last` (its CID), all of them under `digest`. Recorded in [`HeadTable::own_log`] with
    /// the first head that announces each new root, so the lease view can tell which head first
    /// carried a claim, and over which store. Called after every projection, whether or not the
    /// root moved.
    pub fn covers(&mut self, events: u64, last: Option<String>, digest: Option<String>) {
        self.covers = events;
        self.covers_last = last;
        self.covers_digest = digest;
    }

    /// A neighbour joined the topic: it hears the current head within the debounce.
    pub fn neighbor_up(&mut self, now: Instant) {
        self.schedule(now);
    }

    fn schedule(&mut self, now: Instant) {
        self.pending_since.get_or_insert(now);
    }

    /// Whether a head is due now: a change has waited out the debounce, or the periodic
    /// re-announce has come round. Never before this device has a root.
    pub fn due(&self, now: Instant) -> bool {
        if self.root.is_none() {
            return false;
        }
        let debounced = self
            .pending_since
            .is_some_and(|since| now.saturating_duration_since(since) >= ANNOUNCE_DEBOUNCE);
        // Before the first announcement the change itself is pending, so only the debounce
        // applies.
        let periodic = self
            .last_announced
            .is_some_and(|last| now.saturating_duration_since(last) >= REANNOUNCE_EVERY);
        debounced || periodic
    }

    /// Sign this device's next head (`seq` one past the last announced, `folded` from every
    /// device folded so far) at `at` (unix milliseconds), and record it as announced. `None`
    /// before this device has a root.
    ///
    /// # Errors
    ///
    /// [`PeerError::HeadFrame`] when the head does not encode.
    pub fn announce(
        &mut self,
        now: Instant,
        at: u64,
        signer: &HeadSigner,
    ) -> Result<Option<ChannelHead>, PeerError> {
        let Some(root) = self.root.clone() else {
            return Ok(None);
        };
        // Saturating: an admitted device acknowledging u64::MAX cannot overflow this device's seq.
        let seq = self.own_seq().max(self.acked_floor).saturating_add(1);
        let folded: BTreeMap<String, u64> = self
            .table
            .devices
            .iter()
            .map(|(device, head)| (device.clone(), head.seq))
            .collect();
        let head = ChannelHead::sign(self.device.clone(), root, seq, at, folded, signer)?;
        // Only a new root is logged: the entry that first carried each event is kept, and the
        // periodic re-announce of an unchanged root never pushes it out.
        if self.table.own_log.last().map(|logged| &logged.root) != Some(&head.root) {
            self.table.own_log.push(OwnAnnounce {
                seq,
                root: head.root.clone(),
                at,
                events: self.covers,
                last: self.covers_last.clone(),
                digest: self.covers_digest.clone(),
            });
            let excess = self.table.own_log.len().saturating_sub(OWN_LOG_LEN);
            self.table.own_log.drain(..excess);
        }
        self.table.own = Some(head.clone());
        self.pending_since = None;
        self.last_announced = Some(now);
        Ok(Some(head))
    }
}
