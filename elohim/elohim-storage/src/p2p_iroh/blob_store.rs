//! Thin wrapper over [`iroh_blobs::store::fs::FsStore`].
//!
//! The iroh key of a byte CID is its BLAKE3 digest: [`hash_for`] is
//! `Hash::from_bytes(*cid.digest())`, and [`cid_for`] the inverse. One digest, two
//! spellings, no second hash.
//!
//! **Not a payload store.** [`crate::blob_store::BlobStore`] is the one authoritative
//! payload store (C10); persistent iroh-blobs delivery is off this sprint (no
//! dual-write from the HTTP put path). A node in pure-iroh mode therefore has no byte
//! path and answers [`NoBytePath`] ("unavailable(no byte path)"), typed, rather than
//! a silent miss. FsStore as the store is a later item behind its receipts.
//!
//! API drift chokepoint: any breakage when bumping iroh-blobs versions
//! lands here, not in callers.

mod upgrade;

use std::path::Path;
use std::time::Duration;

use anyhow::Result;
use bytes::Bytes;
use futures::StreamExt;
use iroh_blobs::{
    store::fs::{options::Options, FsStore},
    store::GcConfig,
    Hash,
};

/// The iroh-blobs key of a byte CID: its BLAKE3-256 digest.
pub fn hash_for(cid: &elohim_epr::address::ByteCid) -> Hash {
    Hash::from_bytes(*cid.digest())
}

/// The byte CID an iroh-blobs key names.
pub fn cid_for(hash: &Hash) -> elohim_epr::address::ByteCid {
    elohim_epr::address::ByteCid::from_digest(*hash.as_bytes())
}

/// What a pure-iroh node answers for any byte request this sprint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("unavailable(no byte path) for {cid}")]
pub struct NoBytePath {
    pub cid: elohim_epr::address::ByteCid,
}

impl NoBytePath {
    /// The stable reason string carried on the wire.
    pub const REASON: &'static str = "unavailable(no byte path)";
}

/// The pure-iroh byte answer: always [`NoBytePath`] while persistent iroh-blobs
/// delivery is off.
pub fn pure_iroh_byte_answer(cid: &elohim_epr::address::ByteCid) -> Result<Bytes, NoBytePath> {
    Err(NoBytePath { cid: *cid })
}

/// How often the store collects blobs no tag names.
const GC_INTERVAL: Duration = Duration::from_secs(600);

/// Phase 2 wrapper around the iroh-blobs filesystem store.
#[derive(Debug, Clone)]
pub struct IrohBlobStore {
    inner: FsStore,
}

impl IrohBlobStore {
    /// Open or create the iroh-blobs store at `blobs_dir`. Creates the
    /// directory if missing. The store internally uses redb for metadata
    /// + filesystem for blob data — `blobs_dir` is the redb root.
    pub async fn load(blobs_dir: &Path) -> Result<Self> {
        if !blobs_dir.exists() {
            tokio::fs::create_dir_all(blobs_dir).await?;
        }
        Self::load_with_gc_interval(blobs_dir, GC_INTERVAL).await
    }

    /// [`Self::load`] with an explicit collection interval.
    pub async fn load_with_gc_interval(blobs_dir: &Path, interval: Duration) -> Result<Self> {
        if !blobs_dir.exists() {
            tokio::fs::create_dir_all(blobs_dir).await?;
        }
        let mut options = Options::new(blobs_dir);
        // Collection removes only blobs no tag names. Every blob this wrapper
        // adds is tagged, so nothing leaves until [`Self::forget`] drops its
        // tags; without collection, a forgotten blob's bytes would stay.
        options.gc = Some(GcConfig {
            interval,
            add_protected: None,
        });
        let path = blobs_dir.join("blobs.db");
        let path = tokio::task::spawn_blocking(move || {
            upgrade::metadata(&path)?;
            Ok::<_, anyhow::Error>(path)
        })
        .await??;
        let inner = FsStore::load_with_opts(path, options).await?;
        Ok(Self { inner })
    }

    /// Stop holding `hash`: drop every tag that names it. The bytes leave on
    /// the store's next collection run. Returns how many tags were dropped; 0
    /// means the store was not holding it.
    pub async fn forget(&self, hash: Hash) -> Result<usize> {
        let tags = self.inner.tags();
        let mut listed = std::pin::pin!(tags.list().await?);
        let mut names = Vec::new();
        while let Some(info) = listed.next().await {
            let info = info?;
            if info.hash == hash {
                names.push(info.name);
            }
        }
        for name in &names {
            tags.delete(name).await?;
        }
        Ok(names.len())
    }

    /// Add bytes to the store; returns the BLAKE3 hash. iroh-blobs creates
    /// a persistent tag automatically, so the blob is not subject to GC.
    pub async fn add_bytes(&self, data: Vec<u8>) -> Result<Hash> {
        let tag_info = self.inner.blobs().add_bytes(data).await?;
        Ok(tag_info.hash)
    }

    /// Read bytes for a known hash.
    pub async fn get_bytes(&self, hash: Hash) -> Result<Bytes> {
        let bytes = self.inner.blobs().get_bytes(hash).await?;
        Ok(bytes)
    }

    /// Whether the store currently holds the given hash. Errors propagate
    /// (rather than being collapsed to `false`) so transport-level issues
    /// don't masquerade as "not found".
    pub async fn has(&self, hash: Hash) -> Result<bool> {
        let present = self.inner.blobs().has(hash).await?;
        Ok(present)
    }

    /// Borrow the underlying iroh-blobs store. Phase 2 Task 2.2 mounts this
    /// on an iroh `Endpoint` via `BlobsProtocol`.
    pub fn inner(&self) -> &FsStore {
        &self.inner
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[tokio::test]
    async fn the_iroh_key_is_the_byte_cid_digest() {
        let bytes = b"one digest, two spellings".to_vec();
        let cid = elohim_epr::address::compute_bytes_cid(&bytes);
        let dir = tempdir().unwrap();
        let store = IrohBlobStore::load(&dir.path().join("blobs_iroh"))
            .await
            .unwrap();
        let hash = store.add_bytes(bytes).await.unwrap();
        assert_eq!(hash, hash_for(&cid));
        assert_eq!(cid_for(&hash), cid);
    }

    #[test]
    fn pure_iroh_mode_answers_no_byte_path_typed() {
        let cid = elohim_epr::address::compute_bytes_cid(b"wanted");
        let err = pure_iroh_byte_answer(&cid).unwrap_err();
        assert_eq!(err, NoBytePath { cid });
        assert!(err.to_string().starts_with(NoBytePath::REASON));
    }

    #[tokio::test]
    async fn a_forgotten_blob_leaves_on_the_next_collection_and_a_kept_one_stays() {
        let dir = tempdir().unwrap();
        let store = IrohBlobStore::load_with_gc_interval(
            &dir.path().join("blobs_iroh"),
            Duration::from_millis(200),
        )
        .await
        .unwrap();
        // Larger than the inline threshold, so each blob is a file on disk.
        let old = store.add_bytes(vec![1u8; 64 * 1024]).await.unwrap();
        // Added twice: two tags name one blob, and both must go.
        store.add_bytes(vec![1u8; 64 * 1024]).await.unwrap();
        let kept = store.add_bytes(vec![2u8; 64 * 1024]).await.unwrap();

        assert_eq!(store.forget(old).await.unwrap(), 2);
        assert_eq!(store.forget(old).await.unwrap(), 0, "nothing left to drop");

        let mut gone = false;
        for _ in 0..50 {
            tokio::time::sleep(Duration::from_millis(200)).await;
            if !store.has(old).await.unwrap() {
                gone = true;
                break;
            }
        }
        assert!(gone, "the forgotten blob is still held after collection");
        assert!(
            store.has(kept).await.unwrap(),
            "a tagged blob was collected"
        );
        assert_eq!(store.get_bytes(kept).await.unwrap().len(), 64 * 1024);
    }

    #[tokio::test]
    async fn add_then_get_round_trips() {
        let dir = tempdir().unwrap();
        let store = IrohBlobStore::load(&dir.path().join("blobs_iroh"))
            .await
            .unwrap();

        let payload = b"hello iroh blobs".to_vec();
        let hash = store.add_bytes(payload.clone()).await.unwrap();

        let got = store.get_bytes(hash).await.unwrap();
        assert_eq!(&got[..], &payload[..]);
    }

    #[tokio::test]
    async fn has_returns_false_for_unknown() {
        let dir = tempdir().unwrap();
        let store = IrohBlobStore::load(&dir.path().join("blobs_iroh"))
            .await
            .unwrap();

        // A hash with no corresponding blob.
        let unknown = Hash::new(b"nothing-stored-here");
        assert!(!store.has(unknown).await.unwrap());
    }

    #[tokio::test]
    async fn same_bytes_dedupe_to_same_hash() {
        let dir = tempdir().unwrap();
        let store = IrohBlobStore::load(&dir.path().join("blobs_iroh"))
            .await
            .unwrap();

        let payload = b"identical content".to_vec();
        let h1 = store.add_bytes(payload.clone()).await.unwrap();
        let h2 = store.add_bytes(payload.clone()).await.unwrap();
        assert_eq!(
            h1, h2,
            "BLAKE3 is content-addressed; same bytes => same hash"
        );
    }

    #[tokio::test]
    async fn creates_blobs_dir_if_missing() {
        let dir = tempdir().unwrap();
        let blobs_dir = dir.path().join("not-yet-created").join("blobs_iroh");
        assert!(!blobs_dir.exists());
        let _store = IrohBlobStore::load(&blobs_dir).await.unwrap();
        assert!(blobs_dir.exists());
    }

    #[tokio::test]
    async fn has_returns_true_after_add() {
        let dir = tempdir().unwrap();
        let store = IrohBlobStore::load(&dir.path().join("blobs_iroh"))
            .await
            .unwrap();

        let hash = store.add_bytes(b"present".to_vec()).await.unwrap();
        assert!(store.has(hash).await.unwrap());
    }
}
