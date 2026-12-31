//! Content-addressed byte store, byte profile epoch 0.
//!
//! Every payload is named by its byte CID (`raw 0x55 + BLAKE3-256`, `bafkr4i…`,
//! [`ByteCid`]). There is no string address API: callers parse a wire spelling with
//! [`ByteCid::parse`] (full decode) at their own boundary and hand this store the typed
//! value, so a `sha256-…`, `blake3-…` or `bafkrei…` spelling cannot reach a lookup.
//!
//! ## Layout (under the store root)
//!
//! - `blobs/<cid[7..11]>/<cid>`: the payload itself when it cuts into at most one chunk
//!   under the profile's chunker (inline), otherwise a **marker** naming the payload's
//!   layout record (see [`MARKER_MAGIC`]).
//! - `chunks/<cid[7..11]>/<cid>`: one chunk, named by its own byte CID. Chunks are shared
//!   between payloads that contain them.
//! - `index/<cid>`: the payload's dag-cbor layout record `{chunks, profile, byte_len,
//!   artifact_cid}` ([`LayoutRecord`]). The marker carries the record's CID, so a
//!   substituted or edited index is refused before a byte is read.
//! - `records/<cid[7..11]>/<cid>`: dag-cbor records (`0x71 + sha2-256`), the record lane.
//! - `quarantine/<cid>-<micros>/`: whatever failed verification, moved aside with a
//!   `reason` file. Nothing that fails verification is deleted.
//! - `tmp/<uuid>`: in-flight writes; emptied when an owner (or the unlocked store) opens.
//! - `owner.lock`, `ops.lock`: the cross-process locks of an owner/shared store (below).
//!
//! ## Where a byte CID's bytes live
//!
//! On an owner or shared store every byte CID's bytes live at exactly one path,
//! `chunks/<cid>`, whether the CID arrived as a standalone object or as a chunk of a larger
//! payload; a standalone object is a one-chunk layout record and a marker naming that file.
//! Chunk files are published only by linking a verified staging file into place (`link(2)`,
//! which fails when the name exists): concurrent arrivals — in one process or several, for one
//! payload or for distinct payloads sharing a chunk — converge on one file, the loser verifying
//! the winner's file and dropping its own. A corrupt winner is repaired by the owner under the
//! exclusive lock and refused by a shared instance. Nothing is ever renamed into `chunks/`: a
//! filesystem that refuses `link(2)` is refused ([`BlobStoreError::UnsupportedFilesystem`]).
//!
//! The unlocked store ([`BlobStore::new`], elohim-storage's `/blob`) keeps the legacy
//! representation unchanged: a payload of at most one chunk is an inline `blobs/<cid>`, a
//! larger one has its own chunk files, and nothing is shared between the two.
//!
//! ## Which root a store may open: the format marker
//!
//! The two representations never share a root, and the format marker `root/STORE`
//! ([`crate::marker`]) decides which one a root holds. An owner or shared open accepts a root
//! only when it is empty or absent — and then claims it, writing the `blob-store-v1` marker
//! before any other file, lock or directory — or when its marker already says `blob-store-v1`.
//! Any other root (unmarked but not empty, another format, an unreadable marker) is refused
//! ([`BlobStoreError::LegacyLayout`], [`BlobStoreError::Format`]) before anything is written.
//! "Empty" ignores exactly one thing: the claim protocol's own temp file, a small regular file
//! named `.STORE.claim-<32 hex>` ([`crate::marker::is_claim_temp`]), which an owner removes at
//! open under the exclusive lock and a shared instance leaves. Any other entry is content.
//! The unlocked store refuses a root that carries any marker ([`BlobStoreError::MarkedRoot`]),
//! checking before and again after it creates its directories, so an owner that claims the root
//! in between is seen. One race remains, only on a misconfigured root used as both stores: a
//! claim after the unlocked store's second check. elohim-storage refuses that configuration
//! (`EPR_PAYLOAD_STORE` overlapping the `/blob` root composes no tier).
//! So every file under a marked root's `blobs/` is, by construction, a marker (or the empty
//! payload's zero-length file): one that is not — unparseable, or under a name that is not a
//! byte CID filed in its bucket — is corruption. The owner moves it to quarantine (a stray
//! name at open, under the exclusive lock; a damaged entry when a read or its startup scrub
//! verifies it); a shared instance leaves it in place and refuses that unit, typed. It is never
//! read as an inline payload.
//!
//! ## Write protocol
//!
//! Every file is written to `tmp/<uuid>`, `sync_all`ed, renamed into place and its parent
//! directory fsynced. A chunked payload writes its chunks, then its layout record, then
//! the marker **last**: the marker's presence is the claim that everything it names is
//! durable, so a crash at any earlier step leaves the payload absent.
//!
//! ## Read verification
//!
//! [`BlobStore::get`] recomputes the whole payload's BLAKE3 before returning a byte; a
//! mismatch moves the payload (and every chunk that fails its own CID) to quarantine and
//! returns [`BlobStoreError::HashMismatch`]. Range reads are a full verified read and a
//! slice; verified ranges wait for BAO. [`BlobStore::exists`] hashes every byte it vouches
//! for; [`BlobStore::present`] is the structural, side-effect-free probe.
//!
//! ## One root, several processes
//!
//! A root is opened one of three ways:
//!
//! - [`BlobStore::new`] — **unlocked**, today's `/blob` store: one process, no lock files.
//!   It must only be used on a root no other process opens, and it refuses a marked root.
//! - [`BlobStore::open_owner`] — the one instance allowed to move or remove files. It holds
//!   an exclusive, non-blocking `flock` on `owner.lock` for its whole life (a second owner
//!   gets [`BlobStoreError::OwnerHeld`]).
//! - [`BlobStore::open_shared`] — any number of further instances, in any process. A shared
//!   instance stores and reads; it never moves, removes or overwrites a file that fails
//!   verification: `delete`, `quarantine` and `scrub` are refused with
//!   [`BlobStoreError::SharedInstance`], a failed read is a typed `HashMismatch`, a failed
//!   presence check is [`Exists::Corrupt`], and a store over a held copy that fails
//!   verification is refused. Repair waits for the owner.
//!
//! Owner and shared instances both open `ops.lock` once and hold it for their life (neither
//! lock file is ever unlinked or recreated, so every process locks the same inode). Each
//! **publication** — a payload's staging writes, chunks, layout record and marker, a record,
//! and a chunk repair — holds it *shared* for that one publication. Each **destructive**
//! operation — delete and its chunk GC, quarantine, the owner's startup staging sweep, and
//! the quarantine an owner's failed verification leads to — holds it *exclusive*, and
//! re-verifies under it before moving anything. So an owner never collects a chunk a shared
//! writer has written but not yet named in a marker, never sweeps a staging file another
//! process is about to rename, and never quarantines a payload a writer has just repaired.
//! Within one process an `RwLock` plays the same role, since `flock` is per open file.
//!
//! With no owner running, nobody performs destructive maintenance: corrupt objects stay in
//! place (refused on every read) and unreferenced chunks stay on disk until an owner opens.
//! Tallies and the servable index are per instance (diagnostics only).

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, RwLock, RwLockReadGuard, RwLockWriteGuard};

use bytes::Bytes;
use cid::Cid;
use elohim_epr::address::{compute_bytes_cid, compute_record_cid, ByteCid, RECORD_CODEC, SHA2_256};
use elohim_epr::profile::{
    chunk_bytes, chunk_stream, ByteProfile, ValidatedProfile, BYTE_PROFILE_0,
};
use serde::{Deserialize, Serialize};
use tokio::io::AsyncRead;
use tracing::{info, warn};

use crate::error::{BlobStoreError, Result};

/// The first bytes of a marker file. A marker is `MARKER_MAGIC ‖ layout-record CID bytes`.
pub const MARKER_MAGIC: &[u8; 16] = b"elohim-layout-v1";

/// A dag-cbor + sha2-256 CIDv1 is 36 bytes (`01 71 12 20` + digest).
const RECORD_CID_BYTES: usize = 36;

/// Length of every marker file.
const MARKER_LEN: usize = MARKER_MAGIC.len() + RECORD_CID_BYTES;

/// How many locks serialise mutations of the same payload. A CID always maps to the
/// same stripe, so a store and a delete of one payload never interleave and the tally
/// moves exactly once per payload created or removed.
const MUTATION_STRIPES: usize = 256;

/// The profile this store writes under. Local and constant, so `chunk_bytes` cannot
/// panic on it; profiles read back from a layout record are validated first.
pub const STORE_PROFILE: ByteProfile = BYTE_PROFILE_0;

/// The owner's lifetime lock file, in the root.
pub const OWNER_LOCK: &str = "owner.lock";

/// The per-operation lock file every owner and shared instance holds open, in the root.
pub const OPS_LOCK: &str = "ops.lock";

/// The directories a store keeps under its root.
const AREAS: [&str; 6] = ["blobs", "chunks", "index", "records", "quarantine", "tmp"];

/// One chunk of a payload: its byte CID and length.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ChunkRef {
    /// The chunk's own byte CID.
    #[serde(with = "byte_cid_serde")]
    pub cid: ByteCid,
    /// The chunk's length in bytes (a chunk is at most the chunker's max, 4 MiB at epoch 0).
    pub len: u32,
}

/// What [`BlobStore::store`] reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreResult {
    /// The payload's byte CID.
    pub cid: ByteCid,
    /// The payload's length in bytes.
    pub byte_len: u64,
    /// The CID of the payload's layout record (computed for an inline payload too, so
    /// every caller can declare it; written to disk only for a chunked payload).
    pub layout_cid: Cid,
    /// The payload's chunks in order (one chunk naming the payload itself when inline,
    /// none for the empty payload).
    pub chunks: Vec<ChunkRef>,
    /// Whether a verified copy was already held.
    pub already_existed: bool,
}

/// What [`BlobStore::exists`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exists {
    /// Held and hash-verified: every byte hashed to its CID (inline, or every chunk
    /// and the whole of a chunked payload).
    Verified,
    /// Not held (including a write that never reached its marker).
    Absent,
    /// Held at some point, failed verification and is in quarantine; no copy is served.
    Quarantined,
    /// Held, failed verification, and left in place: only a **shared** instance answers
    /// this (it moves nothing; the owner quarantines it). No copy is served. The unlocked
    /// store and an owner never return it.
    Corrupt,
}

/// How an owner or shared store is opened (see the module docs).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenMode {
    /// The one instance that moves and removes files ([`BlobStore::open_owner`]).
    Owner,
    /// Stores and reads, never moves ([`BlobStore::open_shared`]).
    Shared,
}

/// How this instance coordinates with others on its root.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// [`BlobStore::new`]: no lock files, the only process on its root.
    Unlocked,
    Owner,
    Shared,
}

/// The servable-unit index: every CID (verified unit, inline payload, chunked payload)
/// this store has hashed good and not since lost. Maintained where verification
/// already happens (a store, a verified read, `exists`), and pruned on delete and
/// quarantine; `BlobStore::list_servable` answers from it without hashing a byte.
///
/// It is a cache of verification, not a guarantee about the disk: a file that rots
/// after it was marked stays listed until a read or a [`BlobStore::scrub`] re-hashes
/// it (a serving read hashes, so a peer is never handed bad bytes either way).
#[derive(Default)]
struct ServableIndex {
    set: std::collections::HashSet<ByteCid>,
    /// Ephemeral dependencies of advertised multi-unit payloads, rebuilt on
    /// verification or scrub. A fault can withdraw every affected offer
    /// without opening other layouts or hashing their bytes on a listing.
    layouts: std::collections::HashMap<ByteCid, Box<[ByteCid]>>,
    /// Reverse edges keep a missing-unit probe independent of inventory size.
    dependents: std::collections::HashMap<ByteCid, std::collections::HashSet<ByteCid>>,
    /// A withdrawn layout stays reachable for repair, never for serving.
    /// A second fault replaces the token, invalidating any older verification.
    withdrawn: std::collections::HashMap<ByteCid, Arc<()>>,
    /// A scrub is walking the tree. Marks and removals that land meanwhile are kept
    /// here so the scrub's (older) verdicts do not overwrite them.
    scanning: bool,
    marked_during_scan: std::collections::HashSet<ByteCid>,
    removed_during_scan: std::collections::HashSet<ByteCid>,
}

impl ServableIndex {
    fn mark(&mut self, cid: &ByteCid) {
        self.withdrawn.remove(cid);
        self.set.insert(*cid);
        if self.scanning {
            self.removed_during_scan.remove(cid);
            self.marked_during_scan.insert(*cid);
        }
    }

    fn mark_layout(&mut self, cid: &ByteCid, chunks: &[ChunkRef]) {
        if chunks.len() > 1 {
            self.layouts.entry(*cid).or_insert_with(|| {
                for chunk in chunks {
                    self.dependents.entry(chunk.cid).or_default().insert(*cid);
                }
                chunks.iter().map(|chunk| chunk.cid).collect()
            });
        }
        self.mark(cid);
    }

    fn remove(&mut self, cid: &ByteCid) {
        self.withdrawn.remove(cid);
        if let Some(units) = self.layouts.remove(cid) {
            for unit in units.iter() {
                if let Some(parents) = self.dependents.get_mut(unit) {
                    parents.remove(cid);
                    if parents.is_empty() {
                        self.dependents.remove(unit);
                    }
                }
            }
        }
        self.hide(cid);
    }

    fn hide(&mut self, cid: &ByteCid) {
        self.set.remove(cid);
        if self.scanning {
            self.marked_during_scan.remove(cid);
            self.removed_during_scan.insert(*cid);
        }
    }
}

/// What the hashing presence check concluded about a payload. Reaching it moves nothing.
enum Verdict {
    /// Every byte hashed to its CID. Inline bytes have no dependencies.
    Whole(Vec<ChunkRef>),
    /// No `blobs/` entry.
    Absent,
    /// A definitive defect (missing part, wrong length, hash mismatch).
    Defect(String),
    /// A read failed for another reason: not verified, and not evidence of corruption.
    Unknown(String),
}

/// What a publication found already held under the payload's CID.
enum Held {
    /// A verified copy.
    Whole,
    /// Nothing (or, for an owner, a copy it could not read: it is rewritten).
    Absent,
    /// A copy that fails verification: the publication steps out and repairs it.
    Damaged(String),
}

/// What [`Inner::put_chunk`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChunkPut {
    /// The chunk's bytes were already held (as a chunk file or a verified inline payload).
    Held,
    /// The chunk file was written.
    Written,
    /// A held chunk file fails its CID: repair it under the exclusive lock, then put again.
    Damaged,
}

/// How many times a publication steps out to repair damage before it gives up.
const PUBLISH_ATTEMPTS: usize = 4;

/// What a condemnation found once it held the right to move files.
enum Condemned {
    /// Still defective: moved to quarantine.
    Moved,
    /// Whole after all (a writer repaired it meanwhile): servable, nothing moved.
    Healthy,
    /// No longer held.
    Gone,
    /// Nothing moved: a shared instance, an unreadable file, or the lock was refused.
    Kept,
}

/// What [`BlobStore::store_record`] reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordStoreResult {
    /// The record's CID (`dag-cbor 0x71 + sha2-256`).
    pub cid: Cid,
    /// The record's encoded length.
    pub byte_len: u64,
    /// Whether the record was already held.
    pub already_existed: bool,
}

/// A payload's layout record: written to `index/<cid>`, its CID bound in the marker.
///
/// Field order is the dag-cbor canonical key order (length first, then bytes) so the
/// encoding is the canonical one; the record CID is computed over the stored bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayoutRecord {
    /// `(chunk CID, length)` in payload order.
    pub chunks: Vec<(Cid, u32)>,
    /// The profile the chunks were cut under.
    pub profile: ByteProfile,
    /// The payload's length.
    pub byte_len: u64,
    /// The payload's byte CID.
    pub artifact_cid: Cid,
}

impl LayoutRecord {
    fn new(cid: &ByteCid, byte_len: u64, chunks: &[ChunkRef]) -> Self {
        Self {
            chunks: chunks.iter().map(|c| (*c.cid.as_cid(), c.len)).collect(),
            profile: STORE_PROFILE,
            byte_len,
            artifact_cid: *cid.as_cid(),
        }
    }

    fn encode(&self) -> Result<Vec<u8>> {
        serde_ipld_dagcbor::to_vec(self)
            .map_err(|error| BlobStoreError::Internal(format!("layout record encode: {error}")))
    }

    /// Decode and check a stored record against the payload it is filed under.
    fn decode_for(
        bytes: &[u8],
        cid: &ByteCid,
    ) -> std::result::Result<(Self, Vec<ChunkRef>), String> {
        let record: Self = serde_ipld_dagcbor::from_slice(bytes)
            .map_err(|error| format!("layout record decode: {error}"))?;
        record
            .profile
            .validate()
            .map_err(|error| format!("layout record profile: {error}"))?;
        let artifact = ByteCid::try_from(record.artifact_cid)
            .map_err(|error| format!("layout artifact cid: {}", error.check()))?;
        if &artifact != cid {
            return Err(format!("layout record names {artifact}, filed under {cid}"));
        }
        let mut chunks = Vec::with_capacity(record.chunks.len());
        let mut total = 0u64;
        for (chunk_cid, len) in &record.chunks {
            let chunk = ByteCid::try_from(*chunk_cid)
                .map_err(|error| format!("layout chunk cid: {}", error.check()))?;
            total += u64::from(*len);
            chunks.push(ChunkRef {
                cid: chunk,
                len: *len,
            });
        }
        if total != record.byte_len {
            return Err(format!(
                "layout chunks sum to {total}, record declares {}",
                record.byte_len
            ));
        }
        // Two or more chunks; or exactly one, the payload's own bytes held as a chunk file
        // (a standalone object whose CID is already a chunk of another payload).
        let single_self = chunks.len() == 1 && chunks[0].cid == *cid;
        if chunks.len() < 2 && !single_self {
            return Err("a layout record names at least two chunks, or only itself".to_string());
        }
        Ok((record, chunks))
    }
}

/// Byte-CID serde in string form, parsed on read with [`ByteCid::parse`] (full decode).
pub mod byte_cid_serde {
    use elohim_epr::address::ByteCid;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(cid: &ByteCid, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(cid)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<ByteCid, D::Error> {
        let text = String::deserialize(deserializer)?;
        ByteCid::parse(&text).map_err(|error| serde::de::Error::custom(error.check()))
    }

    /// The same for a `Vec<ByteCid>`.
    pub mod vec {
        use elohim_epr::address::ByteCid;
        use serde::ser::SerializeSeq;
        use serde::{Deserialize, Deserializer, Serializer};

        pub fn serialize<S: Serializer>(
            cids: &[ByteCid],
            serializer: S,
        ) -> Result<S::Ok, S::Error> {
            let mut seq = serializer.serialize_seq(Some(cids.len()))?;
            for cid in cids {
                seq.serialize_element(&cid.to_string())?;
            }
            seq.end()
        }

        pub fn deserialize<'de, D: Deserializer<'de>>(
            deserializer: D,
        ) -> Result<Vec<ByteCid>, D::Error> {
            Vec::<String>::deserialize(deserializer)?
                .iter()
                .map(|text| {
                    ByteCid::parse(text).map_err(|error| serde::de::Error::custom(error.check()))
                })
                .collect()
        }
    }
}

/// Storage statistics.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StorageStats {
    pub total_blobs: u64,
    pub total_bytes: u64,
    pub chunked_blobs: u64,
}

/// Blob storage manager. Cheap to share: the state lives behind one `Arc`.
pub struct BlobStore {
    inner: Arc<Inner>,
}

struct Inner {
    root: PathBuf,
    /// What [`BlobStore::stats`] reports, moved by every store and delete.
    tally: BlobTally,
    /// Per-CID mutation locks; see [`MUTATION_STRIPES`].
    stripes: Box<[Mutex<()>]>,
    /// Publication versus destruction, in this process and across processes.
    coord: Coordination,
    /// CIDs this store has verified and not since lost (see [`ServableIndex`]).
    servable: Mutex<ServableIndex>,
    #[cfg(test)]
    faults: Mutex<tests::Faults>,
}

/// `ops.lock`, held open for the instance's life; `publications` counts this process's
/// publications in flight so the shared `flock` (one per open file description) is taken by
/// the first and released by the last.
struct OpsLock {
    file: File,
    publications: Mutex<usize>,
}

/// `owner.lock`, explicitly unlocked before its descriptor closes.
struct OwnerLock(File);

impl Drop for OwnerLock {
    fn drop(&mut self) {
        // An unlock failure leaves the lock to be released when the file closes.
        let _ = self.0.unlock();
    }
}

/// Who may do what on the root (see the module docs).
struct Coordination {
    mode: Mode,
    /// Publications hold it shared, destructive operations exclusively (in this process).
    gc: RwLock<()>,
    /// `ops.lock` (owner and shared instances).
    ops: Option<OpsLock>,
    /// `owner.lock`, locked exclusively for the owner's life.
    _owner: Option<OwnerLock>,
}

/// One publication in flight: the in-process read lock, and (owner/shared) a share of the
/// cross-process shared lock on `ops.lock`.
struct Publication<'a> {
    ops: Option<&'a OpsLock>,
    _gc: RwLockReadGuard<'a, ()>,
}

impl Drop for Publication<'_> {
    fn drop(&mut self) {
        if let Some(ops) = self.ops {
            let mut count = guard(&ops.publications);
            *count = count.saturating_sub(1);
            if *count == 0 {
                // An unlock failure leaves the lock to be released when the file closes.
                let _ = ops.file.unlock();
            }
        }
    }
}

/// One destructive operation in flight: the in-process write lock, and (owner) the
/// exclusive lock on `ops.lock`.
struct Destruction<'a> {
    ops: Option<&'a OpsLock>,
    _gc: RwLockWriteGuard<'a, ()>,
}

impl Drop for Destruction<'_> {
    fn drop(&mut self) {
        if let Some(ops) = self.ops {
            let _ = ops.file.unlock();
        }
    }
}

impl Coordination {
    fn unlocked() -> Self {
        Self {
            mode: Mode::Unlocked,
            gc: RwLock::new(()),
            ops: None,
            _owner: None,
        }
    }

    /// Hold the right to publish (write files that a marker or record will name).
    fn publication(&self) -> Result<Publication<'_>> {
        let gc = read_lock(&self.gc);
        if let Some(ops) = &self.ops {
            let mut count = guard(&ops.publications);
            if *count == 0 {
                ops.file.lock_shared()?;
            }
            *count += 1;
        }
        Ok(Publication {
            ops: self.ops.as_ref(),
            _gc: gc,
        })
    }

    /// Hold the right to move or remove files. Refused on a shared instance.
    fn destruction(&self, op: &'static str) -> Result<Destruction<'_>> {
        if self.mode == Mode::Shared {
            return Err(BlobStoreError::SharedInstance { op });
        }
        let gc = write_lock(&self.gc);
        if let Some(ops) = &self.ops {
            // No publication of this process holds the shared lock: the write lock
            // excludes every one of them, so the count is zero and the file unlocked.
            ops.file.lock()?;
        }
        Ok(Destruction {
            ops: self.ops.as_ref(),
            _gc: gc,
        })
    }

    /// The guard a quarantine move needs: none for the unlocked store (today's behaviour:
    /// it is the only process on its root), the exclusive lock for an owner, a refusal for
    /// a shared instance.
    fn quarantine_right(&self, op: &'static str) -> Result<Option<Destruction<'_>>> {
        match self.mode {
            Mode::Unlocked => Ok(None),
            Mode::Owner => self.destruction(op).map(Some),
            Mode::Shared => Err(BlobStoreError::SharedInstance { op }),
        }
    }
}

impl BlobStore {
    /// Open (or create) an **unlocked** store at `root_dir`: elohim-storage's `/blob` store.
    /// No lock files; it must be the only process on its root. Its on-disk representation is
    /// the legacy one, unchanged: a payload of at most one chunk is an inline `blobs/<cid>`,
    /// a larger one has its own chunk files, and the canonical one-location rule of owner and
    /// shared stores (module docs) does not apply.
    ///
    /// Empties `tmp/` (no write is in flight before the store exists) and walks the
    /// payload tree once, on a blocking thread, to seed the running tally; then verifies
    /// what is already on disk in the background ([`BlobStore::scrub`]).
    ///
    /// # Errors
    ///
    /// [`BlobStoreError::MarkedRoot`], with nothing moved, when the root carries a format
    /// marker, before its directories are created or after (an owner that claimed the root
    /// meanwhile; the empty directories made stay): it belongs to an owner/shared store.
    pub async fn new<P: AsRef<Path>>(root_dir: P) -> Result<Self> {
        Self::open_as(root_dir.as_ref().to_path_buf(), Mode::Unlocked).await
    }

    /// Open (or create, private) the **owner** instance at `root`, under the canonical
    /// one-location rule (module docs): admits the root by its format marker (claiming an
    /// empty one), takes `owner.lock`
    /// exclusively for this instance's life, sweeps crash residue from `tmp/` under the
    /// exclusive operation lock (never a staging file a shared writer is about to rename) and
    /// quarantines any `blobs/` file not filed under a byte CID, and scrubs in the background. The background scrub keeps the instance, and its lock,
    /// alive until it finishes.
    ///
    /// # Errors
    ///
    /// [`BlobStoreError::OwnerHeld`] when another instance (in any process) owns the root;
    /// [`BlobStoreError::UnsafeRoot`] when the root is a symlink, not a directory, or open
    /// to group/other; [`BlobStoreError::LegacyLayout`] for a root that is neither empty nor
    /// marked, and [`BlobStoreError::Format`] for a marker naming another format or one that
    /// cannot be read — each before anything is written (module docs).
    pub async fn open_owner<P: AsRef<Path>>(root: P) -> Result<Self> {
        Self::open_as(root.as_ref().to_path_buf(), Mode::Owner).await
    }

    /// Open (or create, private) a **shared** instance at `root`, under the canonical
    /// one-location rule (module docs): stores and reads, never
    /// moves a file (see the module docs). Sweeps nothing and scrubs nothing.
    ///
    /// # Errors
    ///
    /// [`BlobStoreError::UnsafeRoot`], [`BlobStoreError::LegacyLayout`] and
    /// [`BlobStoreError::Format`] as for [`BlobStore::open_owner`].
    pub async fn open_shared<P: AsRef<Path>>(root: P) -> Result<Self> {
        Self::open_as(root.as_ref().to_path_buf(), Mode::Shared).await
    }

    /// [`BlobStore::open_owner`] or [`BlobStore::open_shared`] by `mode`.
    pub async fn open<P: AsRef<Path>>(root: P, mode: OpenMode) -> Result<Self> {
        match mode {
            OpenMode::Owner => Self::open_owner(root).await,
            OpenMode::Shared => Self::open_shared(root).await,
        }
    }

    async fn open_as(root: PathBuf, mode: Mode) -> Result<Self> {
        let inner = tokio::task::spawn_blocking(move || Inner::open(root, mode))
            .await
            .map_err(|error| BlobStoreError::Internal(format!("blob store open: {error}")))??;
        let store = Self {
            inner: Arc::new(inner),
        };
        let stats = store.stats();
        info!(
            path = %store.inner.root.display(),
            blobs = stats.total_blobs,
            bytes = stats.total_bytes,
            mode = ?mode,
            "Initialized blob store"
        );

        // Verify what is already on disk once, off the serving path: recon answers from
        // the servable index and sees it fill, never blocking on this walk. A shared
        // instance moves nothing, so it does not scrub.
        if stats.total_blobs > 0 && mode != Mode::Shared {
            let scrubbing = Self {
                inner: Arc::clone(&store.inner),
            };
            tokio::task::spawn_blocking(move || {
                if let Err(error) = scrubbing.scrub() {
                    warn!(%error, "startup servable-index scrub failed");
                }
            });
        }
        Ok(store)
    }

    /// An unlocked store in a fresh temporary directory (tests).
    pub fn new_memory() -> Self {
        let root = std::env::temp_dir().join(format!("elohim-blobs-{}", uuid::Uuid::new_v4()));
        // A fresh directory under the system temp dir; failure here is a broken host.
        let inner = Inner::open(root, Mode::Unlocked)
            .unwrap_or_else(|error| panic!("temp blob store: {error}"));
        Self {
            inner: Arc::new(inner),
        }
    }

    /// The store's root directory (free-space probes measure its filesystem).
    pub fn root_dir(&self) -> &Path {
        &self.inner.root
    }

    /// How this instance was opened: `None` for the unlocked store ([`BlobStore::new`]).
    pub fn open_mode(&self) -> Option<OpenMode> {
        match self.inner.coord.mode {
            Mode::Unlocked => None,
            Mode::Owner => Some(OpenMode::Owner),
            Mode::Shared => Some(OpenMode::Shared),
        }
    }

    /// Store a payload, returning its byte CID, layout and chunks.
    pub async fn store(&self, data: &[u8]) -> Result<StoreResult> {
        let inner = self.inner.clone();
        let data = Bytes::copy_from_slice(data);
        blocking(move || {
            inner
                .store(&data)
                .map(|stored| inner.recheck_parents(stored))
        })
        .await
    }

    /// Store a payload read from `reader`, holding at most one maximum chunk (plus the
    /// first chunk, kept until a second arrives) in memory.
    pub async fn store_stream<R>(&self, reader: R) -> Result<StoreResult>
    where
        R: AsyncRead + Send + Unpin + 'static,
    {
        let inner = self.inner.clone();
        let handle = tokio::runtime::Handle::current();
        blocking(move || {
            inner
                .store_stream(BlockingReader { handle, reader })
                .map(|stored| inner.recheck_parents(stored))
        })
        .await
    }

    /// Read a whole payload, recomputing its BLAKE3 before returning a byte.
    pub async fn get(&self, cid: &ByteCid) -> Result<Bytes> {
        let inner = self.inner.clone();
        let cid = *cid;
        blocking(move || inner.get(&cid)).await
    }

    /// Read one chunk by its own byte CID (a chunk file, or an inline payload, which is
    /// its own single chunk), verified against that CID.
    pub async fn get_chunk(&self, cid: &ByteCid) -> Result<Bytes> {
        let inner = self.inner.clone();
        let cid = *cid;
        blocking(move || inner.get_chunk(&cid)).await
    }

    /// `[start, end)` of a payload: a full verified read, then a slice. `end` is clamped
    /// to the payload's length; `start` past it is an empty range.
    pub async fn get_range(&self, cid: &ByteCid, start: u64, end: u64) -> Result<Bytes> {
        let full = self.get(cid).await?;
        let len = full.len() as u64;
        let end = end.min(len);
        let start = start.min(end);
        // Both bounds are clamped to `len`, which came from a `usize`.
        Ok(full.slice(start as usize..end as usize))
    }

    /// A payload's length, from the inline file or its layout record, without reading it.
    pub async fn size(&self, cid: &ByteCid) -> Result<u64> {
        let inner = self.inner.clone();
        let cid = *cid;
        blocking(move || inner.size(&cid)).await
    }

    /// Verified presence; see [`Exists`]. Hashes every byte of the payload (BLAKE3,
    /// one chunk in memory at a time). A held payload that fails is moved to
    /// quarantine and reported [`Exists::Quarantined`] (a shared instance leaves it in
    /// place and reports [`Exists::Corrupt`]).
    pub async fn exists(&self, cid: &ByteCid) -> Exists {
        let inner = self.inner.clone();
        let cid = *cid;
        tokio::task::spawn_blocking(move || inner.exists(&cid))
            .await
            .unwrap_or(Exists::Absent)
    }

    /// Structural presence with no payload hashing and no side effects (see the inner
    /// `present`). For advertising probes only; `exists` is the verified answer.
    pub async fn present(&self, cid: &ByteCid) -> bool {
        let inner = self.inner.clone();
        let cid = *cid;
        tokio::task::spawn_blocking(move || inner.present(&cid))
            .await
            .unwrap_or(false)
    }

    /// Remove a payload: marker (or inline file) first, then its layout record, then the
    /// chunks no remaining layout record names. Removing an absent payload is not an error.
    /// Refused on a shared instance.
    pub async fn delete(&self, cid: &ByteCid) -> Result<()> {
        let inner = self.inner.clone();
        let cid = *cid;
        blocking(move || inner.delete(&cid)).await
    }

    /// Move a payload (marker or inline file, and its layout record) to quarantine.
    /// Refused on a shared instance.
    pub async fn quarantine(&self, cid: &ByteCid, reason: &str) -> Result<()> {
        let inner = self.inner.clone();
        let cid = *cid;
        let reason = reason.to_string();
        blocking(move || inner.quarantine(&cid, &reason)).await
    }

    /// Every payload CID filed under `blobs/`. Names that do not parse as a byte CID are
    /// skipped, as are zero-length files other than the empty payload's own CID (a
    /// zero-length file under any other name cannot verify, so it is never advertised).
    /// Synchronous walk: call from a blocking context when latency matters.
    pub fn list_cids(&self) -> Result<Vec<ByteCid>> {
        let empty = compute_bytes_cid(&[]);
        let mut cids = Vec::new();
        walk_fanout(&self.inner.root.join("blobs"), |_, name, len| {
            if let Ok(cid) = ByteCid::parse(name) {
                if len > 0 || cid == empty {
                    cids.push(cid);
                }
            }
        });
        Ok(cids)
    }

    /// Every custody unit this store holds AND can read back verified: the chunk files
    /// under `chunks/` and the inline payloads under `blobs/` (an inline payload is its
    /// own single chunk, and a Reed-Solomon shard pushed to this node is stored as one).
    /// A chunked payload's marker is a payload, not a unit, and is skipped. Where
    /// [`BlobStore::list_cids`] names what `blobs/` holds, this hashes each candidate
    /// against its own CID (`get_chunk`): a unit that fails is quarantined (left in place
    /// by a shared instance), never listed.
    /// Synchronous and proportional to the bytes held: call from a blocking context.
    pub fn list_units(&self) -> Result<Vec<ByteCid>> {
        let mut verified = Vec::new();
        for cid in self.unit_names() {
            if self.inner.get_chunk(&cid).is_ok() {
                verified.push(cid);
            }
        }
        Ok(verified)
    }

    /// Whether this store holds `cid` AND can read it back verified: a payload whose
    /// every chunk and whole hash (`exists` == `Verified`) or a single unit (a chunk, an
    /// inline payload or a shard) whose bytes hash to its CID. Hashes the bytes; a
    /// failure is quarantined by the underlying read. Synchronous: call from a blocking
    /// context. This is the question custody acts ask instead of "is it named?".
    pub fn holds_verified(&self, cid: &ByteCid) -> bool {
        self.inner.exists(cid) == Exists::Verified || self.inner.get_chunk(cid).is_ok()
    }

    /// Every CID this store can serve verified, answered from the servable index with no
    /// hashing: the verified units and each chunked payload whose marker verified. The
    /// index is kept at write time (a stored unit is servable the moment it is written
    /// from hashed bytes), at verify time (a read or `exists` that hashed good) and
    /// pruned on delete and quarantine. A node that has just started answers with what
    /// it has verified so far while [`BlobStore::scrub`] (spawned by [`BlobStore::new`])
    /// fills in the rest, so a recon peer sees a growing, never an over-claimed, set.
    pub fn list_servable(&self) -> Result<Vec<ByteCid>> {
        Ok(self.inner.index().set.iter().copied().collect())
    }

    /// Rebuild the servable index by hashing every unit and payload the tree names: the
    /// one-time startup verification, and a way to re-check a store whose files may have
    /// changed under it. Verified entries are kept; a named-but-corrupt unit or payload
    /// is quarantined and dropped; stores and deletes that land during the walk win over
    /// the walk's older verdicts. Synchronous and proportional to the bytes held: call
    /// from a blocking context. Refused on a shared instance (its moving step is the
    /// owner's).
    pub fn scrub(&self) -> Result<()> {
        if self.inner.coord.mode == Mode::Shared {
            return Err(BlobStoreError::SharedInstance { op: "scrub" });
        }
        {
            let mut index = self.inner.index();
            index.scanning = true;
            index.marked_during_scan.clear();
            index.removed_during_scan.clear();
        }
        let mut verified: std::collections::HashSet<ByteCid> = std::collections::HashSet::new();
        for cid in self.unit_names() {
            if self.inner.get_chunk(&cid).is_ok() {
                verified.insert(cid);
            }
        }
        for cid in self.payload_names()? {
            if verified.contains(&cid) {
                // On an owner or shared store a unit's verified chunk file can sit beside a
                // damaged `blobs/` entry of the same name: condemn that entry (module docs).
                if self.inner.canonical()
                    && matches!(self.inner.read_entry(&cid), Ok(Some(Entry::Damaged { .. })))
                {
                    let _ = self.inner.exists(&cid);
                }
                continue;
            }
            if self.inner.exists(&cid) == Exists::Verified {
                verified.insert(cid);
            }
        }
        let mut index = self.inner.index();
        verified.extend(index.marked_during_scan.drain());
        for gone in index.removed_during_scan.drain() {
            verified.remove(&gone);
        }
        index.withdrawn.clear();
        index.layouts.retain(|cid, _| verified.contains(cid));
        index.dependents.retain(|_, parents| {
            parents.retain(|parent| verified.contains(parent));
            !parents.is_empty()
        });
        index.set = verified;
        index.scanning = false;
        Ok(())
    }

    /// The payload names a scrub verifies: [`BlobStore::list_cids`], and on an owner or shared
    /// store every byte-CID name under `blobs/` however long, since a zero-length file there is
    /// corruption to quarantine (module docs), not an unadvertisable payload to skip.
    fn payload_names(&self) -> Result<Vec<ByteCid>> {
        if !self.inner.canonical() {
            return self.list_cids();
        }
        let mut cids = Vec::new();
        walk_fanout(&self.inner.root.join("blobs"), |_, name, _| {
            if let Ok(cid) = ByteCid::parse(name) {
                cids.push(cid);
            }
        });
        Ok(cids)
    }

    /// The names [`BlobStore::list_units`] would verify, with no byte read: a filename set,
    /// which is a candidate list for the caller to verify (`get_chunk`) one unit at a time
    /// before it records anything. Never evidence that a unit is whole.
    pub fn unit_names(&self) -> Vec<ByteCid> {
        let empty = compute_bytes_cid(&[]);
        let mut seen = std::collections::HashSet::new();
        for area in ["chunks", "blobs"] {
            walk_fanout(&self.inner.root.join(area), |_, name, len| {
                if let Ok(cid) = ByteCid::parse(name) {
                    if len > 0 || cid == empty {
                        seen.insert(cid);
                    }
                }
            });
        }
        seen.into_iter().collect()
    }

    /// Store a dag-cbor record (`0x71 + sha2-256`) on the record lane.
    pub async fn store_record(&self, canonical: &[u8]) -> Result<RecordStoreResult> {
        let inner = self.inner.clone();
        let bytes = Bytes::copy_from_slice(canonical);
        blocking(move || inner.store_record(&bytes)).await
    }

    /// Read a dag-cbor record, verified against its CID. Any CID that is not
    /// `dag-cbor + sha2-256` is refused.
    pub async fn get_record(&self, cid: &Cid) -> Result<Bytes> {
        let inner = self.inner.clone();
        let cid = *cid;
        blocking(move || inner.get_record(&cid)).await
    }

    /// Constant-time statistics from the running tally (seeded once at open).
    pub fn stats(&self) -> StorageStats {
        self.inner.tally.snapshot()
    }
}

/// Run a store operation on a blocking thread.
async fn blocking<T, F>(op: F) -> Result<T>
where
    F: FnOnce() -> Result<T> + Send + 'static,
    T: Send + 'static,
{
    tokio::task::spawn_blocking(op)
        .await
        .map_err(|error| BlobStoreError::Internal(format!("blob store task: {error}")))?
}

/// A synchronous `Read` over an `AsyncRead`, for the chunker on a blocking thread.
struct BlockingReader<R> {
    handle: tokio::runtime::Handle,
    reader: R,
}

impl<R: AsyncRead + Unpin> Read for BlockingReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        use tokio::io::AsyncReadExt;
        self.handle.block_on(self.reader.read(buf))
    }
}

/// Which tree a file lives in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Area {
    Blob,
    Chunk,
    Index,
    Record,
}

/// What a `blobs/` file is.
enum Entry {
    Inline(Vec<u8>),
    Marker(Cid),
    /// On an owner or shared store, a file that is neither a marker nor the empty payload:
    /// corruption, never an inline payload (module docs). `len` is its length.
    Damaged {
        len: u64,
        reason: String,
    },
}

/// How many times a read re-reads a payload a writer changed under it.
const READ_RETRIES: usize = 4;

/// Why one read attempt did not return bytes.
enum ReadFailure {
    /// A structural miss (layout record or chunk missing or the wrong size): settle it.
    Structural(String),
    /// A verdict already (not found, hash mismatch, I/O).
    Final(BlobStoreError),
}

impl From<BlobStoreError> for ReadFailure {
    fn from(error: BlobStoreError) -> Self {
        Self::Final(error)
    }
}

/// What a second look found after a structural miss.
enum Settled {
    /// The payload verifies: the miss was a race with a writer.
    Healthy,
    /// The read's final error.
    Refused(BlobStoreError),
}

/// Refuse a root that is not a real directory or that group/other may enter — the same refusal
/// eprfs-storage's `DirectoryStorage::open` makes for the directory format. Writes nothing; an
/// absent root passes (it is created private).
fn check_private_root(root: &Path) -> Result<()> {
    let metadata = match fs::symlink_metadata(root) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    let refused = |reason: &str| BlobStoreError::UnsafeRoot {
        root: root.to_path_buf(),
        reason: reason.to_string(),
    };
    if metadata.file_type().is_symlink() {
        return Err(refused("it is a symlink"));
    }
    if !metadata.is_dir() {
        return Err(refused("it is not a directory"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err(refused("it permits group/other access"));
        }
    }
    Ok(())
}

/// A directory builder for private (0700) directories, with any missing parents.
fn private_dirs() -> fs::DirBuilder {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder
}

/// The root's format marker, as an owner or shared open reads it: an unreadable marker is a
/// [`BlobStoreError::Format`] refusal, never absence.
fn read_store_marker(root: &Path) -> Result<Option<String>> {
    crate::marker::read(root).map_err(|error| BlobStoreError::Format {
        path: root.join(crate::marker::FILE),
        found: format!("<unreadable: {error}>"),
    })
}

/// `Ok` only for the marker this store's format writes.
fn expect_blob_store_v1(root: &Path, found: String) -> Result<()> {
    if found == crate::marker::BLOB_STORE_V1 {
        Ok(())
    } else {
        Err(BlobStoreError::Format {
            path: root.join(crate::marker::FILE),
            found,
        })
    }
}

/// Admit `root` for an owner or shared open (module docs): marked `blob-store-v1`, or empty (or
/// absent) and then claimed by writing the marker before anything else. Every refusal comes
/// before any write.
fn admit_canonical_root(root: &Path) -> Result<()> {
    check_private_root(root)?;
    if let Some(found) = read_store_marker(root)? {
        return expect_blob_store_v1(root, found);
    }
    match fs::read_dir(root) {
        Ok(entries) => {
            for entry in entries {
                if crate::marker::is_claim_temp(&entry?.path()) {
                    // Another first open's claim in flight, or a crashed claim's residue: the
                    // claim protocol's own small temp file, never content.
                    continue;
                }
                // A first open writes its marker before any other file, so content without a
                // marker is either a claim that has just landed or a root this format never
                // wrote: look once more.
                return match read_store_marker(root)? {
                    Some(found) => expect_blob_store_v1(root, found),
                    None => Err(BlobStoreError::LegacyLayout {
                        path: root.to_path_buf(),
                    }),
                };
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    private_dirs().create(root)?;
    check_private_root(root)?;
    let won = crate::marker::claim(root, crate::marker::BLOB_STORE_V1)?;
    expect_blob_store_v1(root, won)
}

/// The unlocked store's refusal of a marked root: it must never write its representation into
/// an owner/shared store's root (module docs).
fn refuse_marked_root(root: &Path) -> Result<()> {
    let found = match crate::marker::read(root) {
        Ok(None) => return Ok(()),
        Ok(Some(found)) => found,
        Err(error) => format!("<unreadable: {error}>"),
    };
    Err(BlobStoreError::MarkedRoot {
        path: root.join(crate::marker::FILE),
        found,
    })
}

/// Under an owner's exclusive lock at open: move every `blobs/` file that is not a byte CID
/// filed in its own bucket to quarantine. In a marked root such a file can only be corruption
/// (module docs); nothing would ever read or list it.
fn quarantine_stray_blob_names(root: &Path) -> Result<()> {
    let blobs = root.join("blobs");
    let mut stray = Vec::new();
    let Ok(top) = fs::read_dir(&blobs) else {
        return Ok(());
    };
    for entry in top.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if !kind.is_dir() {
            stray.push(path);
            continue;
        }
        let Ok(files) = fs::read_dir(&path) else {
            continue;
        };
        for file in files.flatten() {
            let name = file.file_name().to_string_lossy().into_owned();
            let filed = ByteCid::parse(&name).is_ok() && fanout_path(&blobs, &name) == file.path();
            if !filed {
                stray.push(file.path());
            }
        }
    }
    for (i, path) in stray.iter().enumerate() {
        let dir = root
            .join("quarantine")
            .join(format!("unnamed-{}-{i}", now_micros()));
        fs::create_dir_all(&dir)?;
        fs::write(
            dir.join("reason"),
            format!(
                "{} is not a byte cid filed in its blobs/ bucket",
                path.display()
            ),
        )?;
        fs::rename(path, dir.join("0-blobs-entry"))?;
        warn!(path = %path.display(), "stray blobs/ entry quarantined");
    }
    if !stray.is_empty() {
        File::open(root.join("quarantine"))?.sync_all()?;
    }
    Ok(())
}

/// Open (creating it, private, if absent; never truncating or recreating it) a lock file.
fn open_lock_file(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

/// Remove every file in `root/tmp`: crash residue of writes that never reached their rename.
fn sweep_staging(root: &Path) {
    if let Ok(entries) = fs::read_dir(root.join("tmp")) {
        for entry in entries.flatten() {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Test-only pauses of [`BlobStore::new`] between its marker check and its directories, by root.
#[cfg(test)]
static UNLOCKED_ADMISSION_GAPS: Mutex<Vec<(PathBuf, Arc<tests::DamageGate>)>> =
    Mutex::new(Vec::new());

#[cfg(test)]
static OWNER_LOCK_DUPLICATES: Mutex<Vec<(PathBuf, Option<File>)>> = Mutex::new(Vec::new());

#[cfg(test)]
fn duplicate_owner_lock(root: &Path, file: &File) {
    let mut duplicates = guard(&OWNER_LOCK_DUPLICATES);
    if let Some((_, duplicate)) = duplicates.iter_mut().find(|(at, _)| at == root) {
        *duplicate = Some(file.try_clone().expect("duplicate owner lock descriptor"));
    }
}

#[cfg(test)]
fn unlocked_admission_gap(root: &Path) {
    let gate = guard(&UNLOCKED_ADMISSION_GAPS)
        .iter()
        .find(|(at, _)| at == root)
        .map(|(_, gate)| gate.clone());
    if let Some(gate) = gate {
        gate.pass();
    }
}

/// Microseconds since the epoch, for quarantine directory names.
fn now_micros() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_micros())
}

impl Inner {
    fn open(root: PathBuf, mode: Mode) -> Result<Self> {
        let coord = match mode {
            Mode::Unlocked => {
                refuse_marked_root(&root)?;
                #[cfg(test)]
                unlocked_admission_gap(&root);
                for dir in AREAS {
                    fs::create_dir_all(root.join(dir))?;
                }
                // An owner or shared open may have claimed the root between the check above and
                // the directories: look again before anything is moved. The directories made
                // here stay, empty. (A claim after this check is the frontier the report names:
                // one root configured as both stores.)
                refuse_marked_root(&root)?;
                // Crash residue: a write that never reached its rename. This store is the
                // only process on its root.
                sweep_staging(&root);
                Coordination::unlocked()
            }
            Mode::Owner | Mode::Shared => {
                admit_canonical_root(&root)?;
                for area in AREAS {
                    private_dirs().create(root.join(area))?;
                }
                let owner = if mode == Mode::Owner {
                    let file = open_lock_file(&root.join(OWNER_LOCK))?;
                    match file.try_lock() {
                        Ok(()) => {
                            let owner = OwnerLock(file);
                            #[cfg(test)]
                            duplicate_owner_lock(&root, &owner.0);
                            Some(owner)
                        }
                        Err(fs::TryLockError::WouldBlock) => {
                            return Err(BlobStoreError::OwnerHeld { root });
                        }
                        Err(fs::TryLockError::Error(error)) => return Err(error.into()),
                    }
                } else {
                    None
                };
                Coordination {
                    mode,
                    gc: RwLock::new(()),
                    ops: Some(OpsLock {
                        file: open_lock_file(&root.join(OPS_LOCK))?,
                        publications: Mutex::new(0),
                    }),
                    _owner: owner,
                }
            }
        };
        if mode == Mode::Owner {
            // Exclusive: no shared writer's staging file is in flight while it is swept.
            let _sweeping = coord.destruction("sweep staging")?;
            sweep_staging(&root);
            quarantine_stray_blob_names(&root)?;
            crate::marker::sweep_claim_temps(&root)?;
        }
        let seeded = scan_blob_tree(&root, mode != Mode::Unlocked);
        Ok(Self {
            root,
            tally: BlobTally::seeded(seeded),
            stripes: (0..MUTATION_STRIPES).map(|_| Mutex::new(())).collect(),
            coord,
            servable: Mutex::new(ServableIndex::default()),
            #[cfg(test)]
            faults: Mutex::new(tests::Faults::default()),
        })
    }

    fn shared(&self) -> bool {
        self.coord.mode == Mode::Shared
    }

    /// An owner or shared store: one canonical location per byte CID (module docs). The
    /// unlocked store keeps the legacy representation.
    fn canonical(&self) -> bool {
        self.coord.mode != Mode::Unlocked
    }

    fn index(&self) -> MutexGuard<'_, ServableIndex> {
        guard(&self.servable)
    }

    fn mark_servable(&self, cid: &ByteCid) {
        self.index().mark(cid);
    }

    fn unmark_servable(&self, cid: &ByteCid) {
        self.index().remove(cid);
    }

    /// Only a bad unit invalidates its dependents. Retiring a standalone
    /// marker while its chunk is retained must leave other offers intact.
    fn withdraw_unit(&self, cid: &ByteCid) {
        let mut index = self.index();
        // Ordinary misses must not grow the scrub's set of tombstones.
        if !index.set.contains(cid) && !index.dependents.contains_key(cid) {
            return;
        }
        index.remove(cid);
        if let Some(parents) = index.dependents.get(cid).cloned() {
            for parent in parents {
                index.hide(&parent);
                index.withdrawn.insert(parent, Arc::new(()));
            }
        }
    }

    /// Runs on the publishing blocking worker, after releasing the write locks.
    /// bounded-work: one streamed verification per affected withdrawn layout,
    /// even if several repaired chunks name it. Never scan unrelated inventory.
    fn recheck_parents(&self, stored: StoreResult) -> StoreResult {
        let pending = {
            let index = self.index();
            if index.withdrawn.is_empty() {
                return stored;
            }
            stored
                .chunks
                .iter()
                .flat_map(|c| index.dependents.get(&c.cid).into_iter().flatten())
                .filter_map(|cid| index.withdrawn.get(cid).map(|token| (*cid, token.clone())))
                .collect::<std::collections::HashMap<_, _>>()
        };
        for (cid, token) in pending {
            let Ok(Some(Entry::Marker(bound))) = self.read_entry(&cid) else {
                continue;
            };
            let Ok(chunks) = self.read_layout(&cid, &bound) else {
                continue;
            };
            // Check the tail first so in-order repair usually needs just one
            // stat. A gap skips hashing the growing prefix. Presence alone
            // never restores an offer, even for a same-length replacement.
            if !chunks
                .iter()
                .rev()
                .all(|chunk| match self.unit_len(&chunk.cid) {
                    Ok(len) if len == u64::from(chunk.len) => true,
                    Ok(_) => {
                        // Only a failed CID check or absence invalidates sibling
                        // offers. A bad layout length implicates this parent alone.
                        let _ = self.verified_unit(chunk);
                        false
                    }
                    Err(error) => {
                        if error.kind() == io::ErrorKind::NotFound {
                            self.withdraw_unit(&chunk.cid);
                        }
                        false
                    }
                })
            {
                continue;
            }
            if !matches!(self.chunked_verdict(&cid, chunks, false), Verdict::Whole(_)) {
                continue;
            }
            let mut index = self.index();
            if index
                .withdrawn
                .get(&cid)
                .is_some_and(|current| Arc::ptr_eq(current, &token))
            {
                index.mark(&cid);
            }
        }
        stored
    }

    /// Mark a payload and each of its chunks servable.
    fn mark_payload(&self, cid: &ByteCid, chunks: &[ChunkRef]) {
        let mut index = self.index();
        index.mark_layout(cid, chunks);
        for chunk in chunks {
            index.mark(&chunk.cid);
        }
    }

    fn stripe(&self, cid: &ByteCid) -> MutexGuard<'_, ()> {
        let digest = cid.digest();
        let index = (usize::from(digest[0]) << 8) | usize::from(digest[1]);
        guard(&self.stripes[index % self.stripes.len()])
    }

    fn blob_path(&self, cid: &ByteCid) -> PathBuf {
        fanout_path(&self.root.join("blobs"), &cid.to_string())
    }

    fn chunk_path(&self, cid: &ByteCid) -> PathBuf {
        fanout_path(&self.root.join("chunks"), &cid.to_string())
    }

    /// A chunk's bytes, from `chunks/<cid>`. Not verified here.
    fn read_unit(&self, cid: &ByteCid) -> io::Result<Vec<u8>> {
        #[cfg(test)]
        {
            guard(&self.faults).unit_reads += 1;
        }
        fs::read(self.chunk_path(cid))
    }

    /// Keep a definite gap distinct from a transient failure to stat a unit.
    fn unit_len(&self, cid: &ByteCid) -> io::Result<u64> {
        fs::metadata(self.chunk_path(cid)).map(|meta| meta.len())
    }

    /// Whether `chunks/<cid>` holds exactly the bytes `cid` names.
    fn chunk_holds(&self, cid: &ByteCid) -> bool {
        fs::read(self.chunk_path(cid)).is_ok_and(|held| &compute_bytes_cid(&held) == cid)
    }

    /// Link `src` to `dest` without replacing anything, making `dest`'s bucket durable first
    /// and its directory entry durable after. `Ok(false)` when `dest` already exists. A link
    /// the filesystem refuses is [`BlobStoreError::UnsupportedFilesystem`]; a failure after the
    /// link (the directory fsync) is an I/O error with the link in place — the next store finds
    /// and verifies it. Nothing here renames.
    fn link_into(&self, src: &Path, dest: &Path) -> Result<bool> {
        let parent = dest
            .parent()
            .ok_or_else(|| io::Error::other("destination has no parent"))?;
        self.ensure_bucket(parent)?;
        #[cfg(test)]
        if self.no_hard_links() {
            return Err(BlobStoreError::UnsupportedFilesystem {
                reason: format!("link(2) into {}: injected refusal", dest.display()),
            });
        }
        match fs::hard_link(src, dest) {
            Ok(()) => {
                File::open(parent)?.sync_all()?;
                Ok(true)
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(false),
            Err(error) => Err(BlobStoreError::UnsupportedFilesystem {
                reason: format!("link(2) into {}: {error}", dest.display()),
            }),
        }
    }

    /// Stage `bytes` in `tmp/` and fsync them, for [`Inner::link_into`].
    fn stage(&self, bytes: &[u8]) -> io::Result<PathBuf> {
        let tmp = self.root.join("tmp").join(uuid::Uuid::new_v4().to_string());
        let written = (|| {
            let mut file = File::create(&tmp)?;
            file.write_all(bytes)?;
            file.sync_all()
        })();
        if let Err(error) = written {
            let _ = fs::remove_file(&tmp);
            return Err(error);
        }
        Ok(tmp)
    }

    /// The chunk file another arrival published first: whole, or damage to repair.
    fn settle_existing_chunk(&self, chunk: &ChunkRef) -> Result<ChunkPut> {
        match fs::read(self.chunk_path(&chunk.cid)) {
            Ok(held) if compute_bytes_cid(&held) == chunk.cid => Ok(ChunkPut::Held),
            Ok(_) => self.damaged_chunk(&chunk.cid),
            Err(error) => Err(error.into()),
        }
    }

    fn damaged_chunk(&self, cid: &ByteCid) -> Result<ChunkPut> {
        self.withdraw_unit(cid);
        if self.shared() {
            return Err(BlobStoreError::HashMismatch {
                expected: cid.to_string(),
                actual: "held chunk fails its cid; left for the store's owner".into(),
            });
        }
        Ok(ChunkPut::Damaged)
    }

    /// The canonical publication of one byte CID at `chunks/<cid>` (module docs): link a
    /// verified staging file into place, never replacing. `EEXIST` verifies the winner.
    fn put_canonical_chunk(&self, chunk: &ChunkRef, bytes: &[u8]) -> Result<ChunkPut> {
        let path = self.chunk_path(&chunk.cid);
        let tmp = self.stage(bytes)?;
        #[cfg(test)]
        self.before_publication(&chunk.cid);
        let linked = self.link_into(&tmp, &path);
        let _ = fs::remove_file(&tmp);
        match linked? {
            true => Ok(ChunkPut::Written),
            false => self.settle_existing_chunk(chunk),
        }
    }

    fn index_path(&self, cid: &ByteCid) -> PathBuf {
        self.root.join("index").join(cid.to_string())
    }

    fn record_path(&self, cid: &Cid) -> PathBuf {
        fanout_path(&self.root.join("records"), &cid.to_string())
    }

    /// Write `bytes` at `dest`: `tmp/<uuid>` → `sync_all` → rename → fsync the parent.
    /// A failure before the rename removes the temporary file. Called only under a
    /// [`Publication`], so an owner's staging sweep never races it.
    fn write_atomic(&self, area: Area, dest: &Path, bytes: &[u8]) -> io::Result<()> {
        let tmp = self.root.join("tmp").join(uuid::Uuid::new_v4().to_string());
        #[cfg(test)]
        let fault = self.next_fault(bytes.len());
        let written = (|| {
            let mut file = File::create(&tmp)?;
            #[cfg(test)]
            if let Some(tests::Fault::Full) = fault {
                return Err(io::Error::from_raw_os_error(libc::ENOSPC));
            }
            #[cfg(test)]
            if let Some(tests::Fault::Enospc) = fault {
                file.write_all(&bytes[..bytes.len() / 2])?;
                return Err(io::Error::from_raw_os_error(libc::ENOSPC));
            }
            file.write_all(bytes)?;
            file.sync_all()
        })();
        if let Err(error) = written {
            let _ = fs::remove_file(&tmp);
            return Err(error);
        }
        #[cfg(test)]
        if let Some(tests::Fault::Crash) = fault {
            // A process that dies here leaves the synced temporary file and nothing else.
            return Err(io::Error::other("injected crash before rename"));
        }
        let parent = dest
            .parent()
            .ok_or_else(|| io::Error::other("destination has no parent"))?;
        self.ensure_bucket(parent)?;
        #[cfg(test)]
        self.event(tests::Event::Rename(dest.to_path_buf()));
        if let Err(error) = fs::rename(&tmp, dest) {
            let _ = fs::remove_file(&tmp);
            return Err(error);
        }
        File::open(parent)?.sync_all()?;
        #[cfg(test)]
        self.journal(area);
        #[cfg(test)]
        if let Some(tests::Fault::CrashAfter) = fault {
            // A process that dies here has made the write durable and told no one.
            return Err(io::Error::other("injected crash after the final fsync"));
        }
        let _ = area;
        Ok(())
    }

    /// Make sure the fan-out bucket `parent` exists and that its own directory entry is
    /// durable: a freshly created bucket is a new entry in `blobs/` (or `chunks/`), and
    /// an fsync of the bucket after the rename persists the file's entry, never the
    /// bucket's. Without syncing the bucket's parent a power loss can drop the bucket
    /// and with it every file renamed into it.
    fn ensure_bucket(&self, parent: &Path) -> io::Result<()> {
        if parent.is_dir() {
            return Ok(());
        }
        fs::create_dir_all(parent)?;
        if let Some(grandparent) = parent.parent() {
            File::open(grandparent)?.sync_all()?;
            #[cfg(test)]
            self.event(tests::Event::BucketSynced(grandparent.to_path_buf()));
        }
        Ok(())
    }

    fn store(&self, data: &[u8]) -> Result<StoreResult> {
        let cid = compute_bytes_cid(data);
        let byte_len = data.len() as u64;
        let cuts = chunk_bytes(&ValidatedProfile::EPOCH_0, data);
        let chunks: Vec<ChunkRef> = cuts
            .iter()
            .map(|&(offset, len)| ChunkRef {
                cid: compute_bytes_cid(&data[offset..offset + len]),
                // A chunk is at most the chunker's max (4 MiB), well inside u32.
                len: len as u32,
            })
            .collect();
        let layout = LayoutRecord::new(&cid, byte_len, &chunks);
        let layout_bytes = layout.encode()?;
        let layout_cid = compute_record_cid(&layout_bytes);
        let chunk_refs = if chunks.len() <= 1 {
            // The inline payload is its own single chunk.
            chunks
                .first()
                .map(|_| {
                    vec![ChunkRef {
                        cid,
                        len: byte_len as u32,
                    }]
                })
                .unwrap_or_default()
        } else {
            chunks.clone()
        };
        let result = |already_existed| StoreResult {
            cid,
            byte_len,
            layout_cid,
            chunks: chunk_refs.clone(),
            already_existed,
        };

        // A publication that finds damage steps out (releasing its stripe and its share of
        // the operation lock), repairs under the exclusive lock, and starts again: no file is
        // moved on a read made under a shared lock, and nothing is upgraded while held.
        for _ in 0..PUBLISH_ATTEMPTS {
            let publication = self.coord.publication()?;
            let stripe = self.stripe(&cid);
            // "Already exists" means exists AND verifies: the verdict hashes every byte it
            // vouches for.
            match self.held(&cid)? {
                Held::Whole => {
                    self.mark_payload(&cid, &chunk_refs);
                    return Ok(result(true));
                }
                Held::Damaged(reason) => {
                    warn!(cid = %cid, %reason, "held blob failed verification — repairing");
                    drop(stripe);
                    drop(publication);
                    self.repair_payload(&cid)?;
                    continue;
                }
                Held::Absent => {}
            }
            if chunks.len() <= 1 && !(self.canonical() && byte_len > 0) {
                // The unlocked store (and the empty payload): an inline file, as ever.
                self.write_atomic(Area::Blob, &self.blob_path(&cid), data)?;
                self.tally.add(Footprint::inline(byte_len));
            } else if chunks.len() <= 1 {
                let unit = ChunkRef {
                    cid,
                    len: byte_len as u32,
                };
                if self.put_chunk(&unit, data)? == ChunkPut::Damaged {
                    drop(stripe);
                    drop(publication);
                    self.repair_chunk(&cid)?;
                    continue;
                }
                self.write_layout(&cid, byte_len, &layout_bytes, &layout_cid)?;
            } else {
                let mut damaged = None;
                for (chunk, &(offset, len)) in chunks.iter().zip(&cuts) {
                    if self.put_chunk(chunk, &data[offset..offset + len])? == ChunkPut::Damaged {
                        damaged = Some(chunk.cid);
                        break;
                    }
                }
                if let Some(bad) = damaged {
                    drop(stripe);
                    drop(publication);
                    self.repair_chunk(&bad)?;
                    continue;
                }
                self.write_layout(&cid, byte_len, &layout_bytes, &layout_cid)?;
            }
            // Written from bytes this call hashed: servable now, no later hashing needed.
            self.mark_payload(&cid, &chunk_refs);
            info!(cid = %cid, size = byte_len, chunks = chunk_refs.len(), "Stored blob");
            return Ok(result(false));
        }
        Err(BlobStoreError::Internal(format!(
            "payload {cid} kept failing verification while it was stored"
        )))
    }

    /// Under a publication and the payload's stripe: what is already held under `cid`. Moves
    /// nothing. A held copy that fails verification is [`Held::Damaged`] for an owner (or the
    /// unlocked store), whose publication then steps out and repairs it under the exclusive
    /// lock ([`Inner::repair_payload`]); a shared instance overwrites nothing and refuses.
    fn held(&self, cid: &ByteCid) -> Result<Held> {
        match self.verdict_locked(cid) {
            Verdict::Whole(_) => Ok(Held::Whole),
            Verdict::Absent => Ok(Held::Absent),
            Verdict::Unknown(reason) => {
                if self.shared() {
                    return Err(BlobStoreError::HeldCopyUnreadable {
                        cid: cid.to_string(),
                        reason,
                    });
                }
                warn!(cid = %cid, %reason, "held blob could not be read — rewriting");
                Ok(Held::Absent)
            }
            Verdict::Defect(reason) => {
                if self.shared() {
                    warn!(cid = %cid, %reason, "held blob failed verification — left for the owner");
                    self.unmark_servable(cid);
                    return Err(BlobStoreError::HashMismatch {
                        expected: cid.to_string(),
                        actual: format!(
                            "held copy fails verification ({reason}); left for the store's owner"
                        ),
                    });
                }
                Ok(Held::Damaged(reason))
            }
        }
    }

    /// A publication found `cid`'s held copy damaged and has released its guards. Under the
    /// exclusive lock and the stripe, verify again and quarantine it, with every chunk that
    /// fails its own CID, only if it is still damaged (another publication may have repaired
    /// it meanwhile).
    fn repair_payload(&self, cid: &ByteCid) -> Result<()> {
        let _exclusive = self.coord.destruction("repair")?;
        let _stripe = self.stripe(cid);
        if let Verdict::Defect(reason) = self.verdict_locked(cid) {
            warn!(cid = %cid, %reason, "held blob failed verification — quarantined");
            self.quarantine_bad_chunks(cid);
            self.quarantine_payload(cid, &reason)?;
        }
        Ok(())
    }

    /// The same for one chunk file a publication found failing its CID: re-read it under the
    /// exclusive lock and quarantine it only if it still fails.
    fn repair_chunk(&self, cid: &ByteCid) -> Result<()> {
        #[cfg(test)]
        self.damage_noticed();
        let _exclusive = self.coord.destruction("repair")?;
        let path = self.chunk_path(cid);
        match fs::read(&path) {
            Ok(held) if &compute_bytes_cid(&held) != cid => {
                self.quarantine_files(
                    cid,
                    std::slice::from_ref(&path),
                    "held chunk fails its cid",
                )?;
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        Ok(())
    }

    /// Write one chunk unless a chunk file already holds exactly its bytes; on a canonical
    /// store through [`Inner::put_canonical_chunk`] (no-replace link), on
    /// the unlocked store by an atomic rename, as ever. A held chunk file that fails its CID is
    /// [`ChunkPut::Damaged`] — moved by nobody here: the owner's publication steps out and
    /// repairs it ([`Inner::repair_chunk`]); a shared instance refuses.
    fn put_chunk(&self, chunk: &ChunkRef, bytes: &[u8]) -> Result<ChunkPut> {
        let path = self.chunk_path(&chunk.cid);
        match fs::read(&path) {
            Ok(held) if compute_bytes_cid(&held) == chunk.cid => return Ok(ChunkPut::Held),
            Ok(_) => return self.damaged_chunk(&chunk.cid),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        if self.canonical() {
            return self.put_canonical_chunk(chunk, bytes);
        }
        self.write_atomic(Area::Chunk, &path, bytes)?;
        Ok(ChunkPut::Written)
    }

    /// [`Inner::put_chunk`] for a streamed publication: a damaged chunk is repaired with the
    /// publication released (`publication` is dropped and taken again), then put again.
    fn put_chunk_resuming<'a>(
        &'a self,
        chunk: &ChunkRef,
        bytes: &[u8],
        publication: &mut Option<Publication<'a>>,
        paused: &mut bool,
    ) -> Result<()> {
        for _ in 0..PUBLISH_ATTEMPTS {
            if self.put_chunk(chunk, bytes)? != ChunkPut::Damaged {
                return Ok(());
            }
            *publication = None;
            self.repair_chunk(&chunk.cid)?;
            *publication = Some(self.coord.publication()?);
            *paused = true;
        }
        Err(BlobStoreError::Internal(format!(
            "chunk {} kept failing verification while it was stored",
            chunk.cid
        )))
    }

    /// Write the layout record, then the marker, and count the payload.
    fn write_layout(
        &self,
        cid: &ByteCid,
        byte_len: u64,
        layout_bytes: &[u8],
        layout_cid: &Cid,
    ) -> Result<()> {
        self.write_atomic(Area::Index, &self.index_path(cid), layout_bytes)?;
        let mut marker = Vec::with_capacity(MARKER_LEN);
        marker.extend_from_slice(MARKER_MAGIC);
        marker.extend_from_slice(&layout_cid.to_bytes());
        self.write_atomic(Area::Blob, &self.blob_path(cid), &marker)?;
        self.tally.add(Footprint::chunked(byte_len));
        Ok(())
    }

    fn store_stream<R: Read>(&self, reader: R) -> Result<StoreResult> {
        let stream = chunk_stream(&STORE_PROFILE, reader)
            .map_err(|error| BlobStoreError::Internal(format!("chunker: {error}")))?;
        // The stream cannot be replayed, so a damaged chunk is repaired in place: the
        // publication steps out, the repair runs under the exclusive lock, and the
        // publication resumes with the chunk still in memory. Chunks written before a pause
        // are named by no marker yet, so they are checked again before the marker is written.
        let mut publication = Some(self.coord.publication()?);
        let mut paused = false;
        let mut whole = blake3::Hasher::new();
        let mut chunks: Vec<ChunkRef> = Vec::new();
        let mut first: Option<Vec<u8>> = None;
        let mut byte_len = 0u64;
        for chunk in stream {
            let chunk = chunk?;
            whole.update(&chunk.data);
            byte_len += chunk.data.len() as u64;
            let chunk_ref = ChunkRef {
                cid: compute_bytes_cid(&chunk.data),
                len: chunk.data.len() as u32,
            };
            match chunks.len() {
                0 => first = Some(chunk.data),
                1 => {
                    // A second chunk: the payload is chunked, so the first is a chunk file.
                    if let Some(held) = first.take() {
                        self.put_chunk_resuming(&chunks[0], &held, &mut publication, &mut paused)?;
                    }
                    self.put_chunk_resuming(
                        &chunk_ref,
                        &chunk.data,
                        &mut publication,
                        &mut paused,
                    )?;
                }
                _ => {
                    self.put_chunk_resuming(&chunk_ref, &chunk.data, &mut publication, &mut paused)?
                }
            }
            chunks.push(chunk_ref);
        }
        let cid = ByteCid::from_digest(*whole.finalize().as_bytes());
        let layout = LayoutRecord::new(&cid, byte_len, &chunks);
        let layout_bytes = layout.encode()?;
        let layout_cid = compute_record_cid(&layout_bytes);
        let mut attempts = 0;
        let (_stripe, already_existed) = loop {
            // Before any marker or layout record is written, every chunk it will name is placed
            // or verified under the publication now held: a pause for a repair released the
            // operation lock, and an owner's GC may have collected what this stream wrote. A
            // single-chunk payload's bytes are still in memory and are republished; a larger
            // payload's are not, so a chunk that no longer verifies fails the store, typed.
            if self.canonical() && chunks.len() == 1 {
                if let Some(held) = &first {
                    self.put_chunk_resuming(&chunks[0], held, &mut publication, &mut paused)?;
                }
            } else if paused && chunks.len() > 1 {
                if let Some(lost) = chunks.iter().find(|chunk| !self.chunk_holds(&chunk.cid)) {
                    self.withdraw_unit(&lost.cid);
                    return Err(BlobStoreError::PublicationLost {
                        cid: cid.to_string(),
                        reason: format!(
                            "chunk {} left the store while the publication paused for a repair; \
                             store it again",
                            lost.cid
                        ),
                    });
                }
            }
            let stripe = self.stripe(&cid);
            match self.held(&cid)? {
                Held::Whole => break (stripe, true),
                Held::Absent => break (stripe, false),
                Held::Damaged(reason) => {
                    warn!(cid = %cid, %reason, "held blob failed verification — repairing");
                    attempts += 1;
                    if attempts >= PUBLISH_ATTEMPTS {
                        return Err(BlobStoreError::Internal(format!(
                            "payload {cid} kept failing verification while it was stored"
                        )));
                    }
                    drop(stripe);
                    drop(publication.take());
                    self.repair_payload(&cid)?;
                    #[cfg(test)]
                    self.repair_gap();
                    publication = Some(self.coord.publication()?);
                    paused = true;
                }
            }
        };
        let _publication = publication;
        let stored = if chunks.len() <= 1 {
            let data = first.unwrap_or_default();
            if !already_existed {
                if self.canonical() && !data.is_empty() {
                    self.write_layout(&cid, byte_len, &layout_bytes, &layout_cid)?;
                } else {
                    self.write_atomic(Area::Blob, &self.blob_path(&cid), &data)?;
                    self.tally.add(Footprint::inline(byte_len));
                }
            }
            self.mark_servable(&cid);
            let chunks = if data.is_empty() && chunks.is_empty() {
                Vec::new()
            } else {
                vec![ChunkRef {
                    cid,
                    len: byte_len as u32,
                }]
            };
            StoreResult {
                cid,
                byte_len,
                layout_cid,
                chunks,
                already_existed,
            }
        } else {
            if !already_existed {
                self.write_layout(&cid, byte_len, &layout_bytes, &layout_cid)?;
            }
            self.mark_payload(&cid, &chunks);
            StoreResult {
                cid,
                byte_len,
                layout_cid,
                chunks,
                already_existed,
            }
        };
        Ok(stored)
    }

    /// Read and classify `blobs/<cid>`. `Ok(None)` when absent.
    fn read_entry(&self, cid: &ByteCid) -> Result<Option<Entry>> {
        let bytes = match fs::read(self.blob_path(cid)) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            // A failed read is not evidence of absence.
            Err(error) => return Err(error.into()),
        };
        Ok(Some(classify(cid, bytes, self.canonical())))
    }

    /// Load the layout record the marker names, refusing a substituted one.
    fn read_layout(
        &self,
        cid: &ByteCid,
        bound: &Cid,
    ) -> std::result::Result<Vec<ChunkRef>, String> {
        let bytes =
            fs::read(self.index_path(cid)).map_err(|error| format!("layout record: {error}"))?;
        Self::layout_from(cid, bound, &bytes)
    }

    /// Decode layout-record `bytes`, refusing one the marker does not bind.
    fn layout_from(
        cid: &ByteCid,
        bound: &Cid,
        bytes: &[u8],
    ) -> std::result::Result<Vec<ChunkRef>, String> {
        let actual = compute_record_cid(bytes);
        if &actual != bound {
            return Err(format!(
                "layout record {actual} is not the {bound} the marker binds"
            ));
        }
        LayoutRecord::decode_for(bytes, cid).map(|(_, chunks)| chunks)
    }

    /// A whole verified read. A read holds no lock, so a racing delete or store can change
    /// the payload between its marker, layout record and chunks; such a structural miss is
    /// settled (see [`Inner::settle`]) and retried when the payload turns out to be whole,
    /// so a read returns the whole payload or a typed error, never a partial one.
    fn get(&self, cid: &ByteCid) -> Result<Bytes> {
        for _ in 0..READ_RETRIES {
            match self.get_once(cid) {
                Ok(bytes) => return Ok(bytes),
                Err(ReadFailure::Final(error)) => return Err(error),
                Err(ReadFailure::Structural(reason)) => match self.settle(cid, &reason) {
                    Settled::Healthy => continue,
                    Settled::Refused(error) => return Err(error),
                },
            }
        }
        Err(BlobStoreError::Internal(format!(
            "payload {cid} kept changing under the read"
        )))
    }

    fn get_once(&self, cid: &ByteCid) -> std::result::Result<Bytes, ReadFailure> {
        let Some(entry) = self.read_entry(cid)? else {
            return Err(BlobStoreError::BlobNotFound(cid.to_string()).into());
        };
        let (data, chunks) = match entry {
            Entry::Inline(data) => (data, Vec::new()),
            Entry::Damaged { reason, .. } => return Err(ReadFailure::Structural(reason)),
            Entry::Marker(bound) => {
                let chunks = match self.read_layout(cid, &bound) {
                    Ok(chunks) => chunks,
                    Err(reason) => return Err(ReadFailure::Structural(reason)),
                };
                let total: u64 = chunks.iter().map(|c| u64::from(c.len)).sum();
                let mut data = Vec::with_capacity(usize::try_from(total).unwrap_or(0));
                for chunk in &chunks {
                    match self.read_unit(&chunk.cid) {
                        Ok(bytes) if bytes.len() == chunk.len as usize => {
                            data.extend_from_slice(&bytes)
                        }
                        Ok(bytes) => {
                            let reason = format!(
                                "chunk {} is {} bytes, not {}",
                                chunk.cid,
                                bytes.len(),
                                chunk.len
                            );
                            return Err(ReadFailure::Structural(reason));
                        }
                        Err(error) => {
                            let reason = format!("chunk {}: {error}", chunk.cid);
                            return Err(ReadFailure::Structural(reason));
                        }
                    }
                }
                (data, chunks)
            }
        };
        let actual = compute_bytes_cid(&data);
        if &actual != cid {
            self.payload_failed(cid, &format!("whole payload hashes to {actual}"));
            return Err(BlobStoreError::HashMismatch {
                expected: cid.to_string(),
                actual: actual.to_string(),
            }
            .into());
        }
        self.index().mark_layout(cid, &chunks);
        Ok(Bytes::from(data))
    }

    /// A read found `cid` structurally broken. Look again: gone is a typed absence; whole
    /// is a read that raced a writer and should be retried; still broken is condemned
    /// (quarantined by an owner, left in place by a shared instance) and refused.
    fn settle(&self, cid: &ByteCid, reason: &str) -> Settled {
        {
            let _stripe = self.stripe(cid);
            match self.read_entry(cid) {
                Ok(None) => return Settled::Refused(BlobStoreError::BlobNotFound(cid.to_string())),
                Err(error) => return Settled::Refused(error),
                Ok(Some(_)) => {}
            }
        }
        match self.exists(cid) {
            Exists::Verified => Settled::Healthy,
            Exists::Absent => Settled::Refused(BlobStoreError::BlobNotFound(cid.to_string())),
            Exists::Quarantined => Settled::Refused(BlobStoreError::HashMismatch {
                expected: cid.to_string(),
                actual: format!("quarantined: {reason}"),
            }),
            Exists::Corrupt => Settled::Refused(BlobStoreError::HashMismatch {
                expected: cid.to_string(),
                actual: format!("corrupt, left for the store's owner: {reason}"),
            }),
        }
    }

    /// Condemn a payload that failed a structural check and build the read's error
    /// (a payload that is no longer there is a typed absence).
    fn refuse(&self, cid: &ByteCid, reason: &str) -> BlobStoreError {
        match self.settle(cid, reason) {
            Settled::Refused(error) => error,
            Settled::Healthy => {
                BlobStoreError::Internal(format!("payload {cid} changed during the read"))
            }
        }
    }

    /// A payload failed verification on a read path: an owner (or the unlocked store)
    /// condemns it; a shared instance only stops calling it servable.
    fn payload_failed(&self, cid: &ByteCid, reason: &str) {
        if self.shared() {
            warn!(cid = %cid, %reason, "held blob failed verification — left for the owner");
            // Recheck each unit even without the right to quarantine. A whole
            // digest mismatch alone cannot tell us which sibling offers to drop.
            if self.exists(cid) != Exists::Verified {
                self.unmark_servable(cid);
            }
            return;
        }
        let _ = self.condemn_payload(cid, reason);
    }

    /// Under the right to move files (none needed by the unlocked store, the exclusive lock
    /// for an owner) and the payload's stripe, verify `cid` again and quarantine it, with
    /// every chunk that fails its own CID, only if it is still defective. Must be called
    /// with no stripe and no publication held.
    fn condemn_payload(&self, cid: &ByteCid, reason: &str) -> Condemned {
        let _right = match self.coord.quarantine_right("quarantine") {
            Ok(right) => right,
            Err(error) => {
                warn!(cid = %cid, %reason, %error, "held blob failed verification — not moved");
                self.unmark_servable(cid);
                return Condemned::Kept;
            }
        };
        let _stripe = self.stripe(cid);
        match self.verdict_locked(cid) {
            Verdict::Whole(chunks) => {
                self.index().mark_layout(cid, &chunks);
                Condemned::Healthy
            }
            Verdict::Absent => Condemned::Gone,
            Verdict::Unknown(again) => {
                warn!(cid = %cid, %again, "held blob could not be read — not verified, not quarantined");
                Condemned::Kept
            }
            Verdict::Defect(defect) => {
                warn!(cid = %cid, %defect, "held blob failed verification — quarantined");
                self.quarantine_bad_chunks(cid);
                let _ = self.quarantine_payload(cid, &defect);
                Condemned::Moved
            }
        }
    }

    /// The same for one chunk file that failed its own CID: re-read it under the right to
    /// move files and quarantine it only if it still fails.
    fn condemn_chunk(&self, cid: &ByteCid, reason: &str) {
        if self.shared() {
            warn!(cid = %cid, %reason, "held chunk failed verification — left for the owner");
            self.unmark_servable(cid);
            return;
        }
        let _right = match self.coord.quarantine_right("quarantine") {
            Ok(right) => right,
            Err(error) => {
                warn!(cid = %cid, %reason, %error, "held chunk failed verification — not moved");
                self.unmark_servable(cid);
                return;
            }
        };
        let path = self.chunk_path(cid);
        match fs::read(&path) {
            Ok(bytes) if &compute_bytes_cid(&bytes) == cid => self.mark_servable(cid),
            Ok(_) => {
                let _ = self.quarantine_files(cid, &[path], reason);
            }
            Err(_) => self.unmark_servable(cid),
        }
    }

    /// After a whole-payload mismatch, find and quarantine every chunk that fails its own
    /// CID, so no later read assembles it again.
    fn quarantine_bad_chunks(&self, cid: &ByteCid) {
        let Ok(Some(Entry::Marker(bound))) = self.read_entry(cid) else {
            return;
        };
        let Ok(chunks) = self.read_layout(cid, &bound) else {
            return;
        };
        for chunk in chunks {
            let path = self.chunk_path(&chunk.cid);
            if let Ok(bytes) = fs::read(&path) {
                if compute_bytes_cid(&bytes) != chunk.cid {
                    self.withdraw_unit(&chunk.cid);
                    let _ = self.quarantine_files(&chunk.cid, &[path], "chunk fails its own cid");
                }
            }
        }
    }

    fn get_chunk(&self, cid: &ByteCid) -> Result<Bytes> {
        let path = self.chunk_path(cid);
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let entry = self.read_entry(cid)?;
                // A probe for a multi-unit payload is an ordinary chunk miss.
                // A legacy inline copy can still serve the unit, but cannot
                // substitute for the missing file when reading a parent.
                if !matches!(entry, Some(Entry::Marker(_)))
                    || !self.index().layouts.contains_key(cid)
                {
                    self.withdraw_unit(cid);
                }
                return match entry {
                    Some(Entry::Inline(data)) => self.verified(cid, data, Area::Blob),
                    _ => Err(BlobStoreError::BlobNotFound(cid.to_string())),
                };
            }
            Err(error) => return Err(error.into()),
        };
        self.verified(cid, bytes, Area::Chunk)
    }

    /// Return `bytes` if they hash to `cid`, else condemn their file and refuse.
    fn verified(&self, cid: &ByteCid, bytes: Vec<u8>, area: Area) -> Result<Bytes> {
        let actual = compute_bytes_cid(&bytes);
        if &actual == cid {
            self.mark_servable(cid);
            return Ok(Bytes::from(bytes));
        }
        let reason = format!("bytes hash to {actual}");
        match area {
            Area::Chunk => {
                self.withdraw_unit(cid);
                self.condemn_chunk(cid, &reason);
            }
            _ => self.payload_failed(cid, &reason),
        }
        Err(BlobStoreError::HashMismatch {
            expected: cid.to_string(),
            actual: actual.to_string(),
        })
    }

    fn size(&self, cid: &ByteCid) -> Result<u64> {
        match self.read_entry(cid)? {
            None => Err(BlobStoreError::BlobNotFound(cid.to_string())),
            Some(Entry::Inline(data)) => Ok(data.len() as u64),
            Some(Entry::Damaged { reason, .. }) => Err(self.refuse(cid, &reason)),
            Some(Entry::Marker(bound)) => self
                .read_layout(cid, &bound)
                .map(|chunks| chunks.iter().map(|c| u64::from(c.len)).sum())
                .map_err(|reason| self.refuse(cid, &reason)),
        }
    }

    /// The hashing presence check. A defect is condemned (owner, unlocked store) or left in
    /// place and reported [`Exists::Corrupt`] (shared instance).
    fn exists(&self, cid: &ByteCid) -> Exists {
        let verdict = {
            let _stripe = self.stripe(cid);
            self.verdict_locked(cid)
        };
        match verdict {
            Verdict::Whole(chunks) => {
                self.index().mark_layout(cid, &chunks);
                Exists::Verified
            }
            Verdict::Absent => self.absent_or_quarantined(cid),
            Verdict::Unknown(reason) => {
                warn!(cid = %cid, %reason, "held blob could not be read — not verified, not quarantined");
                self.absent_or_quarantined(cid)
            }
            Verdict::Defect(reason) => {
                if self.shared() {
                    warn!(cid = %cid, %reason, "held blob failed verification — left for the owner");
                    self.unmark_servable(cid);
                    return Exists::Corrupt;
                }
                match self.condemn_payload(cid, &reason) {
                    Condemned::Moved => Exists::Quarantined,
                    Condemned::Healthy => Exists::Verified,
                    Condemned::Gone | Condemned::Kept => self.absent_or_quarantined(cid),
                }
            }
        }
    }

    /// What `cid` holds, by hashing, with the CID's stripe held by the caller. Moves nothing.
    ///
    /// `Whole` means the bytes were hashed: an inline payload against its CID, a chunked
    /// one chunk by chunk against each chunk's CID and as a whole against the payload CID
    /// (BLAKE3 streamed over the chunks, one chunk in memory at a time). A length check
    /// alone never answers `Whole`: a same-length corrupt chunk passes it.
    fn verdict_locked(&self, cid: &ByteCid) -> Verdict {
        let entry = match self.read_entry(cid) {
            Ok(Some(entry)) => entry,
            Ok(None) => return Verdict::Absent,
            Err(error) => return Verdict::Unknown(format!("blob entry: {error}")),
        };
        match entry {
            Entry::Inline(data) => {
                let actual = compute_bytes_cid(&data);
                if &actual == cid {
                    Verdict::Whole(Vec::new())
                } else {
                    Verdict::Defect(format!("inline bytes hash to {actual}"))
                }
            }
            Entry::Damaged { reason, .. } => Verdict::Defect(reason),
            // One read of the layout record: its bytes are checked against the marker's
            // binding below, never re-read, so a transient error cannot arrive between
            // an existence check and a decode and be mistaken for a defect.
            Entry::Marker(bound) => match fs::read(self.index_path(cid)) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    Verdict::Defect("layout record: missing".to_string())
                }
                // A failed read is not evidence of corruption (as in `read_entry`).
                Err(error) => Verdict::Unknown(format!("layout record: {error}")),
                Ok(bytes) => match Self::layout_from(cid, &bound, &bytes) {
                    Err(reason) => Verdict::Defect(reason),
                    Ok(chunks) => self.chunked_verdict(cid, chunks, true),
                },
            },
        }
    }

    /// Hash every chunk of a chunked payload against its own CID and the whole against
    /// `cid`. Only a definitive defect — a missing chunk, a wrong length, a hash
    /// mismatch — condemns the payload. Any other read error is [`Verdict::Unknown`].
    fn verified_unit(&self, chunk: &ChunkRef) -> std::result::Result<Vec<u8>, Verdict> {
        let bytes = match self.read_unit(&chunk.cid) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                self.withdraw_unit(&chunk.cid);
                return Err(Verdict::Defect(format!("chunk {}: missing", chunk.cid)));
            }
            Err(error) => return Err(Verdict::Unknown(format!("chunk {}: {error}", chunk.cid))),
        };
        let actual = compute_bytes_cid(&bytes);
        if actual != chunk.cid {
            self.withdraw_unit(&chunk.cid);
            return Err(Verdict::Defect(format!(
                "chunk {} hashes to {actual}",
                chunk.cid
            )));
        }
        Ok(bytes)
    }

    fn chunked_verdict(&self, cid: &ByteCid, chunks: Vec<ChunkRef>, update_units: bool) -> Verdict {
        let mut whole = blake3::Hasher::new();
        for chunk in &chunks {
            let bytes = match self.verified_unit(chunk) {
                Ok(bytes) => bytes,
                Err(verdict) => return verdict,
            };
            if bytes.len() as u64 != u64::from(chunk.len) {
                return Verdict::Defect(format!(
                    "chunk {} is {} bytes, not {}",
                    chunk.cid,
                    bytes.len(),
                    chunk.len
                ));
            }
            if update_units {
                self.mark_servable(&chunk.cid);
            }
            whole.update(&bytes);
        }
        let actual = ByteCid::from_digest(*whole.finalize().as_bytes());
        if &actual == cid {
            Verdict::Whole(chunks)
        } else {
            Verdict::Defect(format!("whole payload hashes to {actual}"))
        }
    }

    /// Structural presence without hashing a payload byte and without side effects:
    /// the inline file, or the marker, the layout record it binds and every chunk file
    /// at its declared length. For probes that only advertise (`ShardRequest::Have`,
    /// `HEAD /shard`); a reader verifies on read, and `store`'s idempotence path uses the
    /// hashing [`Self::verdict_locked`].
    fn present(&self, cid: &ByteCid) -> bool {
        let _stripe = self.stripe(cid);
        match self.read_entry(cid) {
            Ok(Some(Entry::Inline(_))) => true,
            Ok(Some(Entry::Damaged { .. })) => false,
            Ok(Some(Entry::Marker(bound))) => self.read_layout(cid, &bound).is_ok_and(|chunks| {
                chunks.iter().all(|chunk| {
                    self.unit_len(&chunk.cid)
                        .is_ok_and(|len| len == u64::from(chunk.len))
                })
            }),
            Ok(None) | Err(_) => false,
        }
    }

    fn absent_or_quarantined(&self, cid: &ByteCid) -> Exists {
        let prefix = format!("{cid}-");
        let quarantined = fs::read_dir(self.root.join("quarantine")).is_ok_and(|entries| {
            entries
                .flatten()
                .any(|entry| entry.file_name().to_string_lossy().starts_with(&prefix))
        });
        if quarantined {
            Exists::Quarantined
        } else {
            Exists::Absent
        }
    }

    /// The public quarantine: under the right to move files and the payload's stripe. On a
    /// canonical store, a CID whose bytes verify and that another layout still names keeps its
    /// bytes: only its standalone entry (marker and layout record) is retired. Bytes that fail are moved to
    /// quarantine with the entry, and every layout naming them then reads as damaged.
    fn quarantine(&self, cid: &ByteCid, reason: &str) -> Result<()> {
        let _right = self.coord.quarantine_right("quarantine")?;
        let _stripe = self.stripe(cid);
        if self.canonical() {
            match self.verdict_locked(cid) {
                Verdict::Whole(_) if self.referenced_chunks_except(cid).contains(cid) => {
                    self.quarantine_payload(cid, reason)?;
                    // Its bytes stay, verified just now, and a layout still names them.
                    self.mark_servable(cid);
                    return Ok(());
                }
                Verdict::Defect(_) => self.quarantine_bad_chunks(cid),
                _ => {}
            }
        }
        self.quarantine_payload(cid, reason)
    }

    /// Move a payload's `blobs/` entry and layout record to quarantine and uncount it.
    fn quarantine_payload(&self, cid: &ByteCid, reason: &str) -> Result<()> {
        let footprint = self.footprint(cid);
        let moved =
            self.quarantine_files(cid, &[self.blob_path(cid), self.index_path(cid)], reason)?;
        if moved.first().copied().unwrap_or(false) {
            if let Some(footprint) = footprint {
                self.tally.remove(footprint);
            }
        }
        Ok(())
    }

    /// Move each existing file in `paths` into `quarantine/<cid>-<micros>/` beside a
    /// `reason` file. Returns, per path, whether it was moved. Never on a shared instance.
    fn quarantine_files(
        &self,
        cid: &ByteCid,
        paths: &[PathBuf],
        reason: &str,
    ) -> Result<Vec<bool>> {
        if self.shared() {
            return Err(BlobStoreError::SharedInstance { op: "quarantine" });
        }
        self.unmark_servable(cid);
        let micros = now_micros();
        let dir = self.root.join("quarantine").join(format!("{cid}-{micros}"));
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("reason"), reason)?;
        let mut moved = Vec::with_capacity(paths.len());
        for (i, path) in paths.iter().enumerate() {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let area = path
                .parent()
                .and_then(|p| p.parent())
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let target = dir.join(format!("{i}-{area}-{name}"));
            moved.push(fs::rename(path, &target).is_ok());
        }
        if let Some(parent) = dir.parent() {
            let _ = File::open(parent).and_then(|d| d.sync_all());
        }
        warn!(cid = %cid, %reason, "quarantined");
        Ok(moved)
    }

    /// What a held payload contributes to the tally, read from disk.
    fn footprint(&self, cid: &ByteCid) -> Option<Footprint> {
        match self.read_entry(cid).ok()?? {
            Entry::Inline(data) => Some(Footprint::inline(data.len() as u64)),
            Entry::Damaged { len, .. } => Some(Footprint::inline(len)),
            Entry::Marker(bound) => Some(Footprint::chunked(
                self.read_layout(cid, &bound)
                    .map(|chunks| chunks.iter().map(|c| u64::from(c.len)).sum())
                    .unwrap_or(0),
            )),
        }
    }

    fn delete(&self, cid: &ByteCid) -> Result<()> {
        // Exclusive across processes: no publication is between its chunks and its marker
        // while the chunks no layout record names are collected.
        let _destruction = self.coord.destruction("delete")?;
        let _stripe = self.stripe(cid);
        let footprint = self.footprint(cid);
        let chunks = match self.read_entry(cid)? {
            Some(Entry::Marker(bound)) => self.read_layout(cid, &bound).unwrap_or_default(),
            _ => Vec::new(),
        };
        self.unmark_servable(cid);
        let blob = self.blob_path(cid);
        match fs::remove_file(&blob) {
            Ok(()) => {
                if let Some(parent) = blob.parent() {
                    File::open(parent)?.sync_all()?;
                }
                if let Some(footprint) = footprint {
                    self.tally.remove(footprint);
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        match fs::remove_file(self.index_path(cid)) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        if !chunks.is_empty() {
            let referenced = self.referenced_chunks();
            for chunk in chunks {
                if !referenced.contains(&chunk.cid) {
                    let _ = fs::remove_file(self.chunk_path(&chunk.cid));
                    if !self.unit_retained(&chunk.cid) {
                        self.unmark_servable(&chunk.cid);
                    }
                }
            }
        }
        self.keep_listed_if_retained(cid);
        info!(cid = %cid, "Deleted blob");
        Ok(())
    }

    /// Whether a unit's bytes are still on disk under its name: a chunk file, or an inline
    /// object.
    fn unit_retained(&self, cid: &ByteCid) -> bool {
        self.chunk_path(cid).exists() || matches!(self.read_entry(cid), Ok(Some(Entry::Inline(_))))
    }

    /// After a delete moved or removed `cid`'s entry: a unit whose bytes remain stays in the
    /// servable index (it was verified to be listed, and nothing it holds changed).
    fn keep_listed_if_retained(&self, cid: &ByteCid) {
        if self.unit_retained(cid)
            && fs::read(self.chunk_path(cid)).is_ok_and(|b| &compute_bytes_cid(&b) == cid)
        {
            self.mark_servable(cid);
        }
    }

    /// Every chunk CID a remaining layout record other than `cid`'s own names.
    fn referenced_chunks_except(&self, cid: &ByteCid) -> std::collections::HashSet<ByteCid> {
        let mut referenced = std::collections::HashSet::new();
        let Ok(entries) = fs::read_dir(self.root.join("index")) else {
            return referenced;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Ok(owner) = ByteCid::parse(&name.to_string_lossy()) else {
                continue;
            };
            if owner == *cid {
                continue;
            }
            if let Ok(bytes) = fs::read(entry.path()) {
                if let Ok((_, chunks)) = LayoutRecord::decode_for(&bytes, &owner) {
                    referenced.extend(chunks.into_iter().map(|c| c.cid));
                }
            }
        }
        referenced
    }

    /// Every chunk CID a remaining layout record names.
    fn referenced_chunks(&self) -> std::collections::HashSet<ByteCid> {
        let mut referenced = std::collections::HashSet::new();
        let Ok(entries) = fs::read_dir(self.root.join("index")) else {
            return referenced;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Ok(cid) = ByteCid::parse(&name.to_string_lossy()) else {
                continue;
            };
            if let Ok(bytes) = fs::read(entry.path()) {
                if let Ok((_, chunks)) = LayoutRecord::decode_for(&bytes, &cid) {
                    referenced.extend(chunks.into_iter().map(|c| c.cid));
                }
            }
        }
        referenced
    }

    fn store_record(&self, bytes: &[u8]) -> Result<RecordStoreResult> {
        let cid = compute_record_cid(bytes);
        let path = self.record_path(&cid);
        let byte_len = bytes.len() as u64;
        let _publication = self.coord.publication()?;
        // Verified, absent, corrupt or unreadable: only the first two are a shared instance's
        // to answer; the others are left for the owner, which rewrites them as before.
        match fs::read(&path) {
            Ok(held) if compute_record_cid(&held) == cid => {
                return Ok(RecordStoreResult {
                    cid,
                    byte_len,
                    already_existed: true,
                });
            }
            Ok(held) if self.shared() => {
                return Err(BlobStoreError::HashMismatch {
                    expected: cid.to_string(),
                    actual: format!(
                        "held record hashes to {}; left for the store's owner",
                        compute_record_cid(&held)
                    ),
                });
            }
            Err(error) if error.kind() != io::ErrorKind::NotFound && self.shared() => {
                return Err(BlobStoreError::HeldCopyUnreadable {
                    cid: cid.to_string(),
                    reason: error.to_string(),
                });
            }
            Ok(_) | Err(_) => {}
        }
        self.write_atomic(Area::Record, &path, bytes)?;
        Ok(RecordStoreResult {
            cid,
            byte_len,
            already_existed: false,
        })
    }

    fn get_record(&self, cid: &Cid) -> Result<Bytes> {
        if cid.codec() != RECORD_CODEC || cid.hash().code() != SHA2_256 {
            return Err(BlobStoreError::InvalidContentAddress(format!(
                "{cid} is not a dag-cbor sha2-256 record cid"
            )));
        }
        let path = self.record_path(cid);
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Err(BlobStoreError::BlobNotFound(cid.to_string()))
            }
            Err(error) => return Err(error.into()),
        };
        let actual = compute_record_cid(&bytes);
        if &actual != cid {
            return Err(BlobStoreError::HashMismatch {
                expected: cid.to_string(),
                actual: actual.to_string(),
            });
        }
        Ok(Bytes::from(bytes))
    }
}

/// Classify a `blobs/` file. On an owner or shared store (`canonical`) every such file is a
/// marker or the empty payload's zero-length file, so anything else is [`Entry::Damaged`]. On
/// the unlocked store a marker is exactly [`MARKER_LEN`] bytes, starts with [`MARKER_MAGIC`]
/// and does not itself hash to the CID it is filed under (an inline payload whose bytes happen
/// to look like a marker does).
fn classify(cid: &ByteCid, bytes: Vec<u8>, canonical: bool) -> Entry {
    if canonical {
        if bytes.is_empty() && *cid == compute_bytes_cid(&[]) {
            return Entry::Inline(bytes);
        }
        if bytes.len() == MARKER_LEN && bytes.starts_with(MARKER_MAGIC) {
            if let Ok(layout) = Cid::try_from(&bytes[MARKER_MAGIC.len()..]) {
                return Entry::Marker(layout);
            }
        }
        return Entry::Damaged {
            len: bytes.len() as u64,
            reason: format!("blobs/ entry is not a marker ({} bytes)", bytes.len()),
        };
    }
    if bytes.len() == MARKER_LEN && bytes.starts_with(MARKER_MAGIC) {
        if let Ok(layout) = Cid::try_from(&bytes[MARKER_MAGIC.len()..]) {
            if &compute_bytes_cid(&bytes) != cid {
                return Entry::Marker(layout);
            }
        }
    }
    Entry::Inline(bytes)
}

/// `<root>/<name[7..11]>/<name>`: four base32 characters after the profile prefix.
pub fn fanout_path(root: &Path, name: &str) -> PathBuf {
    let bucket = name.get(7..11).unwrap_or("____");
    root.join(bucket).join(name)
}

/// Visit every file two levels under `root` with its name and length.
fn walk_fanout(root: &Path, mut visit: impl FnMut(&Path, &str, u64)) {
    let Ok(buckets) = fs::read_dir(root) else {
        return;
    };
    for bucket in buckets.flatten() {
        let Ok(entries) = fs::read_dir(bucket.path()) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_file() {
                visit(&path, &entry.file_name().to_string_lossy(), meta.len());
            }
        }
    }
}

/// Walk `blobs/` once (at open) for the tally: every parseable payload counts; a marker
/// counts its layout record's length.
fn scan_blob_tree(root: &Path, canonical: bool) -> StorageStats {
    let mut stats = StorageStats::default();
    let index = root.join("index");
    walk_fanout(&root.join("blobs"), |path, name, len| {
        let Ok(cid) = ByteCid::parse(name) else {
            return;
        };
        let footprint = if len == MARKER_LEN as u64 {
            match fs::read(path).map(|bytes| classify(&cid, bytes, canonical)) {
                Ok(Entry::Marker(_)) => Footprint::chunked(
                    fs::read(index.join(name))
                        .ok()
                        .and_then(|bytes| LayoutRecord::decode_for(&bytes, &cid).ok())
                        .map_or(0, |(record, _)| record.byte_len),
                ),
                _ => Footprint::inline(len),
            }
        } else {
            Footprint::inline(len)
        };
        stats.total_blobs += 1;
        stats.total_bytes += footprint.bytes;
        if footprint.chunked {
            stats.chunked_blobs += 1;
        }
    });
    stats
}

fn guard<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // Every guarded value here (a stripe's `()`, a count, the servable index) is valid
    // after a panic elsewhere: a poisoned lock protects no state worth refusing over.
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn read_lock(lock: &RwLock<()>) -> RwLockReadGuard<'_, ()> {
    lock.read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn write_lock(lock: &RwLock<()>) -> RwLockWriteGuard<'_, ()> {
    lock.write()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// What one payload contributes to [`StorageStats`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Footprint {
    bytes: u64,
    chunked: bool,
}

impl Footprint {
    fn inline(bytes: u64) -> Self {
        Self {
            bytes,
            chunked: false,
        }
    }

    fn chunked(bytes: u64) -> Self {
        Self {
            bytes,
            chunked: true,
        }
    }
}

/// The running [`StorageStats`] of one store.
#[derive(Debug, Default)]
struct BlobTally {
    blobs: AtomicU64,
    bytes: AtomicU64,
    chunked: AtomicU64,
}

impl BlobTally {
    fn seeded(stats: StorageStats) -> Self {
        Self {
            blobs: AtomicU64::new(stats.total_blobs),
            bytes: AtomicU64::new(stats.total_bytes),
            chunked: AtomicU64::new(stats.chunked_blobs),
        }
    }

    fn add(&self, footprint: Footprint) {
        self.blobs.fetch_add(1, Ordering::Relaxed);
        self.bytes.fetch_add(footprint.bytes, Ordering::Relaxed);
        if footprint.chunked {
            self.chunked.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Subtract a payload, saturating at zero (a payload placed by another process after
    /// the seed walk was never counted).
    fn remove(&self, footprint: Footprint) {
        let saturating_sub = |counter: &AtomicU64, amount: u64| {
            // The closure always returns `Some`, so the update cannot fail.
            let _ = counter.try_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
                Some(current.saturating_sub(amount))
            });
        };
        saturating_sub(&self.blobs, 1);
        saturating_sub(&self.bytes, footprint.bytes);
        if footprint.chunked {
            saturating_sub(&self.chunked, 1);
        }
    }

    fn snapshot(&self) -> StorageStats {
        StorageStats {
            total_blobs: self.blobs.load(Ordering::Relaxed),
            total_bytes: self.bytes.load(Ordering::Relaxed),
            chunked_blobs: self.chunked.load(Ordering::Relaxed),
        }
    }
}

#[cfg(test)]
impl Inner {
    fn next_fault(&self, len: usize) -> Option<tests::Fault> {
        let mut faults = self
            .faults
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        faults.writes += 1;
        let n = faults.writes;
        // Serial fixture volume, measured in file bytes including staged writes.
        if let Some(limit) = faults.capacity {
            let required = tests::volume_bytes(&self.root) + len as u64;
            if required > limit {
                return Some(tests::Fault::Full);
            }
            faults.peak = faults.peak.max(required);
        }
        if faults.enospc_at == Some(n) {
            return Some(tests::Fault::Enospc);
        }
        if faults.crash_at == Some(n) {
            return Some(tests::Fault::Crash);
        }
        if faults.crash_after == Some(n) {
            return Some(tests::Fault::CrashAfter);
        }
        None
    }

    fn event(&self, event: tests::Event) {
        self.faults
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .events
            .push(event);
    }

    fn journal(&self, area: Area) {
        self.faults
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .journal
            .push(area);
    }

    /// A canonical publication passed its absence check and staged its bytes for `cid`, and is
    /// about to link them into place.
    fn before_publication(&self, cid: &ByteCid) {
        let (barrier, hold) = {
            let faults = self
                .faults
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            (
                faults
                    .publish_barrier
                    .as_ref()
                    .filter(|(at, _)| at == cid)
                    .map(|(_, barrier)| barrier.clone()),
                faults
                    .publish_hold
                    .as_ref()
                    .filter(|(at, _)| at == cid)
                    .map(|(_, gate)| gate.clone()),
            )
        };
        if let Some(barrier) = barrier {
            barrier.wait();
        }
        if let Some(gate) = hold {
            gate.pass();
        }
    }

    /// A streamed publication repaired its payload's entry and has not yet taken the operation
    /// lock again.
    fn repair_gap(&self) {
        let gate = self
            .faults
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .repair_gap
            .clone();
        if let Some(gate) = gate {
            gate.pass();
        }
    }

    /// Whether the test asked this store's filesystem to refuse hard links.
    fn no_hard_links(&self) -> bool {
        self.faults
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .no_hard_links
    }

    /// A publication found a held chunk that fails its CID and is about to act on that read.
    fn damage_noticed(&self) {
        let gate = self
            .faults
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .damage_gate
            .clone();
        if let Some(gate) = gate {
            gate.pass();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(super) enum Fault {
        Enospc,
        Full,
        Crash,
        /// The write completes and is durable; the process then dies before returning.
        CrashAfter,
    }

    /// What `write_atomic` did to the directory tree, in order.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(super) enum Event {
        /// A new fan-out bucket's parent was fsynced.
        BucketSynced(PathBuf),
        /// A file is about to be renamed to this destination.
        Rename(PathBuf),
    }

    #[derive(Debug, Default)]
    pub(super) struct Faults {
        pub unit_reads: usize,
        pub writes: usize,
        pub capacity: Option<u64>,
        pub peak: u64,
        pub enospc_at: Option<usize>,
        pub crash_at: Option<usize>,
        pub crash_after: Option<usize>,
        pub journal: Vec<Area>,
        pub events: Vec<Event>,
        pub damage_gate: Option<Arc<DamageGate>>,
        pub no_hard_links: bool,
        /// Every publication of this chunk waits here until all parties arrive.
        pub publish_barrier: Option<(ByteCid, Arc<std::sync::Barrier>)>,
        /// The first publication of this chunk is held here until released.
        pub publish_hold: Option<(ByteCid, Arc<DamageGate>)>,
        pub repair_gap: Option<Arc<DamageGate>>,
    }

    /// Holds the first publication that notices a damaged chunk until released; every later
    /// one passes. Orders two publications' reads and repairs of one chunk.
    #[derive(Debug, Default)]
    pub(super) struct DamageGate {
        state: Mutex<(usize, bool)>,
        changed: std::sync::Condvar,
    }

    impl DamageGate {
        pub(super) fn pass(&self) {
            let mut state = self.state.lock().unwrap();
            state.0 += 1;
            self.changed.notify_all();
            if state.0 == 1 {
                while !state.1 {
                    state = self.changed.wait(state).unwrap();
                }
            }
        }

        fn wait_arrived(&self) {
            let mut state = self.state.lock().unwrap();
            while state.0 == 0 {
                state = self.changed.wait(state).unwrap();
            }
        }

        fn release(&self) {
            self.state.lock().unwrap().1 = true;
            self.changed.notify_all();
        }
    }

    fn faults(store: &BlobStore) -> std::sync::MutexGuard<'_, Faults> {
        store.inner.faults.lock().unwrap()
    }

    /// The kernel's xorshift64* stream (seed `0x454c4f48494d`); every xorshift fixture in
    /// `tree-vectors.json` is a prefix of it.
    fn xorshift_bytes(len: usize) -> Vec<u8> {
        let mut state: u64 = 0x454c_4f48_494d;
        let mut out = Vec::with_capacity(len + 8);
        while out.len() < len {
            state ^= state >> 12;
            state ^= state << 25;
            state ^= state >> 27;
            out.extend_from_slice(&state.wrapping_mul(0x2545_F491_4F6C_DD1D).to_le_bytes());
        }
        out.truncate(len);
        out
    }

    /// A payload that cuts into several chunks.
    fn chunked_payload() -> Vec<u8> {
        xorshift_bytes(6 * 1024 * 1024)
    }

    async fn open() -> (TempDir, BlobStore) {
        let dir = TempDir::new().unwrap();
        let store = BlobStore::new(dir.path()).await.unwrap();
        (dir, store)
    }

    fn tmp_is_empty(dir: &TempDir) -> bool {
        fs::read_dir(dir.path().join("tmp"))
            .unwrap()
            .next()
            .is_none()
    }

    #[tokio::test]
    async fn store_is_idempotent_and_verified() {
        let (_dir, store) = open().await;
        for data in [b"Hello, Elohim!".to_vec(), chunked_payload(), Vec::new()] {
            let first = store.store(&data).await.unwrap();
            assert_eq!(first.cid, compute_bytes_cid(&data));
            assert!(first.cid.to_string().starts_with("bafkr4i"));
            assert_eq!(first.byte_len, data.len() as u64);
            assert!(!first.already_existed);
            let second = store.store(&data).await.unwrap();
            assert!(second.already_existed);
            assert_eq!(first.cid, second.cid);
            assert_eq!(first.layout_cid, second.layout_cid);
            assert_eq!(first.chunks, second.chunks);
            assert_eq!(store.exists(&first.cid).await, Exists::Verified);
            assert_eq!(&store.get(&first.cid).await.unwrap()[..], &data[..]);
            assert_eq!(store.size(&first.cid).await.unwrap(), data.len() as u64);
        }
        let stats = store.stats();
        assert_eq!(stats.total_blobs, 3);
        assert_eq!(stats.chunked_blobs, 1);
    }

    #[tokio::test]
    async fn inline_iff_at_most_one_chunk() {
        let (dir, store) = open().await;
        let small = store.store(b"one chunk").await.unwrap();
        assert_eq!(small.chunks.len(), 1);
        assert_eq!(
            small.chunks[0].cid, small.cid,
            "an inline payload is its own chunk"
        );
        let inline = fs::read(fanout_path(
            &dir.path().join("blobs"),
            &small.cid.to_string(),
        ));
        assert_eq!(inline.unwrap(), b"one chunk");
        assert!(!dir
            .path()
            .join("index")
            .join(small.cid.to_string())
            .exists());

        let big = store.store(&chunked_payload()).await.unwrap();
        assert!(big.chunks.len() >= 2);
        let marker = fs::read(fanout_path(&dir.path().join("blobs"), &big.cid.to_string()));
        assert_eq!(marker.unwrap().len(), MARKER_LEN);
        assert_eq!(
            store.get_chunk(&small.cid).await.unwrap(),
            &b"one chunk"[..]
        );
    }

    #[tokio::test]
    async fn marker_absent_until_all_chunks_fsynced() {
        let (_dir, store) = open().await;
        let result = store.store(&chunked_payload()).await.unwrap();
        let journal = faults(&store).journal.clone();
        let marker_at = journal.iter().rposition(|a| *a == Area::Blob).unwrap();
        let index_at = journal.iter().position(|a| *a == Area::Index).unwrap();
        let chunk_writes: Vec<usize> = journal
            .iter()
            .enumerate()
            .filter(|(_, a)| **a == Area::Chunk)
            .map(|(i, _)| i)
            .collect();
        assert_eq!(chunk_writes.len(), result.chunks.len());
        assert_eq!(
            marker_at,
            journal.len() - 1,
            "the marker is the last durable write"
        );
        assert!(chunk_writes
            .iter()
            .all(|i| *i < index_at && index_at < marker_at));
    }

    #[tokio::test]
    async fn layout_record_cid_is_bound_in_marker() {
        let (dir, store) = open().await;
        let result = store.store(&chunked_payload()).await.unwrap();
        let marker = fs::read(fanout_path(
            &dir.path().join("blobs"),
            &result.cid.to_string(),
        ))
        .unwrap();
        assert_eq!(&marker[..MARKER_MAGIC.len()], MARKER_MAGIC);
        let bound = Cid::try_from(&marker[MARKER_MAGIC.len()..]).unwrap();
        assert_eq!(bound, result.layout_cid);
        let index = fs::read(dir.path().join("index").join(result.cid.to_string())).unwrap();
        assert_eq!(compute_record_cid(&index), bound);
        let (record, chunks) = LayoutRecord::decode_for(&index, &result.cid).unwrap();
        assert_eq!(record.profile, BYTE_PROFILE_0);
        assert_eq!(chunks, result.chunks);
    }

    /// Rewrite a chunked payload's layout record and re-bind the marker to it, as a writer
    /// with access to the store's disk could.
    fn rebind(dir: &TempDir, cid: &ByteCid, record: &LayoutRecord) {
        let bytes = record.encode().unwrap();
        fs::write(dir.path().join("index").join(cid.to_string()), &bytes).unwrap();
        let mut marker = MARKER_MAGIC.to_vec();
        marker.extend_from_slice(&compute_record_cid(&bytes).to_bytes());
        fs::write(
            fanout_path(&dir.path().join("blobs"), &cid.to_string()),
            marker,
        )
        .unwrap();
    }

    #[tokio::test]
    async fn reordered_valid_chunks_are_refused_by_whole_blob_verify() {
        let (dir, store) = open().await;
        let data = chunked_payload();
        let result = store.store(&data).await.unwrap();
        let mut chunks = result.chunks.clone();
        chunks.swap(0, 1);
        rebind(
            &dir,
            &result.cid,
            &LayoutRecord::new(&result.cid, result.byte_len, &chunks),
        );
        // Every chunk is valid and present, so the structure passes...
        let err = store.get(&result.cid).await.unwrap_err();
        // ...and only the whole-payload BLAKE3 refuses the reordering.
        assert!(
            matches!(err, BlobStoreError::HashMismatch { .. }),
            "{err:?}"
        );
        assert_eq!(store.exists(&result.cid).await, Exists::Quarantined);
    }

    #[tokio::test]
    async fn substituted_index_is_refused() {
        let (dir, store) = open().await;
        let result = store.store(&chunked_payload()).await.unwrap();
        let mut chunks = result.chunks.clone();
        chunks.swap(0, 1);
        let substitute = LayoutRecord::new(&result.cid, result.byte_len, &chunks)
            .encode()
            .unwrap();
        // Replace the index only: the marker still binds the original record.
        fs::write(
            dir.path().join("index").join(result.cid.to_string()),
            substitute,
        )
        .unwrap();
        assert!(matches!(
            store.get(&result.cid).await,
            Err(BlobStoreError::HashMismatch { .. })
        ));
        assert_eq!(store.exists(&result.cid).await, Exists::Quarantined);
    }

    #[tokio::test]
    async fn corrupt_chunk_is_quarantined_not_served() {
        let (dir, store) = open().await;
        let data = chunked_payload();
        let result = store.store(&data).await.unwrap();
        let victim = result.chunks[1];
        let path = fanout_path(&dir.path().join("chunks"), &victim.cid.to_string());
        let mut bytes = fs::read(&path).unwrap();
        bytes[7] ^= 0xff; // same length: the structural check cannot see it
        fs::write(&path, &bytes).unwrap();

        // `exists` hashes every chunk (R3): a same-length corruption is never Verified.
        assert_eq!(store.exists(&result.cid).await, Exists::Quarantined);
        assert!(store.get(&result.cid).await.is_err());
        assert!(!path.exists(), "the corrupt chunk left the serving tree");
        assert!(store.get_chunk(&victim.cid).await.is_err());
        assert_eq!(store.exists(&result.cid).await, Exists::Quarantined);
        let quarantined = fs::read_dir(dir.path().join("quarantine")).unwrap().count();
        assert!(
            quarantined >= 2,
            "payload and chunk both kept in quarantine"
        );

        // Fresh bytes heal it.
        let healed = store.store(&data).await.unwrap();
        assert!(!healed.already_existed);
        assert_eq!(&store.get(&result.cid).await.unwrap()[..], &data[..]);
    }

    #[tokio::test]
    async fn corrupt_inline_payload_is_quarantined_not_served() {
        let (dir, store) = open().await;
        let result = store.store(b"inline payload").await.unwrap();
        let path = fanout_path(&dir.path().join("blobs"), &result.cid.to_string());
        fs::write(&path, b"inline paYload").unwrap();
        assert!(store.get(&result.cid).await.is_err());
        assert!(!path.exists());
        assert_eq!(store.exists(&result.cid).await, Exists::Quarantined);
        assert_eq!(store.stats().total_blobs, 0);
    }

    #[test]
    fn sha256_spelling_is_refused_at_type_boundary() {
        let sha = format!("sha256-{}", "a".repeat(64));
        assert!(ByteCid::parse(&sha).is_err());
        assert!(ByteCid::parse(&"a".repeat(64)).is_err());
        assert!(ByteCid::parse(&format!("blake3-{}", "a".repeat(64))).is_err());
        // A raw sha2-256 CID (the citation profile) is not a byte CID either.
        let cite = elohim_epr::address::compute_raw_sha2_cid(b"hello world").to_string();
        assert!(cite.starts_with("bafkrei"));
        assert!(ByteCid::parse(&cite).is_err());
        // The one admitted spelling.
        let byte = compute_bytes_cid(b"hello world");
        assert_eq!(ByteCid::parse(&byte.to_string()).unwrap(), byte);
    }

    #[tokio::test]
    async fn chunk_boundaries_match_kernel_vector() {
        // gate-reads: elohim/eprfs/fixtures/tree-vectors.json
        let vectors: serde_json::Value = serde_json::from_str(include_str!(
            "../../../elohim/eprfs/fixtures/tree-vectors.json"
        ))
        .unwrap();
        let main = vectors["chunker"]["vectors"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["name"] == "main-10MiB")
            .unwrap();
        let data = xorshift_bytes(main["length"].as_u64().unwrap() as usize);
        let (_dir, store) = open().await;
        let result = store.store(&data).await.unwrap();
        assert_eq!(result.cid.to_string(), main["wholeCid"].as_str().unwrap());
        let expected: Vec<(u64, u64, String)> = main["chunks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| {
                (
                    c[0].as_u64().unwrap(),
                    c[1].as_u64().unwrap(),
                    c[2].as_str().unwrap().to_string(),
                )
            })
            .collect();
        let mut offset = 0u64;
        let actual: Vec<(u64, u64, String)> = result
            .chunks
            .iter()
            .map(|c| {
                let row = (offset, u64::from(c.len), c.cid.to_string());
                offset += u64::from(c.len);
                row
            })
            .collect();
        assert_eq!(actual, expected);

        // The streaming path cuts the same boundaries.
        let (_dir2, streamed) = open().await;
        let reader = std::io::Cursor::new(data);
        let from_stream = streamed.store_stream(reader).await.unwrap();
        assert_eq!(from_stream.chunks, result.chunks);
        assert_eq!(from_stream.layout_cid, result.layout_cid);
    }

    #[tokio::test]
    async fn crash_mid_write_leaves_absent() {
        let dir = TempDir::new().unwrap();
        let data = chunked_payload();
        let cid = compute_bytes_cid(&data);
        {
            let store = BlobStore::new(dir.path()).await.unwrap();
            faults(&store).crash_at = Some(2);
            assert!(store.store(&data).await.is_err());
            assert_eq!(store.exists(&cid).await, Exists::Absent);
            assert!(
                !tmp_is_empty(&dir),
                "the dead write's temporary file is still there"
            );
        }
        // Restart: the residue is swept, the payload is still absent, a retry lands it.
        let store = BlobStore::new(dir.path()).await.unwrap();
        assert!(tmp_is_empty(&dir));
        assert_eq!(store.exists(&cid).await, Exists::Absent);
        assert_eq!(store.stats(), StorageStats::default());
        store.store(&data).await.unwrap();
        assert_eq!(store.exists(&cid).await, Exists::Verified);
    }

    #[tokio::test]
    async fn crash_before_marker_leaves_absent() {
        let (_dir, store) = open().await;
        let data = chunked_payload();
        let chunk_count = chunk_bytes(&ValidatedProfile::EPOCH_0, &data).len();
        // Every chunk and the index land; the marker write dies.
        faults(&store).crash_at = Some(chunk_count + 2);
        assert!(store.store(&data).await.is_err());
        assert_eq!(
            store.exists(&compute_bytes_cid(&data)).await,
            Exists::Absent
        );
    }

    pub(super) fn volume_bytes(root: &Path) -> u64 {
        fs::read_dir(root)
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                let meta = entry.metadata().unwrap();
                if meta.is_dir() {
                    volume_bytes(&entry.path())
                } else {
                    meta.len()
                }
            })
            .sum()
    }

    #[tokio::test]
    async fn store_pressure_keeps_committed_reads_and_retries_after_collection() {
        use std::time::{Duration, Instant};
        const UNIT: usize = 64 * 1024;
        const READ_BUDGET: Duration = Duration::from_secs(2);
        // One writer and one reader. Two inline units fit in the volume.
        let (dir, store) = open().await;
        let limit = volume_bytes(dir.path()) + 2 * UNIT as u64;
        faults(&store).capacity = Some(limit);
        let held = vec![1; UNIT];
        let excess = vec![3; UNIT];
        let committed = store.store(&held).await.unwrap();
        let cache = store.store(&vec![2; UNIT]).await.unwrap();
        let cid = compute_bytes_cid(&excess);
        let mut tail = Duration::ZERO;
        for _ in 0..8 {
            let (write, read) = tokio::join!(store.store(&excess), async {
                let start = Instant::now();
                let bytes = store.get(&committed.cid).await.unwrap();
                tail = tail.max(start.elapsed());
                bytes
            });
            assert_eq!(&read[..], held);
            assert!(
                matches!(write, Err(BlobStoreError::Io(e)) if e.raw_os_error() == Some(libc::ENOSPC))
            );
            assert_eq!(store.exists(&cid).await, Exists::Absent);
            assert_eq!(volume_bytes(dir.path()), limit);
            assert!(tmp_is_empty(&dir));
        }
        assert!(tail <= READ_BUDGET);
        store.delete(&cache.cid).await.unwrap();
        store.store(&excess).await.unwrap();
        assert_eq!(&store.get(&cid).await.unwrap()[..], excess);
        assert_eq!(&store.get(&committed.cid).await.unwrap()[..], held);
        let peak = faults(&store).peak;
        assert_eq!(peak, limit);
        eprintln!("Store-pressure capacity={limit} peak={peak} read_max={tail:?} refusals=8 retries_succeeded=1");
    }

    #[tokio::test]
    async fn enospc_returns_error_and_no_file() {
        let (dir, store) = open().await;
        faults(&store).enospc_at = Some(1);
        let err = store.store(b"no room").await.unwrap_err();
        assert!(
            matches!(&err, BlobStoreError::Io(e) if e.raw_os_error() == Some(libc::ENOSPC)),
            "{err:?}"
        );
        let cid = compute_bytes_cid(b"no room");
        assert!(!fanout_path(&dir.path().join("blobs"), &cid.to_string()).exists());
        assert!(tmp_is_empty(&dir), "the partial temporary file was removed");
        assert_eq!(store.exists(&cid).await, Exists::Absent);
        assert_eq!(store.stats(), StorageStats::default());
    }

    #[tokio::test]
    async fn cleanup_failure_is_caught_by_verify_on_exists() {
        let (dir, store) = open().await;
        // A chunked payload whose delete died after removing a chunk but before the
        // marker (the order an older cleanup used): the marker still claims it.
        let chunked = store.store(&chunked_payload()).await.unwrap();
        fs::remove_file(fanout_path(
            &dir.path().join("chunks"),
            &chunked.chunks[0].cid.to_string(),
        ))
        .unwrap();
        assert_eq!(store.exists(&chunked.cid).await, Exists::Quarantined);
        assert!(store.get(&chunked.cid).await.is_err());

        // A truncated file left at an inline payload's final path by a failed cleanup.
        let inline = compute_bytes_cid(b"truncated by a failed cleanup");
        let path = fanout_path(&dir.path().join("blobs"), &inline.to_string());
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"truncated by").unwrap();
        assert_eq!(store.exists(&inline).await, Exists::Quarantined);
        assert!(!store.list_cids().unwrap().contains(&inline));
    }

    #[tokio::test]
    async fn delete_keeps_chunks_another_payload_names() {
        let (_dir, store) = open().await;
        let base = chunked_payload();
        let mut extended = base.clone();
        extended.extend_from_slice(&xorshift_bytes(9 * 1024 * 1024)[6 * 1024 * 1024..]);
        let a = store.store(&base).await.unwrap();
        let b = store.store(&extended).await.unwrap();
        let shared = a.chunks.iter().filter(|c| b.chunks.contains(c)).count();
        assert!(shared > 0, "a common prefix shares chunks under CDC");
        store.delete(&a.cid).await.unwrap();
        assert_eq!(store.exists(&a.cid).await, Exists::Absent);
        assert_eq!(&store.get(&b.cid).await.unwrap()[..], &extended[..]);
        store.delete(&b.cid).await.unwrap();
        store.delete(&b.cid).await.unwrap();
        assert_eq!(store.stats(), StorageStats::default());
    }

    #[tokio::test]
    async fn list_cids_and_stats_follow_the_tree() {
        let dir = TempDir::new().unwrap();
        let store = BlobStore::new(dir.path()).await.unwrap();
        let a = store.store(b"listed").await.unwrap();
        let b = store.store(&chunked_payload()).await.unwrap();
        let empty = store.store(b"").await.unwrap();
        let mut listed = store.list_cids().unwrap();
        listed.sort();
        let mut expected = vec![a.cid, b.cid, empty.cid];
        expected.sort();
        assert_eq!(listed, expected);
        let reopened = BlobStore::new(dir.path()).await.unwrap();
        assert_eq!(reopened.stats(), store.stats());
        assert_eq!(
            store.stats().total_bytes,
            6 + chunked_payload().len() as u64
        );
    }

    #[tokio::test]
    async fn range_reads_are_full_verified_reads() {
        let (_dir, store) = open().await;
        let data = chunked_payload();
        let r = store.store(&data).await.unwrap();
        let range = store.get_range(&r.cid, 100, 5_000_000).await.unwrap();
        assert_eq!(&range[..], &data[100..5_000_000]);
        assert!(store.get_range(&r.cid, 10, 5).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn record_lane_verifies_records_and_refuses_byte_cids() {
        let (_dir, store) = open().await;
        let canonical = serde_ipld_dagcbor::to_vec(&vec![1u8, 2, 3]).unwrap();
        let stored = store.store_record(&canonical).await.unwrap();
        assert_eq!(stored.cid.codec(), RECORD_CODEC);
        assert_eq!(
            &store.get_record(&stored.cid).await.unwrap()[..],
            &canonical[..]
        );
        assert!(
            store
                .store_record(&canonical)
                .await
                .unwrap()
                .already_existed
        );
        let byte = *compute_bytes_cid(&canonical).as_cid();
        assert!(matches!(
            store.get_record(&byte).await,
            Err(BlobStoreError::InvalidContentAddress(_))
        ));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn concurrent_stores_of_one_blob_count_it_once() {
        let (_dir, store) = open().await;
        let store = Arc::new(store);
        let writers: Vec<_> = (0..16)
            .map(|_| {
                let store = store.clone();
                tokio::spawn(async move { store.store(b"raced blob").await.unwrap() })
            })
            .collect();
        let mut created = 0;
        for writer in writers {
            if !writer.await.unwrap().already_existed {
                created += 1;
            }
        }
        assert_eq!(created, 1, "exactly one writer creates the blob");
        assert_eq!(store.stats().total_blobs, 1);
    }

    // ── R3: "exists" means exists and verifies ──────────────────────────────

    /// Flip one byte of a held chunk in place, keeping its length.
    fn corrupt_chunk_in_place(dir: &TempDir, chunk: &ByteCid, at: usize) -> PathBuf {
        let path = fanout_path(&dir.path().join("chunks"), &chunk.to_string());
        let mut bytes = fs::read(&path).unwrap();
        let at = at.min(bytes.len() - 1);
        bytes[at] ^= 0x01;
        fs::write(&path, &bytes).unwrap();
        path
    }

    #[tokio::test]
    async fn same_length_corrupt_chunk_is_never_reported_verified() {
        let data = chunked_payload();
        for (victim, at) in [(0usize, 0usize), (1, 7), (usize::MAX, usize::MAX)] {
            let (dir, store) = open().await;
            let result = store.store(&data).await.unwrap();
            assert!(result.chunks.len() > 2, "fixture must be chunked");
            let victim = result.chunks[victim.min(result.chunks.len() - 1)].cid;
            let path = corrupt_chunk_in_place(&dir, &victim, at);
            assert_eq!(
                fs::metadata(&path).unwrap().len(),
                result
                    .chunks
                    .iter()
                    .find(|c| c.cid == victim)
                    .map(|c| u64::from(c.len))
                    .unwrap(),
                "the corruption keeps the structural length"
            );
            let verdict = store.exists(&result.cid).await;
            assert_ne!(verdict, Exists::Verified, "chunk {victim} at {at}");
            assert_eq!(verdict, Exists::Quarantined);
            assert!(
                !path.exists(),
                "the failing chunk is out of the serving tree"
            );
            // Asked again, it stays not-Verified (the payload is in quarantine).
            assert_ne!(store.exists(&result.cid).await, Exists::Verified);
        }
    }

    #[tokio::test]
    async fn store_over_a_structurally_present_corrupt_object_repairs_it() {
        // Chunked: the marker, the layout record and every chunk file are present at
        // their declared lengths, but one chunk's bytes are wrong.
        let (dir, store) = open().await;
        let data = chunked_payload();
        let first = store.store(&data).await.unwrap();
        let victim = first.chunks[1].cid;
        corrupt_chunk_in_place(&dir, &victim, 3);

        let again = store.store(&data).await.unwrap();
        assert!(
            !again.already_existed,
            "a corrupt object is not 'already stored': it is rewritten"
        );
        assert_eq!(store.exists(&first.cid).await, Exists::Verified);
        assert_eq!(&store.get(&first.cid).await.unwrap()[..], &data[..]);
        let healed =
            fs::read(fanout_path(&dir.path().join("chunks"), &victim.to_string())).unwrap();
        assert_eq!(
            compute_bytes_cid(&healed),
            victim,
            "the chunk file is whole again"
        );
        assert_eq!(store.stats().total_blobs, 1, "counted once");

        // Inline: same length, wrong bytes.
        let (dir, store) = open().await;
        let small = b"an inline payload".to_vec();
        let held = store.store(&small).await.unwrap();
        let path = fanout_path(&dir.path().join("blobs"), &held.cid.to_string());
        let mut bytes = fs::read(&path).unwrap();
        bytes[0] ^= 0x01;
        fs::write(&path, &bytes).unwrap();
        let again = store.store(&small).await.unwrap();
        assert!(!again.already_existed);
        assert_eq!(&store.get(&held.cid).await.unwrap()[..], &small[..]);
        assert_eq!(store.exists(&held.cid).await, Exists::Verified);
    }

    /// Count `Event::BucketSynced` entries whose directory is `dir`.
    fn bucket_syncs(store: &BlobStore, dir: &Path) -> Vec<usize> {
        faults(store)
            .events
            .iter()
            .enumerate()
            .filter(|(_, e)| matches!(e, Event::BucketSynced(p) if p == dir))
            .map(|(i, _)| i)
            .collect()
    }

    /// The index of the first rename into a bucket under `area`.
    fn first_rename_under(store: &BlobStore, area: &Path) -> usize {
        faults(store)
            .events
            .iter()
            .position(|e| matches!(e, Event::Rename(p) if p.starts_with(area)))
            .expect("a rename under the area")
    }

    #[tokio::test]
    async fn new_bucket_parent_is_synced_before_rename() {
        let (dir, store) = open().await;
        let blobs = dir.path().join("blobs");
        let chunks = dir.path().join("chunks");

        // A chunked payload creates buckets in both `chunks/` and `blobs/`.
        let result = store.store(&chunked_payload()).await.unwrap();
        for area in [&blobs, &chunks] {
            let synced = bucket_syncs(&store, area);
            assert!(
                !synced.is_empty(),
                "{area:?} was fsynced after a new bucket"
            );
            assert!(
                synced[0] < first_rename_under(&store, area),
                "{area:?} is synced before the first file is renamed into its bucket"
            );
        }
        // Every bucket a rename landed in had been created and synced first.
        let distinct_buckets: std::collections::HashSet<PathBuf> = faults(&store)
            .events
            .iter()
            .filter_map(|e| match e {
                Event::Rename(p) => p.parent().map(Path::to_path_buf),
                _ => None,
            })
            .filter(|b| b.starts_with(&blobs) || b.starts_with(&chunks))
            .collect();
        let syncs = faults(&store)
            .events
            .iter()
            .filter(|e| matches!(e, Event::BucketSynced(_)))
            .count();
        assert_eq!(
            syncs,
            distinct_buckets.len(),
            "one parent sync per newly created bucket"
        );

        // A second write into an existing bucket syncs nothing more.
        let before = syncs;
        store.store(&chunked_payload()).await.unwrap();
        let after = faults(&store)
            .events
            .iter()
            .filter(|e| matches!(e, Event::BucketSynced(_)))
            .count();
        assert_eq!(before, after, "an existing bucket is not re-synced");
        assert_eq!(store.exists(&result.cid).await, Exists::Verified);
    }

    #[tokio::test]
    async fn power_loss_after_marker_reopens_verified() {
        let (dir, store) = open().await;
        let data = chunked_payload();
        let chunk_count = chunk_bytes(&ValidatedProfile::EPOCH_0, &data).len();
        // Every chunk, the index and the marker are durable; the process dies before
        // `store` returns, so no caller ever learns the payload landed.
        faults(&store).crash_after = Some(chunk_count + 2);
        assert!(store.store(&data).await.is_err());
        drop(store);

        let reopened = BlobStore::new(dir.path()).await.unwrap();
        let cid = compute_bytes_cid(&data);
        assert_eq!(reopened.exists(&cid).await, Exists::Verified);
        assert_eq!(&reopened.get(&cid).await.unwrap()[..], &data[..]);
        assert_eq!(reopened.stats().total_blobs, 1, "the open scan counts it");
        assert!(tmp_is_empty(&dir));
        // Storing it again is the idempotent path, not a rewrite.
        assert!(reopened.store(&data).await.unwrap().already_existed);
    }

    /// Read until told to stop; every read is the whole payload or a typed absence.
    async fn read_whole_or_absent(
        store: std::sync::Arc<BlobStore>,
        cid: ByteCid,
        data: std::sync::Arc<Vec<u8>>,
        stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> usize {
        use std::sync::atomic::Ordering;
        let mut whole = 0;
        while !stop.load(Ordering::Relaxed) {
            match store.get(&cid).await {
                Ok(bytes) => {
                    assert_eq!(&bytes[..], &data[..], "a read is never a partial payload");
                    whole += 1;
                }
                Err(BlobStoreError::BlobNotFound(_)) => {}
                Err(other) => panic!("a racing read returned {other:?}, not whole-or-absent"),
            }
            tokio::task::yield_now().await;
        }
        whole
    }

    #[tokio::test]
    async fn delete_racing_store_never_serves_partial() {
        use std::sync::{atomic::AtomicBool, Arc};
        let (_dir, store) = open().await;
        let store = Arc::new(store);
        let data = Arc::new(chunked_payload());
        let cid = compute_bytes_cid(&data);
        for _ in 0..6 {
            let stop = Arc::new(AtomicBool::new(false));
            let readers: Vec<_> = (0..2)
                .map(|_| {
                    tokio::spawn(read_whole_or_absent(
                        store.clone(),
                        cid,
                        data.clone(),
                        stop.clone(),
                    ))
                })
                .collect();
            let writer = {
                let (store, data) = (store.clone(), data.clone());
                tokio::spawn(async move { store.store(&data).await.map(|_| ()) })
            };
            let deleter = {
                let store = store.clone();
                tokio::spawn(async move { store.delete(&cid).await })
            };
            writer.await.unwrap().unwrap();
            deleter.await.unwrap().unwrap();
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
            for reader in readers {
                reader.await.unwrap();
            }
            // Whichever won, what remains is whole or absent.
            match store.exists(&cid).await {
                Exists::Verified => {
                    assert_eq!(&store.get(&cid).await.unwrap()[..], &data[..]);
                }
                Exists::Absent => {}
                Exists::Quarantined | Exists::Corrupt => {
                    panic!("a store/delete race must not quarantine")
                }
            }
        }
        // And the store still takes the payload afterwards.
        store.store(&data).await.unwrap();
        assert_eq!(store.exists(&cid).await, Exists::Verified);
    }

    #[tokio::test]
    async fn delete_racing_read_returns_whole_or_typed_absent() {
        use std::sync::{atomic::AtomicBool, Arc};
        let (dir, store) = open().await;
        let store = Arc::new(store);
        let data = Arc::new(chunked_payload());
        let cid = compute_bytes_cid(&data);
        for _ in 0..6 {
            store.store(&data).await.unwrap();
            let stop = Arc::new(AtomicBool::new(false));
            let readers: Vec<_> = (0..3)
                .map(|_| {
                    tokio::spawn(read_whole_or_absent(
                        store.clone(),
                        cid,
                        data.clone(),
                        stop.clone(),
                    ))
                })
                .collect();
            tokio::task::yield_now().await;
            store.delete(&cid).await.unwrap();
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
            for reader in readers {
                reader.await.unwrap();
            }
            assert!(matches!(
                store.get(&cid).await,
                Err(BlobStoreError::BlobNotFound(_))
            ));
            assert_eq!(store.exists(&cid).await, Exists::Absent);
            assert_eq!(
                fs::read_dir(dir.path().join("quarantine")).unwrap().count(),
                0,
                "a delete is not a defect: nothing was quarantined"
            );
        }
    }

    #[tokio::test]
    async fn quarantine_leaves_unrelated_objects_readable() {
        let (dir, store) = open().await;
        let victim_data = chunked_payload();
        // A different stream, so no chunk is shared with the victim.
        let other_data: Vec<u8> = chunked_payload().iter().map(|b| b ^ 0xa5).collect();
        let small = b"an unrelated inline payload".to_vec();
        let victim = store.store(&victim_data).await.unwrap();
        let other = store.store(&other_data).await.unwrap();
        let inline = store.store(&small).await.unwrap();
        assert!(
            other.chunks.iter().all(|c| !victim.chunks.contains(c)),
            "fixture shares no chunk"
        );

        corrupt_chunk_in_place(&dir, &victim.chunks[1].cid, 5);
        assert!(store.get(&victim.cid).await.is_err());
        assert_eq!(store.exists(&victim.cid).await, Exists::Quarantined);

        assert_eq!(&store.get(&other.cid).await.unwrap()[..], &other_data[..]);
        assert_eq!(store.exists(&other.cid).await, Exists::Verified);
        assert_eq!(&store.get(&inline.cid).await.unwrap()[..], &small[..]);
        assert_eq!(store.exists(&inline.cid).await, Exists::Verified);
        let listed = store.list_cids().unwrap();
        assert!(listed.contains(&other.cid) && listed.contains(&inline.cid));
        assert!(!listed.contains(&victim.cid));
        assert_eq!(store.stats().total_blobs, 2);
    }

    #[tokio::test]
    async fn repairing_in_order_reads_each_parent_unit_only_when_complete() {
        let dir = private_dir();
        let store = BlobStore::open_owner(dir.path()).await.unwrap();
        let parent = store.store(&chunked_payload()).await.unwrap();
        let mut repairs = Vec::new();
        for chunk in &parent.chunks {
            let path = store.inner.chunk_path(&chunk.cid);
            repairs.push(fs::read(&path).unwrap());
            fs::remove_file(path).unwrap();
        }
        assert!(repairs.len() > 1);
        assert!(store.get_chunk(&parent.chunks[0].cid).await.is_err());
        faults(&store).unit_reads = 0;
        let last = repairs.pop().unwrap();
        for bytes in repairs {
            store.store(&bytes).await.unwrap();
            let offers = store.list_servable().unwrap();
            assert!(!offers.contains(&parent.cid));
            assert!(!offers.contains(&parent.chunks.last().unwrap().cid));
            assert_eq!(faults(&store).unit_reads, 0);
        }
        store.store(&last).await.unwrap();
        assert!(store.list_servable().unwrap().contains(&parent.cid));
        assert_eq!(faults(&store).unit_reads, parent.chunks.len());
    }

    #[tokio::test]
    async fn list_units_names_only_verified_chunks_and_inline_payloads() {
        let (dir, store) = open().await;
        let chunked = store.store(&chunked_payload()).await.unwrap();
        let inline = store.store(b"one inline unit").await.unwrap();

        let units = store.list_units().unwrap();
        for chunk in &chunked.chunks {
            assert!(units.contains(&chunk.cid), "chunk {} is a unit", chunk.cid);
        }
        assert!(units.contains(&inline.cid), "an inline payload is a unit");
        assert!(
            !units.contains(&chunked.cid),
            "a marker is a payload, not a unit"
        );
        assert!(store.list_cids().unwrap().contains(&chunked.cid));

        // A chunk whose bytes are wrong is left out and quarantined, not listed.
        let victim = chunked.chunks[2].cid;
        corrupt_chunk_in_place(&dir, &victim, 9);
        assert!(
            store.unit_names().contains(&victim),
            "its name is still there"
        );
        let units = store.list_units().unwrap();
        assert!(!units.contains(&victim));
        assert!(units.contains(&chunked.chunks[0].cid));
    }

    #[tokio::test]
    async fn recon_set_excludes_unverified_units() {
        let (dir, store) = open().await;
        let good = store.store(&chunked_payload()).await.unwrap();
        let other: Vec<u8> = chunked_payload().iter().map(|b| b ^ 0x5a).collect();
        let broken = store.store(&other).await.unwrap();
        let inline = store.store(b"a whole inline payload").await.unwrap();
        let bad_inline = store.store(b"an inline payload to spoil").await.unwrap();
        let bad_chunk = broken.chunks[1].cid;
        corrupt_chunk_in_place(&dir, &bad_chunk, 4);
        let path = fanout_path(&dir.path().join("blobs"), &bad_inline.cid.to_string());
        fs::write(&path, b"an inline payload to spoiL").unwrap();

        assert!(store.list_cids().unwrap().contains(&broken.cid), "named");
        // The index answers without hashing, so files spoiled after they were stored
        // are found by a scrub (the startup pass) or by a read, not by the listing.
        store.scrub().unwrap();
        let servable = store.list_servable().unwrap();
        assert!(servable.contains(&good.cid) && servable.contains(&inline.cid));
        for chunk in &good.chunks {
            assert!(servable.contains(&chunk.cid));
        }
        assert!(
            !servable.contains(&broken.cid),
            "a payload with a corrupt chunk"
        );
        assert!(!servable.contains(&bad_chunk), "the corrupt chunk");
        assert!(
            !servable.contains(&bad_inline.cid),
            "the corrupt inline payload"
        );
        assert!(store.holds_verified(&good.cid) && store.holds_verified(&good.chunks[0].cid));
        assert!(!store.holds_verified(&broken.cid));
    }

    // ── R3 follow-up: only a definitive defect quarantines; probes do not hash ──

    #[tokio::test]
    async fn transient_read_error_never_quarantines() {
        let (dir, store) = open().await;
        let data = chunked_payload();
        let result = store.store(&data).await.unwrap();
        // A chunk path that cannot be read for a reason other than absence (here a
        // directory where the file should be): not verified, and nothing moves.
        let victim = result.chunks[1].cid;
        let path = fanout_path(&dir.path().join("chunks"), &victim.to_string());
        let held = fs::read(&path).unwrap();
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        assert_ne!(store.exists(&result.cid).await, Exists::Verified);
        assert!(
            fanout_path(&dir.path().join("blobs"), &result.cid.to_string()).exists(),
            "the marker stays in the serving tree"
        );
        assert!(
            fs::read_dir(dir.path().join("quarantine"))
                .map(|mut d| d.next().is_none())
                .unwrap_or(true),
            "nothing quarantined on a non-definitive read error"
        );
        // The fault clears: the payload verifies again, untouched.
        fs::remove_dir(&path).unwrap();
        fs::write(&path, &held).unwrap();
        assert_eq!(store.exists(&result.cid).await, Exists::Verified);

        // The same for the layout record.
        let index = dir.path().join("index").join(result.cid.to_string());
        let record = fs::read(&index).unwrap();
        fs::remove_file(&index).unwrap();
        fs::create_dir(&index).unwrap();
        assert_ne!(store.exists(&result.cid).await, Exists::Verified);
        fs::remove_dir(&index).unwrap();
        fs::write(&index, &record).unwrap();
        assert_eq!(store.exists(&result.cid).await, Exists::Verified);
    }

    #[tokio::test]
    async fn present_is_structural_and_moves_nothing() {
        let (dir, store) = open().await;
        let data = chunked_payload();
        let result = store.store(&data).await.unwrap();
        let victim = result.chunks[1].cid;
        let path = fanout_path(&dir.path().join("chunks"), &victim.to_string());
        let mut bytes = fs::read(&path).unwrap();
        bytes[5] ^= 0x01;
        fs::write(&path, &bytes).unwrap();
        // The structural probe answers from names and lengths: it cannot see a
        // same-length corruption, and it moves nothing.
        assert!(store.present(&result.cid).await);
        assert_eq!(fs::read(&path).unwrap(), bytes, "the probe touched no byte");
        assert!(path.exists());
        // The hashing check still refuses it.
        assert_eq!(store.exists(&result.cid).await, Exists::Quarantined);
        assert!(!store.present(&result.cid).await);
        let absent = compute_bytes_cid(b"never stored");
        assert!(!store.present(&absent).await);
    }

    // ── servable index: recon answers without hashing ──

    #[tokio::test]
    async fn recon_answers_from_the_index_without_hashing() {
        let (dir, store) = open().await;
        let kept = store.store(&chunked_payload()).await.unwrap();
        let spoiled = corrupt_chunk_in_place(&dir, &kept.chunks[1].cid, 7);
        let before = fs::read(&spoiled).unwrap();
        let listed = store.list_servable().unwrap();
        // The listing read no unit: the spoiled chunk is still on disk, unmoved and
        // unquarantined, and still listed (the index is a cache of verification).
        assert!(listed.contains(&kept.cid) && listed.contains(&kept.chunks[1].cid));
        assert_eq!(fs::read(&spoiled).unwrap(), before);
        assert!(
            fs::read_dir(dir.path().join("quarantine"))
                .map(|mut d| d.next().is_none())
                .unwrap_or(true),
            "a listing quarantines nothing: it hashed nothing"
        );
        // A read that does hash drops it from the index.
        assert!(store.get(&kept.cid).await.is_err());
        let listed = store.list_servable().unwrap();
        assert!(!listed.contains(&kept.cid) && !listed.contains(&kept.chunks[1].cid));
    }

    #[tokio::test]
    async fn startup_scrub_fills_the_index_from_disk() {
        let dir = TempDir::new().unwrap();
        let (good, bad_chunk) = {
            let store = BlobStore::new(dir.path()).await.unwrap();
            let good = store.store(b"a payload that stays whole").await.unwrap();
            let bad = store.store(&chunked_payload()).await.unwrap();
            (good, bad.chunks[0].cid)
        };
        corrupt_chunk_in_place(&dir, &bad_chunk, 3);
        let store = BlobStore::new(dir.path()).await.unwrap();
        // The scrub runs in the background; wait for it to land.
        let mut listed = Vec::new();
        for _ in 0..200 {
            listed = store.list_servable().unwrap();
            if listed.contains(&good.cid) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
        assert!(listed.contains(&good.cid));
        store.scrub().unwrap();
        assert!(!store.list_servable().unwrap().contains(&bad_chunk));
    }

    #[tokio::test]
    async fn index_tracks_store_delete_and_quarantine() {
        let (_dir, store) = open().await;
        let chunked = store.store(&chunked_payload()).await.unwrap();
        let inline = store.store(b"one inline unit").await.unwrap();
        let listed: std::collections::HashSet<_> =
            store.list_servable().unwrap().into_iter().collect();
        assert!(listed.contains(&chunked.cid) && listed.contains(&inline.cid));
        for chunk in &chunked.chunks {
            assert!(listed.contains(&chunk.cid), "a stored chunk is servable");
        }
        // A streamed store is indexed too.
        let streamed = store
            .store_stream(std::io::Cursor::new(b"streamed bytes".to_vec()))
            .await
            .unwrap();
        assert!(store.list_servable().unwrap().contains(&streamed.cid));

        store.delete(&inline.cid).await.unwrap();
        assert!(!store.list_servable().unwrap().contains(&inline.cid));

        store.delete(&chunked.cid).await.unwrap();
        let listed = store.list_servable().unwrap();
        assert!(!listed.contains(&chunked.cid));
        for chunk in &chunked.chunks {
            assert!(
                !listed.contains(&chunk.cid),
                "an unreferenced chunk is gone"
            );
        }

        let again = store.store(b"quarantine me").await.unwrap();
        assert!(store.list_servable().unwrap().contains(&again.cid));
        store.quarantine(&again.cid, "test").await.unwrap();
        assert!(!store.list_servable().unwrap().contains(&again.cid));
        // Stored anew, it is servable again.
        store.store(b"quarantine me").await.unwrap();
        assert!(store.list_servable().unwrap().contains(&again.cid));
    }

    #[tokio::test]
    async fn a_transient_error_on_the_layout_read_never_quarantines() {
        let (dir, store) = open().await;
        let result = store.store(&chunked_payload()).await.unwrap();
        let index = dir.path().join("index").join(result.cid.to_string());
        let record = fs::read(&index).unwrap();
        // The layout path unreadable for a reason other than absence: Unknown, nothing
        // moves, and the payload verifies again once the fault clears.
        fs::remove_file(&index).unwrap();
        fs::create_dir(&index).unwrap();
        assert_eq!(store.exists(&result.cid).await, Exists::Absent);
        assert!(
            fanout_path(&dir.path().join("blobs"), &result.cid.to_string()).exists(),
            "the marker is untouched"
        );
        assert!(fs::read_dir(dir.path().join("quarantine"))
            .map(|mut d| d.next().is_none())
            .unwrap_or(true));
        fs::remove_dir(&index).unwrap();
        fs::write(&index, &record).unwrap();
        assert_eq!(store.exists(&result.cid).await, Exists::Verified);
        // The layout is decoded from the one read: a record the marker does not bind is
        // still a definitive defect.
        let (cid, bound) = (result.cid, compute_record_cid(&record));
        assert!(Inner::layout_from(&cid, &bound, &record).is_ok());
        assert!(Inner::layout_from(&cid, &bound, b"other").is_err());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_stale_repair_never_quarantines_a_chunk_another_publication_healed() {
        let (dir, store) = open().await;
        let store = Arc::new(store);
        let first = chunked_payload();
        let mut second = chunked_payload();
        second.extend_from_slice(&xorshift_bytes(9 * 1024 * 1024)[6 * 1024 * 1024..]);
        // Both payloads begin with the same chunk; a corrupt file is held under its CID.
        let (offset, len) = chunk_bytes(&ValidatedProfile::EPOCH_0, &first)[0];
        assert_eq!(
            chunk_bytes(&ValidatedProfile::EPOCH_0, &second)[0],
            (offset, len)
        );
        let shared = compute_bytes_cid(&first[offset..offset + len]);
        let path = fanout_path(&dir.path().join("chunks"), &shared.to_string());
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut spoiled = first[offset..offset + len].to_vec();
        spoiled[9] ^= 0x01;
        fs::write(&path, &spoiled).unwrap();

        let gate = Arc::new(DamageGate::default());
        faults(&store).damage_gate = Some(gate.clone());
        // The second publication reads the damaged chunk first and is held there...
        let late = {
            let (store, second) = (store.clone(), second.clone());
            tokio::spawn(async move { store.store(&second).await })
        };
        {
            let gate = gate.clone();
            tokio::task::spawn_blocking(move || gate.wait_arrived())
                .await
                .unwrap();
        }
        // ...while the first reads it too, repairs it and completes.
        let healed = store.store(&first).await.unwrap();
        assert_eq!(&store.get(&healed.cid).await.unwrap()[..], &first[..]);
        // Then the held publication acts on its stale read, and its next write fails.
        {
            let mut faults = faults(&store);
            faults.enospc_at = Some(faults.writes + 1);
        }
        gate.release();
        let _ = late.await.unwrap();

        assert_eq!(store.exists(&healed.cid).await, Exists::Verified);
        assert_eq!(&store.get(&healed.cid).await.unwrap()[..], &first[..]);
        assert_eq!(
            compute_bytes_cid(&fs::read(&path).unwrap()),
            shared,
            "the healed chunk is still in place"
        );
    }

    /// A fresh private root (owner and shared stores refuse one open to group/other).
    fn private_dir() -> TempDir {
        let dir = TempDir::new().unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        }
        dir
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_failed_owner_open_unlocks_before_its_descriptor_closes() {
        let dir = private_dir();
        drop(BlobStore::open_owner(dir.path()).await.unwrap());
        fs::remove_file(dir.path().join(OPS_LOCK)).unwrap();
        fs::create_dir(dir.path().join(OPS_LOCK)).unwrap();
        guard(&OWNER_LOCK_DUPLICATES).push((dir.path().to_path_buf(), None));

        let failed = BlobStore::open_owner(dir.path()).await;
        assert!(failed.is_err(), "an ops.lock directory must refuse open");
        fs::remove_dir(dir.path().join(OPS_LOCK)).unwrap();
        let reopened = BlobStore::open_owner(dir.path()).await;
        let duplicate = {
            let mut duplicates = guard(&OWNER_LOCK_DUPLICATES);
            let at = duplicates
                .iter()
                .position(|(at, _)| at == dir.path())
                .unwrap();
            duplicates.remove(at).1.unwrap()
        };
        assert!(
            reopened.is_ok(),
            "the failed open left owner.lock held: {:?}",
            reopened.err()
        );
        drop(duplicate);
    }

    /// A multi-chunk payload and its first chunk.
    fn payload_and_first_chunk() -> (Vec<u8>, Vec<u8>) {
        let payload = chunked_payload();
        let (offset, len) = chunk_bytes(&ValidatedProfile::EPOCH_0, &payload)[0];
        let chunk = payload[offset..offset + len].to_vec();
        (payload, chunk)
    }

    /// The distinct inodes under `blobs/` and `chunks/` carrying exactly `cid`'s bytes.
    #[cfg(unix)]
    fn carrier_inodes(root: &Path, cid: &ByteCid) -> std::collections::BTreeSet<(u64, u64)> {
        use std::os::unix::fs::MetadataExt;
        ["blobs", "chunks"]
            .iter()
            .map(|area| fanout_path(&root.join(area), &cid.to_string()))
            .filter(|path| fs::read(path).is_ok_and(|held| &compute_bytes_cid(&held) == cid))
            .map(|path| {
                let meta = fs::metadata(path).unwrap();
                (meta.dev(), meta.ino())
            })
            .collect()
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn racing_publications_of_one_chunk_through_two_instances_hold_one_inode() {
        let (payload, chunk) = payload_and_first_chunk();
        let cid = compute_bytes_cid(&chunk);
        for round in 0..20 {
            let dir = private_dir();
            // Two instances: two open file descriptions of ops.lock, two servable indexes.
            let a = Arc::new(BlobStore::open_shared(dir.path()).await.unwrap());
            let b = Arc::new(BlobStore::open_shared(dir.path()).await.unwrap());
            // Both writers are held after their absence checks, before they publish, and are
            // released together: the standalone object C and the payload P containing C.
            let barrier = Arc::new(std::sync::Barrier::new(2));
            faults(&a).publish_barrier = Some((cid, barrier.clone()));
            faults(&b).publish_barrier = Some((cid, barrier.clone()));
            let (standalone, whole) = tokio::join!(a.store(&chunk), b.store(&payload));
            let (standalone, whole) = (standalone.unwrap(), whole.unwrap());
            assert_eq!(
                carrier_inodes(dir.path(), &cid).len(),
                1,
                "round {round}: one physical copy of C"
            );
            for store in [&a, &b] {
                assert_eq!(&store.get(&standalone.cid).await.unwrap()[..], &chunk[..]);
                assert_eq!(&store.get(&whole.cid).await.unwrap()[..], &payload[..]);
            }
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_corrupt_winner_is_repaired_by_the_owner_and_refused_by_a_shared_instance() {
        let (_, chunk) = payload_and_first_chunk();
        let cid = compute_bytes_cid(&chunk);
        for owner in [true, false] {
            let dir = private_dir();
            let store = Arc::new(if owner {
                BlobStore::open_owner(dir.path()).await.unwrap()
            } else {
                BlobStore::open_shared(dir.path()).await.unwrap()
            });
            let gate = Arc::new(DamageGate::default());
            faults(&store).publish_hold = Some((cid, gate.clone()));
            let writer = {
                let (store, chunk) = (store.clone(), chunk.clone());
                tokio::spawn(async move { store.store(&chunk).await })
            };
            {
                let gate = gate.clone();
                tokio::task::spawn_blocking(move || gate.wait_arrived())
                    .await
                    .unwrap();
            }
            // Between the writer's absence check and its link, a corrupt file takes the name.
            let path = fanout_path(&dir.path().join("chunks"), &cid.to_string());
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let mut spoiled = chunk.clone();
            spoiled[4] ^= 0x01;
            fs::write(&path, &spoiled).unwrap();
            gate.release();
            let stored = writer.await.unwrap();
            if owner {
                stored.unwrap();
                assert_eq!(
                    compute_bytes_cid(&fs::read(&path).unwrap()),
                    cid,
                    "repaired"
                );
                assert_eq!(&store.get(&cid).await.unwrap()[..], &chunk[..]);
                assert!(
                    fs::read_dir(dir.path().join("quarantine")).unwrap().count() > 0,
                    "the corrupt winner is kept aside, not overwritten"
                );
            } else {
                assert!(
                    matches!(stored, Err(BlobStoreError::HashMismatch { .. })),
                    "{stored:?}"
                );
                assert_eq!(
                    fs::read(&path).unwrap(),
                    spoiled,
                    "a shared instance moves nothing"
                );
                assert!(!fanout_path(&dir.path().join("blobs"), &cid.to_string()).exists());
            }
        }
    }

    #[tokio::test]
    async fn a_refused_link_is_a_typed_error_and_renames_nothing() {
        let (payload, chunk) = payload_and_first_chunk();
        for data in [chunk, payload] {
            let dir = private_dir();
            let store = BlobStore::open_owner(dir.path()).await.unwrap();
            faults(&store).no_hard_links = true;
            let refused = store.store(&data).await;
            assert!(
                matches!(refused, Err(BlobStoreError::UnsupportedFilesystem { .. })),
                "{refused:?}"
            );
            let cid = compute_bytes_cid(&data);
            for area in ["blobs", "chunks"] {
                let mut held = 0;
                walk_fanout(&dir.path().join(area), |_, _, _| held += 1);
                assert_eq!(held, 0, "nothing was renamed into {area}/");
            }
            assert!(tmp_is_empty(&dir), "the staging file was dropped");
            assert_eq!(store.exists(&cid).await, Exists::Absent);
        }
    }

    /// Review round 5, ruling 2b: an owner that claims an empty root between `new()`'s marker
    /// check and its directories makes `new()` refuse, before it sweeps or seeds anything.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn an_owner_claim_between_new_and_its_second_marker_check_refuses_new() {
        let dir = private_dir();
        let root = dir.path().to_path_buf();
        let gate = Arc::new(DamageGate::default());
        guard(&UNLOCKED_ADMISSION_GAPS).push((root.clone(), gate.clone()));
        let opening = {
            let root = root.clone();
            tokio::spawn(async move { BlobStore::new(&root).await })
        };
        {
            let gate = gate.clone();
            tokio::task::spawn_blocking(move || gate.wait_arrived())
                .await
                .unwrap();
        }
        // The root is still empty: the owner claims it and opens.
        let owner = BlobStore::open_owner(&root).await.unwrap();
        gate.release();
        let result = opening.await.unwrap();
        guard(&UNLOCKED_ADMISSION_GAPS).retain(|(at, _)| at != &root);
        assert!(
            matches!(result, Err(BlobStoreError::MarkedRoot { .. })),
            "new() opened a root an owner had claimed: {:?}",
            result.map(|_| ())
        );
        let stored = owner.store(b"written after the race").await.unwrap();
        assert_eq!(
            &owner.get(&stored.cid).await.unwrap()[..],
            b"written after the race"
        );
    }

    /// Review round 4, ruling 4: the accepted strictness change that reaches the unlocked store
    /// (`BlobStore::new`). A streamed multi-chunk payload whose publication paused for a repair
    /// re-hashes every chunk before it writes a layout record or marker, and fails typed when one
    /// is gone, rather than naming bytes the store no longer holds.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn the_unlocked_store_fails_a_resumed_stream_whose_chunk_left_typed() {
        let dir = TempDir::new().unwrap();
        let store = Arc::new(BlobStore::new(dir.path()).await.unwrap());
        let payload = chunked_payload();
        let stored = store.store(&payload).await.unwrap();
        assert!(stored.chunks.len() > 1);
        let lost = stored.chunks[1].cid;
        // P's entry is damaged, so streaming P again repairs it, releasing the GC lock.
        fs::write(
            dir.path().join("index").join(stored.cid.to_string()),
            b"not the bound record",
        )
        .unwrap();
        let gate = Arc::new(DamageGate::default());
        faults(&store).repair_gap = Some(gate.clone());
        let stream = {
            let (store, payload) = (store.clone(), payload.clone());
            tokio::spawn(async move { store.store_stream(std::io::Cursor::new(payload)).await })
        };
        {
            let gate = gate.clone();
            tokio::task::spawn_blocking(move || gate.wait_arrived())
                .await
                .unwrap();
        }
        // In the gap, one of the chunks the stream already placed leaves the store.
        let chunk = fanout_path(&dir.path().join("chunks"), &lost.to_string());
        fs::remove_file(&chunk).unwrap();
        gate.release();
        match stream.await.unwrap() {
            Err(BlobStoreError::PublicationLost { cid, .. }) => {
                assert_eq!(cid, stored.cid.to_string())
            }
            other => panic!(
                "a resumed stream named a lost chunk: {:?}",
                other.map(|s| s.cid)
            ),
        }
        assert!(
            !fanout_path(&dir.path().join("blobs"), &stored.cid.to_string()).exists(),
            "no marker names the lost chunk"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_resumed_single_chunk_stream_never_publishes_a_marker_for_collected_bytes() {
        let dir = private_dir();
        let store = Arc::new(BlobStore::open_owner(dir.path()).await.unwrap());
        let (payload, chunk) = payload_and_first_chunk();
        let cid = compute_bytes_cid(&chunk);
        store.store(&chunk).await.unwrap();
        let whole = store.store(&payload).await.unwrap();
        // C's entry is damaged, so streaming C again repairs it, releasing the operation lock.
        fs::write(
            dir.path().join("index").join(cid.to_string()),
            b"not the bound record",
        )
        .unwrap();
        let gate = Arc::new(DamageGate::default());
        faults(&store).repair_gap = Some(gate.clone());
        let stream = {
            let (store, chunk) = (store.clone(), chunk.clone());
            tokio::spawn(async move { store.store_stream(std::io::Cursor::new(chunk)).await })
        };
        {
            let gate = gate.clone();
            tokio::task::spawn_blocking(move || gate.wait_arrived())
                .await
                .unwrap();
        }
        // In the gap, P is deleted: no layout names C's chunk any more, and GC collects it.
        store.delete(&whole.cid).await.unwrap();
        let path = fanout_path(&dir.path().join("chunks"), &cid.to_string());
        assert!(!path.exists(), "the gap really lost C's bytes");
        gate.release();
        match stream.await.unwrap() {
            Ok(stored) => {
                assert_eq!(stored.cid, cid);
                assert_eq!(
                    compute_bytes_cid(&fs::read(&path).unwrap()),
                    cid,
                    "republished"
                );
                assert_eq!(&store.get(&cid).await.unwrap()[..], &chunk[..]);
                assert_eq!(store.exists(&cid).await, Exists::Verified);
            }
            Err(error) => assert!(
                matches!(error, BlobStoreError::PublicationLost { .. }),
                "a failure is typed: {error:?}"
            ),
        }
    }
}
