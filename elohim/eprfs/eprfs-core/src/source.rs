//! Local source views pinned to an immutable descriptor. The producer supplies
//! opaque revision identifiers. The v1 tree remains the authority for names and modes.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bytes::Bytes;
use serde::{de::DeserializeOwned, Deserialize, Serialize};

use crate::tree::{check_root_codec, fetch_checked, fetch_node, Budget};
use crate::walk::descend;
use crate::{
    encode_tree, BatchItem, BatchOptions, BlobCid, BlobLink, EprfsStorage, TreeEntryKind,
    TreeError, TreeLimits, TreeNode, TreePath, TreeResult, VerifiedTree,
};

const VERSION: u8 = 1;

/// The producer owns the format of the reference. Its canonical bytes bind its
/// repository and revision to the descriptor without introducing VCS types here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceIdentity {
    pub kind: String,
    #[serde(with = "serde_bytes")]
    pub reference: Vec<u8>,
}

impl SourceIdentity {
    fn validate(&self) -> TreeResult<()> {
        if self.kind.is_empty() || self.reference.is_empty() {
            return Err(TreeError::Invalid("incomplete source identity".into()));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceDescriptor {
    pub version: u8,
    pub identity: SourceIdentity,
    pub root: BlobLink,
    pub metadata: BlobLink,
}

/// Rows correspond position-for-position to the verified directory's sorted raw
/// names. External references remain opaque and contribute zero logical bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MountMetadata {
    pub version: u8,
    pub directory: BlobLink,
    pub logical_bytes: u64,
    pub entries: Vec<MountEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub enum MountEntry {
    Leaf { bytes: u64 },
    Directory { bytes: u64, metadata: BlobLink },
    External,
}

impl MountEntry {
    fn bytes(&self) -> u64 {
        match self {
            Self::Leaf { bytes } | Self::Directory { bytes, .. } => *bytes,
            Self::External => 0,
        }
    }
}

fn check_record_link(cid: &BlobCid) -> TreeResult<()> {
    check_root_codec(cid)?;
    let hash = cid.as_cid().hash();
    if hash.code() != elohim_address::SHA2_256 || hash.size() != 32 {
        return Err(TreeError::Invalid(
            "source link must use the record profile".into(),
        ));
    }
    Ok(())
}

fn record<T: Serialize>(value: &T, limits: &TreeLimits) -> TreeResult<(BlobCid, Vec<u8>)> {
    let pair = BlobCid::encode_manifest(value).map_err(|e| TreeError::Invalid(e.to_string()))?;
    check_record_size(pair.1.len(), limits)?;
    Ok(pair)
}

fn check_record_size(size: usize, limits: &TreeLimits) -> TreeResult<()> {
    if size > limits.max_node_bytes || size > limits.max_total_bytes {
        return Err(TreeError::Budget("source record bytes"));
    }
    Ok(())
}

fn decode<T: DeserializeOwned + Serialize>(bytes: &[u8], limits: &TreeLimits) -> TreeResult<T> {
    check_record_size(bytes.len(), limits)?;
    let value =
        serde_ipld_dagcbor::from_slice(bytes).map_err(|e| TreeError::Invalid(e.to_string()))?;
    if record(&value, limits)?.1 != bytes {
        return Err(TreeError::Invalid("noncanonical source record".into()));
    }
    Ok(value)
}

fn total(rows: &[MountEntry], limits: &TreeLimits) -> TreeResult<u64> {
    rows.iter().try_fold(0u64, |sum, entry| {
        sum.checked_add(entry.bytes())
            .filter(|sum| *sum <= limits.max_total_bytes as u64)
            .ok_or(TreeError::Budget("logical source bytes"))
    })
}

async fn persist<S: EprfsStorage + ?Sized>(
    store: &S,
    value: &impl Serialize,
    limits: &TreeLimits,
) -> TreeResult<BlobCid> {
    let (cid, bytes) = record(value, limits)?;
    store
        .put_blob_verified(&cid, Bytes::from(bytes))
        .await
        .map_err(|e| TreeError::Storage {
            cid: cid.clone(),
            reason: e.to_string(),
        })?;
    Ok(cid)
}

/// Persist metadata bottom-up. The descriptor is written only after its complete
/// metadata closure exists. Original directory and leaf objects are never written.
pub async fn seal_source<S: EprfsStorage + ?Sized>(
    store: &S,
    tree: &VerifiedTree,
    identity: SourceIdentity,
    limits: &TreeLimits,
) -> TreeResult<BlobCid> {
    identity.validate()?;
    let mut built: HashMap<BlobCid, MountEntry> = HashMap::new();
    let mut checked_leaves = HashSet::new();
    let mut pending = vec![(&tree.root, 0usize, false)];
    let mut budget = Budget::new(limits);
    let mut queued_dirs = 1usize;
    while let Some((cid, depth, expanded)) = pending.pop() {
        if !expanded {
            queued_dirs -= 1;
        }
        if built.contains_key(cid) {
            continue;
        }
        let node = tree.nodes.get(cid).ok_or_else(|| TreeError::Incomplete {
            cid: cid.clone(),
            reason: "verified directory missing".into(),
        })?;
        if !expanded {
            budget.check_depth(depth)?;
            if encode_tree(node, limits)?.0 != *cid {
                return Err(TreeError::Integrity(cid.clone()));
            }
            budget.charge_entries(node.entries.len())?;
            pending.push((cid, depth, true));
            for entry in &node.entries {
                if let TreeEntryKind::Directory { tree: child } = &entry.kind {
                    budget.push_pending(queued_dirs, 0)?;
                    queued_dirs += 1;
                    pending.push((child.as_blob_cid(), depth + 1, false));
                }
            }
            continue;
        }
        let mut rows = Vec::with_capacity(node.entries.len());
        for entry in &node.entries {
            rows.push(match &entry.kind {
                TreeEntryKind::Directory { tree } => built[tree.as_blob_cid()].clone(),
                TreeEntryKind::External { .. } => MountEntry::External,
                TreeEntryKind::File { blob, .. } | TreeEntryKind::Symlink { target: blob } => {
                    let leaf = blob.as_blob_cid();
                    let bytes = tree.leaf(leaf).ok_or_else(|| TreeError::Incomplete {
                        cid: leaf.clone(),
                        reason: "verified leaf missing".into(),
                    })?;
                    if checked_leaves.insert(leaf) && !leaf.verifies(bytes) {
                        return Err(TreeError::Integrity(leaf.clone()));
                    }
                    MountEntry::Leaf {
                        bytes: bytes.len() as u64,
                    }
                }
            });
        }
        let logical_bytes = total(&rows, limits)?;
        let node = MountMetadata {
            version: VERSION,
            directory: cid.clone().into(),
            logical_bytes,
            entries: rows,
        };
        let metadata = persist(store, &node, limits).await?;
        built.insert(
            cid.clone(),
            MountEntry::Directory {
                bytes: logical_bytes,
                metadata: metadata.into(),
            },
        );
    }
    let Some(MountEntry::Directory { metadata, .. }) = built.remove(&tree.root) else {
        return Err(TreeError::Invalid("missing source root".into()));
    };
    persist(
        store,
        &SourceDescriptor {
            version: VERSION,
            identity,
            root: tree.root.clone().into(),
            metadata,
        },
        limits,
    )
    .await
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct HydrationStats {
    /// Successfully loaded descriptor, v1 directory and mount records.
    pub metadata_nodes: u64,
    pub leaves: u64,
    /// Verified objects served again from this descriptor's in-memory cache.
    pub local_hits: u64,
    /// Verified bytes obtained from storage, including metadata.
    pub bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceStat {
    pub kind: TreeEntryKind,
    pub logical_bytes: u64,
}

struct Directory {
    tree: TreeNode,
    mount: MountMetadata,
}

pub struct Hydrator<'a, S: ?Sized> {
    store: &'a S,
    descriptor_cid: BlobCid,
    descriptor: SourceDescriptor,
    budget: Budget<'a>,
    directories: HashMap<BlobCid, Arc<Directory>>,
    leaves: HashMap<BlobCid, Bytes>,
    stats: HydrationStats,
}

impl<'a, S: EprfsStorage + ?Sized> Hydrator<'a, S> {
    pub async fn open(store: &'a S, cid: &BlobCid, limits: &'a TreeLimits) -> TreeResult<Self> {
        check_record_link(cid)?;
        let mut budget = Budget::new(limits);
        let bytes = fetch_checked(
            store,
            cid,
            &BatchItem::new(cid.clone(), TreePath::root()),
            &BatchOptions::default(),
        )
        .await?;
        budget.charge_fetched(bytes.len())?;
        let descriptor: SourceDescriptor = decode(&bytes, limits)?;
        check_record_link(descriptor.root.as_blob_cid())?;
        check_record_link(descriptor.metadata.as_blob_cid())?;
        if descriptor.version != VERSION {
            return Err(TreeError::Invalid(
                "source descriptor profile or version".into(),
            ));
        }
        descriptor.identity.validate()?;
        Ok(Self {
            store,
            descriptor_cid: cid.clone(),
            descriptor,
            budget,
            directories: HashMap::new(),
            leaves: HashMap::new(),
            stats: HydrationStats {
                metadata_nodes: 1,
                bytes: bytes.len() as u64,
                ..Default::default()
            },
        })
    }

    pub fn descriptor(&self) -> &SourceDescriptor {
        &self.descriptor
    }
    pub fn stats(&self) -> &HydrationStats {
        &self.stats
    }

    async fn fetch(&mut self, path: &TreePath, cid: &BlobCid) -> TreeResult<Bytes> {
        let bytes = fetch_checked(
            self.store,
            &self.descriptor_cid,
            &BatchItem::new(cid.clone(), path.clone()),
            &BatchOptions::default(),
        )
        .await?;
        self.budget.charge_fetched(bytes.len())?;
        Ok(bytes)
    }

    async fn directory(
        &mut self,
        path: &TreePath,
        tree: &BlobLink,
        meta: &BlobLink,
        size: Option<u64>,
    ) -> TreeResult<Arc<Directory>> {
        self.budget.check_depth(path.components().len())?;
        let cid = meta.as_blob_cid();
        let dir = if let Some(dir) = self.directories.get(cid) {
            self.stats.local_hits += 1;
            Arc::clone(dir)
        } else {
            let bytes = self.fetch(path, cid).await?;
            let mount: MountMetadata = decode(&bytes, self.budget.limits())?;
            if mount.version != VERSION || mount.directory != *tree {
                return Err(TreeError::Invalid(
                    "mount metadata does not bind this directory".into(),
                ));
            }
            for row in &mount.entries {
                if let MountEntry::Directory { metadata, .. } = row {
                    check_record_link(metadata.as_blob_cid())?;
                }
            }
            self.stats.bytes += bytes.len() as u64;
            let (node, tree_len) = fetch_node(
                self.store,
                &self.descriptor_cid,
                &BatchItem::new(tree.as_blob_cid().clone(), path.clone()),
                &BatchOptions::default(),
                &mut self.budget,
            )
            .await?;
            self.budget.charge_entries(node.entries.len())?;
            if node.entries.len() != mount.entries.len()
                || mount.entries.iter().zip(&node.entries).any(|(row, entry)| {
                    !matches!(
                        (row, &entry.kind),
                        (
                            MountEntry::Leaf { .. },
                            TreeEntryKind::File { .. } | TreeEntryKind::Symlink { .. }
                        ) | (
                            MountEntry::Directory { .. },
                            TreeEntryKind::Directory { .. }
                        ) | (MountEntry::External, TreeEntryKind::External { .. })
                    )
                })
            {
                return Err(TreeError::Invalid(
                    "mount rows do not match the v1 entries".into(),
                ));
            }
            if total(&mount.entries, self.budget.limits())? != mount.logical_bytes {
                return Err(TreeError::Invalid("mount aggregate length mismatch".into()));
            }
            self.stats.bytes += tree_len as u64;
            self.stats.metadata_nodes += 2;
            let dir = Arc::new(Directory { tree: node, mount });
            self.directories.insert(cid.clone(), Arc::clone(&dir));
            dir
        };
        if dir.mount.directory != *tree || size.is_some_and(|s| s != dir.mount.logical_bytes) {
            return Err(TreeError::Invalid(
                "mount directory link or length mismatch".into(),
            ));
        }
        Ok(dir)
    }

    async fn resolve(&mut self, path: &TreePath) -> TreeResult<(SourceStat, Option<BlobLink>)> {
        self.budget
            .check_depth(path.components().len().saturating_sub(1))?;
        path.components()
            .iter()
            .try_fold(0, |len, name| self.budget.child_path_bytes(len, name.len()))?;
        let mut prefix = TreePath::root();
        let mut tree = self.descriptor.root.clone();
        let mut metadata = self.descriptor.metadata.clone();
        let mut size = None;
        for (pos, name) in path.components().iter().enumerate() {
            let dir = self.directory(&prefix, &tree, &metadata, size).await?;
            let index = dir
                .tree
                .entries
                .binary_search_by(|e| e.name.cmp(name))
                .map_err(|_| TreeError::PathNotFound { path: path.clone() })?;
            let kind = &dir.tree.entries[index].kind;
            let row = &dir.mount.entries[index];
            prefix = prefix.join(name);
            let child = match row {
                MountEntry::Directory { metadata, .. } => Some(metadata.clone()),
                _ => None,
            };
            if pos + 1 == path.components().len() {
                return Ok((
                    SourceStat {
                        kind: kind.clone(),
                        logical_bytes: row.bytes(),
                    },
                    child,
                ));
            }
            tree = descend(&dir.tree.entries[index], prefix.clone())?.into();
            metadata =
                child.ok_or_else(|| TreeError::Invalid("missing child metadata link".into()))?;
            size = Some(row.bytes());
        }
        let dir = self.directory(&prefix, &tree, &metadata, None).await?;
        Ok((
            SourceStat {
                kind: TreeEntryKind::Directory { tree },
                logical_bytes: dir.mount.logical_bytes,
            },
            Some(metadata),
        ))
    }

    pub async fn lookup(&mut self, path: &TreePath) -> TreeResult<SourceStat> {
        Ok(self.resolve(path).await?.0)
    }

    /// Return the literal symlink's size and target CID without reading it.
    pub async fn lstat(&mut self, path: &TreePath) -> TreeResult<SourceStat> {
        self.lookup(path).await
    }

    pub async fn list(&mut self, path: &TreePath) -> TreeResult<Vec<(Vec<u8>, SourceStat)>> {
        let (stat, meta) = self.resolve(path).await?;
        let (TreeEntryKind::Directory { tree }, Some(meta)) = (stat.kind, meta) else {
            return Err(TreeError::NotADirectory { path: path.clone() });
        };
        let dir = self
            .directory(path, &tree, &meta, Some(stat.logical_bytes))
            .await?;
        Ok(dir
            .tree
            .entries
            .iter()
            .zip(&dir.mount.entries)
            .map(|(e, row)| {
                (
                    e.name.clone(),
                    SourceStat {
                        kind: e.kind.clone(),
                        logical_bytes: row.bytes(),
                    },
                )
            })
            .collect())
    }

    /// A whole file, or the literal bytes of a symlink. A caller follows a link
    /// by resolving its target under this same descriptor.
    pub async fn read(&mut self, path: &TreePath) -> TreeResult<Bytes> {
        let stat = self.lookup(path).await?;
        let cid = match &stat.kind {
            TreeEntryKind::File { blob, .. } | TreeEntryKind::Symlink { target: blob } => {
                blob.as_blob_cid()
            }
            _ => return Err(TreeError::NotALeaf { path: path.clone() }),
        };
        let bytes = if let Some(bytes) = self.leaves.get(cid) {
            self.stats.local_hits += 1;
            bytes.clone()
        } else {
            let bytes = self.fetch(path, cid).await?;
            if bytes.len() as u64 != stat.logical_bytes {
                return Err(TreeError::Invalid("source leaf length mismatch".into()));
            }
            self.stats.bytes += bytes.len() as u64;
            self.stats.leaves += 1;
            self.leaves.insert(cid.clone(), bytes.clone());
            bytes
        };
        if bytes.len() as u64 != stat.logical_bytes {
            return Err(TreeError::Invalid("source leaf length mismatch".into()));
        }
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests;
