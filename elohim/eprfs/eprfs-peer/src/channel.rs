//! The channel tree: a projection of this device's crossing events and nack leaves, and the store
//! the tier ALPN serves them from (spec §3.3).
//!
//! Events sit at `channel/events/<event-cid>`; each leaf is one FlowEvent's canonical dag-cbor
//! bytes, held under the raw codec eprfs-core requires of leaves, so a leaf's digest is the digest
//! of the event's own atom CID, which names it. Nacks sit at `channel/nacks/<author>` and name the
//! event CIDs this device refused from that author. The tree is rebuilt from the flow store, the
//! allow-list and private nack state, never edited: Ephemeral (C), with those records as its source.
//!
//! [`ChannelStore`] is the only store `epr peer serve` hands the tier. It holds channel trees and
//! nothing else — never the repository's eprfs store, never recall, session or memory stores — so
//! an admitted device can read only what crossed (carry ruling 5). It keeps the last few roots so
//! a peer can diff from the root it last folded; an older base is answered as unknown and the peer
//! lists the new root instead.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::RwLock;

use async_trait::async_trait;
use bytes::Bytes;
use cid::Cid;
use elohim_epr_rea::model::canonical_bytes;
use elohim_epr_rea::{FlowRecord, FlowStore};
use eprfs_core::{
    encode_tree, AttestationDraft, BlobCid, BlobHandle, BlobPresence, EprRecord, EprRef,
    EprfsError, EprfsStorage, FetchPolicy, TierId, TreeEntry, TreeEntryKind, TreeLimits, TreeNode,
};

use crate::allow::CrossingAllowList;
use crate::error::PeerError;
use crate::event_list::{EventList, ListReading};
use crate::head_table::{EventChain, NackLeaf, OwnAnnounce};

/// Where the events sit in a channel tree.
pub const CHANNEL_EVENTS: &str = "channel/events";

/// Where a list too long for one node is split: `channel/parts/<n>` for n = 0, 1, 2 …, each a node
/// of the same form as [`CHANNEL_EVENTS`]. This device reads parts and writes none yet.
pub const CHANNEL_PARTS: &str = "channel/parts";

/// The most parts one channel may name. A part of 8,192 events makes that over a million events.
pub const MAX_CHANNEL_PARTS: usize = 128;

/// Where this device tells each author which records it did not accept.
pub const CHANNEL_NACKS: &str = "channel/nacks";

/// Where this device places its signed serve statement (station-records-cross design §6): the
/// bytes `epr peer serve` signs with the device key, naming the stores it serves. This crate
/// carries them and never reads them.
pub const CHANNEL_BINDING: &str = "channel/binding";

/// The largest serve statement placed or read, in bytes.
pub const MAX_BINDING_BYTES: usize = 16 * 1024;

/// The serve statement a daemon places in its channel tree, set after the daemon starts (the
/// statement names the store incarnation `epr peer serve` writes once the daemon has recorded
/// the store it serves). Setting it marks the tree for projection.
#[derive(Default)]
pub struct BindingSlot {
    decorate: std::sync::OnceLock<Box<BindingProjection>>,
    bytes: RwLock<Option<Vec<u8>>>,
    dirty: std::sync::atomic::AtomicBool,
}

type BindingProjection = dyn Fn(&[u8], &[(Cid, FlowRecord)]) -> Option<Vec<u8>> + Send + Sync;
impl std::fmt::Debug for BindingSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BindingSlot").finish_non_exhaustive()
    }
}

impl BindingSlot {
    /// Project explicit, durable work from the very same log prefix as the channel.
    /// Never called by a timer. The first projector registered owns this slot.
    pub fn with_projection(
        f: impl Fn(&[u8], &[(Cid, FlowRecord)]) -> Option<Vec<u8>> + Send + Sync + 'static,
    ) -> Self {
        Self {
            decorate: std::sync::OnceLock::from(Box::new(f) as Box<BindingProjection>),
            ..Self::default()
        }
    }

    pub(crate) fn project(&self, records: &[(Cid, FlowRecord)]) -> Option<Vec<u8>> {
        let base = self.get()?;
        self.decorate
            .get()
            .and_then(|f| f(&base, records))
            .or(Some(base))
    }

    /// Place `bytes` (at most [`MAX_BINDING_BYTES`]; larger bytes are refused and nothing
    /// changes) as the statement the next projection carries.
    ///
    /// # Errors
    ///
    /// [`PeerError::ChannelTree`] when the statement is over the bound.
    pub fn set(&self, bytes: Vec<u8>) -> Result<(), PeerError> {
        if bytes.len() > MAX_BINDING_BYTES {
            return Err(PeerError::ChannelTree {
                reason: format!(
                    "the serve statement is {} bytes, over {MAX_BINDING_BYTES}",
                    bytes.len()
                ),
            });
        }
        if let Ok(mut held) = self.bytes.write() {
            *held = Some(bytes);
            self.dirty.store(true, std::sync::atomic::Ordering::Release);
        }
        Ok(())
    }

    /// The statement held now.
    pub fn get(&self) -> Option<Vec<u8>> {
        self.bytes.read().ok().and_then(|held| held.clone())
    }

    /// Whether a statement was set since the last call.
    pub(crate) fn take_dirty(&self) -> bool {
        self.dirty.swap(false, std::sync::atomic::Ordering::AcqRel)
    }
}

/// How many recent roots a [`ChannelStore`] keeps by default.
pub const RETAINED_ROOTS: usize = 16;

/// The identity the channel's tier stamps on what it answers, strangers' refusals included. It
/// names no device and no person: a constant for the protocol, never the device's did:key or the
/// lineage's chain root (T4 review, minor 1).
pub fn channel_tier_id() -> TierId {
    TierId::agent("elohim/steward-channel/tier")
}

/// One projection of a device's crossing events: its root and every node and leaf under it.
#[derive(Debug, Clone)]
pub struct ChannelTree {
    root: BlobCid,
    nodes: Vec<(BlobCid, Bytes)>,
    leaves: Vec<(BlobCid, Bytes)>,
    events: usize,
    /// Every flow event of the store the tree was projected from, crossing or not, in order.
    read: EventChain,
}

impl ChannelTree {
    pub fn root(&self) -> &BlobCid {
        &self.root
    }

    /// How many events crossed.
    pub fn events(&self) -> usize {
        self.events
    }

    /// How many flow events of the store it was projected from, crossing or not: the store is
    /// append-only, so the tree covers exactly its first `read` events.
    pub fn read(&self) -> u64 {
        u64::try_from(self.read.events().len()).unwrap_or(u64::MAX)
    }

    /// Whether the store it was projected from still holds what each of `own_log` announced.
    pub(crate) fn holds(&self, own_log: &[OwnAnnounce]) -> bool {
        own_log.iter().all(|logged| self.read.counted(logged))
    }

    /// The CID of the last flow event it was projected from, `None` for an empty store: with
    /// [`Self::read`], the store's identity at that position.
    pub fn last(&self) -> Option<&Cid> {
        self.read.events().last()
    }

    /// The digest over every flow event it was projected from, `None` for an empty store.
    pub(crate) fn digest(&self) -> Option<String> {
        self.read.digest()
    }

    fn blobs(&self) -> impl Iterator<Item = &(BlobCid, Bytes)> {
        self.nodes.iter().chain(&self.leaves)
    }
}

/// Project the crossing events of `store` (the device's SidecarFlowStore) into a channel tree.
/// Only events `allow` admits are placed in it: an event of any other measure or kind, and every
/// event folded from another device, stays local, whatever else the store holds.
///
/// # Errors
///
/// [`PeerError::FlowStore`] when the store cannot be read (a tampered line is an integrity error,
/// never skipped); [`PeerError::ChannelTree`] when an event's bytes do not hash to its stored CID
/// or the tree exceeds the tree limits.
pub fn project_channel<S>(store: &S, allow: &CrossingAllowList) -> Result<ChannelTree, PeerError>
where
    S: FlowStore + ?Sized,
{
    project_channel_with_nacks(store, allow, &BTreeMap::new())
}

/// [`project_channel`] with this device's nack leaves. A leaf is present only for an author with
/// a non-empty refusal set, and its canonical JSON changes only when that set changes.
pub fn project_channel_with_nacks<S>(
    store: &S,
    allow: &CrossingAllowList,
    nacks: &BTreeMap<String, NackLeaf>,
) -> Result<ChannelTree, PeerError>
where
    S: FlowStore + ?Sized,
{
    project_channel_with(store, allow, nacks, None)
}

/// [`project_channel_with_nacks`], with this device's signed serve statement at
/// [`CHANNEL_BINDING`] when there is one.
///
/// # Errors
///
/// As [`project_channel`]; [`PeerError::ChannelTree`] when the statement is over
/// [`MAX_BINDING_BYTES`].
pub fn project_channel_with<S>(
    store: &S,
    allow: &CrossingAllowList,
    nacks: &BTreeMap<String, NackLeaf>,
    binding: Option<&[u8]>,
) -> Result<ChannelTree, PeerError>
where
    S: FlowStore + ?Sized,
{
    let events = store.events().map_err(PeerError::FlowStore)?;
    let mut unread = ListReading::at(std::time::SystemTime::now());
    project_events(
        events,
        allow,
        nacks,
        binding,
        &TreeLimits::default(),
        &mut unread,
    )
}

/// [`project_channel_with`] for the daemon of `device`. How full its event list is goes to `lists`,
/// also when the projection fails because the list is over the limit.
pub(crate) fn project_bound(
    store: &impl FlowStore,
    allow: &CrossingAllowList,
    nacks: &BTreeMap<String, NackLeaf>,
    slot: Option<&BindingSlot>,
    limits: &TreeLimits,
    device: &str,
    lists: &mut BTreeMap<String, EventList>,
) -> Result<ChannelTree, PeerError> {
    let records = store.records().map_err(PeerError::FlowStore)?;
    let binding = slot.and_then(|s| s.project(&records));
    let events = records
        .into_iter()
        .filter_map(|(cid, r)| match r {
            FlowRecord::Event(event) => Some((cid, event)),
            _ => None,
        })
        .collect();
    let mut reading = ListReading::at(std::time::SystemTime::now());
    let projected = project_events(
        events,
        allow,
        nacks,
        binding.as_deref(),
        limits,
        &mut reading,
    );
    reading.record(lists, device, limits, crate::daemon::unix_ms());
    projected
}

fn project_events(
    events: Vec<(Cid, elohim_epr_rea::FlowEvent)>,
    allow: &CrossingAllowList,
    nacks: &BTreeMap<String, NackLeaf>,
    binding: Option<&[u8]>,
    limits: &TreeLimits,
    reading: &mut ListReading,
) -> Result<ChannelTree, PeerError> {
    let tree_error = |reason: String| PeerError::ChannelTree { reason };
    let mut leaves = Vec::new();
    let mut entries = Vec::new();
    let mut seen = HashSet::new();
    let mut read = EventChain::default();
    events.iter().for_each(|(cid, _)| read.push(*cid));
    for (cid, event) in events {
        reading.sibling(&event);
        if !allow.admits(&event) || !seen.insert(cid) {
            continue;
        }
        reading.own(&event);
        let bytes = canonical_bytes(&event).map_err(PeerError::FlowStore)?;
        if BlobCid::compute(&bytes).as_cid() != &cid {
            return Err(tree_error(format!(
                "event {cid} does not re-encode to its own CID"
            )));
        }
        // A tree leaf is raw bytes (eprfs-core requires the raw codec); its digest is the event
        // CID's digest, and the entry's name is the event CID itself.
        let leaf = BlobCid::compute_raw(&bytes);
        entries.push(TreeEntry {
            name: cid.to_string().into_bytes(),
            kind: TreeEntryKind::File {
                blob: leaf.clone().into(),
                executable: false,
            },
        });
        leaves.push((leaf, Bytes::from(bytes)));
    }
    let mut nodes = Vec::with_capacity(4);
    let events = leaves.len();
    let events_node = events_node(entries, limits, &mut nodes, reading)?;
    let mut nack_entries = Vec::new();
    for (device, nack) in nacks {
        if nack.refused_total == 0 {
            continue;
        }
        let bytes = serde_json::to_vec(nack).map_err(|e| tree_error(e.to_string()))?;
        let leaf = BlobCid::compute_raw(&bytes);
        nack_entries.push(TreeEntry {
            name: device.as_bytes().to_vec(),
            kind: TreeEntryKind::File {
                blob: leaf.clone().into(),
                executable: false,
            },
        });
        leaves.push((leaf, Bytes::from(bytes)));
    }
    let nacks_node = node(nack_entries, &mut nodes)?;
    let mut channel_entries = Vec::with_capacity(3);
    if let Some(statement) = binding {
        if statement.len() > MAX_BINDING_BYTES {
            return Err(tree_error(format!(
                "the serve statement is {} bytes, over {MAX_BINDING_BYTES}",
                statement.len()
            )));
        }
        let leaf = BlobCid::compute_raw(statement);
        channel_entries.push(TreeEntry {
            name: b"binding".to_vec(),
            kind: TreeEntryKind::File {
                blob: leaf.clone().into(),
                executable: false,
            },
        });
        leaves.push((leaf, Bytes::copy_from_slice(statement)));
    }
    channel_entries.push(TreeEntry {
        name: b"events".to_vec(),
        kind: TreeEntryKind::Directory {
            tree: events_node.into(),
        },
    });
    channel_entries.push(TreeEntry {
        name: b"nacks".to_vec(),
        kind: TreeEntryKind::Directory {
            tree: nacks_node.into(),
        },
    });
    let channel = node(channel_entries, &mut nodes)?;
    let child = node(
        vec![TreeEntry {
            name: b"channel".to_vec(),
            kind: TreeEntryKind::Directory {
                tree: channel.into(),
            },
        }],
        &mut nodes,
    )?;
    Ok(ChannelTree {
        root: child,
        nodes,
        leaves,
        events,
        read,
    })
}

/// The node of `channel/events`. Its size is read before the limit is applied.
fn events_node(
    entries: Vec<TreeEntry>,
    limits: &TreeLimits,
    nodes: &mut Vec<(BlobCid, Bytes)>,
    reading: &mut ListReading,
) -> Result<BlobCid, PeerError> {
    let tree_error = |reason: String| PeerError::ChannelTree { reason };
    let events = entries.len();
    let node = TreeNode::new(entries).map_err(|e| tree_error(e.to_string()))?;
    let unbounded = TreeLimits {
        max_node_bytes: usize::MAX,
        ..*limits
    };
    let (cid, bytes) = encode_tree(&node, &unbounded).map_err(|e| tree_error(e.to_string()))?;
    reading.own_size = Some((size(events), size(bytes.len())));
    if bytes.len() > limits.max_node_bytes {
        return Err(tree_error(format!(
            "the event list is {} bytes ({events} events), over its {}-byte limit",
            bytes.len(),
            limits.max_node_bytes
        )));
    }
    nodes.push((cid.clone(), Bytes::from(bytes)));
    Ok(cid)
}

fn size(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

fn node(entries: Vec<TreeEntry>, nodes: &mut Vec<(BlobCid, Bytes)>) -> Result<BlobCid, PeerError> {
    let tree_error = |e: eprfs_core::TreeError| PeerError::ChannelTree {
        reason: e.to_string(),
    };
    let node = TreeNode::new(entries).map_err(tree_error)?;
    let (cid, bytes) = encode_tree(&node, &TreeLimits::default()).map_err(tree_error)?;
    nodes.push((cid.clone(), Bytes::from(bytes)));
    Ok(cid)
}

/// The store a device's tier serves: its recent channel trees and nothing else.
///
/// Written only by [`ChannelStore::install`]; the storage seam's own writes are refused, so
/// nothing reaches what is served except a projection.
#[derive(Debug)]
pub struct ChannelStore {
    retain: usize,
    held: RwLock<Held>,
}

#[derive(Debug, Default)]
struct Held {
    blobs: HashMap<BlobCid, Bytes>,
    /// Retained roots, oldest first, each with every blob under it.
    roots: VecDeque<(BlobCid, Vec<BlobCid>)>,
}

impl Default for ChannelStore {
    fn default() -> ChannelStore {
        ChannelStore::new(RETAINED_ROOTS)
    }
}

impl ChannelStore {
    /// A store keeping the last `retain` roots installed (at least one).
    pub fn new(retain: usize) -> ChannelStore {
        ChannelStore {
            retain: retain.max(1),
            held: RwLock::new(Held::default()),
        }
    }

    /// Serve `tree`. The oldest root past the retained count is dropped with every blob no
    /// retained root still holds.
    pub fn install(&self, tree: &ChannelTree) {
        let Ok(mut held) = self.held.write() else {
            // A poisoned lock serves nothing new; the tier keeps answering what it held.
            return;
        };
        if let Some(at) = held.roots.iter().position(|(root, _)| root == &tree.root) {
            if let Some(again) = held.roots.remove(at) {
                held.roots.push_back(again);
            }
            return;
        }
        for (cid, bytes) in tree.blobs() {
            held.blobs.insert(cid.clone(), bytes.clone());
        }
        let under = tree.blobs().map(|(cid, _)| cid.clone()).collect();
        held.roots.push_back((tree.root.clone(), under));
        if held.roots.len() <= self.retain {
            return;
        }
        held.roots.pop_front();
        let kept: HashSet<BlobCid> = held
            .roots
            .iter()
            .flat_map(|(_, under)| under.iter().cloned())
            .collect();
        held.blobs.retain(|cid, _| kept.contains(cid));
    }

    /// The roots served now, oldest first.
    pub fn roots(&self) -> Vec<BlobCid> {
        self.held
            .read()
            .map(|held| held.roots.iter().map(|(root, _)| root.clone()).collect())
            .unwrap_or_default()
    }

    fn get(&self, cid: &BlobCid) -> Option<Bytes> {
        self.held.read().ok()?.blobs.get(cid).cloned()
    }
}

#[async_trait]
impl EprfsStorage for ChannelStore {
    async fn resolve_epr(&self, reference: &EprRef) -> eprfs_core::Result<EprRecord> {
        Err(EprfsError::EprNotFound(reference.clone()))
    }

    async fn has_blob(&self, cid: &BlobCid) -> eprfs_core::Result<BlobPresence> {
        Ok(if self.get(cid).is_some() {
            BlobPresence::Local
        } else {
            BlobPresence::Missing
        })
    }

    async fn fetch_blob(
        &self,
        cid: &BlobCid,
        _policy: FetchPolicy,
    ) -> eprfs_core::Result<BlobHandle> {
        let bytes = self
            .get(cid)
            .ok_or_else(|| EprfsError::BlobNotFound(cid.clone()))?;
        Ok(BlobHandle {
            cid: cid.clone(),
            bytes,
        })
    }

    async fn put_blob(&self, _bytes: Bytes) -> eprfs_core::Result<BlobCid> {
        Err(EprfsError::Storage(
            "the channel store holds projections only".into(),
        ))
    }

    async fn publish_attestation(&self, _draft: AttestationDraft) -> eprfs_core::Result<EprRef> {
        Err(EprfsError::Storage(
            "the channel store publishes nothing".into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(events: usize) -> Vec<TreeEntry> {
        (0..events)
            .map(|n| {
                let bytes = n.to_le_bytes();
                TreeEntry {
                    name: BlobCid::compute(&bytes).to_string().into_bytes(),
                    kind: TreeEntryKind::File {
                        blob: BlobCid::compute_raw(&bytes).into(),
                        executable: false,
                    },
                }
            })
            .collect()
    }

    /// A projection that fails on the limit replaces the size that fitted, and says what it is.
    #[test]
    fn a_list_over_its_limit_is_recorded_at_the_size_that_was_refused() {
        use elohim_epr_rea::{AgentRef, FlowEvent, Magnitude, ReaVerb, SidecarFlowStore};
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SidecarFlowStore::open(dir.path()).expect("store");
        let allow = CrossingAllowList::from_policy(
            &serde_json::json!({"berth": {"channel": {"crosses": {"note@1": ["note"]}}}}),
            &crate::ShapeRegistry::none(),
        )
        .expect("policy");
        let event = |n: u64, via: Option<&str>| {
            let mut slots = vec!["run:observation".to_string(), format!("subject:{n}")];
            slots.extend(["reason:note", "measure:note@1"].map(String::from));
            slots.extend(via.map(|via| format!("via:{via}")));
            let at = *BlobCid::compute(b"subject").as_cid();
            FlowRecord::Event(FlowEvent {
                action: ReaVerb::Cite,
                provider: AgentRef("own".into()),
                receiver: AgentRef("own".into()),
                resource: at,
                quantity: Magnitude::Count {
                    value: 1.0,
                    unit: "note".into(),
                },
                process: None,
                in_scope_of: at,
                fulfills: Vec::new(),
                satisfies: Vec::new(),
                occurred_at: "2026-12-24T00:00:00Z".into(),
                classified_as: slots,
            })
        };
        let limits = TreeLimits {
            max_node_bytes: 2 * 137 + 19,
            ..TreeLimits::default()
        };
        let mut lists = BTreeMap::new();
        let project = |lists: &mut _| {
            project_bound(
                &store,
                &allow,
                &BTreeMap::new(),
                None,
                &limits,
                "own",
                lists,
            )
        };
        let append = |record| store.transaction().expect("tx").append_batch(vec![record]);
        append(event(1, None)).expect("append");
        append(event(2, None)).expect("append");
        project(&mut lists).expect("two fit");
        assert_eq!((lists["own"].events, lists["own"].bytes), (2, 293));
        append(event(3, None)).expect("append");
        append(event(4, Some("sibling"))).expect("append");
        let _ = project(&mut lists).expect_err("three do not fit");
        assert_eq!((lists["own"].events, lists["own"].bytes), (3, 430));
        assert_eq!(
            lists["own"].pace.held, 3,
            "a sibling's event is not in this list"
        );
        assert!(lists["own"].is_full());
    }

    /// One event is 137 bytes of the list and the rest is 21 (19 in a list under 24 events), so
    /// 30,615 fit in 4 MiB. The size of a list that does not fit is read too, and is what the
    /// error states.
    #[test]
    fn the_list_is_measured_on_both_sides_of_its_limit() {
        let limits = TreeLimits::default();
        let measure = |events| {
            let mut reading = ListReading::at(std::time::SystemTime::now());
            let made = events_node(entries(events), &limits, &mut Vec::new(), &mut reading);
            (made, reading.own_size)
        };
        for events in [300, 10_888] {
            let (_, size) = measure(events);
            assert_eq!(size, Some((events as u64, events as u64 * 137 + 21)));
        }
        let (fits, size) = measure(30_615);
        assert!(fits.is_ok());
        assert_eq!(size, Some((30_615, 4_194_276)));
        let (refused, size) = measure(30_616);
        assert_eq!(size, Some((30_616, 4_194_413)));
        let error = refused.expect_err("over the limit").to_string();
        assert!(
            error.contains("the event list is 4194413 bytes (30616 events), over its 4194304-byte"),
            "{error}"
        );
    }
}
