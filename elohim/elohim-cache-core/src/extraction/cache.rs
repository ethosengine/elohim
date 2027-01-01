//! ExtractionCache — TTL + budget governed cache wrapping a CacheBackend
//!
//! Manages extracted app files with:
//! - TTL-based expiry (hot items stay, cold items expire)
//! - Budget enforcement (evict LRA apps when over budget)
//! - Hash-based invalidation (stale extractions auto-evict)

use std::collections::HashMap;
use std::sync::Mutex;
use tokio::sync::{broadcast, RwLock};

use super::backend::CacheBackend;
use super::CacheError;
// `ExtractionCacheConfig` lives in the sibling `config` module, which is NOT
// gated on `native`: it is plain serde data that the storage node's boot
// `Config` embeds as a field, and `elohim-settings` (runtime-free, boundary
// test denies tokio) cannot enable `native` to reach it. Same type, same path.
use super::ExtractionCacheConfig;

/// Metadata for a cached app extraction.
#[derive(Debug, Clone)]
pub struct AppCacheEntry {
    /// Blob hash this extraction was derived from
    pub blob_hash: String,
    /// When the extraction was cached (unix timestamp secs)
    pub extracted_at: u64,
    /// Last time any file from this app was accessed (unix timestamp secs)
    pub last_accessed: u64,
    /// Total size of all extracted files in bytes
    pub total_size: u64,
    /// The bundle's file names, in archive order
    pub files: Vec<String>,
}

/// What a current extraction answers for one requested file.
#[derive(Debug, PartialEq, Eq)]
pub enum CachedFile {
    /// The file's bytes.
    Found(Vec<u8>),
    /// The bundle is extracted and holds no such file.
    Absent,
    /// The cache cannot say: the bundle is not extracted at this address, has
    /// expired, or a file it lists could not be read.
    Unknown,
}

/// Extraction cache — serves pre-extracted content from a CacheBackend.
///
/// Wraps a `CacheBackend` with an in-memory index for fast lookups,
/// TTL-based expiry, budget enforcement, and blob hash validation.
pub struct ExtractionCache {
    backend: Box<dyn CacheBackend>,
    index: RwLock<HashMap<String, AppCacheEntry>>,
    /// One writer from budget check through publication. The per-app flight
    /// coalesces downloads but different apps share the same byte budget.
    /// Readers of other apps can proceed during backend writes.
    publication: tokio::sync::Mutex<()>,
    config: ExtractionCacheConfig,
    /// In-flight extractions: app_id → broadcast sender.
    /// First request extracts, concurrent requests wait on the broadcast.
    /// Uses std::sync::Mutex (not tokio) because held only for HashMap insert/remove.
    in_flight: Mutex<HashMap<String, broadcast::Sender<()>>>,
}

impl ExtractionCache {
    /// Create a new extraction cache with the given backend and config.
    pub fn new(backend: Box<dyn CacheBackend>, config: ExtractionCacheConfig) -> Self {
        Self {
            backend,
            index: RwLock::new(HashMap::new()),
            publication: tokio::sync::Mutex::new(()),
            config,
            in_flight: Mutex::new(HashMap::new()),
        }
    }

    /// Acquire extraction rights for an app_id.
    ///
    /// Returns `Ok(None)` if this caller is the first (should extract).
    /// Returns `Ok(Some(receiver))` if another caller is already extracting (wait on it).
    /// The caller who gets None MUST call `finish_extraction()` when done.
    pub fn begin_extraction(&self, app_id: &str) -> Option<broadcast::Receiver<()>> {
        let mut in_flight = self.in_flight.lock().unwrap();
        if let Some(tx) = in_flight.get(app_id) {
            // Someone is already extracting — subscribe to their broadcast
            Some(tx.subscribe())
        } else {
            // We're first — register ourselves
            let (tx, _) = broadcast::channel(1);
            in_flight.insert(app_id.to_string(), tx);
            None
        }
    }

    /// Signal that extraction is complete. All waiters receive the notification.
    fn finish_extraction(&self, app_id: &str) {
        let mut in_flight = self.in_flight.lock().unwrap();
        if let Some(tx) = in_flight.remove(app_id) {
            // Notify all waiters — ignore errors (no receivers is fine)
            let _ = tx.send(());
        }
    }

    /// Create a drop guard that calls finish_extraction on all exit paths.
    /// Prevents deadlock when early returns skip explicit cleanup.
    pub fn extraction_guard(&self, app_id: &str) -> ExtractionGuard<'_> {
        ExtractionGuard {
            cache: self,
            app_id: app_id.to_string(),
        }
    }

    /// Check if an app's extraction is current (matching hash, not expired).
    pub async fn is_current(&self, app_id: &str, blob_cid: &str) -> bool {
        let index = self.index.read().await;
        match index.get(app_id) {
            Some(entry) => entry.blob_hash == blob_cid && !self.is_expired(entry),
            None => false,
        }
    }

    /// Get a cached file from an extracted app.
    ///
    /// Returns the file bytes, or None on cache miss.
    /// Touches the app's last_accessed timestamp on hit.
    pub async fn get_file(&self, app_id: &str, file_path: &str) -> Option<Vec<u8>> {
        // A concurrent replacement may publish a different bundle under
        // the same path during the backend read. Recheck before serving it.
        let expected = {
            let index = self.index.read().await;
            let entry = index.get(app_id).filter(|entry| !self.is_expired(entry))?;
            entry.blob_hash.clone()
        };
        self.read_file(app_id, file_path, &expected).await
    }

    /// Look up `file_path` in the extraction of `blob_cid`: by its own path
    /// first, else the first listed name that `matches`.
    pub async fn find_file(
        &self,
        app_id: &str,
        blob_cid: &str,
        file_path: &str,
        matches: impl Fn(&str) -> bool,
    ) -> CachedFile {
        if !self.is_current(app_id, blob_cid).await {
            return CachedFile::Unknown;
        }
        if let Some(data) = self.read_file(app_id, file_path, blob_cid).await {
            return CachedFile::Found(data);
        }
        let listed = {
            let index = self.index.read().await;
            match index.get(app_id) {
                Some(entry) if entry.blob_hash == blob_cid && !self.is_expired(entry) => {
                    entry.files.iter().find(|name| matches(name)).cloned()
                }
                _ => return CachedFile::Unknown,
            }
        };
        let Some(name) = listed else {
            return CachedFile::Absent;
        };
        match self.read_file(app_id, &name, blob_cid).await {
            Some(data) => CachedFile::Found(data),
            None => CachedFile::Unknown,
        }
    }

    /// Read one file of the extraction of `expected`, touching its last access.
    async fn read_file(&self, app_id: &str, file_path: &str, expected: &str) -> Option<Vec<u8>> {
        let key = format!("{}/{}", app_id, file_path);
        match self.backend.get(&key).await {
            Ok(Some(data)) => {
                // Touch last_accessed
                let mut index = self.index.write().await;
                let entry = index.get_mut(app_id)?;
                if entry.blob_hash != expected || self.is_expired(entry) {
                    return None;
                }
                entry.last_accessed = now_secs();
                Some(data)
            }
            _ => None,
        }
    }

    /// Cache all extracted files for an app.
    ///
    /// `files` is a vec of (relative_path, bytes) pairs from ZIP extraction.
    /// Enforces budget — may evict other apps to make room.
    pub async fn put_app(
        &self,
        app_id: &str,
        blob_cid: &str,
        files: Vec<(String, Vec<u8>)>,
    ) -> Result<(), CacheError> {
        let total_size: u64 = files.iter().map(|(_, data)| data.len() as u64).sum();
        let names: Vec<String> = files.iter().map(|(name, _)| name.clone()).collect();

        // Check single-app budget
        if total_size > self.config.budget_bytes {
            return Err(CacheError::BudgetExceeded {
                limit: self.config.budget_bytes,
                requested: total_size,
            });
        }

        let _publication = self.publication.lock().await;
        // Reclaim the previous version first so it cannot push a still-live
        // neighboring app out of the cache during an equal-sized replacement.
        self.remove_app(app_id).await?;
        self.enforce_budget(total_size).await?;

        // Write all files
        for (path, data) in files {
            let key = format!("{}/{}", app_id, path);
            self.backend.put(&key, data).await?;
        }

        // Update index
        let now = now_secs();
        let mut index = self.index.write().await;
        index.insert(
            app_id.to_string(),
            AppCacheEntry {
                blob_hash: blob_cid.to_string(),
                extracted_at: now,
                last_accessed: now,
                total_size,
                files: names,
            },
        );

        Ok(())
    }

    /// Evict an app's cached files.
    ///
    /// The prefix delete is UNCONDITIONAL — deliberately not gated on the index
    /// entry existing. `put_app` removes the index entry BEFORE it writes and
    /// re-inserts it only on success, so any failed `put_app` leaves files on
    /// disk with no index entry. Gating the delete on `index.remove(..).is_some()`
    /// then made the NEXT `put_app` skip the delete and write the new bundle ON
    /// TOP of the orphaned one: every file present in the old bundle but absent
    /// from the new one survived and was served, under an index entry claiming
    /// the new blob hash. `delete_prefix` is a no-op on a missing path
    /// (`disk.rs` returns `Ok(0)`), so this costs nothing in the common case.
    pub async fn evict_app(&self, app_id: &str) -> Result<(), CacheError> {
        let _publication = self.publication.lock().await;
        self.remove_app(app_id).await
    }

    /// Caller holds the publication lock.
    async fn remove_app(&self, app_id: &str) -> Result<(), CacheError> {
        self.index.write().await.remove(app_id);
        // delete_prefix expects the app directory prefix
        let prefix = format!("{}/", app_id);
        self.backend.delete_prefix(&prefix).await?;
        Ok(())
    }

    /// Evict every extraction made from `blob_cid`, whatever key it was
    /// cached under. Returns how many were evicted.
    pub async fn evict_blob(&self, blob_cid: &str) -> Result<usize, CacheError> {
        let _publication = self.publication.lock().await;
        let app_ids: Vec<String> = {
            let index = self.index.read().await;
            index
                .iter()
                .filter(|(_, entry)| entry.blob_hash == blob_cid)
                .map(|(app_id, _)| app_id.clone())
                .collect()
        };
        for app_id in &app_ids {
            self.remove_app(app_id).await?;
        }
        Ok(app_ids.len())
    }

    /// Get cache statistics.
    pub async fn stats(&self) -> ExtractionCacheStats {
        let index = self.index.read().await;
        let cached_apps = index.len() as u32;
        let total_cached_bytes: u64 = index.values().map(|e| e.total_size).sum();
        ExtractionCacheStats {
            cached_apps,
            total_cached_bytes,
            budget_bytes: self.config.budget_bytes,
            ttl_secs: self.config.ttl_secs,
        }
    }

    /// Returns blob hashes of all currently cached (non-expired) extractions.
    /// Used for capability advertisement — tells peers which content
    /// this node can serve file-by-file right now.
    pub async fn ready_content_hashes(&self) -> Vec<String> {
        let index = self.index.read().await;
        index
            .values()
            .filter(|entry| !self.is_expired(entry))
            .map(|entry| entry.blob_hash.clone())
            .collect()
    }

    // --- Private helpers ---

    fn is_expired(&self, entry: &AppCacheEntry) -> bool {
        let age = now_secs().saturating_sub(entry.last_accessed);
        age > self.config.ttl_secs
    }

    /// Evict least-recently-accessed apps until there's room for `needed_bytes`.
    async fn enforce_budget(&self, needed_bytes: u64) -> Result<(), CacheError> {
        let mut index = self.index.write().await;
        let current_size: u64 = index.values().map(|e| e.total_size).sum();

        let target = current_size.saturating_sub(self.config.budget_bytes - needed_bytes);
        if target == 0 {
            return Ok(());
        }

        // Sort by last_accessed ascending (oldest first)
        let mut apps: Vec<(String, u64, u64)> = index
            .iter()
            .map(|(id, e)| (id.clone(), e.last_accessed, e.total_size))
            .collect();
        apps.sort_by_key(|(_, accessed, _)| *accessed);

        let mut freed = 0u64;

        for (app_id, _, size) in &apps {
            if freed >= target {
                break;
            }
            let prefix = format!("{}/", app_id);
            self.backend.delete_prefix(&prefix).await?;
            index.remove(app_id);
            freed += size;
        }

        Ok(())
    }
}

/// Cache statistics snapshot.
#[derive(Debug, Clone)]
pub struct ExtractionCacheStats {
    pub cached_apps: u32,
    pub total_cached_bytes: u64,
    pub budget_bytes: u64,
    pub ttl_secs: u64,
}

/// Drop guard that ensures finish_extraction is called on all exit paths.
/// Prevents deadlock when early returns skip explicit cleanup.
pub struct ExtractionGuard<'a> {
    cache: &'a ExtractionCache,
    app_id: String,
}

impl Drop for ExtractionGuard<'_> {
    fn drop(&mut self) {
        self.cache.finish_extraction(&self.app_id);
    }
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
mod tests {
    use super::super::disk::DiskBackend;
    use super::*;

    async fn test_cache(ttl: u64, budget: u64) -> (ExtractionCache, tempfile::TempDir) {
        let tmp = tempfile::tempdir().unwrap();
        let backend = DiskBackend::new(tmp.path().to_path_buf()).await.unwrap();
        let config = ExtractionCacheConfig {
            enabled: true,
            budget_bytes: budget,
            ttl_secs: ttl,
            cache_dir: tmp.path().to_path_buf(),
        };
        (ExtractionCache::new(Box::new(backend), config), tmp)
    }

    fn sample_files() -> Vec<(String, Vec<u8>)> {
        vec![
            ("index.html".into(), b"<html>hello</html>".to_vec()),
            ("js/main.js".into(), b"console.log('hi')".to_vec()),
            ("css/style.css".into(), b"body { margin: 0 }".to_vec()),
        ]
    }

    #[tokio::test]
    async fn test_put_and_get_file() {
        let (cache, _tmp) = test_cache(3600, 1024 * 1024).await;
        cache
            .put_app("app1", "hash-abc", sample_files())
            .await
            .unwrap();

        let html = cache.get_file("app1", "index.html").await;
        assert_eq!(html, Some(b"<html>hello</html>".to_vec()));

        let js = cache.get_file("app1", "js/main.js").await;
        assert_eq!(js, Some(b"console.log('hi')".to_vec()));
    }

    #[tokio::test]
    async fn a_failed_put_leaves_no_orphan_files_for_the_next_put_to_inherit() {
        // Reproduces the shape a failed `put_app` leaves behind: files on disk
        // with NO index entry (put_app removes the entry before writing and
        // restores it only on success). The next put_app used to SKIP the
        // prefix delete in that state — because `index.remove()` returned None
        // — and wrote the new bundle on top of the orphan.
        let (cache, _tmp) = test_cache(3600, 1024 * 1024).await;
        cache
            .put_app("app1", "hash-v1", sample_files())
            .await
            .unwrap();

        // Simulate the post-failure state: entry gone, files still on disk.
        cache.index.write().await.remove("app1");
        assert_eq!(
            cache.get_file("app1", "js/main.js").await,
            None,
            "no index entry -> reads miss, but the BYTES are still there"
        );

        // A v2 bundle that does NOT contain js/main.js.
        let v2 = vec![("index.html".to_string(), b"<html>v2</html>".to_vec())];
        cache.put_app("app1", "hash-v2", v2).await.unwrap();

        assert_eq!(
            cache.get_file("app1", "index.html").await,
            Some(b"<html>v2</html>".to_vec())
        );
        assert_eq!(
            cache.get_file("app1", "js/main.js").await,
            None,
            "the orphaned v1 file must NOT survive into the v2 extraction"
        );
    }

    #[tokio::test]
    async fn the_extraction_flight_grants_rights_to_exactly_one_caller() {
        // The contract `serve_app_file`'s coalescing loop depends on: while an
        // extraction is registered every other caller is told to wait, and once
        // it finishes, a re-entering waiter becomes the single new extractor.
        // Before 2026-08-21 a waiter whose post-wait cache re-check missed fell
        // through and extracted WITHOUT re-entering, so every waiter became a
        // simultaneous extractor and their concurrent put_app calls raced.
        let (cache, _tmp) = test_cache(3600, 1024 * 1024).await;

        assert!(
            cache.begin_extraction("app1").is_none(),
            "first caller owns the flight"
        );
        assert!(
            cache.begin_extraction("app1").is_some(),
            "second caller must WAIT, not extract"
        );
        assert!(cache.begin_extraction("app1").is_some(), "and a third");

        cache.finish_extraction("app1");

        assert!(
            cache.begin_extraction("app1").is_none(),
            "after finish, a re-entering waiter becomes the new sole extractor"
        );
        assert!(
            cache.begin_extraction("app1").is_some(),
            "and everyone else waits on IT — never a second concurrent extractor"
        );
    }

    #[tokio::test]
    async fn test_get_missing_app_returns_none() {
        let (cache, _tmp) = test_cache(3600, 1024 * 1024).await;
        assert_eq!(cache.get_file("nonexistent", "index.html").await, None);
    }

    #[tokio::test]
    async fn test_is_current_with_matching_hash() {
        let (cache, _tmp) = test_cache(3600, 1024 * 1024).await;
        cache
            .put_app("app1", "hash-abc", sample_files())
            .await
            .unwrap();

        assert!(cache.is_current("app1", "hash-abc").await);
        assert!(!cache.is_current("app1", "hash-different").await);
        assert!(!cache.is_current("nonexistent", "hash-abc").await);
    }

    #[tokio::test]
    async fn a_current_extraction_knows_which_files_it_does_not_hold() {
        let (cache, tmp) = test_cache(3600, 1024 * 1024).await;
        let find = |blob: &'static str, path: &'static str| {
            cache.find_file("app1", blob, path, move |name| name.ends_with(path))
        };
        assert_eq!(find("hash-abc", "none.js").await, CachedFile::Unknown);
        cache
            .put_app("app1", "hash-abc", sample_files())
            .await
            .unwrap();

        let main = CachedFile::Found(b"console.log('hi')".to_vec());
        assert_eq!(find("hash-abc", "js/main.js").await, main);
        assert_eq!(find("hash-abc", "main.js").await, main, "found by its end");
        assert_eq!(find("hash-abc", "none.js").await, CachedFile::Absent);
        assert_eq!(find("hash-other", "none.js").await, CachedFile::Unknown);

        // A listed file that cannot be read is not reported absent.
        std::fs::remove_file(tmp.path().join("app1/js/main.js")).unwrap();
        assert_eq!(find("hash-abc", "js/main.js").await, CachedFile::Unknown);
    }

    #[tokio::test]
    async fn test_evict_app() {
        let (cache, _tmp) = test_cache(3600, 1024 * 1024).await;
        cache
            .put_app("app1", "hash-abc", sample_files())
            .await
            .unwrap();

        cache.evict_app("app1").await.unwrap();
        assert_eq!(cache.get_file("app1", "index.html").await, None);
        assert!(!cache.is_current("app1", "hash-abc").await);
    }

    #[tokio::test]
    async fn test_hash_mismatch_triggers_re_extraction() {
        let (cache, _tmp) = test_cache(3600, 1024 * 1024).await;
        cache
            .put_app("app1", "hash-v1", sample_files())
            .await
            .unwrap();

        // Simulate re-seed with new hash
        assert!(!cache.is_current("app1", "hash-v2").await);

        // Put with new hash evicts old
        let new_files = vec![("index.html".into(), b"<html>v2</html>".to_vec())];
        cache.put_app("app1", "hash-v2", new_files).await.unwrap();

        assert!(cache.is_current("app1", "hash-v2").await);
        assert_eq!(
            cache.get_file("app1", "index.html").await,
            Some(b"<html>v2</html>".to_vec())
        );
    }

    #[tokio::test]
    async fn test_budget_eviction() {
        // Budget of 100 bytes
        let (cache, _tmp) = test_cache(3600, 100).await;

        // App1: 50 bytes
        let files1 = vec![("data.bin".into(), vec![0u8; 50])];
        cache.put_app("app1", "h1", files1).await.unwrap();

        // App2: 60 bytes — exceeds budget, should evict app1
        let files2 = vec![("data.bin".into(), vec![1u8; 60])];
        cache.put_app("app2", "h2", files2).await.unwrap();

        // App1 should be evicted
        assert_eq!(cache.get_file("app1", "data.bin").await, None);
        // App2 should exist
        assert!(cache.get_file("app2", "data.bin").await.is_some());
    }

    #[tokio::test]
    async fn updating_a_bundle_does_not_charge_for_both_versions() {
        let (cache, _tmp) = test_cache(3600, 100).await;
        for id in ["neighbor", "app"] {
            cache
                .put_app(id, "v1", vec![("index".into(), vec![1; 50])])
                .await
                .unwrap();
        }
        // Make the neighboring app the first eviction candidate.
        cache
            .index
            .write()
            .await
            .get_mut("neighbor")
            .unwrap()
            .last_accessed -= 10;
        cache
            .put_app("app", "v2", vec![("index".into(), vec![2; 50])])
            .await
            .unwrap();
        assert!(cache.is_current("neighbor", "v1").await);
        assert!(cache.is_current("app", "v2").await);
        assert_eq!(cache.stats().await.total_cached_bytes, 100);
        assert_eq!(cache.backend.total_size().await.unwrap(), 100);
    }

    #[tokio::test]
    async fn concurrent_refills_share_one_byte_budget() {
        let (cache, _tmp) = test_cache(3600, 100).await;
        let (a, b) = tokio::join!(
            cache.put_app("a", "v1", vec![("index".into(), vec![1; 60])]),
            cache.put_app("b", "v2", vec![("index".into(), vec![2; 60])]),
        );
        a.unwrap();
        b.unwrap();
        let stats = cache.stats().await;
        assert_eq!(stats.cached_apps, 1);
        assert_eq!(stats.total_cached_bytes, 60);
        assert_eq!(cache.backend.total_size().await.unwrap(), 60);
        assert_ne!(
            cache.is_current("a", "v1").await,
            cache.is_current("b", "v2").await
        );
    }

    #[tokio::test]
    async fn test_over_budget_single_app_rejected() {
        let (cache, _tmp) = test_cache(3600, 50).await;

        // 100 bytes > 50 byte budget
        let files = vec![("data.bin".into(), vec![0u8; 100])];
        let result = cache.put_app("app1", "h1", files).await;
        assert!(matches!(result, Err(CacheError::BudgetExceeded { .. })));
    }

    #[tokio::test]
    async fn test_ttl_expiry() {
        // TTL of 1 second
        let (cache, _tmp) = test_cache(1, 1024 * 1024).await;
        cache
            .put_app("app1", "hash-abc", sample_files())
            .await
            .unwrap();

        // Force the entry to look old by backdating last_accessed
        {
            let mut index = cache.index.write().await;
            if let Some(entry) = index.get_mut("app1") {
                entry.last_accessed = entry.last_accessed.saturating_sub(10);
            }
        }

        // is_current should return false (expired)
        assert!(!cache.is_current("app1", "hash-abc").await);

        // get_file should return None (expired)
        assert_eq!(cache.get_file("app1", "index.html").await, None);
    }

    #[tokio::test]
    async fn test_ttl_not_expired() {
        // TTL of 3600 seconds — entries stay alive
        let (cache, _tmp) = test_cache(3600, 1024 * 1024).await;
        cache
            .put_app("app1", "hash-abc", sample_files())
            .await
            .unwrap();

        // Should still be current
        assert!(cache.is_current("app1", "hash-abc").await);
        assert!(cache.get_file("app1", "index.html").await.is_some());
    }

    #[tokio::test]
    async fn test_ready_content_hashes_empty_cache() {
        let (cache, _tmp) = test_cache(3600, 1024 * 1024).await;
        let hashes = cache.ready_content_hashes().await;
        assert!(hashes.is_empty());
    }

    #[tokio::test]
    async fn test_ready_content_hashes_returns_warm_entries() {
        let (cache, _tmp) = test_cache(3600, 1024 * 1024).await;
        cache
            .put_app("app1", "hash-aaa", sample_files())
            .await
            .unwrap();
        cache
            .put_app("app2", "hash-bbb", sample_files())
            .await
            .unwrap();

        let mut hashes = cache.ready_content_hashes().await;
        hashes.sort();
        assert_eq!(hashes, vec!["hash-aaa", "hash-bbb"]);
    }

    #[tokio::test]
    async fn test_ready_content_hashes_excludes_expired() {
        let (cache, _tmp) = test_cache(1, 1024 * 1024).await;
        cache
            .put_app("app1", "hash-aaa", sample_files())
            .await
            .unwrap();
        cache
            .put_app("app2", "hash-bbb", sample_files())
            .await
            .unwrap();

        // Backdate app1 so it expires (same pattern as test_ttl_expiry)
        {
            let mut index = cache.index.write().await;
            if let Some(entry) = index.get_mut("app1") {
                entry.last_accessed = entry.last_accessed.saturating_sub(10);
            }
        }

        let hashes = cache.ready_content_hashes().await;
        assert_eq!(hashes, vec!["hash-bbb"]);
    }

    #[tokio::test]
    async fn test_stats() {
        let (cache, _tmp) = test_cache(3600, 1024 * 1024).await;

        let stats = cache.stats().await;
        assert_eq!(stats.cached_apps, 0);
        assert_eq!(stats.total_cached_bytes, 0);

        cache.put_app("app1", "h1", sample_files()).await.unwrap();

        let stats = cache.stats().await;
        assert_eq!(stats.cached_apps, 1);
        assert!(stats.total_cached_bytes > 0);
    }
}
