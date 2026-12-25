//! Membership proofs for channel directories fetched through the existing tier protocol.
//!
//! Tier answers prove their own bytes and path. This module joins those answers from the signed
//! root down to a requested directory, so a self-consistent tree from another root is never folded.

use std::collections::{BTreeMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex, OnceLock};

use cid::Cid;
use eprfs_core::{
    encode_tree, BlobCid, DirListing, TreeChange, TreeEntry, TreeEntryKind, TreeLimits, TreeNode,
    TreePath,
};
use iroh::endpoint::Connection;

use crate::error::PeerError;
use crate::tier::{tier_request, TierAnswer, TierRequest};

/// The number of verified events nodes retained for diff recomputation.
const VERIFIED_EVENTS_CACHE_LEN: usize = 64;

/// The most events the retained parts hold together: a whole channel of parts
/// ([`crate::MAX_CHANNEL_PARTS`]) of 8,192. A channel over it still folds while its parts can be
/// listed within one fold's bounds.
const VERIFIED_PARTS_CACHE_EVENTS: usize = 1024 * 1024;

/// The most parts retained, whatever they hold.
const VERIFIED_PARTS_CACHE_LEN: usize = 1024;

/// An events directory whose entries were joined to `root` through a CID-checked spine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct VerifiedEventsNode {
    /// The channel root these entries were proven under.
    pub(crate) root: BlobCid,
    /// The CID of the events directory node.
    pub(crate) cid: BlobCid,
    /// The directory's canonical entries.
    pub(crate) entries: Vec<TreeEntry>,
    /// The encoded size of the node, in bytes.
    pub(crate) bytes: usize,
    /// What `channel/parts` under the same root was read to hold; `None` when there is none.
    pub(crate) parts: Option<VerifiedParts>,
}

/// The parts of one root, as far as they were read. When the fold of that root was complete, every
/// event of every part here is held.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct VerifiedParts {
    /// The CID of `channel/parts`.
    pub(crate) cid: BlobCid,
    /// How many parts it names.
    pub(crate) named: usize,
    /// Each part that was read.
    pub(crate) read: Vec<PartSize>,
}

/// One part and its size.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PartSize {
    pub(crate) cid: BlobCid,
    pub(crate) events: usize,
    /// The encoded size of the node, in bytes.
    pub(crate) bytes: usize,
}

/// A part whose listing was checked against its CID. What it holds follows from that CID, so it is
/// good under any root and for any device.
#[derive(Debug)]
pub(crate) struct VerifiedPart {
    pub(crate) size: PartSize,
    /// Each event's own CID and its leaf.
    pub(crate) events: Vec<(Cid, BlobCid)>,
}

/// The result of applying a supported diff to a verified events node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RecomputedEventsNode {
    /// The recomputed events node, keyed by the new root it represents.
    pub(crate) node: VerifiedEventsNode,
    /// File entries added by the diff.
    pub(crate) added: Vec<TreeEntry>,
}

/// Verify every directory from `root` to `path`, without listing the directory at `path`, and
/// return the CID the verified parent names for it. The root path itself is listed and checked.
///
/// # Errors
///
/// Returns the tier request errors, [`PeerError::FoldUnanswered`] for a non-list answer, or
/// [`PeerError::FoldIntegrity`] when a listing is not the node named by its verified parent.
pub(crate) async fn verify_spine(
    connection: &Connection,
    root: &BlobCid,
    path: &TreePath,
    tree: &TreeLimits,
) -> Result<BlobCid, PeerError> {
    let (cid, _) = verify_spine_listed(connection, root, path, tree).await?;
    Ok(cid)
}

/// [`verify_spine`], with the last directory it listed: the one that names `path`.
pub(crate) async fn verify_spine_listed(
    connection: &Connection,
    root: &BlobCid,
    path: &TreePath,
    tree: &TreeLimits,
) -> Result<(BlobCid, DirListing), PeerError> {
    let mut expected = root.clone();
    let mut parent = TreePath::root();
    let components = path.components();
    let mut listing = verified_listing(connection, root, &parent, &expected, tree).await?;
    for (index, component) in components.iter().enumerate() {
        let entry = listing
            .entries
            .iter()
            .find(|entry| entry.name.as_slice() == component.as_slice())
            .ok_or_else(|| {
                integrity(format!(
                    "verified directory {} has no `{}` child",
                    parent,
                    String::from_utf8_lossy(component)
                ))
            })?;
        let TreeEntryKind::Directory { tree: child } = &entry.kind else {
            return Err(integrity(format!(
                "verified path {}/{} is not a directory",
                parent,
                String::from_utf8_lossy(component)
            )));
        };
        expected = child.as_blob_cid().clone();
        if index + 1 < components.len() {
            parent = parent.join(component);
            listing = verified_listing(connection, root, &parent, &expected, tree).await?;
        }
    }

    Ok((expected, listing))
}

/// List `path` and require the self-consistent answer to have the CID its verified parent names.
///
/// # Errors
///
/// Returns the tier request errors, [`PeerError::FoldUnanswered`] for a non-list answer, or
/// [`PeerError::FoldIntegrity`] when the listing CID differs from `expected`.
pub(crate) async fn verified_listing(
    connection: &Connection,
    root: &BlobCid,
    path: &TreePath,
    expected: &BlobCid,
    tree: &TreeLimits,
) -> Result<DirListing, PeerError> {
    let request = TierRequest::List {
        root: root.clone(),
        path: path.clone(),
    };
    let listing = match tier_request(connection, &request, tree).await? {
        TierAnswer::List(listing) => listing,
        other => return Err(unanswered(format!("listing {path} under {root}"), &other)),
    };
    if listing.cid != *expected {
        return Err(integrity(format!(
            "listing {path} is {} but its verified parent names {expected}",
            listing.cid
        )));
    }
    Ok(listing)
}

/// Apply `changes` under `events_dir` to `previous`, re-encode the resulting node, and return it
/// only when every change is a direct file addition or removal consistent with the prior node.
/// The returned node is keyed by `new_root`, never by whichever head was most recently observed.
pub(crate) fn recompute_events_node(
    previous: &VerifiedEventsNode,
    new_root: &BlobCid,
    changes: &[TreeChange],
    events_dir: &TreePath,
    tree: &TreeLimits,
) -> Option<RecomputedEventsNode> {
    // By name: a sender that splits its list takes thousands of entries out of it at once.
    let mut entries: BTreeMap<Vec<u8>, TreeEntryKind> = previous
        .entries
        .iter()
        .map(|entry| (entry.name.clone(), entry.kind.clone()))
        .collect();
    let mut added = Vec::new();
    let mut changed_names = HashSet::new();
    for change in changes {
        let parts = change.path.components();
        let direct_child = parts.len() == events_dir.components().len() + 1
            && parts.starts_with(events_dir.components());
        if !direct_child {
            return None;
        }
        let name = parts.last().cloned().unwrap_or_default();
        if !changed_names.insert(name.clone()) {
            return None;
        }
        match (&change.old, &change.new, entries.get(&name)) {
            (Some(old @ TreeEntryKind::File { .. }), None, Some(held)) if held == old => {
                entries.remove(&name);
            }
            (None, Some(kind @ TreeEntryKind::File { .. }), None) => {
                entries.insert(name.clone(), kind.clone());
                added.push(TreeEntry {
                    name,
                    kind: kind.clone(),
                });
            }
            _ => return None,
        }
    }
    let entries = entries
        .into_iter()
        .map(|(name, kind)| TreeEntry { name, kind })
        .collect();
    let node = TreeNode::new(entries).ok()?;
    let (cid, bytes) = encode_tree(&node, tree).ok()?;
    Some(RecomputedEventsNode {
        node: VerifiedEventsNode {
            root: new_root.clone(),
            cid,
            entries: node.entries,
            bytes: bytes.len(),
            parts: None,
        },
        added,
    })
}

/// Return the verified events node cached for exactly `root`.
pub(crate) fn cached_events_node(root: &BlobCid) -> Option<VerifiedEventsNode> {
    verified_events_cache()
        .lock()
        .ok()?
        .iter()
        .find(|node| node.root == *root)
        .cloned()
}

/// What was read of the parts under exactly `root`.
pub(crate) fn cached_parts(root: &BlobCid) -> Option<VerifiedParts> {
    let cache = verified_events_cache().lock().ok()?;
    cache.iter().find(|node| node.root == *root)?.parts.clone()
}

/// Keep what was read of the parts beside the events node cached for `root`.
pub(crate) fn remember_parts(root: &BlobCid, parts: VerifiedParts) {
    if let Ok(mut cache) = verified_events_cache().lock() {
        if let Some(node) = cache.iter_mut().find(|node| node.root == *root) {
            node.parts = Some(parts);
        }
    }
}

/// How many events the list verified for exactly `root` holds, and its encoded bytes; then how many
/// parts stand beside it. With parts, the size is that of the fullest list that was read.
pub(crate) fn verified_list_size(root: &BlobCid) -> Option<((u64, u64), u64)> {
    let cache = verified_events_cache().lock().ok()?;
    let node = cache.iter().find(|node| node.root == *root)?;
    let parts = node.parts.as_ref();
    let (events, bytes) = parts
        .into_iter()
        .flat_map(|parts| &parts.read)
        .map(|part| (part.events, part.bytes))
        .chain([(node.entries.len(), node.bytes)])
        .max_by_key(|(_, bytes)| *bytes)?;
    let count = |n: usize| u64::try_from(n).ok();
    Some((
        (count(events)?, count(bytes)?),
        count(parts.map_or(0, |parts| parts.named))?,
    ))
}

/// The retained part whose node is `cid`.
pub(crate) fn cached_part(cid: &BlobCid) -> Option<Arc<VerifiedPart>> {
    let mut cache = verified_parts_cache().lock().ok()?;
    let at = cache.iter().position(|part| part.size.cid == *cid)?;
    let part = cache.remove(at)?;
    cache.push_back(part.clone());
    Some(part)
}

/// Retain `part`, so that a fold that ends early does not list it again. The part used longest ago
/// goes first.
pub(crate) fn remember_part(part: Arc<VerifiedPart>) {
    let Ok(mut cache) = verified_parts_cache().lock() else {
        return;
    };
    cache.push_back(part);
    let mut events: usize = cache.iter().map(|part| part.events.len()).sum();
    while events > VERIFIED_PARTS_CACHE_EVENTS || cache.len() > VERIFIED_PARTS_CACHE_LEN {
        let Some(oldest) = cache.pop_front() else {
            break;
        };
        events -= oldest.events.len();
    }
}

/// Drop the lists of the parts under `root`, which is folded whole. Their sizes and CIDs stay beside
/// its events node, so the next root still skips them.
pub(crate) fn forget_part_lists(root: &BlobCid) {
    let Some(parts) = cached_parts(root) else {
        return;
    };
    if let Ok(mut cache) = verified_parts_cache().lock() {
        cache.retain(|part| parts.read.iter().all(|size| size.cid != part.size.cid));
    }
}

fn verified_parts_cache() -> &'static Mutex<VecDeque<Arc<VerifiedPart>>> {
    static CACHE: OnceLock<Mutex<VecDeque<Arc<VerifiedPart>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(VecDeque::new()))
}

/// Retain `node` for later diff recomputation, evicting the oldest distinct root at the bound.
pub(crate) fn remember_events_node(node: VerifiedEventsNode) {
    let Ok(mut cache) = verified_events_cache().lock() else {
        return;
    };
    if let Some(at) = cache.iter().position(|held| held.root == node.root) {
        cache.remove(at);
    }
    cache.push_back(node);
    while cache.len() > VERIFIED_EVENTS_CACHE_LEN {
        cache.pop_front();
    }
}

fn verified_events_cache() -> &'static Mutex<VecDeque<VerifiedEventsNode>> {
    static CACHE: OnceLock<Mutex<VecDeque<VerifiedEventsNode>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(VecDeque::new()))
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
mod tests {
    use super::*;

    #[test]
    fn a_root_folded_whole_keeps_which_parts_it_covers_and_not_their_lists() {
        let cid = |name: &str| BlobCid::compute(format!("forgotten parts: {name}").as_bytes());
        let size = |name: &str| PartSize {
            cid: cid(name),
            events: 0,
            bytes: 1,
        };
        for name in ["covered", "of another root"] {
            remember_part(Arc::new(VerifiedPart {
                size: size(name),
                events: Vec::new(),
            }));
        }
        let parts = VerifiedParts {
            cid: cid("parts"),
            named: 1,
            read: vec![size("covered")],
        };
        remember_events_node(VerifiedEventsNode {
            root: cid("root"),
            cid: cid("events"),
            entries: Vec::new(),
            bytes: 1,
            parts: Some(parts.clone()),
        });
        forget_part_lists(&cid("root"));
        assert!(cached_part(&cid("covered")).is_none());
        assert!(cached_part(&cid("of another root")).is_some());
        assert_eq!(cached_parts(&cid("root")), Some(parts));
    }
}
