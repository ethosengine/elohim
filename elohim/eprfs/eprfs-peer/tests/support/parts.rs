//! A writer that splits a device's event list into parts. It exists only for tests: no released
//! device writes parts yet, and every device must read them first.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use bytes::Bytes;
use elohim_epr_rea::{atom_cid, model::canonical_bytes, FlowEvent};
use eprfs_core::{
    encode_tree, AttestationDraft, BlobCid, BlobHandle, BlobPresence, EprRecord, EprRef,
    EprfsError, EprfsStorage, FetchPolicy, TreeEntry, TreeEntryKind, TreeLimits, TreeNode,
};
use eprfs_peer::{ChannelStore, LANDING_STOP_KINDS};

/// The events of one device as its channel tree lists them.
#[derive(Debug, Clone, Default)]
pub struct Split {
    /// `channel/events`.
    pub events: Vec<FlowEvent>,
    /// `channel/parts`, each with its name; no directory at all when empty.
    pub parts: Vec<(String, Vec<FlowEvent>)>,
}

impl Split {
    /// `parts` numbered from 0, beside `events`.
    pub fn of(events: &[FlowEvent], parts: &[&[FlowEvent]]) -> Split {
        Split {
            events: events.to_vec(),
            parts: parts
                .iter()
                .enumerate()
                .map(|(n, part)| (n.to_string(), part.to_vec()))
                .collect(),
        }
    }

    /// `log` cut into full parts of `block` events. The newest one to two blocks stay in
    /// `channel/events`, and with them every stop on peer landing, whatever its age.
    pub fn cut(log: &[FlowEvent], block: usize) -> Split {
        let full = (log.len() / block).saturating_sub(1);
        let (old, new) = log.split_at(full * block);
        let mut split = Split::of(new, &old.chunks(block).collect::<Vec<_>>());
        split
            .events
            .extend(old.iter().filter(|e| is_stop(e)).cloned());
        split
    }
}

fn is_stop(event: &FlowEvent) -> bool {
    LANDING_STOP_KINDS
        .iter()
        .any(|kind| event.classified_as.contains(&format!("reason:{kind}")))
}

/// Serves the split trees put in it, and what a [`ChannelStore`] serves.
#[derive(Debug, Default)]
pub struct SplitStore {
    whole: Arc<ChannelStore>,
    blobs: Mutex<HashMap<BlobCid, Bytes>>,
    /// A node whose reading never ends.
    pub stalled: Mutex<Option<BlobCid>>,
}

impl SplitStore {
    pub fn beside(whole: Arc<ChannelStore>) -> SplitStore {
        SplitStore {
            whole,
            ..SplitStore::default()
        }
    }

    /// Serve `split`, and give its root.
    pub fn serve(&self, split: &Split) -> BlobCid {
        let part = |(name, events): &(String, Vec<FlowEvent>)| {
            (name.clone(), self.list(events).expect("the part fits"))
        };
        let parts = split.parts.iter().map(part).collect::<Vec<_>>();
        self.serve_nodes(&split.events, &parts)
    }

    /// Serve `events` beside `parts`, each a name and the node that stands there, whatever it is.
    pub fn serve_nodes(&self, events: &[FlowEvent], parts: &[(String, BlobCid)]) -> BlobCid {
        let events = self.list(events).expect("the event list fits");
        let mut channel = vec![directory("events", events)];
        if !parts.is_empty() {
            let parts = parts
                .iter()
                .map(|(name, node)| directory(name, node.clone()))
                .collect();
            channel.push(directory("parts", self.node(parts).expect("parts")));
        }
        channel.push(directory("nacks", self.node(Vec::new()).expect("nacks")));
        let channel = self.node(channel).expect("channel");
        self.node(vec![directory("channel", channel)])
            .expect("root")
    }

    /// The node that lists `events`, served from now on; `None` when they do not fit in one.
    pub fn list(&self, events: &[FlowEvent]) -> Option<BlobCid> {
        let mut blobs = self.blobs.lock().expect("blobs");
        let entries = events
            .iter()
            .map(|event| {
                let bytes = canonical_bytes(event).expect("event bytes");
                let blob = BlobCid::compute_raw(&bytes);
                blobs.insert(blob.clone(), Bytes::from(bytes));
                TreeEntry {
                    name: atom_cid(event).expect("event cid").to_string().into_bytes(),
                    kind: TreeEntryKind::File {
                        blob: blob.into(),
                        executable: false,
                    },
                }
            })
            .collect();
        drop(blobs);
        self.node(entries)
    }

    /// Stop serving the node `cid`.
    pub fn lose(&self, cid: &BlobCid) {
        self.blobs.lock().expect("blobs").remove(cid);
    }

    fn node(&self, entries: Vec<TreeEntry>) -> Option<BlobCid> {
        let node = TreeNode::new(entries).ok()?;
        let (cid, bytes) = encode_tree(&node, &TreeLimits::default()).ok()?;
        self.blobs
            .lock()
            .expect("blobs")
            .insert(cid.clone(), Bytes::from(bytes));
        Some(cid)
    }
}

fn directory(name: &str, tree: BlobCid) -> TreeEntry {
    TreeEntry {
        name: name.as_bytes().to_vec(),
        kind: TreeEntryKind::Directory { tree: tree.into() },
    }
}

#[async_trait]
impl EprfsStorage for SplitStore {
    async fn resolve_epr(&self, reference: &EprRef) -> eprfs_core::Result<EprRecord> {
        self.whole.resolve_epr(reference).await
    }

    async fn has_blob(&self, cid: &BlobCid) -> eprfs_core::Result<BlobPresence> {
        if self.blobs.lock().expect("blobs").contains_key(cid) {
            return Ok(BlobPresence::Local);
        }
        self.whole.has_blob(cid).await
    }

    async fn fetch_blob(
        &self,
        cid: &BlobCid,
        policy: FetchPolicy,
    ) -> eprfs_core::Result<BlobHandle> {
        if self.stalled.lock().expect("stalled").as_ref() == Some(cid) {
            std::future::pending::<()>().await;
        }
        let held = self.blobs.lock().expect("blobs").get(cid).cloned();
        match held {
            Some(bytes) => Ok(BlobHandle {
                cid: cid.clone(),
                bytes,
            }),
            None => self.whole.fetch_blob(cid, policy).await,
        }
    }

    async fn put_blob(&self, _bytes: Bytes) -> eprfs_core::Result<BlobCid> {
        Err(EprfsError::Storage("test store is immutable".into()))
    }

    async fn publish_attestation(&self, _draft: AttestationDraft) -> eprfs_core::Result<EprRef> {
        Err(EprfsError::Storage("test store publishes nothing".into()))
    }
}
