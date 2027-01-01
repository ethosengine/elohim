//! App File Cache Service
//!
//! Manages a MongoDB-backed cache of extracted HTML5 app files. When a browser
//! loads an HTML5 app (e.g., a Sophia quiz), it fires 30+ concurrent requests
//! for JS/CSS/image assets. This service absorbs that web2 traffic pattern so
//! elohim-storage stays focused on P2P.
//!
//! ## In-flight Coalescing
//!
//! When multiple requests arrive for the same file before the first fetch
//! completes, only one fetch is made to elohim-storage. All other requests
//! wait on a broadcast channel and receive the result when it arrives.
//!
//! ## Invalidation
//!
//! Files are keyed by `{slug}:{file_path}:{blob_cid}`. When a new
//! blob_cid arrives (re-seed), the old entries become unreachable. MongoDB's
//! TTL index on `last_accessed` garbage-collects stale entries after 24h.
//! `invalidate_app()` provides immediate bulk purge when needed.

use std::collections::HashMap;
use std::sync::Arc;

use bson::{doc, DateTime};
use dashmap::DashMap;
use futures_util::TryStreamExt;
use mongodb::options::ReplaceOptions;
use tokio::sync::{broadcast, RwLock};
use tracing::{debug, error, info, warn};

use crate::db::mongo::MongoClient;
use crate::db::schemas::{AppFileCacheDoc, APP_FILE_CACHE_COLLECTION};

// =============================================================================
// CachedFile — the public return type
// =============================================================================

/// A cached file ready to serve over HTTP
#[derive(Debug, Clone)]
pub struct CachedFile {
    /// Raw file bytes
    pub data: Vec<u8>,
    /// MIME content type
    pub content_type: String,
    /// Blob hash of the source zip bundle
    pub blob_cid: String,
    /// See `AppFileCacheDoc::head_bound` — whether these bytes were fetched by
    /// `blob_cid` rather than merely stocked under it. Legacy docs read
    /// `false`, and the warm-shell path refuses to call those at-head.
    pub head_bound: bool,
}

// =============================================================================
// AppFileCacheService
// =============================================================================

/// Service managing the MongoDB-backed app file cache with in-flight coalescing.
///
/// Designed for concurrent access from the HTTP handler layer — all methods
/// are safe to call from multiple tokio tasks simultaneously.
/// Collection name for projected entries in MongoDB (the projection store).
const PROJECTED_ENTRIES_COLLECTION: &str = "projected_entries";

/// Is `identifier` a content address — a byte CID admitted by full decode
/// (`ByteCid::parse`)? Anything else on `/apps/{identifier}/…` is a slug. There is no
/// prefix or length heuristic: a `sha256-…` or `bafkrei…` identifier is a slug that
/// resolves to nothing, never an address.
pub fn is_content_address(identifier: &str) -> bool {
    elohim_address::ByteCid::parse(identifier).is_ok()
}

/// A projected head value, admitted only when it is a byte CID. A projection row
/// written under another spelling names no bundle this doorway can address.
fn projected_head(data: &bson::Document, key: &str) -> Option<String> {
    data.get_str(key)
        .ok()
        .filter(|h| is_content_address(h))
        .map(str::to_string)
}

/// What the doorway's own content projection says about a bundled app: the
/// facts the content-app chrome shell needs, read from the same projected
/// document the slug index is built from. No storage round trip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppDescriptor {
    /// Byte CID of the current bundle head.
    pub blob_cid: String,
    /// The content node id (the EPR address is `/epr/{content_id}`).
    pub content_id: String,
    /// `html5-app`, `spa-bundle`, ...
    pub content_format: String,
    /// The bundle's declared entry file, when the node declares one.
    pub entry_point: Option<String>,
    /// The node's human title.
    pub title: Option<String>,
}

impl AppDescriptor {
    /// Read a descriptor from a projected content `data` document (camelCase
    /// on the wire). `None` when the document names no bundle blob by byte CID.
    pub fn from_data(data: &bson::Document) -> Option<Self> {
        let blob_cid = projected_head(data, "blobCid")?;
        let non_empty = |key: &str| {
            data.get_str(key)
                .ok()
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        };
        Some(Self {
            blob_cid,
            content_id: non_empty("id").unwrap_or_default(),
            content_format: non_empty("contentFormat").unwrap_or_default(),
            entry_point: content_body_field(data, "entryPoint"),
            title: non_empty("title"),
        })
    }

    /// The entry file the chrome branch compares the served path against:
    /// the declared entry point, else `index.html`.
    pub fn entry_file(&self) -> &str {
        self.entry_point
            .as_deref()
            .map(|e| e.trim_start_matches("./"))
            .filter(|e| !e.is_empty())
            .unwrap_or("index.html")
    }
}

pub struct AppFileCacheService {
    /// MongoDB client for persistent cache storage
    mongo: MongoClient,

    /// EPR agreement ID authorizing cache entries
    agreement_id: String,

    /// In-flight fetch coalescing: prevents thundering herd when many
    /// requests arrive for the same file before the first fetch completes.
    /// Key format: "apps:{slug}:{file_path}"
    in_flight: DashMap<String, broadcast::Sender<Option<CachedFile>>>,

    /// slug -> blob_cid mapping (populated from content projection).
    /// Used to construct cache keys for HTML5 app file lookups.
    slug_index: Arc<RwLock<HashMap<String, String>>>,

    /// slug -> descriptor (same projection, same lifetime as `slug_index`).
    descriptor_index: Arc<RwLock<HashMap<String, AppDescriptor>>>,
}

impl AppFileCacheService {
    /// Create a new app file cache service.
    ///
    /// The `agreement_id` is the EPR agreement authorizing this doorway to
    /// cache extracted app files. For self-hosted doorways this is typically
    /// "self-negotiated".
    pub fn new(mongo: &MongoClient, agreement_id: String) -> Self {
        Self {
            mongo: mongo.clone(),
            agreement_id,
            in_flight: DashMap::new(),
            slug_index: Arc::new(RwLock::new(HashMap::new())),
            descriptor_index: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Build the MongoDB `_id` for a cached file.
    ///
    /// Format: `{slug}:{file_path}:{blob_cid}`
    pub fn cache_key(slug: &str, file_path: &str, blob_cid: &str) -> String {
        format!("{slug}:{file_path}:{blob_cid}")
    }

    /// Build the in-flight coalescing key for a file being fetched.
    ///
    /// Format: `apps:{slug}:{file_path}`
    ///
    /// Note: this is blob_cid-independent because we only ever fetch the
    /// latest version of a file — the blob_cid is determined by the fetch.
    pub fn in_flight_key(slug: &str, file_path: &str) -> String {
        format!("apps:{slug}:{file_path}")
    }

    /// Look up a cached file by slug, file_path, and blob_cid.
    ///
    /// On cache hit, updates `last_accessed` in a fire-and-forget spawn
    /// to keep the TTL index fresh without blocking the caller.
    pub async fn get(&self, slug: &str, file_path: &str, blob_cid: &str) -> Option<CachedFile> {
        let mongo_id = Self::cache_key(slug, file_path, blob_cid);

        let db = self.mongo.inner().database(self.mongo.db_name());
        let collection = db.collection::<AppFileCacheDoc>(APP_FILE_CACHE_COLLECTION);

        let doc = match collection.find_one(doc! { "_id": &mongo_id }).await {
            Ok(Some(doc)) => doc,
            Ok(None) => return None,
            Err(e) => {
                warn!(mongo_id = %mongo_id, error = %e, "App file cache lookup failed");
                return None;
            }
        };

        // Fire-and-forget: touch last_accessed to reset TTL
        let touch_collection = db.collection::<AppFileCacheDoc>(APP_FILE_CACHE_COLLECTION);
        let touch_id = mongo_id.clone();
        tokio::spawn(async move {
            let update = doc! {
                "$set": { "last_accessed": DateTime::now() }
            };
            if let Err(e) = touch_collection
                .update_one(doc! { "_id": &touch_id }, update)
                .await
            {
                debug!(mongo_id = %touch_id, error = %e, "Failed to touch last_accessed");
            }
        });

        Some(CachedFile {
            data: doc.data,
            content_type: doc.content_type,
            blob_cid: doc.blob_cid,
            head_bound: doc.head_bound,
        })
    }

    /// Look up the most recently cached copy of a file at ANY blob_cid.
    ///
    /// The warm-boot shell cache's "last reconciled bundle" read: when the
    /// declared head is unknown, or known but not yet stocked, the newest
    /// archived copy is still true (content-addressed, possibly one-behind)
    /// content — and serving it beats riding a doomed upstream fetch on the `/`
    /// hot path. Local-only, like every other method here.
    pub async fn latest_file(&self, slug: &str, file_path: &str) -> Option<CachedFile> {
        let db = self.mongo.inner().database(self.mongo.db_name());
        let collection = db.collection::<AppFileCacheDoc>(APP_FILE_CACHE_COLLECTION);

        let options = mongodb::options::FindOneOptions::builder()
            .sort(doc! { "cached_at": -1 })
            .build();

        match collection
            .find_one(doc! { "slug": slug, "file_path": file_path })
            .with_options(options)
            .await
        {
            Ok(Some(doc)) => Some(CachedFile {
                data: doc.data,
                content_type: doc.content_type,
                blob_cid: doc.blob_cid,
                head_bound: doc.head_bound,
            }),
            Ok(None) => None,
            Err(e) => {
                warn!(slug = %slug, file_path = %file_path, error = %e, "latest_file lookup failed");
                None
            }
        }
    }

    /// Insert or update a cached file.
    ///
    /// Uses upsert semantics — if the file already exists with the same
    /// composite key, it is replaced.
    pub async fn put(
        &self,
        slug: &str,
        file_path: &str,
        blob_cid: &str,
        content_type: &str,
        data: Vec<u8>,
    ) {
        self.put_marked(slug, file_path, blob_cid, content_type, data, false)
            .await
    }

    /// [`Self::put`] for bytes that were FETCHED by `blob_cid` — a
    /// hash-addressed `/apps/{blob_cid}/{file}` read, not a slug read.
    ///
    /// Only such a doc is proof of its own address, so only such a doc lets the
    /// warm-shell path classify a shell `AtHead`. See `AppFileCacheDoc::head_bound`.
    pub async fn put_head_bound(
        &self,
        slug: &str,
        file_path: &str,
        blob_cid: &str,
        content_type: &str,
        data: Vec<u8>,
    ) {
        self.put_marked(slug, file_path, blob_cid, content_type, data, true)
            .await
    }

    async fn put_marked(
        &self,
        slug: &str,
        file_path: &str,
        blob_cid: &str,
        content_type: &str,
        data: Vec<u8>,
        head_bound: bool,
    ) {
        let doc = AppFileCacheDoc::new(
            slug.to_string(),
            file_path.to_string(),
            blob_cid.to_string(),
            self.agreement_id.clone(),
            content_type.to_string(),
            data,
        );
        let doc = if head_bound {
            doc.mark_head_bound()
        } else {
            doc
        };

        let mongo_id = doc
            .mongo_id
            .clone()
            .expect("AppFileCacheDoc::new always sets mongo_id");

        let db = self.mongo.inner().database(self.mongo.db_name());
        let collection = db.collection::<AppFileCacheDoc>(APP_FILE_CACHE_COLLECTION);

        let options = ReplaceOptions::builder().upsert(true).build();

        match collection
            .replace_one(doc! { "_id": &mongo_id }, doc)
            .with_options(options)
            .await
        {
            Ok(_) => {
                debug!(mongo_id = %mongo_id, "App file cached");
            }
            Err(e) => {
                error!(mongo_id = %mongo_id, error = %e, "Failed to cache app file");
            }
        }
    }

    /// Delete all cached files for an app.
    ///
    /// Returns the number of documents deleted.
    pub async fn invalidate_app(&self, slug: &str) -> u64 {
        let db = self.mongo.inner().database(self.mongo.db_name());
        let collection = db.collection::<AppFileCacheDoc>(APP_FILE_CACHE_COLLECTION);

        match collection.delete_many(doc! { "slug": slug }).await {
            Ok(result) => {
                let count = result.deleted_count;
                if count > 0 {
                    debug!(slug = %slug, count = count, "Invalidated app file cache");
                }
                count
            }
            Err(e) => {
                error!(slug = %slug, error = %e, "Failed to invalidate app file cache");
                0
            }
        }
    }

    // =========================================================================
    // App Index — blob hash resolution for HTML5 apps
    // =========================================================================

    /// Load the slug index from the projection store (MongoDB).
    ///
    /// Queries `projected_entries` for Content documents with
    /// `contentFormat == "html5-app"` or `contentFormat == "spa-bundle"` and
    /// builds a HashMap of `slug -> blob_cid`. Called at startup and can be
    /// called to refresh the entire index.
    pub async fn load_slug_index(&self) {
        let db = self.mongo.inner().database(self.mongo.db_name());
        let collection = db.collection::<bson::Document>(PROJECTED_ENTRIES_COLLECTION);

        // Query for Content documents where data.contentFormat is a bundled app format
        let filter = doc! {
            "doc_type": "Content",
            "data.contentFormat": { "$in": ["html5-app", "spa-bundle"] },
            "metadata.is_deleted": { "$ne": true },
        };

        let mut cursor = match collection.find(filter).await {
            Ok(cursor) => cursor,
            Err(e) => {
                warn!(error = %e, "Failed to query projected_entries for slug index");
                return;
            }
        };

        let mut index = HashMap::new();
        let mut descriptors = HashMap::new();
        let mut count = 0u32;

        while let Ok(Some(doc)) = cursor.try_next().await {
            if let Some(data) = doc.get("data").and_then(|v| v.as_document()) {
                let blob_cid = projected_head(data, "blobCid");

                // The HTML5 app's slug lives inside contentBody (a JSON string),
                // NOT in data.hAppId (which is the Holochain app context, e.g. "lamad").
                let app_slug = extract_app_slug_from_data(data);

                if let (Some(slug), Some(blob_cid)) = (app_slug, blob_cid) {
                    if !slug.is_empty() && !blob_cid.is_empty() {
                        index.insert(slug.to_string(), blob_cid.to_string());
                        if let Some(d) = AppDescriptor::from_data(data) {
                            descriptors.insert(slug.to_string(), d);
                        }
                        count += 1;
                    }
                }
            }
        }

        let mut locked = self.slug_index.write().await;
        *locked = index;
        drop(locked);
        *self.descriptor_index.write().await = descriptors;

        info!(count = count, "Slug index loaded from projection store");
    }

    /// Resolve the current blob_cid for an identifier (slug or content address).
    ///
    /// Short-circuits for content addresses (a byte CID, `bafkr4i…`) — returns the
    /// identifier directly since it IS the bundle's address. For slugs, checks
    /// the in-memory index first, then falls back to a lazy single-document
    /// query against MongoDB.
    pub async fn resolve_blob_cid(&self, identifier: &str) -> Option<String> {
        // Short-circuit: if identifier is already a content address, return it directly
        if is_content_address(identifier) {
            return Some(identifier.to_string());
        }

        let slug = identifier;

        // Fast path: check index
        {
            let index = self.slug_index.read().await;
            if let Some(hash) = index.get(slug) {
                return Some(hash.clone());
            }
        }

        // Slow path: lazy load from MongoDB for this specific app
        let data = self.scan_projected_app(slug).await?;
        let blob_cid = projected_head(&data, "blobCid")?;
        self.slug_index
            .write()
            .await
            .insert(slug.to_string(), blob_cid.clone());
        if let Some(d) = AppDescriptor::from_data(&data) {
            self.descriptor_index
                .write()
                .await
                .insert(slug.to_string(), d);
        }
        Some(blob_cid)
    }

    /// The projected `data` document of the bundled app whose slug is `slug`,
    /// or `None` when no such app is projected or the projection is unreachable.
    ///
    /// The app's slug is inside contentBody (JSON string), not at data.hAppId
    /// (which is the Holochain app context). We can't query inside a JSON
    /// string with MongoDB, so this scans all bundled-app entries.
    async fn scan_projected_app(&self, slug: &str) -> Option<bson::Document> {
        let db = self.mongo.inner().database(self.mongo.db_name());
        let collection = db.collection::<bson::Document>(PROJECTED_ENTRIES_COLLECTION);
        let filter = doc! {
            "doc_type": "Content",
            "data.contentFormat": { "$in": ["html5-app", "spa-bundle"] },
            "metadata.is_deleted": { "$ne": true },
        };
        let mut cursor = match collection.find(filter).await {
            Ok(c) => c,
            Err(e) => {
                warn!(slug = %slug, error = %e, "Failed to query for app blob hash");
                return None;
            }
        };
        while let Ok(Some(doc)) = cursor.try_next().await {
            if let Some(data) = doc.get("data").and_then(|v| v.as_document()) {
                if extract_app_slug_from_data(data).as_deref() == Some(slug) {
                    return Some(data.clone());
                }
            }
        }
        None
    }

    /// The projected descriptor for an app slug, from the doorway's own
    /// projection only (index first, then one lazy scan). `None` for a
    /// content address, an unknown slug, or when the projection is
    /// unavailable — the caller then serves the bundle raw.
    pub async fn resolve_app_descriptor(&self, identifier: &str) -> Option<AppDescriptor> {
        if is_content_address(identifier) {
            return None;
        }
        if let Some(d) = self.descriptor_index.read().await.get(identifier) {
            return Some(d.clone());
        }
        // Read the projection directly rather than through resolve_blob_cid:
        // a head the reconciler declared (set_slug_head) or re-resolved after
        // refresh_app makes that fast path return before any scan, which would
        // leave the descriptor empty for as long as the head stays cached.
        // Only the descriptor is filled here — the head index belongs to the
        // reconciler, and the projection's blobCid may be the stale one.
        let data = self.scan_projected_app(identifier).await?;
        let descriptor = AppDescriptor::from_data(&data)?;
        self.descriptor_index
            .write()
            .await
            .insert(identifier.to_string(), descriptor.clone());
        Some(descriptor)
    }

    /// Reverse the slug index: which app slug currently declares `blob_cid` as
    /// its head?
    ///
    /// The serving-eligibility fold needs this because a content-addressed read
    /// (`/blob/{cid}`, `/apps/{bafkr4i…}/…`) names no slug and no mount, so
    /// without it there is no way to ask which EPR's reach governs the bytes.
    /// Index-only by construction — never a Mongo scan — so an unknown hash is
    /// an immediate `None` and the caller passes it through unchanged rather
    /// than paying a read to learn nothing.
    pub async fn slug_for_head(&self, blob_cid: &str) -> Option<String> {
        if blob_cid.is_empty() {
            return None;
        }
        let index = self.slug_index.read().await;
        index
            .iter()
            .find(|(_, hash)| hash.as_str() == blob_cid)
            .map(|(slug, _)| slug.clone())
    }

    /// Declare `blob_cid` as this doorway's head for `slug` in the in-memory
    /// index — the fast path `resolve_blob_cid` reads first.
    ///
    /// The write-through half of the bundle-heads reconciler. Distinct from
    /// [`Self::refresh_app`] on purpose: dropping the entry only sends the next
    /// request back to the SAME stale projection it was already reading, which
    /// is exactly why the storage `content.updated` bridge never moved the
    /// declared head (2026-09-08).
    pub async fn set_slug_head(&self, slug: &str, blob_cid: &str) {
        if blob_cid.is_empty() {
            return;
        }
        let mut index = self.slug_index.write().await;
        index.insert(slug.to_string(), blob_cid.to_string());
        debug!(slug = %slug, blob_cid = %blob_cid, "Slug head declared in the index");
    }

    /// Write the reconciled heads through to the DURABLE projected entry, so a
    /// restart (or an index eviction) re-resolves to the reconciled head rather
    /// than the stale one the boot-time bulk pull left behind.
    ///
    /// Narrow by construction: it `$set`s only the two head fields on the one
    /// matching bundled-app document. Returns whether a document was updated.
    pub async fn write_projected_heads(
        &self,
        slug: &str,
        browser: Option<&str>,
        server: Option<&str>,
    ) -> bool {
        let mut set = bson::Document::new();
        if let Some(h) = browser.filter(|h| !h.is_empty()) {
            set.insert("data.blobCid", h);
        }
        if let Some(h) = server.filter(|h| !h.is_empty()) {
            set.insert("data.serverBlobCid", h);
        }
        if set.is_empty() {
            return false;
        }

        let db = self.mongo.inner().database(self.mongo.db_name());
        let collection = db.collection::<bson::Document>(PROJECTED_ENTRIES_COLLECTION);
        let filter = doc! {
            "doc_type": "Content",
            "data.contentFormat": { "$in": ["html5-app", "spa-bundle"] },
            "metadata.is_deleted": { "$ne": true },
        };
        let mut cursor = match collection.find(filter).await {
            Ok(c) => c,
            Err(e) => {
                warn!(slug = %slug, error = %e, "write_projected_heads: projection query failed");
                return false;
            }
        };

        // The app's slug lives inside contentBody (a JSON string), which Mongo
        // cannot filter on — the same scan `resolve_blob_cid`'s slow path does.
        while let Ok(Some(document)) = cursor.try_next().await {
            let matches = document
                .get("data")
                .and_then(|v| v.as_document())
                .and_then(extract_app_slug_from_data)
                .as_deref()
                == Some(slug);
            if !matches {
                continue;
            }
            let Some(id) = document.get("_id").cloned() else {
                continue;
            };
            return match collection
                .update_one(doc! { "_id": id }, doc! { "$set": set })
                .await
            {
                Ok(r) => r.matched_count > 0,
                Err(e) => {
                    error!(slug = %slug, error = %e, "write_projected_heads: update failed");
                    false
                }
            };
        }
        false
    }

    /// Remove a slug from the index so the next request re-resolves
    /// with a fresh blob_cid from MongoDB.
    ///
    /// Called by the invalidation hook when a content update signal
    /// arrives for a bundled app (html5-app or spa-bundle).
    pub async fn refresh_app(&self, slug: &str) {
        let mut index = self.slug_index.write().await;
        index.remove(slug);
        drop(index);
        self.descriptor_index.write().await.remove(slug);
        debug!(slug = %slug, "Removed app from index (will re-resolve on next request)");
    }

    /// Count the total number of cached files in MongoDB.
    ///
    /// Used by the admin cache stats endpoint to report how many files are
    /// currently stored in the app file cache collection.
    pub async fn cached_file_count(&self) -> usize {
        let db = self.mongo.inner().database(self.mongo.db_name());
        let collection = db.collection::<AppFileCacheDoc>(APP_FILE_CACHE_COLLECTION);
        match collection.count_documents(doc! {}).await {
            Ok(count) => count as usize,
            Err(e) => {
                warn!(error = %e, "Failed to count cached files");
                0
            }
        }
    }

    /// Clear all cached files for a specific slug.
    ///
    /// Returns the number of documents removed. Used by the admin cache
    /// clear endpoint to evict a single app's entries from MongoDB.
    pub async fn clear_slug(&self, slug: &str) -> usize {
        let deleted = self.invalidate_app(slug).await;
        self.refresh_app(slug).await;
        deleted as usize
    }

    /// Check whether any cached files exist for the given slug and blob_cid.
    ///
    /// Returns true if at least one file with this `slug:*:blob_cid` key
    /// exists in MongoDB. Used by the /health/startup endpoint to report
    /// whether the root app is ready to serve.
    pub async fn has_cached_files(&self, slug: &str, blob_cid: &str) -> bool {
        if blob_cid.is_empty() {
            return false;
        }

        let db = self.mongo.inner().database(self.mongo.db_name());
        let collection = db.collection::<AppFileCacheDoc>(APP_FILE_CACHE_COLLECTION);

        let filter = doc! {
            "slug": slug,
            "blob_cid": blob_cid,
        };

        match collection.count_documents(filter).await {
            Ok(count) => count > 0,
            Err(e) => {
                warn!(slug = %slug, error = %e, "has_cached_files query failed");
                false
            }
        }
    }

    /// Take a turn at fetching a file.
    ///
    /// The first caller leads: it fetches the file and hands the result to
    /// [`FetchLead::finish`]. A caller that arrives while the leader is still
    /// fetching waits for that result instead of fetching again.
    pub fn begin_fetch(&self, slug: &str, file_path: &str) -> FetchTurn<'_> {
        let key = Self::in_flight_key(slug, file_path);

        // Atomic check-and-insert via entry() API to prevent TOCTOU race.
        // Without this, two concurrent tasks could both see an empty slot,
        // both insert, and the first task's broadcast sender gets overwritten
        // — orphaning its waiters.
        match self.in_flight.entry(key.clone()) {
            dashmap::mapref::entry::Entry::Occupied(entry) => {
                FetchTurn::Wait(entry.get().subscribe())
            }
            dashmap::mapref::entry::Entry::Vacant(entry) => {
                let (tx, _) = broadcast::channel(1);
                entry.insert(tx);
                FetchTurn::Lead(FetchLead {
                    in_flight: &self.in_flight,
                    key,
                    finished: false,
                })
            }
        }
    }
}

/// What a caller of [`AppFileCacheService::begin_fetch`] does next.
pub enum FetchTurn<'a> {
    /// Nobody is fetching this file: fetch it, then call [`FetchLead::finish`].
    Lead(FetchLead<'a>),
    /// Somebody is: the receiver yields their result. It closes without one
    /// when they stop early, and the caller then fetches for itself.
    Wait(broadcast::Receiver<Option<CachedFile>>),
}

/// The leader's hold on one file's in-flight slot.
///
/// A request's future is dropped when its browser goes away, at whatever await
/// it had reached, so no line of the leader's own code is certain to run.
/// Dropping this hold frees the slot and releases the waiters. Without that, one
/// visitor who left during the fetch kept the file from everyone who came after.
pub struct FetchLead<'a> {
    in_flight: &'a DashMap<String, broadcast::Sender<Option<CachedFile>>>,
    key: String,
    /// The slot was freed by [`finish`](Self::finish) and may already belong to
    /// the next leader, so the drop must leave it alone.
    finished: bool,
}

impl FetchLead<'_> {
    /// Hand the result to every waiter and free the slot. `None` says the fetch
    /// failed, and each waiter then asks storage itself.
    pub fn finish(mut self, result: Option<CachedFile>) {
        if let Some((_, sender)) = self.in_flight.remove(&self.key) {
            let waiting = sender.receiver_count();
            // Broadcast result — ignore errors (receivers may have dropped)
            let _ = sender.send(result);
            if waiting > 0 {
                debug!(file = %self.key, waiting, "Coalesced app file fetch completed");
            }
        }
        self.finished = true;
    }
}

impl Drop for FetchLead<'_> {
    fn drop(&mut self) {
        if !self.finished {
            self.in_flight.remove(&self.key);
        }
    }
}

// =============================================================================
// Projection Invalidation Hook
// =============================================================================

/// Extract the `slug` from a projected content document's data field,
/// but only if the content format is a bundled app format (`html5-app` or `spa-bundle`).
///
/// Returns `None` for non-app content or if required fields are missing.
fn extract_app_slug(doc: &crate::projection::document::ProjectedDocument) -> Option<String> {
    if doc.doc_type != "Content" {
        return None;
    }

    let data = &doc.data;
    let format = data.get("contentFormat").and_then(|v| v.as_str())?;
    if format != "html5-app" && format != "spa-bundle" {
        return None;
    }

    // The HTML5 app's slug is inside contentBody (a JSON string containing
    // {slug, entryPoint, fallbackUrl}). data.hAppId is the Holochain app
    // context (e.g., "lamad"), NOT the HTML5 app identifier.
    if let Some(content_body) = data.get("contentBody").and_then(|v| v.as_str()) {
        if let Ok(body) = serde_json::from_str::<serde_json::Value>(content_body) {
            if let Some(slug) = body.get("slug").and_then(|v| v.as_str()) {
                if !slug.is_empty() {
                    return Some(slug.to_string());
                }
            }
        }
    }

    // Fallback: try contentBody as object (not string) — depends on projection format
    if let Some(body) = data.get("contentBody") {
        if let Some(slug) = body.get("slug").and_then(|v| v.as_str()) {
            if !slug.is_empty() {
                return Some(slug.to_string());
            }
        }
    }

    // Last resort: use content id (e.g., "simulation-evolution-of-trust")
    data.get("id")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
}

/// Extract app slug from a raw BSON data document.
/// Same logic as `extract_app_slug` but for raw MongoDB documents
/// used in the slug index load and resolve paths.
fn extract_app_slug_from_data(data: &bson::Document) -> Option<String> {
    // contentBody (JSON string or BSON object) carries the HTML5 slug
    content_body_field(data, "slug")
        // Last resort: content id
        .or_else(|| data.get_str("id").ok().map(|s| s.to_string()))
}

/// Read a non-empty string field of the app metadata under `contentBody`,
/// which the projection stores either as a JSON string or as a BSON document.
fn content_body_field(data: &bson::Document, key: &str) -> Option<String> {
    if let Ok(content_body) = data.get_str("contentBody") {
        if let Ok(body) = serde_json::from_str::<serde_json::Value>(content_body) {
            if let Some(v) = body.get(key).and_then(|v| v.as_str()) {
                if !v.is_empty() {
                    return Some(v.to_string());
                }
            }
        }
    }
    if let Ok(body) = data.get_document("contentBody") {
        if let Ok(v) = body.get_str(key) {
            if !v.is_empty() {
                return Some(v.to_string());
            }
        }
    }
    None
}

/// The doorway's own projection IS the write-through target for a reconciled
/// bundle head: the in-memory slug index (what the shell path reads first) plus
/// the durable projected entry (what a restart reads).
#[async_trait::async_trait]
impl crate::render::bundle_heads::HeadProjection for AppFileCacheService {
    async fn write_heads(&self, slug: &str, browser: Option<&str>, server: Option<&str>) {
        if let Some(head) = browser {
            self.set_slug_head(slug, head).await;
        }
        let persisted = self.write_projected_heads(slug, browser, server).await;
        if !persisted {
            // Honest, non-fatal: the in-memory declaration still moved, so this
            // pod converges; the next restart re-reads whatever the bulk pull
            // left and the tick moves it again.
            debug!(
                slug = %slug,
                "Reconciled head not persisted — no projected entry matched this slug"
            );
        }
    }
}

/// Spawn a background task that watches the projection store's update channel
/// for bundled app content changes and invalidates the app file cache accordingly.
///
/// When a content update signal arrives with `contentFormat == "html5-app"` or
/// `contentFormat == "spa-bundle"`:
/// 1. `invalidate_app(app_id)` — clears all cached files for that app
/// 2. `refresh_app(app_id)` — clears the blob hash index entry so the next
///    request re-resolves with the fresh blob_cid
/// 3. `warm_shell.evict(app_id)` — drops the in-process warm shell. That hot
///    map is consulted BEFORE the archive, so without this step an invalidation
///    cleared Mongo and left the old shell serving (2026-09-04).
pub fn spawn_app_cache_invalidation_task(
    cache: Arc<AppFileCacheService>,
    warm_shell: Arc<crate::render::warm_shell::WarmShellStore>,
    mut update_rx: tokio::sync::broadcast::Receiver<crate::projection::document::ProjectedDocument>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        info!("App file cache invalidation hook started");

        loop {
            match update_rx.recv().await {
                Ok(doc) => {
                    if let Some(slug) = extract_app_slug(&doc) {
                        info!(
                            slug = %slug,
                            doc_id = %doc.doc_id,
                            "App content updated — invalidating cache"
                        );
                        let deleted = cache.invalidate_app(&slug).await;
                        cache.refresh_app(&slug).await;
                        warm_shell.evict(&slug);
                        debug!(
                            slug = %slug,
                            deleted_files = deleted,
                            "App cache invalidation complete"
                        );
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => {
                    warn!(
                        lagged = n,
                        "App cache invalidation hook lagged — some updates may not have triggered invalidation"
                    );
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                    info!(
                        "Projection update channel closed — app cache invalidation hook stopping"
                    );
                    break;
                }
            }
        }
    })
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    fn service() -> super::AppFileCacheService {
        super::AppFileCacheService::new(
            &crate::db::mongo::MongoClient::unconnected_for_test(),
            "t".to_string(),
        )
    }

    fn a_file() -> super::CachedFile {
        super::CachedFile {
            data: b"js".to_vec(),
            content_type: "text/javascript".into(),
            blob_cid: "bafkr4ihyuzi4wqrm55obvuschyzp43epraesvedyt4pcncofhloatqng7e".into(),
            head_bound: false,
        }
    }

    #[tokio::test]
    async fn a_leader_that_leaves_releases_its_waiters_and_the_file() {
        use super::FetchTurn;
        let svc = service();
        let FetchTurn::Lead(lead) = svc.begin_fetch("game", "js/main.js") else {
            panic!("the first caller leads");
        };
        let FetchTurn::Wait(mut rx) = svc.begin_fetch("game", "js/main.js") else {
            panic!("the second caller waits");
        };
        drop(lead);
        let told = tokio::time::timeout(std::time::Duration::from_secs(5), rx.recv()).await;
        assert!(
            matches!(told, Ok(Err(_))),
            "the waiter is told to go itself"
        );
        assert!(
            matches!(svc.begin_fetch("game", "js/main.js"), FetchTurn::Lead(_)),
            "the next caller can fetch the file"
        );
    }

    #[tokio::test]
    async fn a_finished_fetch_reaches_its_waiters_and_spares_the_next_leader() {
        use super::FetchTurn;
        let svc = service();
        let FetchTurn::Lead(lead) = svc.begin_fetch("game", "js/main.js") else {
            panic!("the first caller leads");
        };
        let FetchTurn::Wait(mut rx) = svc.begin_fetch("game", "js/main.js") else {
            panic!("the second caller waits");
        };
        lead.finish(Some(a_file()));
        assert_eq!(rx.recv().await.unwrap().unwrap().data, b"js");
        let _next = svc.begin_fetch("game", "js/main.js");
        assert!(matches!(
            svc.begin_fetch("game", "js/main.js"),
            FetchTurn::Wait(_)
        ));
    }

    #[tokio::test]
    async fn refresh_app_drops_the_descriptor_with_the_slug_head() {
        let svc = super::AppFileCacheService::new(
            &crate::db::mongo::MongoClient::unconnected_for_test(),
            "t".to_string(),
        );
        let d = super::AppDescriptor {
            blob_cid: "bafkr4ihyuzi4wqrm55obvuschyzp43epraesvedyt4pcncofhloatqng7e".into(),
            content_id: "quiz-1".into(),
            content_format: "html5-app".into(),
            entry_point: Some("old.html".into()),
            title: Some("Old".into()),
        };
        svc.descriptor_index
            .write()
            .await
            .insert("quiz-1".into(), d.clone());
        assert_eq!(svc.resolve_app_descriptor("quiz-1").await, Some(d));
        svc.refresh_app("quiz-1").await;
        // The store is unreachable here, so a fresh read yields None; the
        // point is that the stale descriptor is not returned.
        assert_eq!(svc.resolve_app_descriptor("quiz-1").await, None);
    }

    #[test]
    fn descriptor_parses_from_a_projected_document() {
        // contentBody as a JSON string
        let data = bson::doc! {
            "id": "quiz-1",
            "contentFormat": "html5-app",
            "blobCid": "bafkr4ihm4wnjcf5lwxbys33uq6nv6atjh5hdtxnui35oc5fdl54rflgasy",
            "title": "A quiz",
            "contentBody": r#"{"slug":"quiz-1","entryPoint":"./game.html"}"#,
        };
        let d = super::AppDescriptor::from_data(&data).unwrap();
        assert_eq!(d.content_id, "quiz-1");
        assert_eq!(d.content_format, "html5-app");
        assert_eq!(
            d.blob_cid,
            "bafkr4ihm4wnjcf5lwxbys33uq6nv6atjh5hdtxnui35oc5fdl54rflgasy"
        );
        assert_eq!(d.title.as_deref(), Some("A quiz"));
        assert_eq!(d.entry_file(), "game.html");

        // contentBody as a BSON document
        let data = bson::doc! {
            "id": "quiz-1", "contentFormat": "html5-app", "blobCid": "bafkr4igwwrl7wk4pi4wpgpy7crozgrjle675jhco2s4xjtfhs4s5ivqpsi",
            "contentBody": { "slug": "quiz-1", "entryPoint": "game.html" },
        };
        assert_eq!(
            super::AppDescriptor::from_data(&data).unwrap().entry_file(),
            "game.html"
        );

        // a top-level entryPoint is not where the wire carries it
        let top = bson::doc! { "blobCid": "bafkr4igwwrl7wk4pi4wpgpy7crozgrjle675jhco2s4xjtfhs4s5ivqpsi", "entryPoint": "game.html" };
        assert_eq!(
            super::AppDescriptor::from_data(&top).unwrap().entry_file(),
            "index.html"
        );

        let bare = bson::doc! { "blobCid": "bafkr4igwwrl7wk4pi4wpgpy7crozgrjle675jhco2s4xjtfhs4s5ivqpsi", "contentFormat": "spa-bundle" };
        let d = super::AppDescriptor::from_data(&bare).unwrap();
        assert_eq!(d.entry_point, None);
        assert_eq!(d.entry_file(), "index.html");

        assert!(super::AppDescriptor::from_data(&bson::doc! { "id": "no-blob" }).is_none());
    }

    use super::*;

    #[test]
    fn test_cache_key_format() {
        let key = AppFileCacheService::cache_key(
            "app-123",
            "js/main.js",
            "bafkr4idez22xnaj2qzvh3cqw6r2zy4xx2bc47s3w6rbdfgafr7565p2n4y",
        );
        assert_eq!(
            key,
            "app-123:js/main.js:bafkr4idez22xnaj2qzvh3cqw6r2zy4xx2bc47s3w6rbdfgafr7565p2n4y"
        );
    }

    #[test]
    fn test_cache_key_with_nested_path() {
        let key = AppFileCacheService::cache_key(
            "app-xyz",
            "assets/css/theme.css",
            "bafkr4ielkywifgr4zplce3h6nuflr7xnpjya4synzrmz3pmzn3tj4b3ljy",
        );
        assert_eq!(key, "app-xyz:assets/css/theme.css:bafkr4ielkywifgr4zplce3h6nuflr7xnpjya4synzrmz3pmzn3tj4b3ljy");
    }

    #[test]
    fn test_in_flight_key_format() {
        let key = AppFileCacheService::in_flight_key("app-123", "index.html");
        assert_eq!(key, "apps:app-123:index.html");
    }

    #[test]
    fn test_in_flight_key_with_nested_path() {
        let key = AppFileCacheService::in_flight_key("app-xyz", "js/vendor/lib.js");
        assert_eq!(key, "apps:app-xyz:js/vendor/lib.js");
    }

    // =========================================================================
    // extract_app_slug tests
    // =========================================================================

    fn make_projected_doc(
        doc_type: &str,
        doc_id: &str,
        data: serde_json::Value,
    ) -> crate::projection::document::ProjectedDocument {
        crate::projection::document::ProjectedDocument::new(
            doc_type,
            doc_id,
            "test-action",
            "test-author",
            data,
        )
    }

    #[test]
    fn test_extract_app_slug_html5_app_with_slug_field() {
        // slug for HTML5 apps lives inside contentBody (JSON string),
        // NOT at the top level of data (which is the Holochain app context)
        let doc = make_projected_doc(
            "Content",
            "content-quiz-1",
            serde_json::json!({
                "contentFormat": "html5-app",
                "hAppId": "lamad",  // Holochain app context — NOT the HTML5 app slug
                "contentBody": "{\"slug\":\"quiz-1\",\"entryPoint\":\"index.html\"}",
                "blobCid": "bafkr4idez22xnaj2qzvh3cqw6r2zy4xx2bc47s3w6rbdfgafr7565p2n4y"
            }),
        );
        assert_eq!(extract_app_slug(&doc), Some("quiz-1".to_string()));
    }

    #[test]
    fn test_extract_app_slug_spa_bundle_with_slug_field() {
        // spa-bundle format must also be matched (the bug this fixes)
        let doc = make_projected_doc(
            "Content",
            "content-lamad-app",
            serde_json::json!({
                "contentFormat": "spa-bundle",
                "hAppId": "lamad",
                "contentBody": "{\"slug\":\"lamad\",\"entryPoint\":\"index.html\"}",
                "blobCid": "bafkr4ic5ccvdzh6jpdcemmh6kl4zs4cb4k2mc4ptfsnmo6ptnjhn6qbvwq"
            }),
        );
        assert_eq!(extract_app_slug(&doc), Some("lamad".to_string()));
    }

    #[test]
    fn test_extract_app_slug_spa_bundle_falls_back_to_id() {
        let doc = make_projected_doc(
            "Content",
            "lamad-root",
            serde_json::json!({
                "contentFormat": "spa-bundle",
                "id": "lamad-root",
                "blobCid": "bafkr4ic5ccvdzh6jpdcemmh6kl4zs4cb4k2mc4ptfsnmo6ptnjhn6qbvwq"
            }),
        );
        assert_eq!(extract_app_slug(&doc), Some("lamad-root".to_string()));
    }

    #[test]
    fn test_extract_app_slug_html5_app_falls_back_to_id() {
        let doc = make_projected_doc(
            "Content",
            "simulation-phys",
            serde_json::json!({
                "contentFormat": "html5-app",
                "id": "simulation-phys",
                "blobCid": "bafkr4iahsa4zvxtj2y3kc23afy5yuie5bg7igmuosdxo5sorushl6thveu"
            }),
        );
        assert_eq!(extract_app_slug(&doc), Some("simulation-phys".to_string()));
    }

    #[test]
    fn test_extract_app_slug_ignores_non_app_format() {
        let doc = make_projected_doc(
            "Content",
            "concept-123",
            serde_json::json!({
                "contentFormat": "markdown",
                "slug": "concept-123"
            }),
        );
        assert_eq!(extract_app_slug(&doc), None);
    }

    #[test]
    fn test_extract_app_slug_ignores_non_content_doc_type() {
        let doc = make_projected_doc(
            "Human",
            "human-abc",
            serde_json::json!({
                "contentFormat": "html5-app",
                "slug": "quiz-1"
            }),
        );
        assert_eq!(extract_app_slug(&doc), None);
    }

    #[test]
    fn test_extract_app_slug_returns_none_for_missing_format() {
        let doc = make_projected_doc(
            "Content",
            "content-no-format",
            serde_json::json!({
                "slug": "quiz-1",
                "blobCid": "bafkr4idez22xnaj2qzvh3cqw6r2zy4xx2bc47s3w6rbdfgafr7565p2n4y"
            }),
        );
        assert_eq!(extract_app_slug(&doc), None);
    }

    #[test]
    fn test_extract_app_slug_returns_none_for_empty_slug() {
        let doc = make_projected_doc(
            "Content",
            "content-empty",
            serde_json::json!({
                "contentFormat": "html5-app",
                "slug": "",
                "id": ""
            }),
        );
        assert_eq!(extract_app_slug(&doc), None);
    }

    #[test]
    fn test_extract_app_slug_spa_bundle_returns_none_for_empty_slug() {
        let doc = make_projected_doc(
            "Content",
            "spa-empty",
            serde_json::json!({
                "contentFormat": "spa-bundle",
                "slug": "",
                "id": ""
            }),
        );
        assert_eq!(extract_app_slug(&doc), None);
    }
}
