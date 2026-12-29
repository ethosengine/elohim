//! The fold: another device's crossing events, read from its tier and appended to this device's
//! own flow store with provenance `via:<device>` (spec §3.3).
//!
//! Fetching first verifies the directory spine from the announced root to `channel/events`. A diff
//! is accepted only when applying it to the cached node for its exact base root reproduces the
//! verified new events-node CID; otherwise a full, CID-checked listing is used. Every leaf is then
//! checked three ways before it is folded: the tier client checks its bytes hash to its CID and
//! that it is at the path asked; here its name must be that CID, and its bytes must be a FlowEvent
//! whose canonical encoding they are. Appending is idempotent by event CID: a replay or duplicate
//! announce appends nothing.
//!
//! A list too long for one node is split: `channel/parts/<n>` holds what `channel/events` does not.
//! Each part is joined to the announced root and checked as `channel/events` is. The fold is
//! complete only when all of them are covered; a part that cannot be read leaves it incomplete and
//! holds back nothing else. The parts of the last complete fold are not listed again.

use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead as _, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use cid::Cid;
use elohim_epr_rea::model::canonical_bytes;
use elohim_epr_rea::{atom_cid, FlowEvent, FlowRecord, FlowStore, SidecarFlowStore};
use eprfs_core::{
    encode_tree, BlobCid, DirListing, TreeEntry, TreeEntryKind, TreeLimits, TreeNode, TreePath,
    View,
};
use iroh::endpoint::{Connection, VarInt};
use iroh::{Endpoint, EndpointAddr as NodeAddr};
use tokio::task::JoinSet;
use tokio::time::Instant;

use crate::allow::{crossing_kind, via_device, without_via, CrossingAllowList, VIA_SLOT};
use crate::channel::{
    CHANNEL_EVENTS, CHANNEL_NACKS, CHANNEL_PARTS, MAX_BINDING_BYTES, MAX_CHANNEL_PARTS,
};
use crate::error::PeerError;
use crate::gate::SharedAdmission;
use crate::head_table::{FoldFailureClass, NackLeaf, MAX_NACK_CIDS};
use crate::lease_view::{LeaseEvent, LeaseKind};
use crate::proof::{
    cached_events_node, cached_part, cached_parts, forget_part_lists, recompute_events_node,
    remember_events_node, remember_part, remember_parts, verified_listing, verify_spine,
    verify_spine_listed, PartSize, VerifiedEventsNode, VerifiedPart, VerifiedParts,
};
use crate::tier::{tier_request, tier_request_capped, TierAnswer, TierRequest, TIER_ALPN};

/// The most events one fold reads. A larger change is folded across successive heads: the fold
/// reports itself incomplete and the head is not recorded, so the next one resumes from the same
/// base and skips what was already folded.
pub const MAX_FOLD_EVENTS: usize = 1024;

/// The most events committed as one progress unit. At the daemon's 30 second fold deadline this
/// leaves about 468 ms per sequential relay round trip before a full batch reaches the deadline;
/// a partial batch reached by the deadline is committed too.
pub const FOLD_BATCH_EVENTS: usize = 64;

/// Event reads kept in flight by default. This equals the server's
/// [`crate::tier::MAX_CONCURRENT_STREAMS`] per connection.
pub const FOLD_READ_WINDOW: usize = 8;

/// How many times one event read is re-issued after a BUSY reset before the fold gives up on it
/// with that error: a peer that sheds every stream must end the fold, not spin it.
const MAX_BUSY_RETRIES_PER_EVENT: u32 = 3;

/// The longest one event read may extend a fold that reached its shared deadline without keeping
/// any event. Ten seconds is long enough for a healthy relay round trip under transient load, but
/// still bounds an unresponsive peer well below the daemon's next ordinary 30 second fold budget.
pub const FOLD_FLOOR_READ: Duration = Duration::from_secs(10);

/// The largest event one fold accepts, in bytes. A berth record is well under a kilobyte; a
/// larger leaf is refused before its bytes are read past this, and leaves the fold incomplete.
pub const MAX_EVENT_BYTES: usize = 64 * 1024;

/// The most event bytes one fold reads before it stops (and reports itself incomplete), so an
/// admitted device that misbehaves costs this device bounded memory per fold.
pub const MAX_FOLD_BYTES: usize = 8 * 1024 * 1024;

/// The most bytes of parts one fold lists before it stops (and reports itself incomplete). The part
/// that crosses it is the last. A part listed once is retained until a fold is complete, so the next
/// fold goes on from there. A part whose list came and was bad counts as a full node.
pub const MAX_PART_LIST_BYTES: usize = 16 * 1024 * 1024;

/// What one read answer may carry beyond the event's own bytes: its path, CIDs and framing.
const READ_ANSWER_OVERHEAD: usize = 4096;

/// How much one fold reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FoldLimits {
    /// New events read per fold ([`MAX_FOLD_EVENTS`]).
    pub max_events: usize,
    /// The largest event accepted ([`MAX_EVENT_BYTES`]); a larger one leaves the fold incomplete.
    pub max_event_bytes: usize,
    /// Event bytes read per fold ([`MAX_FOLD_BYTES`]); the event that crosses it is the last.
    pub max_fold_bytes: usize,
    /// Bytes of parts listed per fold, all parts together ([`MAX_PART_LIST_BYTES`]).
    pub max_part_list_bytes: usize,
    /// Event reads kept in flight ([`FOLD_READ_WINDOW`]); values below one act as one.
    pub read_window: usize,
    /// Bound for the one progress-floor event read ([`FOLD_FLOOR_READ`]).
    pub floor_read: Duration,
    /// Event-read deadline override. Production leaves this `None` to share [`FoldPlan::deadline`];
    /// deterministic callers may isolate the post-list deadline boundary.
    pub read_deadline: Option<Instant>,
}

/// Per-call fold inputs that vary for the daemon but not for standalone callers.
#[derive(Debug, Clone, Copy, Default)]
pub struct FoldPlan<'a> {
    /// Resource bounds for this fold.
    pub limits: FoldLimits,
    /// Original event CIDs already held from the target device; `None` rebuilds from the store.
    pub known: Option<&'a HashSet<Cid>>,
    /// Stop network reads at this instant, retaining every event verified before it.
    pub deadline: Option<Instant>,
}

impl Default for FoldLimits {
    fn default() -> FoldLimits {
        FoldLimits {
            max_events: MAX_FOLD_EVENTS,
            max_event_bytes: MAX_EVENT_BYTES,
            max_fold_bytes: MAX_FOLD_BYTES,
            max_part_list_bytes: MAX_PART_LIST_BYTES,
            read_window: FOLD_READ_WINDOW,
            floor_read: FOLD_FLOOR_READ,
            read_deadline: None,
        }
    }
}

/// One crossing event as another device's channel tree holds it.
#[derive(Debug, Clone, PartialEq)]
pub struct ChannelEvent {
    /// The event's own atom CID: its name in the tree (its leaf is the same digest, raw codec).
    pub cid: Cid,
    pub event: FlowEvent,
}

type BatchConsumer<'a> = &'a mut (dyn FnMut(&[ChannelEvent]) -> Result<u64, PeerError> + Send);

#[derive(Default)]
struct FetchProgress<'a> {
    reader: Option<&'a str>,
    deadline: Option<Instant>,
    consume_batch: Option<BatchConsumer<'a>>,
}

/// One channel leaf this device could address but would not fold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Quarantined {
    pub cid: Cid,
    pub path: String,
    pub reason: String,
    bytes: Option<Vec<u8>>,
}

/// What [`fetch_channel`] read.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Fetched {
    pub events: Vec<ChannelEvent>,
    /// False when the fold stopped short of every new event: past the event count, at an event
    /// over the per-event cap, or past the byte budget ([`FoldLimits`]); and when a part of the
    /// event list was not read.
    pub complete: bool,
    /// Events refused for exceeding the per-event cap (at most one: the fold stops there).
    pub oversized: u64,
    /// Whether the fold stopped at a byte budget.
    pub over_budget: bool,
    /// Whether the fold stopped at its wall-clock deadline.
    pub deadline_reached: bool,
    /// Event streams the peer shed with its exact BUSY reset and this fold re-issued.
    pub shed: u64,
    /// Why the parts of the event list, or the first of them that failed, could not be read.
    pub parts_unread: Option<(FoldFailureClass, String)>,
    /// Leaves skipped without stopping the rest of the fold.
    pub quarantined: Vec<Quarantined>,
    /// The peer's nack leaf for this device, from the root being folded.
    pub peer_nack: NackLeaf,
}

type EventRead = Result<TierAnswer, PeerError>;

/// An event this device does not hold yet, and the list it was found in.
struct Offer {
    cid: Cid,
    leaf: BlobCid,
    list: Arc<TreePath>,
}

impl Offer {
    fn path(&self) -> TreePath {
        self.list.join(self.cid.to_string().as_bytes())
    }
}

/// The events found in the lists of one root that are not `known`, each once.
struct Offers<'a> {
    known: &'a HashSet<Cid>,
    seen: HashSet<Cid>,
    fresh: Vec<Offer>,
}

impl Offers<'_> {
    fn add<'e>(&mut self, list: TreePath, events: impl IntoIterator<Item = &'e (Cid, BlobCid)>) {
        let list = Arc::new(list);
        for (cid, leaf) in events {
            if !self.known.contains(cid) && self.seen.insert(*cid) {
                self.fresh.push(Offer {
                    cid: *cid,
                    leaf: leaf.clone(),
                    list: list.clone(),
                });
            }
        }
    }
}

// The progress floor permits one late request only if no read was issued yet.
fn event_read_window(late: bool, issued: usize, normal: usize) -> usize {
    if late {
        usize::from(issued == 0)
    } else {
        normal
    }
}

fn spawn_event_read(
    reads: &mut JoinSet<(usize, EventRead)>,
    connection: &Connection,
    index: usize,
    root: &BlobCid,
    path: TreePath,
    tree: TreeLimits,
    answer_cap: u32,
) {
    let connection = connection.clone();
    let root = root.clone();
    reads.spawn(async move {
        let request = TierRequest::Read { root, path };
        let answer = tier_request_capped(&connection, &request, &tree, answer_cap).await;
        (index, answer)
    });
}

fn joined_read(
    joined: Result<(usize, EventRead), tokio::task::JoinError>,
) -> Result<(usize, EventRead), PeerError> {
    joined.map_err(|error| PeerError::TierStream(Box::new(error)))
}

fn drain_completed(
    reads: &mut JoinSet<(usize, EventRead)>,
    ready: &mut BTreeMap<usize, EventRead>,
) -> Result<(), PeerError> {
    while let Some(joined) = reads.try_join_next() {
        let (index, answer) = joined_read(joined)?;
        ready.insert(index, answer);
    }
    Ok(())
}

async fn next_ordered_answer(
    reads: &mut JoinSet<(usize, EventRead)>,
    ready: &mut BTreeMap<usize, EventRead>,
    index: usize,
) -> Result<Option<EventRead>, PeerError> {
    if let Some(answer) = ready.remove(&index) {
        return Ok(Some(answer));
    }
    while let Some(joined) = reads.join_next().await {
        let (completed, answer) = joined_read(joined)?;
        if completed == index {
            return Ok(Some(answer));
        }
        ready.insert(completed, answer);
    }
    Ok(None)
}

/// What [`fold_events`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FoldOutcome {
    /// Events appended to this device's flow store.
    pub appended: u64,
    /// Events already folded (the same event CID via the same device).
    pub already: u64,
    /// Events this device's own allow-list does not admit; never appended.
    pub refused: u64,
    /// Refused event CIDs, for this device's nack leaf for their author.
    pub refused_cids: Vec<Cid>,
    /// Refused events with the crossing identity their sender supplied.
    pub refused_crossings: Vec<RefusedCrossing>,
    /// Original CIDs now held from this device, whether appended by this fold or already present.
    pub held_cids: Vec<Cid>,
}

impl FoldOutcome {
    fn absorb(&mut self, batch: FoldOutcome) {
        self.appended = self.appended.saturating_add(batch.appended);
        self.already = self.already.saturating_add(batch.already);
        self.refused = self.refused.saturating_add(batch.refused);
        self.refused_cids.extend(batch.refused_cids);
        self.refused_crossings.extend(batch.refused_crossings);
        self.held_cids.extend(batch.held_cids);
    }
}

/// One event refused by the receiving device's crossing allow-list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefusedCrossing {
    /// An unknown shape, a malformed event or a mere measure label cannot prove this.
    pub validated_station: bool,
    pub cid: Cid,
    pub measure: String,
    pub kind: String,
}

/// Read the events of the channel tree at `root` on an open tier connection that `known` does not
/// already hold (the original CIDs [`folded_from`] returns for that device). `since` is the root
/// last folded from that device, the diff's base.
///
/// # Errors
///
/// The [`tier_request`] errors; [`PeerError::FoldUnanswered`] when the tier does not answer for
/// `root`; [`PeerError::FoldIntegrity`] when the tree does not hold events at their own CIDs.
pub async fn fetch_channel(
    connection: &Connection,
    since: Option<&BlobCid>,
    root: &BlobCid,
    known: &HashSet<Cid>,
    tree: &TreeLimits,
    limits: &FoldLimits,
) -> Result<Fetched, PeerError> {
    fetch_channel_for(
        connection,
        since,
        root,
        known,
        tree,
        limits,
        FetchProgress::default(),
    )
    .await
}

async fn fetch_channel_for(
    connection: &Connection,
    since: Option<&BlobCid>,
    root: &BlobCid,
    known: &HashSet<Cid>,
    tree: &TreeLimits,
    limits: &FoldLimits,
    mut progress: FetchProgress<'_>,
) -> Result<Fetched, PeerError> {
    let events_dir = TreePath::from_slash_bytes(CHANNEL_EVENTS.as_bytes())
        .map_err(|e| integrity(e.to_string()))?;
    let listing = async {
        let (events_cid, channel) =
            verify_spine_listed(connection, root, &events_dir, tree).await?;
        let added = match since {
            Some(old) if old == root => Ok(Vec::new()),
            Some(old) => match diff(connection, old, root, &events_cid, &events_dir, tree).await? {
                Some(added) => Ok(added),
                None => list(connection, root, &events_cid, &events_dir, tree).await,
            },
            None => list(connection, root, &events_cid, &events_dir, tree).await,
        }?;
        Ok::<_, PeerError>((added, channel))
    };
    let (offered, channel) = match progress.deadline {
        Some(deadline) => match tokio::time::timeout_at(deadline, listing).await {
            Ok(offered) => offered?,
            Err(_) => {
                return Ok(Fetched {
                    complete: false,
                    deadline_reached: true,
                    ..Fetched::default()
                });
            }
        },
        None => listing.await?,
    };
    let mut offers = Offers {
        known,
        seen: HashSet::new(),
        fresh: Vec::new(),
    };
    offers.add(events_dir, &offered);
    let parts = if since == Some(root) {
        PartsRead::default()
    } else {
        let reader = PartsReader {
            connection,
            root,
            tree,
            limits,
            // Half of what is left, so that long parts do not hold back the events found so far.
            until: progress.deadline.map(|deadline| {
                let now = Instant::now();
                now + deadline.saturating_duration_since(now) / 2
            }),
        };
        reader
            .read(&channel, since.and_then(cached_parts), &mut offers)
            .await
    };
    let mut fresh = offers.fresh;
    let mut fetched = Fetched {
        complete: parts.whole() && fresh.len() <= limits.max_events,
        over_budget: parts.over_budget,
        deadline_reached: parts.late,
        parts_unread: parts
            .unread
            .map(|error| (FoldFailureClass::of(&error), error.to_string()))
            .or_else(|| {
                let late = "the parts of the event list did not all come in time";
                parts
                    .late
                    .then(|| (FoldFailureClass::Ours, late.to_string()))
            }),
        ..Fetched::default()
    };
    fresh.truncate(limits.max_events);
    // The answer frame is capped too, so an oversized leaf is refused before its bytes are read.
    let answer_cap = u32::try_from(limits.max_event_bytes.saturating_add(READ_ANSWER_OVERHEAD))
        .unwrap_or(u32::MAX);
    let mut read_bytes = 0usize;
    let mut reads = JoinSet::new();
    let mut ready = BTreeMap::new();
    let mut next_issue = 0usize;
    let mut next_consume = 0usize;
    let mut read_window = limits.read_window.max(1);
    let deadline = limits.read_deadline.or(progress.deadline);
    let mut deadline_expired = false;
    // (listing index, BUSY retries) of the event at the head; reset when the head moves on.
    let mut head_busy = (usize::MAX, 0u32);
    let event_result = 'events: loop {
        if next_consume == fresh.len() {
            break Ok(());
        }
        if read_bytes >= limits.max_fold_bytes {
            fetched.over_budget = true;
            fetched.complete = false;
            break Ok(());
        }
        if let Err(error) = drain_completed(&mut reads, &mut ready) {
            break Err(error);
        }
        // timeout_at can return a ready answer even after expiry. Mark the one
        // late read when issuing it, so a fast reply cannot open another window.
        let late = deadline.is_some_and(|end| end <= Instant::now());
        let window = event_read_window(late, next_issue, read_window);
        let mut floor_read = late && window == 1;
        // A quarantined head made no progress. Its already-issued successor
        // can still use the bounded floor wait, without starting another read.
        deadline_expired |= window == 0 && reads.is_empty();
        if !deadline_expired {
            while next_issue < fresh.len() && next_issue.saturating_sub(next_consume) < window {
                spawn_event_read(
                    &mut reads,
                    connection,
                    next_issue,
                    root,
                    fresh[next_issue].path(),
                    *tree,
                    answer_cap,
                );
                next_issue += 1;
            }
        }

        let no_pending_progress = fetched.events.is_empty();
        let answer = if let Some(answer) = ready.remove(&next_consume) {
            answer
        } else if deadline_expired {
            // A completed answer behind an unfinished head is dropped: that is the price of
            // keeping the partial fold independent of response timing.
            fetched.complete = false;
            fetched.deadline_reached = true;
            break Ok(());
        } else {
            let next = next_ordered_answer(&mut reads, &mut ready, next_consume);
            let awaited = match deadline {
                Some(deadline) => match tokio::time::timeout_at(deadline, next).await {
                    Ok(answer) => answer,
                    Err(_) => {
                        deadline_expired = true;
                        if let Err(error) = drain_completed(&mut reads, &mut ready) {
                            break Err(error);
                        }
                        if let Some(answer) = ready.remove(&next_consume) {
                            Ok(Some(answer))
                        } else if no_pending_progress {
                            floor_read = true;
                            match tokio::time::timeout(
                                limits.floor_read,
                                next_ordered_answer(&mut reads, &mut ready, next_consume),
                            )
                            .await
                            {
                                Ok(answer) => answer,
                                Err(_) => {
                                    fetched.complete = false;
                                    fetched.deadline_reached = true;
                                    break Ok(());
                                }
                            }
                        } else {
                            fetched.complete = false;
                            fetched.deadline_reached = true;
                            break Ok(());
                        }
                    }
                },
                None => next.await,
            };
            match awaited {
                Ok(Some(answer)) => answer,
                Ok(None) => {
                    fetched.complete = false;
                    break Ok(());
                }
                Err(error) => break Err(error),
            }
        };

        if answer.as_ref().is_err_and(crate::tier::is_busy) {
            head_busy = if head_busy.0 == next_consume {
                (next_consume, head_busy.1.saturating_add(1))
            } else {
                (next_consume, 1)
            };
            if head_busy.1 > MAX_BUSY_RETRIES_PER_EVENT {
                if let Err(error) = answer {
                    break Err(error);
                }
            }
            fetched.shed = fetched.shed.saturating_add(1);
            read_window = (read_window / 2).max(1);
            if deadline_expired || floor_read {
                fetched.complete = false;
                fetched.deadline_reached = true;
                break Ok(());
            }
            while reads.len() >= read_window {
                let joined = match deadline {
                    Some(deadline) => {
                        match tokio::time::timeout_at(deadline, reads.join_next()).await {
                            Ok(joined) => joined,
                            Err(_) => {
                                fetched.complete = false;
                                fetched.deadline_reached = true;
                                break 'events Ok(());
                            }
                        }
                    }
                    None => reads.join_next().await,
                };
                let Some(joined) = joined else {
                    break;
                };
                match joined_read(joined) {
                    Ok((index, answer)) => {
                        ready.insert(index, answer);
                    }
                    Err(error) => break 'events Err(error),
                }
            }
            // Waiting for room after BUSY may itself have crossed the deadline.
            if deadline.is_some_and(|end| end <= Instant::now()) {
                fetched.complete = false;
                fetched.deadline_reached = true;
                break Ok(());
            }
            spawn_event_read(
                &mut reads,
                connection,
                next_consume,
                root,
                fresh[next_consume].path(),
                *tree,
                answer_cap,
            );
            continue;
        }

        let offer = &fresh[next_consume];
        let (cid, leaf, path) = (offer.cid, &offer.leaf, offer.path());
        next_consume += 1;
        let read = match answer {
            Ok(TierAnswer::Read(read)) if read.bytes.len() <= limits.max_event_bytes => read,
            Ok(TierAnswer::Read(_)) | Err(PeerError::TierFrameTooLarge { .. }) => {
                fetched.oversized += 1;
                fetched.quarantined.push(Quarantined {
                    cid,
                    path: path.to_string(),
                    reason: "unread-oversize".into(),
                    bytes: None,
                });
                if floor_read {
                    fetched.complete = false;
                    fetched.deadline_reached = true;
                    break 'events Ok(());
                }
                continue;
            }
            Ok(other) => break Err(unanswered(format!("event {cid}"), &other)),
            Err(error) => break Err(error),
        };
        if read.cid != *leaf {
            break Err(integrity(format!("event {cid} was served as {}", read.cid)));
        }
        if BlobCid::compute_raw(&read.bytes) != read.cid {
            break Err(integrity(format!("event {cid} bytes fail {}", read.cid)));
        }
        read_bytes = read_bytes.saturating_add(read.bytes.len());
        match decode_event(&cid, &read.bytes) {
            Ok(event) => {
                fetched.events.push(ChannelEvent { cid, event });
            }
            Err(reason) => fetched.quarantined.push(Quarantined {
                cid,
                path: path.to_string(),
                reason,
                bytes: Some(read.bytes.to_vec()),
            }),
        }
        if floor_read {
            fetched.complete = false;
            fetched.deadline_reached = true;
            break Ok(());
        }
    };
    reads.abort_all();
    event_result?;
    if let Some(consume) = progress.consume_batch.as_mut() {
        let mut ordered = fetched.events.clone();
        order_sender_events(&mut ordered);
        for batch in ordered.chunks(FOLD_BATCH_EVENTS) {
            let _ = consume(batch)?;
        }
    }
    if let Some(reader) = progress.reader.filter(|_| !fetched.deadline_reached) {
        let nack = read_nack(connection, root, reader, tree);
        match progress.deadline {
            Some(deadline) => match tokio::time::timeout_at(deadline, nack).await {
                Ok(peer_nack) => fetched.peer_nack = peer_nack?,
                Err(_) => {
                    fetched.complete = false;
                    fetched.deadline_reached = true;
                }
            },
            None => fetched.peer_nack = nack.await?,
        }
    }
    Ok(fetched)
}

/// How far the parts of one root were read.
#[derive(Debug, Default)]
struct PartsRead {
    late: bool,
    over_budget: bool,
    unread: Option<PeerError>,
}

impl PartsRead {
    fn whole(&self) -> bool {
        !self.late && !self.over_budget && self.unread.is_none()
    }
}

/// Reads the parts of the event list under `root`, within the bounds of one fold.
struct PartsReader<'a> {
    connection: &'a Connection,
    root: &'a BlobCid,
    tree: &'a TreeLimits,
    limits: &'a FoldLimits,
    until: Option<Instant>,
}

impl PartsReader<'_> {
    /// Add to `offers` what the parts named by the verified `channel` directory hold. `base` is
    /// what was read for the root last folded whole: its parts are covered and are not read again.
    async fn read(
        &self,
        channel: &DirListing,
        base: Option<VerifiedParts>,
        offers: &mut Offers<'_>,
    ) -> PartsRead {
        let mut read = PartsRead::default();
        let Some(entry) = channel
            .entries
            .iter()
            .find(|entry| entry.name.as_slice() == b"parts")
        else {
            return read;
        };
        if let Err(error) = self.read_named(entry, base, offers, &mut read).await {
            read.unread = Some(error);
        }
        read
    }

    async fn read_named(
        &self,
        entry: &TreeEntry,
        base: Option<VerifiedParts>,
        offers: &mut Offers<'_>,
        read: &mut PartsRead,
    ) -> Result<(), PeerError> {
        let parts_dir = TreePath::from_slash_bytes(CHANNEL_PARTS.as_bytes())
            .map_err(|e| integrity(e.to_string()))?;
        let cid = directory(entry)?;
        let covered = match base {
            Some(base) if base.cid == cid => {
                remember_parts(self.root, base);
                return Ok(());
            }
            Some(base) => base.read,
            None => Vec::new(),
        };
        let Some(listing) = self.list(&parts_dir, &cid).await? else {
            read.late = true;
            return Ok(());
        };
        let mut record = VerifiedParts {
            cid,
            named: listing.entries.len(),
            read: Vec::new(),
        };
        let numbered = numbered_parts(&listing.entries);
        let mut listed = 0usize;
        for (n, cid) in numbered.iter().flatten().enumerate() {
            if let Some(size) = covered.iter().find(|size| size.cid == *cid) {
                record.read.push(size.clone());
                continue;
            }
            if offers.fresh.len() > self.limits.max_events {
                // More than this fold reads, so it is incomplete already.
                break;
            }
            let path = parts_dir.join(n.to_string().as_bytes());
            let part = match cached_part(cid) {
                Some(part) => part,
                None if listed >= self.limits.max_part_list_bytes => {
                    read.over_budget = true;
                    break;
                }
                None => match self.part(&path, cid).await {
                    Ok(Some(part)) => {
                        listed = listed.saturating_add(part.size.bytes);
                        part
                    }
                    Ok(None) => {
                        read.late = true;
                        break;
                    }
                    Err(error) => {
                        // An answer without a list cost nothing. What anything else cost is unknown.
                        if !matches!(error, PeerError::FoldUnanswered { .. }) {
                            listed = listed.saturating_add(self.tree.max_node_bytes);
                        }
                        read.unread.get_or_insert(error);
                        continue;
                    }
                },
            };
            offers.add(path, &part.events);
            record.read.push(part.size.clone());
        }
        remember_parts(self.root, record);
        numbered.map(drop)
    }

    /// The part at `path`, or `None` when the time for the parts is over.
    async fn part(
        &self,
        path: &TreePath,
        cid: &BlobCid,
    ) -> Result<Option<Arc<VerifiedPart>>, PeerError> {
        let Some(listing) = self.list(path, cid).await? else {
            return Ok(None);
        };
        let events = event_entries(listing.entries.clone())?;
        let (_, bytes) = events_node(listing.entries, self.tree)?;
        let part = Arc::new(VerifiedPart {
            size: PartSize {
                cid: listing.cid,
                events: events.len(),
                bytes,
            },
            events,
        });
        remember_part(part.clone());
        Ok(Some(part))
    }

    async fn list(&self, path: &TreePath, cid: &BlobCid) -> Result<Option<DirListing>, PeerError> {
        let listing = verified_listing(self.connection, self.root, path, cid, self.tree);
        match self.until {
            Some(until) => tokio::time::timeout_at(until, listing)
                .await
                .ok()
                .transpose(),
            None => listing.await.map(Some),
        }
    }
}

/// The nodes of the parts 0, 1, 2 … in that order. Any other name, a gap, or too many is refused.
fn numbered_parts(entries: &[TreeEntry]) -> Result<Vec<BlobCid>, PeerError> {
    if entries.len() > MAX_CHANNEL_PARTS {
        return Err(integrity(format!(
            "`{CHANNEL_PARTS}` names {} parts, over {MAX_CHANNEL_PARTS}",
            entries.len()
        )));
    }
    (0..entries.len())
        .map(|n| {
            let name = n.to_string();
            let entry = entries
                .iter()
                .find(|entry| entry.name == name.as_bytes())
                .ok_or_else(|| {
                    integrity(format!(
                        "`{CHANNEL_PARTS}` names {} parts and none of them is `{name}`",
                        entries.len()
                    ))
                })?;
            directory(entry)
        })
        .collect()
}

/// The node `entry` names, when it is a directory.
fn directory(entry: &TreeEntry) -> Result<BlobCid, PeerError> {
    match &entry.kind {
        TreeEntryKind::Directory { tree } => Ok(tree.as_blob_cid().clone()),
        _ => Err(integrity(format!(
            "`{}` is not a directory of events",
            String::from_utf8_lossy(&entry.name)
        ))),
    }
}

async fn read_nack(
    connection: &Connection,
    root: &BlobCid,
    reader: &str,
    tree: &TreeLimits,
) -> Result<NackLeaf, PeerError> {
    let nacks_dir = TreePath::from_slash_bytes(CHANNEL_NACKS.as_bytes())
        .map_err(|e| integrity(e.to_string()))?;
    let nacks_cid = verify_spine(connection, root, &nacks_dir, tree).await?;
    let listing = verified_listing(connection, root, &nacks_dir, &nacks_cid, tree).await?;
    let Some(entry) = listing
        .entries
        .into_iter()
        .find(|entry| entry.name.as_slice() == reader.as_bytes())
    else {
        return Ok(NackLeaf::default());
    };
    let TreeEntryKind::File { blob, .. } = entry.kind else {
        return Err(integrity(format!("nack `{reader}` is not a file")));
    };
    let expected_leaf = blob.as_blob_cid().clone();
    let path = nacks_dir.join(reader.as_bytes());
    let request = TierRequest::Read {
        root: root.clone(),
        path,
    };
    match tier_request(connection, &request, tree).await? {
        TierAnswer::Read(read) => {
            if read.cid != expected_leaf {
                return Err(integrity(format!(
                    "nack `{reader}` was served as {} but the verified root names {expected_leaf}",
                    read.cid
                )));
            }
            if BlobCid::compute_raw(&read.bytes) != read.cid {
                return Err(integrity("nack bytes fail their CID".into()));
            }
            let nack: NackLeaf = serde_json::from_slice(&read.bytes)
                .map_err(|e| integrity(format!("nack leaf is not valid: {e}")))?;
            let listed = nack.refused.len().saturating_add(nack.quarantined.len());
            if listed > MAX_NACK_CIDS
                || nack
                    .lease_v1
                    .as_ref()
                    .is_some_and(|scope| scope.cids.len() > MAX_NACK_CIDS)
                || nack.refused_total < u64::try_from(listed).unwrap_or(u64::MAX)
            {
                return Err(integrity("nack leaf exceeds its declared bounds".into()));
            }
            Ok(nack)
        }
        other => Err(unanswered(format!("nack for {reader}"), &other)),
    }
}

/// The `(name, leaf)` pairs the diff from `old` to `new` adds under `channel/events`, or `None`
/// when the old root has no cached verified node, the diff is not answered, its changes are not
/// direct file additions or removals, or applying it does not reproduce `events_cid`. A verified
/// full listing answers every `None` case instead.
async fn diff(
    connection: &Connection,
    old: &BlobCid,
    new: &BlobCid,
    events_cid: &BlobCid,
    events_dir: &TreePath,
    tree: &TreeLimits,
) -> Result<Option<Vec<(Cid, BlobCid)>>, PeerError> {
    let Some(previous) = cached_events_node(old) else {
        return Ok(None);
    };
    if previous.cid == *events_cid {
        remember_events_node(VerifiedEventsNode {
            root: new.clone(),
            cid: previous.cid,
            entries: previous.entries,
            bytes: previous.bytes,
            parts: None,
        });
        return Ok(Some(Vec::new()));
    }
    let request = TierRequest::Diff {
        old: old.clone(),
        new: new.clone(),
        view: View::from_tree_paths([events_dir.clone()]),
    };
    let TierAnswer::Diff(changes) = tier_request(connection, &request, tree).await? else {
        return Ok(None);
    };
    let Some(recomputed) = recompute_events_node(&previous, new, &changes, events_dir, tree) else {
        return Ok(None);
    };
    if recomputed.node.cid != *events_cid {
        return Ok(None);
    }
    let added = event_entries(recomputed.added)?;
    remember_events_node(recomputed.node);
    Ok(Some(added))
}

/// Every `(name, leaf)` under `channel/events` at `root`.
async fn list(
    connection: &Connection,
    root: &BlobCid,
    events_cid: &BlobCid,
    events_dir: &TreePath,
    tree: &TreeLimits,
) -> Result<Vec<(Cid, BlobCid)>, PeerError> {
    let listing = verified_listing(connection, root, events_dir, events_cid, tree).await?;
    let offered = event_entries(listing.entries.clone())?;
    let (entries, bytes) = events_node(listing.entries, tree)?;
    remember_events_node(VerifiedEventsNode {
        root: root.clone(),
        cid: listing.cid,
        entries,
        bytes,
        parts: None,
    });
    Ok(offered)
}

/// The canonical entries of a listed node, and its encoded size in bytes.
fn events_node(
    entries: Vec<TreeEntry>,
    tree: &TreeLimits,
) -> Result<(Vec<TreeEntry>, usize), PeerError> {
    let node = TreeNode::new(entries).map_err(|e| integrity(e.to_string()))?;
    let (_, bytes) = encode_tree(&node, tree).map_err(|e| integrity(e.to_string()))?;
    Ok((node.entries, bytes.len()))
}

fn event_entries(entries: Vec<TreeEntry>) -> Result<Vec<(Cid, BlobCid)>, PeerError> {
    entries
        .into_iter()
        .map(|entry| {
            let name = String::from_utf8(entry.name)
                .map_err(|_| integrity("an entry name is not UTF-8".into()))?;
            let cid = Cid::try_from(name.as_str())
                .map_err(|error| integrity(format!("entry `{name}` is not a CID: {error}")))?;
            match entry.kind {
                TreeEntryKind::File { blob, .. }
                    if blob.as_blob_cid().as_cid().hash() == cid.hash() =>
                {
                    Ok((cid, blob.as_blob_cid().clone()))
                }
                TreeEntryKind::File { blob, .. } => Err(integrity(format!(
                    "entry {cid} holds leaf {}",
                    blob.as_blob_cid()
                ))),
                _ => Err(integrity(format!("entry `{name}` is not an event file"))),
            }
        })
        .collect()
}

/// The FlowEvent `bytes` hold, refused unless they are its canonical encoding and its atom CID is
/// `cid`.
fn decode_event(cid: &Cid, bytes: &[u8]) -> Result<FlowEvent, String> {
    let event: FlowEvent =
        serde_ipld_dagcbor::from_slice(bytes).map_err(|_| "decode".to_string())?;
    let canonical = canonical_bytes(&event).map_err(|_| "canonical".to_string())?;
    if canonical != bytes || atom_cid(&event).map_err(|_| "canonical".to_string())? != *cid {
        return Err("canonical".into());
    }
    Ok(event)
}

/// One sender's record order. Current writers stamp every crossing record with a strictly
/// increasing `env:dseq`; legacy records precede counted records and retain their timestamp/CID
/// order. Sorting before chunking appends each sender's events in its own order WITHIN what one
/// fetch returned. It does not make every prefix a state the sender held: the fetch itself is
/// truncated in CID order (count, bytes, deadline) before this sort, so a later event can be fetched
/// and appended before an earlier one that has not arrived yet (claim A, release A, claim B can be
/// seen as A and B both held). Reading a sender only up to its gap-free coverage is LANE L's work.
fn order_sender_events(events: &mut [ChannelEvent]) {
    events.sort_by(|left, right| sender_event_order(left).cmp(&sender_event_order(right)));
}

fn sender_event_order(event: &ChannelEvent) -> (bool, Option<u64>, &str, Cid) {
    let dseq = event.event.classified_as.iter().find_map(|slot| {
        slot.strip_prefix("env:dseq=")
            .and_then(|raw| raw.parse().ok())
    });
    (
        dseq.is_some(),
        dseq,
        event.event.occurred_at.as_str(),
        event.cid,
    )
}

/// Append `events`, read from `device`'s channel, to this device's flow store, each with a
/// `via:<device>` slot, under one transaction ([`SidecarFlowStore::transaction`]). An event this
/// device's own `allow` does not admit is refused; an event already folded via `device` is not
/// appended again.
///
/// # Errors
///
/// [`PeerError::FlowStore`] when the store cannot be read or appended to;
/// [`PeerError::FoldIntegrity`] when an event is not at its stated CID.
pub fn fold_events(
    store: &SidecarFlowStore,
    device: &str,
    events: &[ChannelEvent],
    allow: &CrossingAllowList,
) -> Result<FoldOutcome, PeerError> {
    fold_events_admitted(store, device, events, allow, None)
}

/// [`fold_events`], refusing with [`PeerError::FoldRevoked`] — and appending nothing — when
/// `admission` no longer admits `device`. The check is made under the flow store's exclusive
/// lock, immediately before the first append; a poisoned admission admits nobody.
fn fold_events_admitted(
    store: &SidecarFlowStore,
    device: &str,
    events: &[ChannelEvent],
    allow: &CrossingAllowList,
    admission: Option<&SharedAdmission>,
) -> Result<FoldOutcome, PeerError> {
    // Sidecar appends are individually synced and cannot be rolled back. Check the whole batch's
    // logical fallible conditions before its first append, so a bad event rejects the batch.
    for ChannelEvent { cid, event } in events {
        if atom_cid(event).map_err(PeerError::FlowStore)? != *cid {
            return Err(integrity(format!("event {cid} is not at its own CID")));
        }
        atom_cid(&with_via(event, device)).map_err(PeerError::FlowStore)?;
    }
    let mut tx = store.transaction().map_err(PeerError::FlowStore)?;
    let mut held: HashSet<Cid> = tx
        .records()
        .map_err(PeerError::FlowStore)?
        .into_iter()
        .map(|(cid, _)| cid)
        .collect();
    let admitted = admission.is_none_or(|admission| {
        admission
            .read()
            .is_ok_and(|admission| admission.admits_device(device))
    });
    if !admitted {
        return Err(PeerError::FoldRevoked {
            device: device.to_string(),
        });
    }
    let mut ordered = events.to_vec();
    order_sender_events(&mut ordered);
    let mut outcome = FoldOutcome::default();
    let mut received = HashSet::new();
    let mut to_append = Vec::new();
    for ChannelEvent { cid, event } in &ordered {
        if !received.insert(*cid) {
            outcome.already += 1;
            continue;
        }
        if !allow.admits(event) {
            outcome.refused += 1;
            outcome.refused_cids.push(*cid);
            if let Some((measure, kind)) = crossing_kind(event) {
                outcome.refused_crossings.push(RefusedCrossing {
                    validated_station: matches!(measure, "station-record@1" | "station-record@2")
                        && allow
                            .registry()
                            .get(measure)
                            .is_some_and(|validate| validate(event).is_ok()),
                    cid: *cid,
                    measure: measure.to_owned(),
                    kind: kind.to_owned(),
                });
            }
            continue;
        }
        let folded = with_via(event, device);
        let folded_cid = atom_cid(&folded).map_err(PeerError::FlowStore)?;
        if !held.insert(folded_cid) {
            outcome.already += 1;
            outcome.held_cids.push(*cid);
            continue;
        }
        to_append.push(FlowRecord::Event(folded));
        outcome.appended += 1;
        outcome.held_cids.push(*cid);
    }
    tx.append_batch(to_append).map_err(PeerError::FlowStore)?;
    Ok(outcome)
}

/// The original CIDs of every event this device has folded via `device`.
///
/// # Errors
///
/// [`PeerError::FlowStore`] when the store cannot be read.
pub fn folded_from<S>(store: &S, device: &str) -> Result<HashSet<Cid>, PeerError>
where
    S: FlowStore + ?Sized,
{
    scan_folded(store, device, |_, _| {})
}

/// Rebuild the sender index once on restart or relist. Only the original
/// event under the current allow-list can retire a prior refusal.
pub(crate) fn recheck_held(
    store: &SidecarFlowStore,
    device: &str,
    nacks: &crate::NackState,
    allow: &CrossingAllowList,
    admitted: &mut Vec<Cid>,
) -> Result<HashSet<Cid>, PeerError> {
    let pending: HashSet<Cid> = nacks
        .refused
        .difference(&nacks.quarantined)
        .filter_map(|id| id.parse().ok())
        .collect();
    let mut count = 0;
    let index = scan_folded(store, device, |cid, event| {
        count += 1;
        if pending.contains(&cid) && allow.admits(event) {
            admitted.push(cid);
        }
    })?;
    // A duplicate original cannot certify coverage. The index counts distinct
    // CIDs while the coverage reader counts rows.
    if count != index.len() {
        admitted.clear();
    }
    Ok(index)
}

fn scan_folded<S: FlowStore + ?Sized>(
    store: &S,
    device: &str,
    mut inspect: impl FnMut(Cid, &FlowEvent),
) -> Result<HashSet<Cid>, PeerError> {
    let mut known = HashSet::new();
    for (_, event) in store.events().map_err(PeerError::FlowStore)? {
        if via_device(&event) == Some(device) {
            let original =
                without_via(event).ok_or_else(|| integrity("invalid fold provenance".into()))?;
            let cid = atom_cid(&original).map_err(PeerError::FlowStore)?;
            inspect(cid, &original);
            known.insert(cid);
        }
    }
    Ok(known)
}

/// Which tree a fold reads: `root`, announced by `device`, diffed from `since` (the root last
/// folded from that device, if any). With `admission`, the device must still be admitted when the
/// fold appends: the daemon passes the admission it reloads, so a Contest folded while the fold
/// ran leaves nothing of it appended.
#[derive(Debug, Clone, Copy)]
pub struct FoldTarget<'a> {
    pub device: &'a str,
    pub since: Option<&'a BlobCid>,
    pub root: &'a BlobCid,
    pub admission: Option<&'a SharedAdmission>,
    /// The folding device itself: whose nack leaf the fold reads, and where it quarantines.
    pub reader: FoldReader<'a>,
}

/// The folding device itself: whose nack leaf to read from the peer, and where its private
/// quarantine lives.
#[derive(Debug, Clone, Copy)]
pub struct FoldReader<'a> {
    pub device: &'a str,
    pub state_dir: &'a Path,
}

/// What [`fold_root`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FoldReport {
    pub outcome: FoldOutcome,
    /// False when the fold stopped short ([`Fetched::complete`]); the head is then not recorded.
    pub complete: bool,
    /// Events refused for exceeding the per-event cap.
    pub oversized: u64,
    /// Whether the fold stopped at its byte budget.
    pub over_budget: bool,
    /// Whether the fold stopped at its wall-clock deadline.
    pub deadline_reached: bool,
    /// Why the parts of the event list, or the first of them that failed, could not be read.
    pub parts_unread: Option<(FoldFailureClass, String)>,
    /// Leaves skipped by this fold.
    pub quarantined: Vec<Quarantined>,
    /// The author's nack leaf for this device at the folded root.
    pub peer_nack: NackLeaf,
    /// Whole-store parses used to build the per-device held-CID index for this fold.
    pub store_parses: u64,
    /// Quarantine, rather than a work budget, kept this fold at its prior head.
    pub quarantine_blocks: bool,
    /// The held-CID index after this successful fold, for the daemon's next fold from the device.
    pub known: HashSet<Cid>,
    /// The end of the flow-log prefix captured after a complete fold. `None` for an incomplete
    /// fold, whose appended events remain beyond the last recorded head's coverage.
    pub coverage_offset: Option<u64>,
    /// The sender's serve statement at `channel/binding` of the folded root, read after a
    /// complete fold; `None` when the root holds none or it could not be read. This crate never
    /// interprets it (station-records-cross design §6).
    pub binding: Option<Vec<u8>>,
}

/// Fold `target` from the device whose tier answers at `peer`: dial it, fetch what this device has
/// not folded within `limits`, and append it.
///
/// # Errors
///
/// [`PeerError::TierConnect`] when the device cannot be reached, and the [`fetch_channel`] and
/// [`fold_events`] errors.
pub async fn fold_root(
    endpoint: &Endpoint,
    peer: NodeAddr,
    target: FoldTarget<'_>,
    store: &SidecarFlowStore,
    allow: &CrossingAllowList,
    tree: &TreeLimits,
    fold_limits: &FoldLimits,
) -> Result<FoldReport, PeerError> {
    fold_root_planned(
        endpoint,
        peer,
        target,
        store,
        allow,
        tree,
        FoldPlan {
            limits: *fold_limits,
            known: None,
            deadline: None,
        },
    )
    .await
}

/// [`fold_root`] with a snapshot of the original event CIDs already held from this device.
/// `None` rebuilds the snapshot from the store, preserving the standalone caller's behaviour.
///
/// # Errors
///
/// The same dial, fetch, append, quarantine, and store errors as [`fold_root`].
pub async fn fold_root_planned(
    endpoint: &Endpoint,
    peer: NodeAddr,
    target: FoldTarget<'_>,
    store: &SidecarFlowStore,
    allow: &CrossingAllowList,
    tree: &TreeLimits,
    plan: FoldPlan<'_>,
) -> Result<FoldReport, PeerError> {
    let rebuilt;
    let (known, store_parses) = match plan.known {
        Some(known) => (known, 0),
        None => {
            rebuilt = folded_from(store, target.device)?;
            (&rebuilt, 1)
        }
    };
    let connecting = endpoint.connect(peer, TIER_ALPN);
    let connection = match plan.deadline {
        Some(deadline) => tokio::time::timeout_at(deadline, connecting)
            .await
            .map_err(|_| PeerError::FoldUnanswered {
                what: format!("root {} (timed out connecting)", target.root),
            })?,
        None => connecting.await,
    }
    .map_err(|e| PeerError::TierConnect(Box::new(e)))?;
    let mut outcome = FoldOutcome::default();
    let mut known_after = (*known).clone();
    let mut consume_batch = |events: &[ChannelEvent]| {
        let batch = fold_events_admitted(store, target.device, events, allow, target.admission)?;
        let appended = batch.appended;
        known_after.extend(batch.held_cids.iter().copied());
        outcome.absorb(batch);
        Ok(appended)
    };
    let fetched = fetch_channel_for(
        &connection,
        target.since,
        target.root,
        known,
        tree,
        &plan.limits,
        FetchProgress {
            reader: Some(target.reader.device),
            deadline: plan.deadline,
            consume_batch: Some(&mut consume_batch),
        },
    )
    .await;
    // The statement is read only from a root folded whole: a partial fold's root is not one the
    // sender's records were all read from.
    let binding = match &fetched {
        Ok(fetched) if fetched.complete => {
            let reading = read_binding(&connection, target.root, tree);
            match plan.deadline {
                Some(deadline) => tokio::time::timeout_at(deadline, reading)
                    .await
                    .ok()
                    .and_then(Result::ok)
                    .flatten(),
                None => reading.await.ok().flatten(),
            }
        }
        _ => None,
    };
    connection.close(VarInt::from_u32(0), b"");
    let fetched = fetched?;
    write_quarantine(target.reader.state_dir, target.device, &fetched.quarantined)?;
    let quarantine_blocks =
        !fetched.quarantined.is_empty() && !author_reads_nacks(store, target.device)?;
    let complete = fetched.complete && !quarantine_blocks;
    if complete {
        forget_part_lists(target.root);
    }
    // A daemon serializes folds from one sender and excludes one-shot folds with its serve lock.
    // Other writers may append own or other-sender records before this shared-lock snapshot; that
    // is harmless because coverage membership also joins on `via:<sender>`.
    let coverage_offset = if complete {
        Some(store.end_offset().map_err(PeerError::FlowStore)?)
    } else {
        None
    };
    Ok(FoldReport {
        outcome,
        complete,
        oversized: fetched.oversized,
        over_budget: fetched.over_budget,
        deadline_reached: fetched.deadline_reached,
        parts_unread: fetched.parts_unread,
        quarantined: fetched.quarantined,
        peer_nack: fetched.peer_nack,
        store_parses,
        quarantine_blocks,
        known: known_after,
        coverage_offset,
        binding,
    })
}

/// The serve statement at `channel/binding` under the verified `root`, when it holds one: its
/// bytes must hash to the leaf the verified `channel` listing names, and be no larger than
/// [`MAX_BINDING_BYTES`].
async fn read_binding(
    connection: &Connection,
    root: &BlobCid,
    tree: &TreeLimits,
) -> Result<Option<Vec<u8>>, PeerError> {
    let channel_dir =
        TreePath::from_slash_bytes(b"channel").map_err(|e| integrity(e.to_string()))?;
    let channel_cid = verify_spine(connection, root, &channel_dir, tree).await?;
    let listing = verified_listing(connection, root, &channel_dir, &channel_cid, tree).await?;
    let Some(entry) = listing
        .entries
        .into_iter()
        .find(|entry| entry.name.as_slice() == b"binding")
    else {
        return Ok(None);
    };
    let TreeEntryKind::File { blob, .. } = entry.kind else {
        return Err(integrity("`channel/binding` is not a file".into()));
    };
    let expected = blob.as_blob_cid().clone();
    let request = TierRequest::Read {
        root: root.clone(),
        path: channel_dir.join(b"binding"),
    };
    match tier_request(connection, &request, tree).await? {
        TierAnswer::Read(read) => {
            if read.cid != expected || BlobCid::compute_raw(&read.bytes) != read.cid {
                return Err(integrity("the serve statement fails its CID".into()));
            }
            if read.bytes.len() > MAX_BINDING_BYTES {
                return Err(integrity("the serve statement is over its bound".into()));
            }
            Ok(Some(read.bytes.to_vec()))
        }
        other => Err(unanswered("the serve statement".into(), &other)),
    }
}

fn author_reads_nacks(store: &SidecarFlowStore, device: &str) -> Result<bool, PeerError> {
    let mut latest = None;
    for (written, (_, event)) in (1u64..).zip(store.events().map_err(PeerError::FlowStore)?) {
        if via_device(&event) != Some(device) {
            continue;
        }
        let Some(moor) =
            LeaseEvent::from_event(&event, written).filter(|event| event.kind == LeaseKind::Moor)
        else {
            continue;
        };
        let order = (moor.dseq.is_some(), moor.dseq, moor.at, written);
        if latest.as_ref().is_none_or(|(prior, _)| order > *prior) {
            latest = Some((order, moor.reads_nacks));
        }
    }
    Ok(latest.is_some_and(|(_, reads)| reads))
}

#[derive(serde::Serialize)]
struct QuarantineLine<'a> {
    cid: String,
    path: &'a str,
    reason: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    bytes: Option<&'a [u8]>,
}

/// The file that lists what was quarantined of `device`, beside the head table in `state_dir`.
pub fn quarantine_file(state_dir: &Path, device: &str) -> PathBuf {
    let safe: String = device
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || ".:_-".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    state_dir.join("quarantine").join(format!("{safe}.jsonl"))
}

/// Why each record of `device` was quarantined, by CID, the latest reason of each. What cannot be
/// read is left out.
pub fn quarantine_reasons(state_dir: &Path, device: &str) -> BTreeMap<String, String> {
    #[derive(serde::Deserialize)]
    struct Line {
        cid: String,
        reason: String,
    }
    let Ok(file) = File::open(quarantine_file(state_dir, device)) else {
        return BTreeMap::new();
    };
    BufReader::new(file)
        .split(b'\n')
        .map_while(Result::ok)
        .filter_map(|line| serde_json::from_slice::<Line>(&line).ok())
        .map(|line| (line.cid, line.reason))
        .collect()
}

fn write_quarantine(
    state_dir: &Path,
    device: &str,
    quarantined: &[Quarantined],
) -> Result<(), PeerError> {
    if quarantined.is_empty() {
        return Ok(());
    }
    let dir = state_dir.join("quarantine");
    fs::create_dir_all(&dir).map_err(|source| PeerError::HeadTableIo { path: dir, source })?;
    let path = quarantine_file(state_dir, device);
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|source| PeerError::HeadTableIo {
            path: path.clone(),
            source,
        })?;
    for entry in quarantined {
        let line = QuarantineLine {
            cid: entry.cid.to_string(),
            path: &entry.path,
            reason: &entry.reason,
            bytes: entry.bytes.as_deref(),
        };
        serde_json::to_writer(&mut file, &line).map_err(|source| PeerError::HeadTableIo {
            path: path.clone(),
            source: std::io::Error::other(source),
        })?;
        file.write_all(b"\n")
            .map_err(|source| PeerError::HeadTableIo {
                path: path.clone(),
                source,
            })?;
    }
    file.sync_data()
        .map_err(|source| PeerError::HeadTableIo { path, source })
}

fn with_via(event: &FlowEvent, device: &str) -> FlowEvent {
    let mut folded = event.clone();
    folded.classified_as.push(format!("{VIA_SLOT}{device}"));
    folded
}

fn integrity(reason: String) -> PeerError {
    PeerError::FoldIntegrity { reason }
}

fn unanswered(what: String, answer: &TierAnswer) -> PeerError {
    let why = match answer {
        TierAnswer::Failed { reason } => format!(" ({reason})"),
        TierAnswer::Unanswered { .. } => " (unanswered)".to_string(),
        _ => " (an answer of another kind)".to_string(),
    };
    PeerError::FoldUnanswered {
        what: format!("{what}{why}"),
    }
}

#[cfg(test)]
mod compatibility_tests {
    use super::*;
    use elohim_epr_rea::{AgentRef, Magnitude, ReaVerb};

    #[tokio::test]
    async fn a_ready_answer_cannot_reopen_an_expired_read_window() {
        let end = Instant::now();
        let window = |issued| event_read_window(end <= Instant::now(), issued, 8);
        assert_eq!(window(0), 1);
        // Poll after the deadline with an answer already waiting, without a scheduling race.
        tokio::time::timeout_at(end, std::future::ready(()))
            .await
            .unwrap();
        assert_eq!(window(1), 0);
        assert_eq!(window(8), 0);
    }

    fn sequenced(kind: &str, dseq: u64) -> ChannelEvent {
        let event = FlowEvent {
            action: ReaVerb::Cite,
            provider: AgentRef("did:key:sender".into()),
            receiver: AgentRef("human:steward".into()),
            resource: atom_cid(&"lease-resource").unwrap(),
            quantity: Magnitude::Count {
                value: 1.0,
                unit: "lease-events".into(),
            },
            process: None,
            in_scope_of: atom_cid(&"scope").unwrap(),
            fulfills: Vec::new(),
            satisfies: Vec::new(),
            occurred_at: "2026-11-25T00:00:00Z".into(),
            classified_as: vec![
                format!("dev-berth-events:{kind}"),
                "lease-resource".into(),
                format!("reason:{kind}"),
                "measure:dev-berth-events@1".into(),
                format!("env:dseq={dseq}"),
            ],
        };
        ChannelEvent {
            cid: atom_cid(&event).unwrap(),
            event,
        }
    }

    fn dseq(event: &ChannelEvent) -> u64 {
        event
            .event
            .classified_as
            .iter()
            .find_map(|slot| slot.strip_prefix("env:dseq="))
            .unwrap()
            .parse()
            .unwrap()
    }

    #[test]
    fn release_then_reclaim_keeps_sender_order_at_full_and_deadline_chunk_boundaries() {
        let mut events: Vec<_> = (1..=130)
            .map(|sequence| {
                let kind = match sequence {
                    64 | 97 => "release",
                    65 | 98 => "claim",
                    _ => "moor",
                };
                sequenced(kind, sequence)
            })
            .collect();
        events.sort_by_key(|event| event.cid);

        order_sender_events(&mut events);

        assert_eq!(
            events.iter().map(dseq).collect::<Vec<_>>(),
            (1..=130).collect::<Vec<_>>()
        );
        let full_chunks: Vec<_> = events.chunks(FOLD_BATCH_EVENTS).collect();
        assert_eq!(dseq(full_chunks[0].last().unwrap()), 64);
        assert_eq!(dseq(full_chunks[1].first().unwrap()), 65);
        let deadline_prefix = &events[..97];
        assert_eq!(dseq(deadline_prefix.last().unwrap()), 97);
        assert_eq!(dseq(&events[deadline_prefix.len()]), 98);
    }

    #[test]
    fn old_reader_decodes_and_folds_produce_with_additive_family_requires_tags() {
        let output = BlobCid::compute_bytes(b"artifact");
        let event = FlowEvent {
            action: ReaVerb::Produce,
            provider: AgentRef("builder".into()),
            receiver: AgentRef("device".into()),
            resource: *output.as_cid(),
            quantity: Magnitude::Count {
                value: 8.0,
                unit: "bytes".into(),
            },
            process: None,
            in_scope_of: atom_cid(&"scope").unwrap(),
            fulfills: vec![],
            satisfies: vec![],
            occurred_at: "2026-11-11T00:00:00Z".into(),
            classified_as: vec![
                "custody-blob".into(),
                output.to_string(),
                "measure:artifact-produce@1".into(),
                "reason:produce".into(),
                format!("env:key={}", BlobCid::compute(b"key")),
                format!("env:output={output}"),
                format!("env:family={}", BlobCid::compute(b"family")),
                format!("env:requires={}", BlobCid::compute_bytes(b"[]")),
            ],
        };
        let cid = atom_cid(&event).unwrap();
        // These are the pre-K3 decoder and fold, unchanged: neither interprets env:* tags.
        let decoded = decode_event(&cid, &canonical_bytes(&event).unwrap()).unwrap();
        assert_eq!(decoded, event);
        let root = tempfile::tempdir().unwrap();
        let store = SidecarFlowStore::open(root.path()).unwrap();
        let policy = root.path().join("policy.json");
        std::fs::write(
            &policy,
            r#"{"berth":{"channel":{"crosses":{"artifact-produce@1":["produce"]}}}}"#,
        )
        .unwrap();
        let allow =
            CrossingAllowList::from_policy_file(&policy, &crate::ShapeRegistry::none()).unwrap();
        let outcome = fold_events(
            &store,
            "device",
            &[ChannelEvent {
                cid,
                event: decoded,
            }],
            &allow,
        )
        .unwrap();
        assert_eq!((outcome.appended, outcome.refused), (1, 0));
        let folded = store.events().unwrap().pop().unwrap().1;
        for slot in &event.classified_as {
            assert!(folded.classified_as.contains(slot));
        }
    }
}
