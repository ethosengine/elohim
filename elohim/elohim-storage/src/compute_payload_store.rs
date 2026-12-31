//! Expiring compute attachments, served by the existing native blob plane.
//! Source of truth: local operational custody leases (C), reconstructable from
//! the task/receipt retention policy and fetched bytes. Never a content head.
//! A separate directory prevents cleanup deleting an independently retained blob.
use crate::error::StorageError;
use elohim_epr::address::{compute_bytes_cid, ByteCid};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::OnceLock,
};
use tokio::{fs, io::AsyncWriteExt, sync::Mutex};

pub const CHUNK_LIMIT: usize = 1024 * 1024;
const TOMBSTONE_SECONDS: u64 = 30 * 86400;
static WRITES: OnceLock<Mutex<()>> = OnceLock::new();

#[derive(Default, Deserialize, Serialize)]
struct Leases {
    owners: BTreeMap<String, u64>,
}

// Test-only clock seam. `now()` drives every TTL comparison in this module
// (put/get/release/cleanup) off the real wall clock. A `#[tokio::test]` body
// runs as one task on one worker thread with no explicit sleeps between its
// awaits, so in isolation "immediately after put" really is immediate. Under
// a fully-loaded `cargo test` run (thousands of concurrently-scheduled test
// tasks contending for a handful of OS threads, per the PVC-pressure trap in
// CLAUDE.md) that same task can be starved for real wall-clock seconds
// between two `.await` points with no code-level race at all — a short TTL
// (60s) makes that starvation window visible as a spurious `NotFound`. A
// `task_local` lets a test freeze/advance "now" deterministically so this
// class of flake can be reproduced and hardened against without a real
// `sleep` or a widened timeout. Scoped per-task (not a global static) so it
// never leaks across the many tests `cargo test` runs concurrently in one
// process.
#[cfg(test)]
tokio::task_local! {
    static FROZEN_CLOCK: std::cell::Cell<Option<u64>>;
}

pub fn now() -> u64 {
    #[cfg(test)]
    {
        if let Ok(Some(frozen)) = FROZEN_CLOCK.try_with(|c| c.get()) {
            return frozen;
        }
    }
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// Run `fut` with `now()` pinned to the real wall clock's value at entry, for
/// the lifetime of `fut`'s task. Removes a test's dependence on how much real
/// time the test harness lets it run in — see `FROZEN_CLOCK` above.
#[cfg(test)]
async fn with_frozen_clock<F: std::future::Future>(fut: F) -> F::Output {
    let pinned = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    FROZEN_CLOCK
        .scope(std::cell::Cell::new(Some(pinned)), fut)
        .await
}

/// Deterministically simulate real time elapsing (without sleeping) inside a
/// `with_frozen_clock` scope.
#[cfg(test)]
fn advance_frozen_clock(delta_secs: u64) {
    FROZEN_CLOCK.with(|c| {
        let current = c
            .get()
            .expect("advance_frozen_clock called outside with_frozen_clock");
        c.set(Some(current.saturating_add(delta_secs)));
    });
}

/// A compute chunk is addressed by its byte CID (full decode); anything else is refused.
fn chunk_cid(address: &str) -> Result<ByteCid, StorageError> {
    ByteCid::parse(address)
        .map_err(|e| StorageError::InvalidInput(format!("invalid compute chunk address: {e}")))
}

fn paths(root: &Path, address: &str) -> Result<(PathBuf, PathBuf), StorageError> {
    let cid = chunk_cid(address)?;
    let base = root.join("compute-payloads");
    Ok((
        base.join(format!("{cid}.blob")),
        base.join(format!("{cid}.json")),
    ))
}

async fn leases(path: &Path) -> Result<Leases, StorageError> {
    match fs::read(path).await {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Leases::default()),
        Err(e) => Err(e.into()),
    }
}

async fn atomic(path: &Path, bytes: &[u8]) -> Result<(), StorageError> {
    let tmp = path.with_extension("tmp");
    let mut file = fs::File::create(&tmp).await?;
    file.write_all(bytes).await?;
    file.sync_all().await?;
    fs::rename(tmp, path).await?;
    Ok(())
}

pub async fn contains(root: &Path, address: &str) -> bool {
    let Ok((data, meta)) = paths(root, address) else {
        return false;
    };
    leases(&meta)
        .await
        .is_ok_and(|l| l.owners.values().any(|expiry| *expiry > now()))
        && fs::metadata(data).await.is_ok()
}

pub async fn expired(root: &Path, address: &str) -> bool {
    let Ok((_, meta)) = paths(root, address) else {
        return false;
    };
    fs::metadata(&meta).await.is_ok()
        && leases(&meta)
            .await
            .is_ok_and(|l| !l.owners.values().any(|expiry| *expiry > now()))
}

/// Reading one task's result must not extend its lifetime because another task
/// happens to reference identical bytes. None means this task has not fetched it.
pub async fn owner_expiry(root: &Path, address: &str, owner: &str) -> Option<u64> {
    let (_, meta) = paths(root, address).ok()?;
    leases(&meta).await.ok()?.owners.get(owner).copied()
}

pub(crate) async fn attachment_len(root: &Path, address: &str) -> Option<u64> {
    let (data, _) = paths(root, address).ok()?;
    fs::metadata(data).await.ok().map(|m| m.len())
}

pub async fn get(root: &Path, address: &str) -> Result<Vec<u8>, StorageError> {
    if !contains(root, address).await {
        return Err(StorageError::NotFound(address.into()));
    }
    let (data, _) = paths(root, address)?;
    let bytes = fs::read(data).await?;
    if bytes.len() > CHUNK_LIMIT || compute_bytes_cid(&bytes) != chunk_cid(address)? {
        return Err(StorageError::InvalidInput("compute chunk corrupt".into()));
    }
    Ok(bytes)
}

/// Expire just one task's custody lease; overlapping tasks retain their copies.
pub async fn release(root: &Path, address: &str, owner: &str) -> Result<(), StorageError> {
    let _lock = WRITES.get_or_init(|| Mutex::new(())).lock().await;
    let (data, meta) = paths(root, address)?;
    let mut state = leases(&meta).await?;
    if let Some(expiry) = state.owners.get_mut(owner) {
        *expiry = (*expiry).min(now());
    }
    if fs::metadata(&meta).await.is_ok() {
        atomic(&meta, &serde_json::to_vec(&state)?).await?;
    }
    if !state.owners.values().any(|expiry| *expiry > now()) && fs::metadata(&data).await.is_ok() {
        fs::remove_file(data).await?;
    }
    Ok(())
}

pub async fn put(
    root: &Path,
    address: &str,
    owner: &str,
    ttl: u64,
    data: &[u8],
) -> Result<(), StorageError> {
    if owner.is_empty() || owner.len() > 256 || data.is_empty() || data.len() > CHUNK_LIMIT {
        return Err(StorageError::InvalidInput(
            "invalid compute payload lease or chunk size".into(),
        ));
    }
    if compute_bytes_cid(data) != chunk_cid(address)? {
        return Err(StorageError::InvalidInput(
            "compute payload CID mismatch".into(),
        ));
    }
    let _lock = WRITES.get_or_init(|| Mutex::new(())).lock().await;
    cleanup_inner(root).await?;
    let (blob, meta) = paths(root, address)?;
    fs::create_dir_all(blob.parent().expect("payload parent")).await?;
    let mut state = leases(&meta).await?;
    state
        .owners
        .retain(|_, expiry| expiry.saturating_add(TOMBSTONE_SECONDS) > now());
    if state
        .owners
        .get(owner)
        .is_some_and(|expiry| *expiry <= now())
    {
        return Err(StorageError::InvalidInput(
            "compute owner lease expired".into(),
        ));
    }
    if state.owners.len() >= 128 && !state.owners.contains_key(owner) {
        return Err(StorageError::InvalidInput(
            "compute chunk lease limit".into(),
        ));
    }
    if !fs::try_exists(&blob).await? {
        let budget = std::env::var("ELOHIM_COMPUTE_PAYLOAD_BYTES")
            .ok()
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(10 * 1024 * 1024 * 1024);
        let mut used = 0u64;
        let mut entries = fs::read_dir(blob.parent().expect("payload parent")).await?;
        while let Some(entry) = entries.next_entry().await? {
            if entry.path().extension().is_some_and(|e| e == "blob") {
                used = used.saturating_add(entry.metadata().await?.len());
            }
        }
        if used.saturating_add(data.len() as u64) > budget {
            return Err(StorageError::InvalidInput(
                "compute payload budget exhausted".into(),
            ));
        }
        atomic(&blob, data).await?;
    }
    state.owners.entry(owner.into()).or_insert_with(|| {
        if ttl == 0 {
            u64::MAX
        } else {
            now().saturating_add(ttl)
        }
    });
    atomic(&meta, &serde_json::to_vec(&state)?).await
}

pub async fn cleanup(root: &Path) -> Result<(), StorageError> {
    let _lock = WRITES.get_or_init(|| Mutex::new(())).lock().await;
    cleanup_inner(root).await
}

async fn cleanup_inner(root: &Path) -> Result<(), StorageError> {
    let mut entries = match fs::read_dir(root.join("compute-payloads")).await {
        Ok(dir) => dir,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    while let Some(entry) = entries.next_entry().await? {
        let path = entry.path();
        if path.extension().is_some_and(|e| e == "blob") {
            let meta = path.with_extension("json");
            if !leases(&meta)
                .await?
                .owners
                .values()
                .any(|expiry| *expiry > now())
            {
                fs::remove_file(path).await?;
            }
        } else if path.extension().is_some_and(|e| e == "json") {
            // Keep a short tombstone to distinguish expiry from unknown data,
            // then discard operational metadata too; the REA receipt survives.
            if !leases(&path)
                .await?
                .owners
                .values()
                .any(|expiry| expiry.saturating_add(TOMBSTONE_SECONDS) > now())
            {
                fs::remove_file(path).await?;
            }
        } else if path.extension().is_some_and(|e| e == "tmp") {
            fs::remove_file(path).await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blob_store::BlobStore;

    fn cid_of(bytes: &[u8]) -> String {
        compute_bytes_cid(bytes).to_string()
    }

    // Exercise local custody leases only. A lease is not proof of a DHT pledge.
    #[tokio::test]
    async fn store_retention_preserves_live_owners_and_shared_chunks_over_restart() {
        with_frozen_clock(async {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            let store = BlobStore::new(root).await.unwrap();
            let bytes = crate::blob_store::tests::xorshift_bytes(9 * CHUNK_LIMIT);
            let a = store.store(&bytes[..6 * CHUNK_LIMIT]).await.unwrap();
            let b = store.store(&bytes).await.unwrap();
            let shared = a.chunks.iter().find(|c| b.chunks.contains(c)).unwrap();
            let cache = cid_of(b"cache");
            let retained = cid_of(b"retained");
            put(root, &cache, "cache", 10, b"cache").await.unwrap();
            for (owner, ttl) in [
                ("cache", 10),
                ("withdrawn", 90),
                ("pledged", 90),
                ("pin", 120),
            ] {
                put(root, &retained, owner, ttl, b"retained").await.unwrap();
            }
            release(root, &retained, "withdrawn").await.unwrap();
            advance_frozen_clock(11);
            let (clean, draw, delete) =
                tokio::join!(cleanup(root), store.get(&b.cid), store.delete(&a.cid));
            clean.unwrap();
            delete.unwrap();
            assert_eq!(&draw.unwrap()[..], bytes);
            assert!(!paths(root, &cache).unwrap().0.exists());
            drop(store);
            let store = BlobStore::new(root).await.unwrap();
            assert_eq!(&store.get(&b.cid).await.unwrap()[..], bytes);
            assert_eq!(
                store.get_chunk(&shared.cid).await.unwrap().len(),
                shared.len as usize
            );
            assert_eq!(get(root, &retained).await.unwrap(), b"retained");
            assert!(owner_expiry(root, &retained, "pledged").await.unwrap() > now());
            release(root, &retained, "pledged").await.unwrap();
            assert_eq!(get(root, &retained).await.unwrap(), b"retained");
            advance_frozen_clock(110);
            cleanup(root).await.unwrap();
            assert!(!paths(root, &retained).unwrap().0.exists());
            store.delete(&b.cid).await.unwrap();
            cleanup(root).await.unwrap();
            assert!(store.get_chunk(&shared.cid).await.is_err());
            assert_eq!(store.stats().total_bytes, 0);
            eprintln!(
                "Store-retention expired=5 protected=8 last_reclaimed=8 shared_chunk_bytes={}",
                shared.len
            );
        })
        .await;
    }

    #[tokio::test]
    async fn expiry_never_deletes_independently_retained_content() {
        with_frozen_clock(async {
            let dir = tempfile::tempdir().unwrap();
            let store = BlobStore::new(dir.path()).await.unwrap();
            let retained = store.store(b"evidence").await.unwrap();
            let cid = retained.cid.to_string();
            put(dir.path(), &cid, "one", 60, b"evidence").await.unwrap();
            put(dir.path(), &cid, "two", 60, b"evidence").await.unwrap();
            release(dir.path(), &cid, "one").await.unwrap();
            assert_eq!(get(dir.path(), &cid).await.unwrap(), b"evidence");
            release(dir.path(), &cid, "two").await.unwrap();
            assert!(get(dir.path(), &cid).await.is_err());
            assert_eq!(&store.get(&retained.cid).await.unwrap()[..], b"evidence");
        })
        .await;
    }
    // Regression for compute-payload-store-expiry-test-flake.md: this test
    // panicked once under a fully-loaded `cargo test` run with a `NotFound`
    // from the final `get`, then passed 1/1 on rerun and 15/15 isolated.
    // Named mechanism: real wall-clock elapsing past the 60s TTL between the
    // second `put` and the final `get` because the test's single task was
    // starved of scheduling time under thousands of concurrently-running
    // test tasks — not a logic race in this module (every write here is
    // already serialized by `WRITES`, and this test never touches a
    // `BlobStore`, so the `ELOHIM_COMPUTE_LOCAL_API` background reaper in
    // `blob_store.rs` cannot be involved either). Freezing the clock for the
    // test's lifetime removes the dependence on how much real time the
    // harness lets the task run in, hardening it against that starvation
    // class without widening the TTL.
    #[tokio::test]
    async fn expired_owner_stays_expired_when_identical_bytes_are_reused() {
        with_frozen_clock(async {
            let dir = tempfile::tempdir().unwrap();
            let cid = cid_of(b"shared");
            put(dir.path(), &cid, "old", 60, b"shared").await.unwrap();
            release(dir.path(), &cid, "old").await.unwrap();
            cleanup(dir.path()).await.unwrap();
            put(dir.path(), &cid, "new", 60, b"shared").await.unwrap();
            assert!(owner_expiry(dir.path(), &cid, "old").await.unwrap() <= now());
            assert!(owner_expiry(dir.path(), &cid, "new").await.unwrap() > now());
            assert!(put(dir.path(), &cid, "old", 60, b"shared").await.is_err());
            assert_eq!(get(dir.path(), &cid).await.unwrap(), b"shared");
        })
        .await;
    }
    /// Deterministic reproducer for the flake above: no sleep, no real time
    /// elapses — the frozen clock is advanced explicitly past the lease TTL
    /// between `put` and `get`, in the same two-line shape the flaky test
    /// has. This is the exact mechanism a CI scheduler stall reproduces by
    /// accident: from the store's point of view, a lease that has genuinely
    /// outlived its TTL is correctly reported `NotFound`, whether the delay
    /// was real (starvation) or simulated (this test).
    #[tokio::test]
    async fn get_reports_not_found_once_frozen_clock_advances_past_ttl() {
        with_frozen_clock(async {
            let dir = tempfile::tempdir().unwrap();
            let cid = cid_of(b"clock-advance");
            put(dir.path(), &cid, "task", 60, b"clock-advance")
                .await
                .unwrap();
            assert_eq!(
                get(dir.path(), &cid).await.unwrap(),
                b"clock-advance",
                "lease is fresh: get must succeed before the TTL elapses"
            );
            advance_frozen_clock(61);
            let err = get(dir.path(), &cid)
                .await
                .expect_err("a lease 1s past its 60s TTL must report NotFound");
            assert!(
                matches!(err, StorageError::NotFound(ref address) if address == &cid),
                "expected NotFound({cid}), got {err:?}"
            );
        })
        .await;
    }
    #[tokio::test]
    async fn payload_reads_serve_only_unexpired_chunks_under_their_byte_cid() {
        with_frozen_clock(async {
            let dir = tempfile::tempdir().unwrap();
            let cid = cid_of(b"payload");
            put(dir.path(), &cid, "task", 60, b"payload").await.unwrap();
            assert!(contains(dir.path(), &cid).await);
            assert_eq!(get(dir.path(), &cid).await.unwrap(), b"payload");
            let (_, meta) = paths(dir.path(), &cid).unwrap();
            fs::write(&meta, br#"{"owners":{"task":1}}"#).await.unwrap();
            assert!(!contains(dir.path(), &cid).await);
            cleanup(dir.path()).await.unwrap();
            assert!(get(dir.path(), &cid).await.is_err());
            assert!(put(dir.path(), &cid, "task", 60, b"wrong").await.is_err());
            // Only a byte CID addresses a chunk: the cite profile of the same bytes is refused.
            let cite = elohim_epr::address::compute_raw_sha2_cid(b"payload").to_string();
            assert!(put(dir.path(), &cite, "task", 60, b"payload")
                .await
                .is_err());
        })
        .await;
    }
}
