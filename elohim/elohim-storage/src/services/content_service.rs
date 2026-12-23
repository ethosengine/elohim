//! Content service - business logic for content operations
//!
//! Wraps the content repository with validation, event emission,
//! and cross-entity orchestration.

use std::sync::Arc;

use crate::db::content_diesel::ContentProjectionPatch;
use crate::db::{self, content_diesel, context::AppContext, DbPool};
use crate::error::StorageError;
use crate::generated_enums::{ALL_CONTENT_FORMATS, ALL_CONTENT_TYPES, ALL_REACH_LEVELS};
use crate::hc_client::HcClient;
use crate::services::conductor_writes;

use super::events::{EventBus, StorageEvent};

/// A missing projection anchor does not establish native absence. If the
/// conductor confirms that this ID already exists, apply the requested patch
/// through its normal update/authority checks. Every other failure propagates;
/// this recovery spends at most one create and one update. Heal callers retain
/// their existing readback recovery and never mint a replacement version here.
async fn create_or_update_existing_content(
    election: content_diesel::HeadElection,
    create: impl std::future::Future<Output = Result<Vec<u8>, StorageError>>,
    update: impl std::future::Future<Output = Result<Vec<u8>, StorageError>>,
) -> Result<Vec<u8>, StorageError> {
    match create.await {
        Err(error)
            if matches!(election, content_diesel::HeadElection::Declare)
                && super::reanchor_backfill::is_already_anchored_error(&error) =>
        {
            update.await
        }
        result => result,
    }
}

/// A recovery can create an absent root. Only an explicit declaration can
/// update the version already on the conductor, even when SQL reports a
/// different type for the same ID.
async fn write_at_anchor<U>(
    id: &str,
    anchored: bool,
    election: content_diesel::HeadElection,
    create: impl std::future::Future<Output = Result<Vec<u8>, StorageError>>,
    update: impl Fn() -> U,
) -> Result<Vec<u8>, StorageError>
where
    U: std::future::Future<Output = Result<Vec<u8>, StorageError>>,
{
    if anchored && matches!(election, content_diesel::HeadElection::Declare) {
        match update().await {
            Err(e) if is_stale_anchor_error(&e) => {
                tracing::warn!(
                    id,
                    "conductor has no root behind the stored anchor; attempting checked create"
                );
            }
            result => return result,
        }
    }
    create_or_update_existing_content(election, create, update()).await
}

/// True when `update_content` refused because THIS network holds no Content
/// root for the id at all — the stale-anchor class `update_via_conductor`
/// heals by re-publishing the full entry through `create_content`.
///
/// Two spellings of one fact. `"no Content entry found"` is the original
/// (2026-06-10). `"canonical root history unavailable"` is what the zome says
/// since `update_content` resolves the canonical identity root FIRST: with no
/// `IdToContent` link anywhere, that resolution is empty and the zome answers
/// `PENDING` before it can reach the older message — so the post-reset class
/// the heal exists for stopped matching it (the 2026-10-07 household recast:
/// 50+ minutes of PENDING on `elohim-host-landing`). Healing on it is safe for
/// the same reason the original is: `create_content` refuses (`already exists`)
/// whenever any `IdToContent` link is visible on the network, so a root that
/// does exist is never shadowed. The sibling `"candidate root history
/// unavailable"` (links exist, a root has not gossiped in) is deliberately NOT
/// matched — that is a wait, not an absence.
pub(crate) fn is_stale_anchor_error(err: &StorageError) -> bool {
    let msg = err.to_string();
    msg.contains("no Content entry found") || msg.contains("canonical root history unavailable")
}

/// Largest batch of freshly authored rows [`ContentService::bulk_create_and_notarize`]
/// roots inline. An app registration is one row; a seed batch is hundreds, and
/// rooting those inline would hold the HTTP request on the conductor for
/// minutes — they stay with the re-anchor backfill, marked locally authored.
pub(crate) const INLINE_ROOT_NOTARIZE_MAX: usize = 16;

/// Aggregate wall-clock budget for all inline root notarizations in one bulk
/// request; kept below the doorway's 12 s POST forward deadline so the request
/// answers in time. Rows past it stay with the re-anchor backfill.
pub(crate) const INLINE_ROOT_BUDGET_MS: u64 = 8_000;

/// Bound on a single inline conductor root call (further clamped to the
/// remaining aggregate budget). On elapse the row keeps its Diesel-only write.
pub(crate) const INLINE_ROOT_PER_CALL_MS: u64 = 4_000;

/// Prefix of the refusal a heal-class write returns for a row this peer did
/// not author. Callers pre-filter, so reaching it means a race, not a loop.
pub(crate) const NOT_LOCAL_AUTHOR_REFUSAL: &str = "not locally authored";
const ISSUER_REQUIRED: &str = "attestation requires its issuer";

/// A heal lacking authority waits for the authentic record to arrive.
pub(crate) fn is_reauthor_forbidden(err: &StorageError) -> bool {
    matches!(err, StorageError::Forbidden(msg) if msg.starts_with(NOT_LOCAL_AUTHOR_REFUSAL) || msg.starts_with(ISSUER_REQUIRED))
}

/// The snapshot and the proposed type must both permit a background write.
/// Even a locally marked row cannot supply the issuer's original signed action.
fn check_heal_content_type(
    election: content_diesel::HeadElection,
    stored: &str,
    proposed: Option<&str>,
) -> Result<(), StorageError> {
    if election == content_diesel::HeadElection::Declare {
        return Ok(());
    }
    if let Some(kind) = std::iter::once(stored)
        .chain(proposed)
        .find(|kind| kind.starts_with(content_diesel::ATTESTATION_KIND_PREFIX))
    {
        return Err(StorageError::Forbidden(format!(
            "{ISSUER_REQUIRED}: {kind}"
        )));
    }
    Ok(())
}

/// The receiver guard. A heal-class write (`PreserveExistingDeclaration` —
/// the re-anchor backfill, the ghost witness, an inline registration root) may
/// mint a DHT root only for a row this peer authored; minting one for a row
/// that arrived from a peer makes THIS peer the root author of somebody else's
/// content (runbook I1/I2). A request-borne write (`Declare` — the HTTP PATCH a
/// person or deploy sends this peer) is itself the local act of authority.
pub(crate) fn may_mint_root(
    election: content_diesel::HeadElection,
    locally_authored: bool,
) -> bool {
    locally_authored || matches!(election, content_diesel::HeadElection::Declare)
}

/// A PATCH that changes nothing: on a NULL-anchor row `update_via_conductor`
/// publishes the row as it stands (its root).
pub(crate) fn empty_update_view() -> crate::views::UpdateContentInputView {
    crate::views::UpdateContentInputView {
        title: None,
        description: None,
        content_body: None,
        content_format: None,
        content_type: None,
        metadata: None,
        tags: None,
        reach: None,
        blob_cid: None,
        server_blob_cid: None,
        p2p_published_at: None,
    }
}

/// Root each freshly authored id, THEN announce — the author-side ordering of
/// [`ContentService::bulk_create_and_notarize`], lifted out so it is testable
/// without a conductor. Rows are rooted in order while the aggregate `budget`
/// remains (checked before each call; each call is bounded by
/// [`INLINE_ROOT_PER_CALL_MS`] and the remaining budget), at most
/// [`INLINE_ROOT_NOTARIZE_MAX`]. A row held for its author is skipped.
/// On exhaustion or a conductor error rooting stops and
/// the rest is left to the backfill (rows stay marked locally authored). The
/// announcement always happens, exactly once.
pub(crate) async fn notarize_roots_then_announce<F, Fut>(
    authored: &[String],
    budget: std::time::Duration,
    mut notarize: F,
    announce: impl FnOnce(),
) where
    F: FnMut(String) -> Fut,
    Fut: std::future::Future<Output = Result<(), StorageError>>,
{
    let deadline = tokio::time::Instant::now() + budget;
    let per_call = std::time::Duration::from_millis(INLINE_ROOT_PER_CALL_MS);
    let mut rooted_inline = 0usize;
    let mut held_for_author = 0usize;
    for id in authored.iter().take(INLINE_ROOT_NOTARIZE_MAX) {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            break;
        }
        let bound = remaining.min(per_call);
        let outcome = match tokio::time::timeout(bound, notarize(id.clone())).await {
            Ok(r) => r,
            Err(_) => Err(StorageError::Timeout(format!(
                "root notarization for {id} exceeded {bound:?}"
            ))),
        };
        match outcome {
            Ok(()) => rooted_inline += 1,
            Err(e) if is_reauthor_forbidden(&e) => held_for_author += 1,
            Err(e) => {
                tracing::warn!(
                    content_id = %id, error = %e,
                    "bulk create: the author's root was not notarized before announcement; \
                     the re-anchor backfill roots it (the row is marked locally authored)"
                );
                break;
            }
        }
    }
    tracing::info!(
        rooted_inline,
        held_for_author,
        left_to_backfill = authored.len() - rooted_inline - held_for_author,
        "bulk create: inline roots done; the re-anchor backfill roots the rest"
    );
    announce();
}

/// Content service for business logic
pub struct ContentService {
    pool: DbPool,
    ctx: AppContext,
    events: Arc<EventBus>,
    /// The content search fold, when this peer runs one: woken after every write this service
    /// makes, so a new or changed row folds without waiting for the fold's sweep.
    search: std::sync::OnceLock<Arc<crate::search::SearchIndex>>,
}

/// Merge into canonical metadata without importing the denormalized server column.
fn merge_server_bundle_metadata(
    existing: Option<&str>,
    patch: Option<&serde_json::Value>,
    server_hash: Option<&str>,
) -> Result<Option<String>, StorageError> {
    if patch.is_none() && server_hash.is_none() {
        return Ok(None);
    }
    let base = existing
        .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok())
        .unwrap_or_else(|| serde_json::json!({}));
    let mut merged = match (base, patch) {
        (serde_json::Value::Object(mut base), Some(serde_json::Value::Object(patch))) => {
            base.extend(patch.clone());
            serde_json::Value::Object(base)
        }
        (_, Some(patch)) => patch.clone(),
        (base, None) => base,
    };
    if let Some(hash) = server_hash {
        let object = merged.as_object_mut().ok_or_else(|| {
            StorageError::Validation("SSR bundle metadata must be an object".into())
        })?;
        object.insert(
            "serverBlobCid".into(),
            serde_json::Value::String(hash.into()),
        );
    }
    Ok(Some(
        serde_json::to_string(&merged).map_err(|e| StorageError::Internal(e.to_string()))?,
    ))
}

impl ContentService {
    /// Create a new content service
    pub fn new(pool: DbPool, ctx: AppContext, events: Arc<EventBus>) -> Self {
        Self {
            pool,
            ctx,
            events,
            search: std::sync::OnceLock::new(),
        }
    }

    /// Attach the content search fold this service wakes after a write. Once per service; a
    /// second attach is ignored (the first fold keeps being woken).
    pub fn attach_search_index(&self, index: Arc<crate::search::SearchIndex>) {
        let _ = self.search.set(index);
    }

    /// The content search fold this service wakes, if one is attached.
    pub fn search_index(&self) -> Option<&Arc<crate::search::SearchIndex>> {
        self.search.get()
    }

    /// Wake the search fold, if there is one: `content` changed.
    fn notify_search(&self) {
        if let Some(index) = self.search.get() {
            index.notify();
        }
    }

    /// Get a connection from the pool
    fn conn(
        &self,
    ) -> Result<
        diesel::r2d2::PooledConnection<diesel::r2d2::ConnectionManager<diesel::SqliteConnection>>,
        StorageError,
    > {
        self.pool
            .get()
            .map_err(|e| StorageError::Internal(format!("Pool error: {}", e)))
    }

    // =========================================================================
    // Read Operations
    // =========================================================================

    /// Get content by ID — INTERNAL use only.
    ///
    /// Passes `require_provenance: false` so internal callers (update merge,
    /// relationship existence check, delete_cascade) can see pre-drain rows.
    /// The external HTTP boundary (`handle_db_content_by_id`) does NOT route
    /// through this method — it calls `content_diesel::get_content_with_tags`
    /// directly with `require_provenance: true`.
    pub fn get(&self, id: &str) -> Result<Option<crate::db::models::Content>, StorageError> {
        let mut conn = self.conn()?;
        content_diesel::get_content(
            &mut conn,
            &self.ctx,
            id,
            content_diesel::MinTrust::Invisible,
        )
    }

    /// List content with filters — INTERNAL use only.
    ///
    /// Passes `require_provenance: false`. The external HTTP boundary
    /// (`handle_db_content_list`) does NOT route through this method.
    pub fn list(
        &self,
        query: &content_diesel::ContentQuery,
    ) -> Result<Vec<crate::db::models::ContentWithTags>, StorageError> {
        let mut conn = self.conn()?;
        content_diesel::list_content(
            &mut conn,
            &self.ctx,
            query,
            content_diesel::MinTrust::Invisible,
        )
    }

    /// Get content by tag — INTERNAL use only.
    pub fn get_by_tag(
        &self,
        tag: &str,
        limit: u32,
    ) -> Result<Vec<crate::db::models::ContentWithTags>, StorageError> {
        let mut conn = self.conn()?;
        content_diesel::get_content_by_tag(&mut conn, &self.ctx, tag, limit as i64)
    }

    /// Search content by text — INTERNAL use only.
    pub fn search(
        &self,
        query: &str,
        limit: u32,
    ) -> Result<Vec<crate::db::models::ContentWithTags>, StorageError> {
        self.list(&content_diesel::ContentQuery {
            search: Some(query.to_string()),
            limit: limit as i64,
            ..Default::default()
        })
    }

    // =========================================================================
    // Write Operations
    // =========================================================================

    /// Create a single content item THIS peer authors (HTTP create, local
    /// producers). The row is marked locally authored, so the re-anchor
    /// backfill may mint its DHT root if no conductor was attached at write
    /// time. A row that arrived from a peer must use
    /// [`Self::create_received_from_peer`] instead.
    pub fn create(
        &self,
        input: content_diesel::CreateContentInput,
    ) -> Result<crate::db::models::ContentWithTags, StorageError> {
        self.create_with_authority(input, true)
    }

    /// Persist a content row that arrived from a peer (resolve-on-read). NOT
    /// marked locally authored: this peer holds no authority to mint its DHT
    /// root, so the heal-class sweeps hold it until the author's root is
    /// adopted (runbook I1/I2 — transport evidence is never authority).
    pub fn create_received_from_peer(
        &self,
        input: content_diesel::CreateContentInput,
    ) -> Result<crate::db::models::ContentWithTags, StorageError> {
        self.create_with_authority(input, false)
    }

    fn create_with_authority(
        &self,
        input: content_diesel::CreateContentInput,
        locally_authored: bool,
    ) -> Result<crate::db::models::ContentWithTags, StorageError> {
        // Validate required fields
        self.validate_content(&input)?;

        // Create content
        let mut conn = self.conn()?;
        let result = content_diesel::create_content(&mut conn, &self.ctx, input)?;
        if locally_authored {
            content_diesel::mark_locally_authored(
                &mut conn,
                &self.ctx,
                std::slice::from_ref(&result.content.id),
                content_diesel::AUTHORED_VIA_LOCAL_CREATE,
            )?;
        }

        // Emit event
        self.events.emit(StorageEvent::ContentCreated {
            id: result.content.id.clone(),
            title: result.content.title.clone(),
            content_type: Some(result.content.content_type.clone()),
        });
        self.notify_search();

        Ok(result)
    }

    /// Bulk create content items THIS peer authors (seeding, app
    /// registration). Rows this call inserted are marked locally authored;
    /// rows that already existed (e.g. received from a peer first) are not.
    pub fn bulk_create(
        &self,
        items: Vec<content_diesel::CreateContentInput>,
    ) -> Result<content_diesel::BulkResult, StorageError> {
        let (result, ids, _authored) = self.bulk_insert_authored(items)?;
        self.announce_bulk(&result, ids);
        Ok(result)
    }

    /// [`Self::bulk_create`], notarizing each freshly authored root through the
    /// own conductor BEFORE the creation is announced to sync.
    ///
    /// The announcement is what carries the row to peers. Announced first, a
    /// sibling's heal sweep could reach the row before this peer's root exists
    /// (household, 2026-10-17: the receiver rooted the author's slug 3 s ahead
    /// of the author). The receiver guard already refuses that; this ordering
    /// closes the window from the author's side, so a registration leaves the
    /// author holding its root.
    ///
    /// Bounded: only a batch of at most [`INLINE_ROOT_NOTARIZE_MAX`] fresh rows
    /// is notarized inline, within the [`INLINE_ROOT_BUDGET_MS`] aggregate budget. A larger
    /// seed batch, a failed notarization, or no conductor (`hc = None`) keeps
    /// today's Diesel-only write; the rows stay marked locally authored, so the
    /// re-anchor backfill roots them later. HTTP shapes are unchanged.
    pub async fn bulk_create_and_notarize(
        &self,
        hc: Option<&Arc<HcClient>>,
        items: Vec<content_diesel::CreateContentInput>,
    ) -> Result<content_diesel::BulkResult, StorageError> {
        let (result, ids, roots) = self.bulk_insert_authored(items)?;
        let announce = || self.announce_bulk(&result, ids);
        match hc {
            Some(hc) => {
                notarize_roots_then_announce(
                    &roots,
                    std::time::Duration::from_millis(INLINE_ROOT_BUDGET_MS),
                    |id| async move {
                        self.update_via_conductor(
                            hc,
                            &id,
                            empty_update_view(),
                            // The same write the backfill would make for
                            // this row: a heal-class root, not a head
                            // declaration (a release declares its own).
                            content_diesel::HeadElection::PreserveExistingDeclaration,
                        )
                        .await
                        .map(|_| ())
                    },
                    announce,
                )
                .await
            }
            None => announce(),
        }
        Ok(result)
    }

    /// Validate, insert, and mark the rows THIS call inserted as locally
    /// authored. Returns the result, every input id (for the announcement), and
    /// the freshly authored ids born without an anchor (the roots left to
    /// mint). Emits nothing.
    fn bulk_insert_authored(
        &self,
        items: Vec<content_diesel::CreateContentInput>,
    ) -> Result<(content_diesel::BulkResult, Vec<String>, Vec<String>), StorageError> {
        // Validate all items first
        for (i, item) in items.iter().enumerate() {
            if let Err(e) = self.validate_content(item) {
                return Err(StorageError::InvalidInput(format!("item[{}]: {}", i, e)));
            }
        }

        let ids: Vec<String> = items.iter().map(|i| i.id.clone()).collect();
        // Only a row born WITHOUT an anchor has a root left to mint; a row the
        // caller stamped with a provenance anchor keeps today's path.
        let inline_eligible: std::collections::HashSet<String> = items
            .iter()
            .filter(|i| {
                i.dht_anchor_hash.is_none()
                    && !i
                        .content_type
                        .starts_with(content_diesel::ATTESTATION_KIND_PREFIX)
            })
            .map(|i| i.id.clone())
            .collect();

        // Perform bulk create
        let mut conn = self.conn()?;
        // Chunked: a seed batch can carry more ids than one IN list may bind.
        let present = |conn: &mut diesel::SqliteConnection| {
            let mut found = std::collections::HashSet::new();
            for chunk in ids.chunks(500) {
                found.extend(content_diesel::check_content_exists(
                    conn, &self.ctx, chunk,
                )?);
            }
            Ok::<_, StorageError>(found)
        };
        let existed = present(&mut conn)?;
        let result = content_diesel::bulk_create_content(&mut conn, &self.ctx, items)?;
        let mut authored: Vec<String> = present(&mut conn)?
            .into_iter()
            .filter(|id| !existed.contains(id))
            .collect();
        authored.sort();
        authored.dedup();
        content_diesel::mark_locally_authored(
            &mut conn,
            &self.ctx,
            &authored,
            content_diesel::AUTHORED_VIA_LOCAL_BULK,
        )?;
        let roots = authored
            .into_iter()
            .filter(|id| inline_eligible.contains(id))
            .collect();
        Ok((result, ids, roots))
    }

    /// Announce a bulk creation (the event the sync projector broadcasts from).
    fn announce_bulk(&self, result: &content_diesel::BulkResult, ids: Vec<String>) {
        // Emit event if any items were inserted
        if result.inserted > 0 {
            self.events.emit(StorageEvent::ContentBulkCreated {
                count: result.inserted as usize,
                ids,
            });
            self.notify_search();
        }
    }

    /// Partially update a content item (PATCH semantics) — metadata-only /
    /// non-notarized fields.
    ///
    /// The `view.metadata` field is shallow-merged with existing metadata:
    /// only the keys present in the patch object are overwritten.
    ///
    /// Notarized fields (blob_cid, reach) are NOT written here — they are
    /// authored through the conductor by [`Self::update_via_conductor`] so the
    /// Holochain DHT witnesses a single head (in context with the network) that
    /// gossips to every peer. There is no diesel-direct "amber" write: a
    /// per-peer, un-witnessed head could never derive green (green == DHT
    /// witnessed / anchored) and would diverge across backends. The amber *tier*
    /// survives as a derived read signal; cross-peer amber convergence is healed
    /// by the DocStore reverse-projection
    /// (`sync::projector::reverse_project_content_doc`), which writes
    /// `crdt_converged_at` at the db layer directly — not through this method.
    pub fn update(
        &self,
        id: &str,
        view: crate::views::UpdateContentInputView,
    ) -> Result<crate::db::models::ContentWithTags, StorageError> {
        if view.server_blob_cid.is_some()
            || view
                .metadata
                .as_ref()
                .is_some_and(|metadata| metadata.0.get("serverBlobCid").is_some())
        {
            return Err(StorageError::Validation(
                "serverBlobCid requires the conductor-backed Content update".into(),
            ));
        }
        let mut conn = self.conn()?;

        // Compute merged metadata_json before entering the DB layer
        let merged_metadata_json =
            if let Some(patch_meta) = &view.metadata {
                let existing = content_diesel::get_content(
                    &mut conn,
                    &self.ctx,
                    id,
                    content_diesel::MinTrust::Invisible,
                )?
                .ok_or_else(|| StorageError::NotFound(format!("Content not found: {}", id)))?;

                let existing_meta: serde_json::Value = existing
                    .metadata_json
                    .as_deref()
                    .and_then(|s| serde_json::from_str(s).ok())
                    .unwrap_or(serde_json::Value::Object(serde_json::Map::new()));

                let patch_value = patch_meta.0.clone();
                if existing_meta.get("serverBlobCid").is_some() && !patch_value.is_object() {
                    return Err(StorageError::Validation(
                    "replacing SSR bundle metadata requires the conductor-backed Content update"
                        .into(),
                ));
                }
                let merged = match (existing_meta, patch_value) {
                    (serde_json::Value::Object(mut base), serde_json::Value::Object(patch)) => {
                        for (k, v) in patch {
                            base.insert(k, v);
                        }
                        serde_json::Value::Object(base)
                    }
                    (_, patch) => patch, // fallback: replace entirely
                };

                Some(serde_json::to_string(&merged).map_err(|e| {
                    StorageError::Internal(format!("Metadata serialize error: {}", e))
                })?)
            } else {
                None
            };

        let input = content_diesel::UpdateContentInput {
            id: id.to_string(),
            title: view.title,
            description: view.description,
            content_body: view.content_body,
            content_format: view.content_format,
            content_type: view.content_type,
            metadata_json: merged_metadata_json,
            tags: view.tags,
            reach: view.reach,
            blob_cid: view.blob_cid,
            server_blob_cid: view.server_blob_cid,
            p2p_published_at: view.p2p_published_at,
            // The HTTP PATCH path never stamps the amber tier — that is the
            // DocStore reverse-projection's job (drift-heal). Always None here.
            crdt_converged_at: None,
        };

        let result = content_diesel::update_content(&mut conn, &self.ctx, input)?;

        self.events.emit(StorageEvent::ContentUpdated {
            id: result.content.id.clone(),
        });
        self.notify_search();

        Ok(result)
    }

    /// Substrate-correct PATCH path: round-trip the patch through the local
    /// conductor's content_store zome so DHT gossip propagates the entry to
    /// every alpha peer.
    ///
    /// Per substrate-rea-replication-fix Task 8c, this branches on whether
    /// the row already has a DHT anchor:
    ///
    /// 1. **Lazy-migration bootstrap** (`dht_anchor_hash IS NULL`). The row
    ///    was created via `bulk_create_content` during seeding and never
    ///    published to the DHT. First PATCH must publish — we construct a
    ///    full `CreateContentInput` from the existing SQL row + patch
    ///    applied, call `create_content` on the zome, then wait for the
    ///    `ContentCommitted` signal to project the anchor + patch into SQL.
    ///
    /// 2. **Standard update** (`dht_anchor_hash IS NOT NULL`). The DHT
    ///    already has a prior entry. Send only the patched fields via
    ///    `update_content`, which fetches the prev entry, applies the patch
    ///    preserving absent fields, and writes the update via `update_entry`.
    ///
    /// Both paths converge on `ContentCommitted` → `upsert_with_anchor` →
    /// local SQL row with the new `dht_anchor_hash` (and patched fields).
    /// The bounded poll below sees the projection land in ~tens of ms via
    /// the in-process signal subscriber wired in Task 6.5.
    ///
    /// `election` decides whether the committed action also becomes this row's
    /// NOTARY-DECLARED head, and is required at every call site rather than
    /// defaulted — see [`content_diesel::HeadElection`]. Request-borne
    /// re-notarization declares; the heal-class re-author sweeps preserve.
    /// The author's publish is the head-declaration act, so it also declares the
    /// author's own staging election for the version it just committed. The
    /// caller records the returned ordering on the row in the same transaction
    /// that declares the version there.
    ///
    /// Two things follow. Siblings can adopt the version from the author's own
    /// signed election before it gossips in (`services::courier_obey`); the
    /// author's standing over its own version is what they check. And the row
    /// never names a published version with a cleared ordering, which a stale
    /// sibling doc still naming the previous head could otherwise use to roll
    /// the author back (a complete old election beats a NULL ordering).
    ///
    /// [`AuthorElection::Unrecorded`] when the election could not be declared or
    /// is out-voted by something other than an earned head this version stands
    /// beneath: the row then keeps the declaration the publish makes, with no
    /// ordering, exactly as before this existed, and siblings adopt only once
    /// some election for the version reaches them.
    ///
    /// [`AuthorElection::StagedBeneath`] when the election's winner is another
    /// head and this version is the election's STAGING CANDIDATE: the version is
    /// admitted as the candidate (the live election, not a SQL column, carries
    /// it — `staging_candidate_from_election` reads it back) and the canonical
    /// projection must stay on the winner.
    async fn declare_author_election(
        &self,
        hc: &Arc<HcClient>,
        id: &str,
        action: &str,
    ) -> AuthorElection {
        // No label here: this declare speaks in whatever voice the CALLER of
        // `update_via_conductor` / the create path declared (an operator's
        // PATCH, the sweep's re-author, the re-anchor backfill). Naming it
        // `HttpAuthor` at this depth made a machine's declare read as a
        // person's act.
        let declared = conductor_writes::call_declare_canonical_content_head(
            hc,
            id,
            action.to_string(),
            None,
            false,
        )
        .await;
        let declared = match declared {
            Ok(d) => d,
            Err(e) => {
                tracing::warn!(
                    content_id = %id, head = %action, error = %e,
                    "publish: the author's own election for its new version was not declared; \
                     siblings cannot adopt it from carried evidence until an election for it exists"
                );
                return AuthorElection::Unrecorded;
            }
        };
        crate::metrics::inc_content_canonical_link_minted("author_publish");
        let elected = declared.head_action_hash.to_string();
        let candidate = declared.staging_candidate.as_ref().map(|c| c.to_string());
        match author_election_disposition(action, &elected, candidate.as_deref()) {
            AuthorElectionDisposition::Elected => declared
                .canonical_ordering()
                .map(|ordering| AuthorElection::Declared(ordering, declared.declared_at))
                .unwrap_or(AuthorElection::Unrecorded),
            AuthorElectionDisposition::StagedBeneath => {
                tracing::info!(
                    content_id = %id, head = %action, elected = %elected,
                    "publish: the author's version is the staging candidate beneath the \
                     elected head; the canonical projection stays on the winner"
                );
                AuthorElection::StagedBeneath
            }
            AuthorElectionDisposition::OutVoted => {
                tracing::info!(
                    content_id = %id, head = %action, elected = %elected,
                    "publish: the author's election for its new version is out-voted (an earned \
                     head stands over it); the row keeps the declaration the publish makes"
                );
                AuthorElection::Unrecorded
            }
        }
    }

    pub async fn update_via_conductor(
        &self,
        hc: &Arc<HcClient>,
        id: &str,
        view: crate::views::UpdateContentInputView,
        election: content_diesel::HeadElection,
    ) -> Result<crate::db::models::ContentWithTags, StorageError> {
        self.update_via_conductor_with_receipt(hc, id, view, election)
            .await
            .map(|(row, _)| row)
    }

    /// [`Self::update_via_conductor`], and the action hash of the version it wrote. The hash comes
    /// from the conductor's own output: the row is read again afterwards and can name another
    /// version by then.
    pub async fn update_via_conductor_with_receipt(
        &self,
        hc: &Arc<HcClient>,
        id: &str,
        view: crate::views::UpdateContentInputView,
        election: content_diesel::HeadElection,
    ) -> Result<(crate::db::models::ContentWithTags, String), StorageError> {
        let existing = {
            let mut conn = self.conn()?;
            content_diesel::get_content_with_tags(
                &mut conn,
                &self.ctx,
                id,
                content_diesel::MinTrust::Invisible,
            )?
            .ok_or_else(|| StorageError::NotFound(format!("Content not found: {}", id)))?
        };

        check_heal_content_type(
            election,
            &existing.content.content_type,
            view.content_type.as_deref(),
        )?;

        // Refuse a reach change the substrate cannot carry, BEFORE any write —
        // a partial apply followed by a refusal would diverge SQL from the DHT.
        // See `reach_patch_refusal` for why the anchored path cannot honor it.
        if let Some(refusal) = reach_patch_refusal(
            id,
            existing.content.dht_anchor_hash.as_deref(),
            &existing.content.reach,
            view.reach.as_deref(),
        ) {
            return Err(refusal);
        }

        // RECEIVER GUARD — both create fallbacks below (the NULL-anchor
        // bootstrap and the stale-anchor heal) mint a DHT root under THIS
        // conductor's key. Resolved once, enforced at each fallback.
        let locally_authored = {
            let mut conn = self.conn()?;
            content_diesel::is_locally_authored(&mut conn, &self.ctx, id)?
        };
        let root_refusal = || {
            StorageError::Forbidden(format!(
                "{NOT_LOCAL_AUTHOR_REFUSAL}: content {id} arrived from a peer; this peer holds \
                 no authority to mint its root — held for adoption of the author's root"
            ))
        };
        let may_mint = may_mint_root(election, locally_authored);

        // Both executable hashes belong to the same Content snapshot. Never
        // bootstrap from the mutable SQL server column (an unverified hint).
        let merged_metadata_json = merge_server_bundle_metadata(
            existing.content.metadata_json.as_deref(),
            view.metadata.as_ref().map(|value| &value.0),
            view.server_blob_cid.as_deref(),
        )?;

        let new_blob_cid = view.blob_cid.clone();

        // Built unconditionally: the NULL-anchor branch publishes it, and the
        // stale-anchor heal below re-publishes it when the conductor has lost
        // the entry the anchor points at (post-DHT-reset class, 2026-06-10).
        // Lazy-migration bootstrap: publish the full entry, applying patch
        // on top of the existing SQL row's data. Fields not patched fall
        // through to the existing row's values.
        let bootstrap = {
            lamad_types::CreateContentInput {
                id: existing.content.id.clone(),
                content_type: view
                    .content_type
                    .clone()
                    .unwrap_or_else(|| existing.content.content_type.clone()),
                title: view
                    .title
                    .clone()
                    .unwrap_or_else(|| existing.content.title.clone()),
                description: view
                    .description
                    .clone()
                    .unwrap_or_else(|| existing.content.description.clone().unwrap_or_default()),
                summary: None,
                content: view
                    .content_body
                    .clone()
                    .or_else(|| existing.content.content_body.clone())
                    .unwrap_or_default(),
                content_format: view
                    .content_format
                    .clone()
                    .unwrap_or_else(|| existing.content.content_format.clone()),
                tags: view.tags.clone().unwrap_or_else(|| existing.tags.clone()),
                source_path: None,
                related_node_ids: Vec::new(),
                reach: view
                    .reach
                    .clone()
                    .unwrap_or_else(|| existing.content.reach.clone()),
                estimated_minutes: None,
                thumbnail_url: None,
                metadata_json: merged_metadata_json
                    .clone()
                    .or_else(|| existing.content.metadata_json.clone())
                    .unwrap_or_else(|| "{}".to_string()),
                blob_cid: new_blob_cid
                    .clone()
                    .or_else(|| existing.content.blob_cid.clone()),
                content_size_bytes: existing.content.content_size_bytes.map(|n| n as u64),
            }
        };

        let patch = anchored_update_input(
            id,
            &view,
            new_blob_cid.clone(),
            merged_metadata_json.clone(),
        );
        let output_bytes = write_at_anchor(
            id,
            existing.content.dht_anchor_hash.is_some(),
            election,
            async {
                if !may_mint {
                    return Err(root_refusal());
                }
                conductor_writes::call_create_content(hc, &bootstrap).await
            },
            || conductor_writes::call_update_content(hc, &patch),
        )
        .await?;

        // Eagerly project the SQL row from the zome output (Gap-F fix).
        //
        //    The conductor returned successfully and gave us the committed
        //    Content entry + ActionHash. We project synchronously here using
        //    the same upsert_with_anchor the signal handler calls, with the
        //    same field mapping (ContentEntry → ContentProjectionPatch).
        //    This is idempotent with the async signal: both derive the same
        //    patch fields from the same committed entry, so a later signal
        //    arrival produces the same SQL row.
        //
        //    action_hash string form: holo_hash ActionHash Display → "uhCkk…"
        //    base32 form, identical to what the signal carries.
        let output =
            rmp_serde::from_slice::<lamad_types::ContentOutput>(&output_bytes).map_err(|e| {
                StorageError::Internal(format!(
                    "conductor returned success for content write but output \
                     could not be decoded as ContentOutput: {e}"
                ))
            })?;
        let action_hash_str = format!("{}", output.action_hash);
        let oc = &output.content;
        let patch = committed_projection_patch(oc);
        // Declare the author's own election for the version BEFORE the row names
        // it, so the declaration and its ordering land together below: a row
        // naming B with a cleared ordering is exactly what an older complete
        // election could otherwise beat.
        let author_election = if matches!(election, content_diesel::HeadElection::Declare) {
            self.declare_author_election(hc, id, &action_hash_str).await
        } else {
            AuthorElection::Unrecorded
        };
        // A version admitted only as the STAGING CANDIDATE beneath an elected
        // head must not become the local projected head: the row keeps the
        // winner's declaration (and its version fields). An ordinary anchor
        // records the authored action; an attestation keeps the winner's anchor.
        // The later canonical-head declare of
        // the winner is an idempotent same-head refresh instead of a B->A move
        // at equal ordering.
        let staged = matches!(author_election, AuthorElection::StagedBeneath);
        let (election, author_election) = match author_election {
            AuthorElection::StagedBeneath => (
                content_diesel::HeadElection::PreserveExistingDeclaration,
                None,
            ),
            AuthorElection::Declared(ordering, at) => (election, Some((ordering, at))),
            AuthorElection::Unrecorded => (election, None),
        };
        // Mirror the COMMITTED reach into SQL when the re-publish carried a
        // reach change the projection would otherwise drop. See
        // `reach_mirror_after_renotarize` for why the projection drops it and
        // why this stays on the request-borne path only. It lands INSIDE the
        // projection's transaction (`project_own_commit`), so the row's reach
        // and its edges' reach move together.
        let mirror_reach = reach_mirror_after_renotarize(
            view.reach.as_deref(),
            &output.content.reach,
            &existing.content.reach,
        );
        let projection = {
            let mut pooled = self.conn()?;
            let projection = project_own_commit(
                &mut pooled,
                &self.ctx,
                id,
                patch,
                &action_hash_str,
                election,
                author_election,
                mirror_reach.as_deref(),
            )?;
            if !staged {
                projection.require_applied(id, &action_hash_str)?;
            }
            // The own conductor just committed this row: this peer now holds a
            // chain for it, so a later heal of it (dead / ghost anchor) is its
            // own to make. Non-fatal — a lost mark only holds that heal.
            if projection == content_diesel::AnchorProjection::Applied {
                if let Err(e) = content_diesel::mark_locally_authored(
                    &mut pooled,
                    &self.ctx,
                    &[id.to_string()],
                    content_diesel::AUTHORED_VIA_OWN_COMMIT,
                ) {
                    tracing::warn!(content_id = %id, error = %e, "could not mark the own commit locally authored");
                }
            }
            projection
        };

        // Tags, type and authored edges ride `committed_projection_patch` (the
        // eager projection above), exactly as every adopting peer projects them.

        let updated = {
            let mut conn = self.conn()?;
            content_diesel::get_content_with_tags(
                &mut conn,
                &self.ctx,
                id,
                content_diesel::MinTrust::Invisible,
            )?
            .ok_or_else(|| {
                StorageError::Internal(format!(
                    "content {id} projection written but row missing on re-read — \
                         this should not happen; check upsert_with_anchor for id"
                ))
            })?
        };

        if projection == content_diesel::AnchorProjection::Applied {
            self.events
                .emit(StorageEvent::ContentUpdated { id: id.to_string() });
        }
        Ok((updated, action_hash_str))
    }

    /// Recover and project the DHT anchor for content that is ALREADY committed
    /// to THIS conductor's DHT view but whose local SQL row is still
    /// NULL-anchor.
    ///
    /// The idempotent-success recovery for the reanchor backfill: when a
    /// re-author via `create_content` is refused with "… already exists. Use
    /// update_content …", the entry IS on the DHT — its anchored state is
    /// already reachable. Read the committed entry back (`get_content_by_id`,
    /// which recovers the `ActionHash` from the IdToContent link) and project it
    /// through the SAME `upsert_with_anchor` path a `ContentCommitted` signal
    /// uses, stamping the REAL `dht_anchor_hash`. The row then leaves the
    /// NULL-anchor candidate set permanently — ending the per-boot re-thrash
    /// that saturated adam's Cache-DB read pool.
    ///
    /// `Ok(true)` when the anchor was recovered and stamped. `Ok(false)` when
    /// the conductor unexpectedly has no entry for the id (the "already exists"
    /// claim could not be corroborated) — the caller keeps the row as a
    /// retryable failure, never fabricating an anchor.
    ///
    /// `election` is required for the same reason as on
    /// [`Self::update_via_conductor`]: recovering an anchor is a heal-class act,
    /// and its only caller (the re-anchor sweep) passes
    /// `PreserveExistingDeclaration` so a recovery can never crown a head.
    pub async fn project_existing_anchor(
        &self,
        hc: &Arc<HcClient>,
        id: &str,
        election: content_diesel::HeadElection,
    ) -> Result<bool, StorageError> {
        let Some(output) = conductor_writes::get_content_by_id(hc, id).await? else {
            return Ok(false);
        };

        // Mirror the projection the create/update path runs (upsert_with_anchor
        // with the committed ActionHash), so a recovered anchor is byte-identical
        // to one stamped by a fresh ContentCommitted signal. Field mapping is
        // identical to the eager-projection block in `update_via_conductor`.
        let action_hash_str = format!("{}", output.action_hash);
        let oc = &output.content;
        let patch = committed_projection_patch(oc);
        {
            let mut conn = self.conn()?;
            content_diesel::upsert_with_anchor(
                &mut conn,
                &self.ctx,
                id,
                patch,
                &action_hash_str,
                election,
            )?;
        }
        Ok(true)
    }

    /// Delete content by ID
    pub fn delete(&self, id: &str) -> Result<bool, StorageError> {
        let mut conn = self.conn()?;
        let deleted = content_diesel::delete_content(&mut conn, &self.ctx, id)?;
        content_diesel::clear_locally_authored(&mut conn, &self.ctx, id)?;

        if deleted {
            self.events
                .emit(StorageEvent::ContentDeleted { id: id.to_string() });
            self.notify_search();
        }

        Ok(deleted)
    }

    /// Delete content and cascade to relationships
    ///
    /// This is the preferred delete method as it maintains referential integrity.
    pub fn delete_cascade(&self, id: &str) -> Result<bool, StorageError> {
        // First check if content exists
        let exists = self.get(id)?.is_some();
        if !exists {
            return Ok(false);
        }

        let mut conn = self.conn()?;
        // Delete relationships where this content is source or target
        let _ =
            db::relationships_diesel::delete_relationships_for_content(&mut conn, &self.ctx, id);
        // Then delete content
        content_diesel::delete_content(&mut conn, &self.ctx, id)?;
        content_diesel::clear_locally_authored(&mut conn, &self.ctx, id)?;

        self.events
            .emit(StorageEvent::ContentDeleted { id: id.to_string() });
        self.notify_search();

        Ok(true)
    }

    // =========================================================================
    // Validation
    // =========================================================================

    /// Validate content input
    fn validate_content(
        &self,
        input: &content_diesel::CreateContentInput,
    ) -> Result<(), StorageError> {
        if input.id.is_empty() {
            return Err(StorageError::InvalidInput("id is required".into()));
        }

        if input.id.len() > 255 {
            return Err(StorageError::InvalidInput(
                "id must be <= 255 characters".into(),
            ));
        }

        if input.title.is_empty() {
            return Err(StorageError::InvalidInput("title is required".into()));
        }

        if input.title.len() > 500 {
            return Err(StorageError::InvalidInput(
                "title must be <= 500 characters".into(),
            ));
        }

        // Validate content_type — from protocol schema (generated_enums), permissive
        if !ALL_CONTENT_TYPES.contains(&input.content_type.as_str())
            && !input.content_type.starts_with("custom:")
        {
            // Allow custom types with prefix
            // Just warn, don't reject - be permissive
        }

        // Validate content_format — from protocol schema (generated_enums) + storage-specific extensions
        const STORAGE_EXTRA_FORMATS: &[&str] =
            &["yaml", "toml", "latex", "asciidoc", "iframe", "embed"];
        if !ALL_CONTENT_FORMATS.contains(&input.content_format.as_str())
            && !STORAGE_EXTRA_FORMATS.contains(&input.content_format.as_str())
        {
            return Err(StorageError::InvalidInput(format!(
                "content_format '{}' is not valid. Valid formats: {:?} (+ storage: {:?})",
                input.content_format, ALL_CONTENT_FORMATS, STORAGE_EXTRA_FORMATS
            )));
        }

        // Validate reach level — from protocol schema (generated_enums) + legacy for backward compat
        // 'local' removed 2026-06-27: it is not a content-visibility reach
        // (it belongs to the relationship/distance vocabulary) and the DNA
        // rejects it; accepting it here only let invalid rows reach the
        // conductor. See genesis check-reach-drift + reanchor_backfill guard.
        const LEGACY_REACH_LEVELS: &[&str] = &["regional", "invited", "federated"];
        if !ALL_REACH_LEVELS.contains(&input.reach.as_str())
            && !LEGACY_REACH_LEVELS.contains(&input.reach.as_str())
        {
            return Err(StorageError::InvalidInput(format!(
                "reach '{}' is not valid. Valid values: {:?} (+ legacy: {:?})",
                input.reach, ALL_REACH_LEVELS, LEGACY_REACH_LEVELS
            )));
        }

        // Validate metadata_json is valid JSON if provided
        if let Some(ref json_str) = input.metadata_json {
            if !json_str.is_empty() {
                serde_json::from_str::<serde_json::Value>(json_str).map_err(|e| {
                    StorageError::InvalidInput(format!("metadata_json is not valid JSON: {}", e))
                })?;
            }
        }

        Ok(())
    }

    // =========================================================================
    // Stats
    // =========================================================================

    /// Get content count by type
    pub fn get_stats(&self) -> Result<ContentStats, StorageError> {
        let mut conn = self.conn()?;
        let total = content_diesel::content_count(&mut conn, &self.ctx)? as u64;

        // For by_type stats, use a simplified approach
        // The Diesel module doesn't have a group-by-type function,
        // so we return total count with empty by_type map
        Ok(ContentStats {
            total_count: total,
            by_type: std::collections::HashMap::new(),
        })
    }
}

/// Project a commit THIS conductor just returned onto its row, in ONE
/// transaction: the committed reach mirror (when the request carried a reach
/// change), the verified version (`upsert_with_anchor` — body, tags, type and
/// the authored edges its metadata states), and the author's own election.
///
/// Order is load-bearing. The reach mirror runs FIRST: it narrows every stored
/// edge of the atom to the new reach (`authored_edges::narrow_edges_of_source`)
/// and moves the row's reach, so `upsert_with_anchor`'s authored-edge
/// projection — which stamps edges at the row's CURRENT reach — writes them at
/// the committed reach. Mirrored after (as it used to be, in a second
/// transaction), a reach-narrowing PATCH left the atom's authored edges at the
/// OLD, wider reach: an edge more open than the atom that authored it.
#[expect(
    clippy::too_many_arguments,
    reason = "The local commit applies its anchor, election, content patch and edge reach in one transaction"
)]
pub(crate) fn project_own_commit(
    conn: &mut diesel::SqliteConnection,
    ctx: &AppContext,
    id: &str,
    patch: ContentProjectionPatch,
    action_hash: &str,
    election: content_diesel::HeadElection,
    author_election: Option<(content_diesel::CanonicalOrdering, i64)>,
    mirror_reach: Option<&str>,
) -> Result<content_diesel::AnchorProjection, StorageError> {
    // Read-then-write (the stamp and the upsert both read the row first):
    // take the write lock up front so a concurrent projection makes this wait
    // under the busy timeout rather than fail the lock upgrade at once.
    crate::db::read_then_write_transaction::<_, StorageError, _>(conn, |conn| {
        let projection = content_diesel::project_committed_anchor(
            conn,
            ctx,
            id,
            patch,
            action_hash,
            election,
            mirror_reach,
        )?;
        if projection == content_diesel::AnchorProjection::KeptDeclaredAttestation {
            return Ok(projection);
        }
        if let Some((ordering, declared_at)) = author_election {
            let outcome = content_diesel::stamp_declared_head_mode(
                conn,
                ctx,
                id,
                action_hash,
                Some(declared_at),
                None,
                content_diesel::StampMode::HealCanonical,
                Some(ordering),
            )?;
            if outcome != content_diesel::StampOutcome::Refreshed {
                tracing::warn!(
                    content_id = %id, head = %action_hash, outcome = ?outcome,
                    "publish: the author's election ordering was not recorded on the \
                     row the publish just declared"
                );
            }
        }
        Ok(projection)
    })
}

/// The reach value a request-borne re-notarization must mirror into SQL, or
/// `None` when there is nothing to mirror.
///
/// `ContentProjectionPatch` CARRIES `reach`, but `apply_content_patch_fields`
/// writes it only on the defensive-INSERT branch — on the UPDATE branch (every
/// existing row) it is silently dropped. So a reach change that legitimately
/// reached the DHT through the bootstrap/stale-anchor re-publish left the local
/// row on its OLD grade: a projection DIVERGING from the entry it had just
/// notarized, which is worse than the silent no-op `reach_patch_refusal`
/// covers.
///
/// Mirror the COMMITTED reach (what the conductor returned), never the
/// requested one — SQL must say what the DHT says, not what the caller hoped.
///
/// Deliberately narrow to this request-borne path. Teaching the SHARED
/// signal-projection path to re-project reach for every anchored row would
/// re-grade the whole corpus off DHT entries in one deploy — a corpus-wide
/// product decision, not a defect fix (see
/// `genesis/data/timeline/backlog/2026-08-21-seed-doorway-unauthored-reach-default.md`).
fn reach_mirror_after_renotarize(
    requested_reach: Option<&str>,
    committed_reach: &str,
    row_reach: &str,
) -> Option<String> {
    requested_reach?;
    (committed_reach != row_reach).then(|| committed_reach.to_string())
}

/// Decide whether a reach-carrying PATCH must be REFUSED rather than answered
/// with a success it cannot honor.
///
/// `reach` is a DNA-notarized, DHT-witnessed field. Two write paths exist, and
/// only one of them can carry it:
///
/// - **NULL / stale `dht_anchor_hash`** → `update_via_conductor` re-publishes
///   the whole entry through `create_content`, which DOES carry `reach`. The
///   patch genuinely applies; nothing to refuse.
/// - **Live `dht_anchor_hash`** → the standard update path calls the
///   content_store zome's `update_content`, whose input struct has NO reach
///   field (`lamad_types::UpdateContentInput`). The conductor round-trip then
///   returns the entry with its ORIGINAL reach, and the projection re-stamps
///   that unchanged value. The write reported 200, bumped `updated_at`, and
///   changed nothing — the worse half of a silent no-op.
///
/// Making reach patchable on an anchored entry needs a zome change
/// (reach-floor-foundation-plan.md Task 6), which is a DNA-hash-moving
/// integrity concern and not this layer's to invent. Until it lands, the honest
/// answer is a refusal.
///
/// A re-send of the SAME reach is not a change and is never refused — the
/// deploy PATCH sends `{blobCid, reach}` together on every deploy and must
/// keep working.
fn reach_patch_refusal(
    id: &str,
    dht_anchor_hash: Option<&str>,
    current_reach: &str,
    requested_reach: Option<&str>,
) -> Option<StorageError> {
    let requested = requested_reach?;
    if requested == current_reach {
        return None;
    }
    // Reach-floor Task 6 (landed 2026-08-30): the content_store zome's
    // `update_content` now carries a `reach` field, so a reach change on a
    // DHT-anchored entry re-notarizes through the conductor — the silent-no-op
    // class this refusal existed for is closed at the substrate. Anchored and
    // unanchored rows both accept the patch; the conductor round-trip is the
    // gate (a refused/failed zome call still surfaces as an error, never a 200
    // that changed nothing).
    let _ = (id, dht_anchor_hash);
    None
}

/// Content statistics
#[derive(Debug, Clone, serde::Serialize)]
pub struct ContentStats {
    pub total_count: u64,
    pub by_type: std::collections::HashMap<String, i64>,
}

/// The patch an anchored-row PATCH sends to `content_store::update_content`:
/// only the fields the request carried cross the wire (absent = unchanged).
///
/// `blob_cid` is the view's byte CID; `content_size_bytes` comes from the
/// entry's existing fields (the coordinator
/// keeps an inline-only entry's size coherent with a patched body). The BODY
/// rides here (content-body-travels): a changed body on an anchored row is a
/// new signed version, and it reaches other peers only inside the entry they
/// adopt. Before this, only the NULL-anchor bootstrap carried a body, and an
/// anchored body edit never left the authoring peer. Format, tags and TYPE
/// (F17 — a recomposed atom is retyped in place) ride with it so the notarized
/// entry stays coherent with the row; authored edges ride inside
/// `metadata_json` (F16).
pub(crate) fn anchored_update_input(
    id: &str,
    view: &crate::views::UpdateContentInputView,
    blob_cid: Option<String>,
    merged_metadata_json: Option<String>,
) -> lamad_types::UpdateContentInput {
    lamad_types::UpdateContentInput {
        id: id.to_string(),
        blob_cid,
        content_size_bytes: None,
        title: view.title.clone(),
        description: view.description.clone(),
        metadata_json: merged_metadata_json,
        // REACH (reach-floor Task 6): the zome re-notarizes the entry with it;
        // `reach_patch_refusal` only refuses when the bridge cannot carry it.
        reach: view.reach.clone(),
        content: view.content_body.clone(),
        content_format: view.content_format.clone(),
        tags: view.tags.clone(),
        content_type: view.content_type.clone(),
    }
}

/// The projection of an entry THIS conductor just committed (or returned from
/// its own DHT view): every mutable field, including the inline body. The
/// entry is conductor-verified, so its body is the version's body. Shared by
/// the eager projection in `update_via_conductor` and the anchor recovery in
/// `project_existing_anchor`, so both stay byte-identical to the
/// `ContentCommitted` signal arm (`rea_projection.rs`).
pub(crate) fn committed_projection_patch(oc: &lamad_types::Content) -> ContentProjectionPatch {
    ContentProjectionPatch {
        blob_cid: oc.blob_cid.clone(),
        // u64 to i32, saturating: the SQL column is i32.
        content_size_bytes: oc
            .content_size_bytes
            .map(|n| i32::try_from(n).unwrap_or(i32::MAX)),
        title: Some(oc.title.clone()),
        description: Some(oc.description.clone()),
        content_type: Some(oc.content_type.clone()),
        content_format: Some(oc.content_format.clone()),
        reach: Some(oc.reach.clone()),
        metadata_json: Some(oc.metadata_json.clone()),
        ..Default::default()
    }
    .carry_verified_version(
        &oc.id,
        &oc.content,
        oc.blob_cid.as_deref(),
        &oc.tags,
        &oc.metadata_json,
    )
}

/// What the author's own election for a version it just committed came to.
enum AuthorElection {
    /// The version won; its ordering is recorded on the row it declares.
    Declared(content_diesel::CanonicalOrdering, i64),
    /// The version is the staging candidate beneath another elected head.
    StagedBeneath,
    /// No election was declared, or the version is out-voted without being
    /// admitted as the candidate.
    Unrecorded,
}

#[derive(Debug, PartialEq, Eq)]
enum AuthorElectionDisposition {
    Elected,
    StagedBeneath,
    OutVoted,
}

/// PURE. Classify the election answer for an authored `action`: it won, it is
/// the election's staging candidate beneath another winner, or it lost outright.
fn author_election_disposition(
    action: &str,
    elected: &str,
    staging_candidate: Option<&str>,
) -> AuthorElectionDisposition {
    if elected == action {
        AuthorElectionDisposition::Elected
    } else if staging_candidate == Some(action) {
        AuthorElectionDisposition::StagedBeneath
    } else {
        AuthorElectionDisposition::OutVoted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn author_election_disposition_retains_a_staging_candidate_beneath_the_winner() {
        use AuthorElectionDisposition::*;
        assert_eq!(author_election_disposition("B", "B", None), Elected);
        assert_eq!(author_election_disposition("B", "B", Some("C")), Elected);
        assert_eq!(
            author_election_disposition("B", "A", Some("B")),
            StagedBeneath
        );
        assert_eq!(author_election_disposition("B", "A", Some("C")), OutVoted);
        assert_eq!(author_election_disposition("B", "A", None), OutVoted);
    }

    /// The 2026-10-07 household recast: `update_content` answers PENDING (no
    /// canonical identity root on this network) where it used to answer "no
    /// Content entry found", so the stale-anchor heal never fired and the
    /// stage leg's blobCid PATCH failed for 50+ minutes. Both spellings of
    /// "no root here" heal; a root that exists but has not gossiped in does not.
    #[test]
    fn stale_anchor_heal_matches_both_spellings_of_no_root() {
        let pending = StorageError::Conductor(
            "Zome call failed: External API wire error: InternalError(\"Wasm runtime error \
             while working with Ribosome: RuntimeError: content_store:2522: \
             Guest(\\\"update_content: canonical root history unavailable — PENDING\\\")\")"
                .into(),
        );
        assert!(is_stale_anchor_error(&pending));
        let legacy = StorageError::Conductor(
            "Zome call failed: Guest(\"update_content: no Content entry found for id 'x'\")".into(),
        );
        assert!(is_stale_anchor_error(&legacy));
        let waiting = StorageError::Conductor(
            "Zome call failed: Guest(\"update_content: candidate root history unavailable — \
             PENDING\")"
                .into(),
        );
        assert!(
            !is_stale_anchor_error(&waiting),
            "links exist and a root has not gossiped in: that is a wait, not an absence"
        );
        assert!(!is_stale_anchor_error(&StorageError::Internal(
            "Pool error: connection timed out".into()
        )));
    }

    #[tokio::test]
    async fn duplicate_native_root_updates_once_and_returns_the_committed_update() {
        let calls = std::cell::RefCell::new(Vec::new());
        let result = create_or_update_existing_content(
            content_diesel::HeadElection::Declare,
            async {
                calls.borrow_mut().push("create");
                Err(StorageError::Conductor(
                    "Content with id 'owned-app' already exists. Use update_content to modify existing entries.".into(),
                ))
            },
            async {
                calls.borrow_mut().push("update");
                Ok(b"committed-update-with-new-bundle".to_vec())
            },
        )
        .await
        .unwrap();
        assert_eq!(&*calls.borrow(), &["create", "update"]);
        assert_eq!(result, b"committed-update-with-new-bundle");
    }

    #[tokio::test]
    async fn native_create_success_never_authors_an_extra_update() {
        let result = create_or_update_existing_content(
            content_diesel::HeadElection::Declare,
            async { Ok(vec![7]) },
            async { panic!("successful creation must not spend another native write") },
        )
        .await
        .unwrap();
        assert_eq!(result, vec![7]);
    }

    #[tokio::test]
    async fn native_create_fault_never_falls_back_to_an_update() {
        for message in [
            "admission deadline",
            "unauthorized",
            "unrelated entry already exists",
        ] {
            let result = create_or_update_existing_content(
                content_diesel::HeadElection::Declare,
                async { Err(StorageError::Conductor(message.into())) },
                async {
                    panic!("only the existing native duplicate-root refusal licenses recovery")
                },
            )
            .await;
            assert!(result.unwrap_err().to_string().contains(message));
        }
    }

    #[tokio::test]
    async fn duplicate_root_recovery_preserves_native_update_refusal() {
        let result = create_or_update_existing_content(
            content_diesel::HeadElection::Declare,
            async {
                Err(StorageError::Conductor(
                    "Content already exists. Use update_content".into(),
                ))
            },
            async {
                Err(StorageError::Conductor(
                    "root author authorization refused".into(),
                ))
            },
        )
        .await;
        assert!(result
            .unwrap_err()
            .to_string()
            .contains("root author authorization refused"));
    }

    #[tokio::test]
    async fn anchored_heal_leaves_an_existing_issuer_record_to_readback() {
        use content_diesel::HeadElection::PreserveExistingDeclaration as Heal;
        // A stale ordinary projection passes the SQL check. The conductor's
        // checked create sees an existing issuer record and refuses the ID.
        assert!(check_heal_content_type(Heal, "narrative", None).is_ok());
        let result = write_at_anchor(
            "existing-issue",
            true,
            Heal,
            async { Err(StorageError::Conductor(
                "Content with id 'existing-issue' already exists. Use update_content to modify existing entries.".into()
            )) },
            || async { panic!("recovery must never mutate the existing conductor version") },
        ).await;
        assert!(super::super::reanchor_backfill::is_already_anchored_error(
            &result.unwrap_err()
        ));
    }

    #[tokio::test]
    async fn heal_duplicate_root_remains_a_readback_recovery_without_an_update() {
        let result = create_or_update_existing_content(
            content_diesel::HeadElection::PreserveExistingDeclaration,
            async {
                Err(StorageError::Conductor(
                    "Content already exists. Use update_content".into(),
                ))
            },
            async { panic!("a heal must not mint a replacement version") },
        )
        .await;
        assert!(super::super::reanchor_backfill::is_already_anchored_error(
            &result.unwrap_err()
        ));
    }

    // Note: Tests would require setting up a test database
    // For now, just test validation logic

    #[test]
    fn test_validate_empty_id() {
        let _events = Arc::new(EventBus::new());
        // Can't test without a database connection, but validation is straightforward
    }

    #[test]
    fn test_content_service_has_update_method() {
        fn _assert_update_exists(
            _s: &ContentService,
            _id: &str,
            _v: crate::views::UpdateContentInputView,
        ) {
            // If this compiles, the method exists
        }
    }

    // ---------------------------------------------------------------------
    // Reach-patch refusal (the silent-no-op fix)
    //
    // A reach-carrying PATCH on a DHT-ANCHORED row used to answer 200 while
    // changing nothing: the standard-update branch cannot carry `reach` (the
    // content_store zome's `update_content` has no reach field), and the
    // post-write projection then re-stamped the entry's UNCHANGED reach. The
    // guard is real and deliberate — so it must be loud, not silent.
    // ---------------------------------------------------------------------

    const ANCHOR: &str = "uhCkk87JiPmogR2U93nUTJLa9kolkN5GhYwqSKen9lMZLm3JdxGwY";

    #[test]
    fn reach_change_on_anchored_row_is_now_carried_not_refused() {
        // Reach-floor Task 6 (2026-08-30): the zome's `update_content` carries
        // `reach`, so the anchored-row refusal is retired — the patch proceeds
        // to the conductor, which re-notarizes with the new reach. The refusal
        // fn stays as the seam (a future substrate that cannot carry a change
        // refuses HERE, before any write), but today it must pass this through.
        assert!(reach_patch_refusal(
            "community-garden-club",
            Some(ANCHOR),
            "public",
            Some("community"),
        )
        .is_none());
    }

    #[test]
    fn idempotent_reach_resend_is_not_refused() {
        // The deploy PATCH sends {blobCid, reach} together and re-sends the
        // SAME reach on every deploy. Refusing that would 400 every deploy.
        assert!(reach_patch_refusal("c1", Some(ANCHOR), "public", Some("public")).is_none());
    }

    #[test]
    fn unanchored_row_accepts_a_reach_change() {
        // A NULL anchor takes the bootstrap branch, which re-publishes the whole
        // entry via `create_content` — that call DOES carry reach, so the patch
        // genuinely applies and must not be refused.
        assert!(reach_patch_refusal("c1", None, "public", Some("community")).is_none());
    }

    #[test]
    fn reach_mirror_writes_the_committed_grade_when_the_republish_carried_one() {
        // Unanchored row: the bootstrap re-publish DID carry reach to the DHT,
        // but the projection drops it on the UPDATE branch — so the mirror must
        // write the COMMITTED value, not the requested one and not nothing.
        assert_eq!(
            reach_mirror_after_renotarize(Some("community"), "community", "public"),
            Some("community".to_string())
        );
    }

    #[test]
    fn reach_mirror_is_silent_when_nothing_asked_or_nothing_moved() {
        // No reach in the patch → never touch the column.
        assert_eq!(
            reach_mirror_after_renotarize(None, "public", "public"),
            None
        );
        // The conductor committed the grade the row already had → no write.
        assert_eq!(
            reach_mirror_after_renotarize(Some("public"), "public", "public"),
            None
        );
    }

    #[test]
    fn reach_mirror_trusts_the_conductor_over_the_request() {
        // The caller asked for `intimate`; the committed entry says `community`.
        // SQL must say what the DHT says.
        assert_eq!(
            reach_mirror_after_renotarize(Some("intimate"), "community", "public"),
            Some("community".to_string())
        );
    }

    #[test]
    fn patch_without_reach_is_never_refused() {
        assert!(reach_patch_refusal("c1", Some(ANCHOR), "public", None).is_none());
    }

    // ---------------------------------------------------------------------
    /// Build an all-`None` PATCH view (mirrors `http.rs`'s `patch_view` test
    /// helper — `UpdateContentInputView` deliberately does not derive
    /// `Default`, a shared ts-rs-anchored view).
    fn empty_patch_view() -> crate::views::UpdateContentInputView {
        crate::views::UpdateContentInputView {
            title: None,
            description: None,
            content_body: None,
            content_format: None,
            content_type: None,
            metadata: None,
            tags: None,
            reach: None,
            blob_cid: None,
            server_blob_cid: None,
            p2p_published_at: None,
        }
    }

    #[test]
    fn server_blob_cid_only_patch_requires_conductor() {
        let service = ContentService::new(
            crate::test_util::test_pool(),
            AppContext::default_lamad(),
            Arc::new(EventBus::new()),
        );
        let view = crate::views::UpdateContentInputView {
            server_blob_cid: Some(
                "bafkr4iefvth2jsdt7a22dqadp4ygyw2qhs65dirv6k775is65geyeaaf4m".into(),
            ),
            ..empty_patch_view()
        };
        assert!(matches!(
            service.update("app", view),
            Err(StorageError::Validation(_))
        ));
    }

    #[test]
    fn legacy_metadata_replacement_cannot_erase_canonical_server_identity() {
        let pool = crate::test_util::test_pool();
        let ctx = AppContext::default_lamad();
        {
            let mut conn = pool.get().unwrap();
            for (id, metadata) in [
                (
                    "ssr-app",
                    r#"{"serverBlobCid":"bafkr4iefvth2jsdt7a22dqadp4ygyw2qhs65dirv6k775is65geyeaaf4m","keep":1}"#,
                ),
                ("plain", "{}"),
            ] {
                content_diesel::upsert_with_anchor(
                    &mut conn,
                    &ctx,
                    id,
                    content_diesel::ContentProjectionPatch {
                        metadata_json: Some(metadata.into()),
                        ..Default::default()
                    },
                    "head",
                    content_diesel::HeadElection::Declare,
                )
                .unwrap();
            }
        }
        let service = ContentService::new(pool, ctx, Arc::new(EventBus::new()));
        let patch = |metadata| crate::views::UpdateContentInputView {
            metadata: Some(crate::views::JsonVal(metadata)),
            ..empty_patch_view()
        };
        assert!(matches!(
            service.update("ssr-app", patch(serde_json::json!([]))),
            Err(StorageError::Validation(_))
        ));
        let updated = service
            .update("ssr-app", patch(serde_json::json!({"other":2})))
            .unwrap();
        assert_eq!(
            updated.content.server_blob_cid.as_deref(),
            Some("bafkr4iefvth2jsdt7a22dqadp4ygyw2qhs65dirv6k775is65geyeaaf4m")
        );
        let metadata: serde_json::Value =
            serde_json::from_str(updated.content.metadata_json.as_deref().unwrap()).unwrap();
        assert_eq!(
            metadata["serverBlobCid"],
            "bafkr4iefvth2jsdt7a22dqadp4ygyw2qhs65dirv6k775is65geyeaaf4m"
        );
        assert_eq!(metadata["keep"], 1);
        assert_eq!(metadata["other"], 2);
        assert!(service
            .update("plain", patch(serde_json::json!([])))
            .is_ok());
    }

    #[test]
    fn server_bundle_metadata_preserves_other_fields_and_never_imports_a_sql_hint() {
        let patch = serde_json::json!({"newField": true});
        let merged = merge_server_bundle_metadata(
            Some(r#"{"keep":42,"serverBlobCid":"old"}"#),
            Some(&patch),
            Some("new"),
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&merged).unwrap(),
            serde_json::json!({"keep":42,"newField":true,"serverBlobCid":"new"})
        );
        assert_eq!(
            merge_server_bundle_metadata(Some("{}"), None, None).unwrap(),
            None
        );
    }

    // ---------------------------------------------------------------------
    // content-body-travels: a changed body on an anchored row is a signed
    // version. The patch sent to the conductor carries it; the projection of
    // the committed entry writes it.
    // ---------------------------------------------------------------------

    fn committed_entry(id: &str, body: &str) -> lamad_types::Content {
        serde_json::from_value(serde_json::json!({
            "id": id,
            "content_type": "reference",
            "title": "Psalm 13",
            "description": "Scripture: Psalm 13",
            "content": body,
            "content_format": "markdown",
            "tags": ["bible"],
            "related_node_ids": [],
            "reach": "commons",
            "trust_score": 0.0,
            "metadata_json": "{}",
            "created_at": "t0",
            "updated_at": "t1",
        }))
        .expect("a Content wire value")
    }

    #[test]
    fn anchored_update_input_carries_body_format_and_tags() {
        let view = crate::views::UpdateContentInputView {
            content_body: Some("## Psalm 13\n\nHow long, O LORD?\n".into()),
            content_format: Some("markdown".into()),
            tags: Some(vec!["bible".into(), "fct".into()]),
            reach: Some("commons".into()),
            ..empty_patch_view()
        };
        let input = anchored_update_input("fct-bible-psalm-13", &view, None, None);
        assert_eq!(input.id, "fct-bible-psalm-13");
        assert_eq!(
            input.content.as_deref(),
            Some("## Psalm 13\n\nHow long, O LORD?\n"),
            "the body must cross the wire on the anchored-update path"
        );
        assert_eq!(input.content_format.as_deref(), Some("markdown"));
        assert_eq!(
            input.tags.as_deref(),
            Some(&["bible".to_string(), "fct".to_string()][..])
        );
        assert_eq!(input.reach.as_deref(), Some("commons"));

        // Absent in the request = absent on the wire (patch semantics).
        let bare = anchored_update_input("x", &empty_patch_view(), None, None);
        assert!(bare.content.is_none());
        assert!(bare.content_format.is_none());
        assert!(bare.tags.is_none());
    }

    #[test]
    fn committed_entry_projection_writes_the_body() {
        let pool = crate::test_util::test_pool();
        let ctx = AppContext::default_lamad();
        let mut conn = pool.get().unwrap();
        content_diesel::upsert_with_anchor(
            &mut conn,
            &ctx,
            "psalm",
            committed_projection_patch(&committed_entry("psalm", "old body")),
            "uhCkk-v1",
            content_diesel::HeadElection::Declare,
        )
        .unwrap();
        let body = |conn: &mut diesel::SqliteConnection| {
            content_diesel::get_content(conn, &ctx, "psalm", content_diesel::MinTrust::Invisible)
                .unwrap()
                .unwrap()
                .content_body
        };
        assert_eq!(
            body(&mut conn).as_deref(),
            Some("old body"),
            "a first projection inserts the body"
        );

        content_diesel::upsert_with_anchor(
            &mut conn,
            &ctx,
            "psalm",
            committed_projection_patch(&committed_entry("psalm", "new body")),
            "uhCkk-v2",
            content_diesel::HeadElection::Declare,
        )
        .unwrap();
        assert_eq!(
            body(&mut conn).as_deref(),
            Some("new body"),
            "the committed version's body replaces the old one"
        );

        // A blob-backed version carries an empty inline body: preserve.
        content_diesel::upsert_with_anchor(
            &mut conn,
            &ctx,
            "psalm",
            committed_projection_patch(&committed_entry("psalm", "")),
            "uhCkk-v3",
            content_diesel::HeadElection::Declare,
        )
        .unwrap();
        assert_eq!(body(&mut conn).as_deref(), Some("new body"));
    }

    /// The authoring peer, end to end after the conductor answers: a PATCH
    /// that narrows reach routes through the conductor (`patch_needs_conductor`
    /// — the reach clause), the committed entry re-states its authored edges
    /// (`carry_verified_version`), and `project_own_commit` lands the row's new
    /// reach AND its edges' new reach in ONE transaction — the authored edge it
    /// states AND an unauthored (seeded `path`) edge of the same atom, which the
    /// verified projection does not replace. Reach and
    /// edge-reach move together; no committed state has an edge more open than
    /// the atom that authored it.
    #[test]
    fn a_reach_narrowing_patch_narrows_the_atoms_edges_in_the_same_commit() {
        use crate::db::relationships_diesel;
        let pool = crate::test_util::test_pool();
        let ctx = AppContext::default_lamad();
        let mut conn = pool.get().unwrap();

        let mut v1 = committed_entry("psalm", "body");
        v1.metadata_json = serde_json::json!({
            "relationships": [{ "type": "RELATES_TO", "targetId": "psalm-23" }]
        })
        .to_string();
        content_diesel::upsert_with_anchor(
            &mut conn,
            &ctx,
            "psalm",
            committed_projection_patch(&v1),
            "uhCkk-v1",
            content_diesel::HeadElection::Declare,
        )
        .unwrap();
        relationships_diesel::create_relationship(
            &mut conn,
            &ctx,
            relationships_diesel::CreateRelationshipInput {
                id: Some("rel-seeded-path".into()),
                source_id: "psalm".into(),
                target_id: "psalm-139".into(),
                relationship_type: "RELATES_TO".into(),
                confidence: 1.0,
                inference_source: "path".into(),
                is_bidirectional: false,
                provenance_chain_json: None,
                governance_layer: None,
                reach: Some("commons".into()),
                metadata_json: None,
            },
        )
        .unwrap();
        let edges = |conn: &mut diesel::SqliteConnection| {
            let mut e: Vec<(String, String, bool)> =
                relationships_diesel::get_outgoing_relationships(conn, &ctx, "psalm", None)
                    .unwrap()
                    .into_iter()
                    .map(|r| {
                        let marked = crate::db::authored_edges::is_authored_projection(
                            r.provenance_chain_json.as_deref(),
                        );
                        (r.target_id, r.reach, marked)
                    })
                    .collect();
            e.sort();
            e
        };
        assert_eq!(
            edges(&mut conn),
            vec![
                ("psalm-139".into(), "commons".into(), false),
                ("psalm-23".into(), "commons".into(), true),
            ]
        );

        // The PATCH: reach only.
        let view = crate::views::UpdateContentInputView {
            reach: Some("intimate".into()),
            ..empty_patch_view()
        };
        assert!(
            crate::http::patch_needs_conductor(&view),
            "a reach PATCH is a signed version — it routes through the conductor"
        );
        // The conductor re-notarizes the WHOLE entry at the new reach.
        let mut v2 = v1.clone();
        v2.reach = "intimate".into();
        let row_reach = content_diesel::reach_for(&mut conn, &ctx, "psalm")
            .unwrap()
            .unwrap();
        let mirror = reach_mirror_after_renotarize(view.reach.as_deref(), &v2.reach, &row_reach);
        assert_eq!(mirror.as_deref(), Some("intimate"));
        project_own_commit(
            &mut conn,
            &ctx,
            "psalm",
            committed_projection_patch(&v2),
            "uhCkk-v2",
            content_diesel::HeadElection::Declare,
            None,
            mirror.as_deref(),
        )
        .unwrap();

        assert_eq!(
            content_diesel::reach_for(&mut conn, &ctx, "psalm")
                .unwrap()
                .as_deref(),
            Some("intimate")
        );
        assert_eq!(
            edges(&mut conn),
            vec![
                ("psalm-139".into(), "intimate".into(), false),
                ("psalm-23".into(), "intimate".into(), true),
            ],
            "every edge of the atom narrowed with it, in the same commit"
        );
    }

    #[test]
    fn a_staged_attestation_commit_succeeds_with_the_elected_projection_intact() {
        let pool = crate::test_util::test_pool();
        let ctx = AppContext::default_lamad();
        let mut conn = pool.get().unwrap();
        let mut elected = committed_entry("witness", "signed body");
        elected.content_type = "attestation:humanness".into();
        elected.reach = "community".into();
        content_diesel::upsert_with_anchor(
            &mut conn,
            &ctx,
            "witness",
            committed_projection_patch(&elected),
            "winner",
            content_diesel::HeadElection::Declare,
        )
        .unwrap();

        let mut staged = elected.clone();
        staged.content = "staged body".into();
        staged.reach = "intimate".into();
        let projection = project_own_commit(
            &mut conn,
            &ctx,
            "witness",
            committed_projection_patch(&staged),
            "candidate",
            content_diesel::HeadElection::PreserveExistingDeclaration,
            None,
            Some(&staged.reach),
        )
        .unwrap();
        assert_eq!(
            projection,
            content_diesel::AnchorProjection::KeptDeclaredAttestation
        );
        let row = content_diesel::get_content(
            &mut conn,
            &ctx,
            "witness",
            content_diesel::MinTrust::Invisible,
        )
        .unwrap()
        .unwrap();
        assert_eq!(row.content_body.as_deref(), Some("signed body"));
        assert_eq!(row.dht_anchor_hash.as_deref(), Some("winner"));
        assert_eq!(row.declared_head_action_hash.as_deref(), Some("winner"));
        assert_eq!(row.reach, "community");
    }

    /// Another write lands between the author's own projection and the read that answers the PATCH.
    /// The row then names the other version; the answer must still name the author's.
    #[test]
    fn a_patch_answer_names_its_own_version_when_a_later_write_moved_the_row() {
        let pool = crate::test_util::test_pool();
        let ctx = AppContext::default_lamad();
        let mut conn = pool.get().unwrap();
        for (body, action) in [("mine", "my-version"), ("theirs", "other-version")] {
            content_diesel::upsert_with_anchor(
                &mut conn,
                &ctx,
                "channel",
                committed_projection_patch(&committed_entry("channel", body)),
                action,
                content_diesel::HeadElection::Declare,
            )
            .unwrap();
        }
        let row = content_diesel::get_content_with_tags(
            &mut conn,
            &ctx,
            "channel",
            content_diesel::MinTrust::Invisible,
        )
        .unwrap()
        .unwrap();

        let answer = serde_json::to_value(crate::views::authored_content_view(
            row.clone(),
            "my-version".into(),
        ))
        .unwrap();
        assert_eq!(answer["authoredActionHash"], "my-version");
        assert_eq!(answer["dhtAnchorHash"], "other-version");

        // A patch that wrote no version says so by leaving the field out.
        let plain = serde_json::to_value(crate::views::ContentWithTagsView::from(row)).unwrap();
        assert!(plain.get("authoredActionHash").is_none());
    }

    // ── Receiver guard: only a local author mints a content root ────────────

    fn registration(id: &str) -> content_diesel::CreateContentInput {
        content_diesel::CreateContentInput {
            id: id.into(),
            title: id.into(),
            description: None,
            content_type: "concept".into(),
            content_format: "markdown".into(),
            blob_cid: None,
            content_size_bytes: None,
            metadata_json: None,
            reach: "commons".into(),
            created_by: None,
            tags: vec![],
            content_body: None,
            dht_anchor_hash: None,
        }
    }

    /// The 2026-10-17 household defect at its selection: a row stored by the
    /// acquisition arm (`bulk_create_content` direct — received from a peer)
    /// or by resolve-on-read is never a re-anchor candidate, so the backfill
    /// makes no create call for it, and it is counted held. A NULL-anchor row
    /// this peer registered stays a candidate: the backfill's real job.
    #[test]
    fn received_rows_are_held_and_own_rows_stay_backfill_candidates() {
        let pool = crate::test_util::test_pool();
        let ctx = AppContext::default_lamad();
        let service = ContentService::new(pool.clone(), ctx.clone(), Arc::new(EventBus::new()));
        service.bulk_create(vec![registration("own-slug")]).unwrap();
        service
            .create_received_from_peer(registration("resolved-on-read"))
            .unwrap();
        {
            let mut conn = pool.get().unwrap();
            content_diesel::bulk_create_content(&mut conn, &ctx, vec![registration("their-slug")])
                .unwrap();
        }
        // Re-registering an id that arrived first does not claim it.
        service
            .bulk_create(vec![registration("their-slug")])
            .unwrap();
        let mut conn = pool.get().unwrap();
        assert!(!content_diesel::is_locally_authored(&mut conn, &ctx, "their-slug").unwrap());

        let candidates: Vec<String> =
            content_diesel::list_unanchored_content_ids(&mut conn, &ctx, 100)
                .unwrap()
                .into_iter()
                .map(|(id, _, _)| id)
                .collect();
        assert_eq!(candidates, vec!["own-slug".to_string()]);
        assert_eq!(
            content_diesel::count_unanchored_not_locally_authored(&mut conn, &ctx).unwrap(),
            2,
            "both received rows are held, and counted"
        );
        assert_eq!(
            content_diesel::count_unanchored_content(&mut conn, &ctx).unwrap(),
            3,
            "a held row is still pending, not healed"
        );
    }

    #[test]
    fn a_mixed_registration_only_schedules_ordinary_roots() {
        let service = ContentService::new(
            crate::test_util::test_pool(),
            AppContext::default_lamad(),
            Arc::new(EventBus::new()),
        );
        let mut attestation = registration("a-first");
        attestation.content_type = "attestation:humanness".into();
        let (result, announced, roots) = service
            .bulk_insert_authored(vec![attestation, registration("b-next")])
            .unwrap();
        assert_eq!(result.inserted, 2);
        assert_eq!(announced, ["a-first", "b-next"]);
        assert_eq!(roots, ["b-next"]);
    }

    #[test]
    fn only_a_local_author_or_a_request_borne_write_may_mint_a_root() {
        use content_diesel::HeadElection::{Declare, PreserveExistingDeclaration};
        assert!(
            may_mint_root(PreserveExistingDeclaration, true),
            "its own rows"
        );
        assert!(
            !may_mint_root(PreserveExistingDeclaration, false),
            "never a received row"
        );
        assert!(
            may_mint_root(Declare, false),
            "a PATCH sent to this peer is the local act"
        );
        let refusal = StorageError::Forbidden(format!("{NOT_LOCAL_AUTHOR_REFUSAL}: x"));
        assert!(is_reauthor_forbidden(&refusal));
        assert!(!is_reauthor_forbidden(&StorageError::Forbidden("x".into())));
    }

    #[test]
    fn healing_preserves_the_issuer_of_an_attestation() {
        use content_diesel::HeadElection::{Declare, PreserveExistingDeclaration as Heal};
        let attestation = "attestation:humanness";
        for (stored, proposed) in [
            (attestation, None),
            (attestation, Some("narrative")),
            ("narrative", Some(attestation)),
        ] {
            let error = check_heal_content_type(Heal, stored, proposed).unwrap_err();
            assert!(is_reauthor_forbidden(&error));
        }
        assert!(check_heal_content_type(Heal, "narrative", None).is_ok());
        assert!(check_heal_content_type(Declare, attestation, None).is_ok());
    }

    /// Author-side ordering: a registration's root is notarized BEFORE the
    /// creation is announced to sync. A failed root still announces (the
    /// backfill roots it later); a seed-sized batch skips inline roots.
    #[tokio::test]
    async fn the_author_roots_its_registration_before_announcing_it() {
        let calls = std::cell::RefCell::new(Vec::<String>::new());
        let budget = std::time::Duration::from_millis(INLINE_ROOT_BUDGET_MS);
        notarize_roots_then_announce(
            &["app".to_string()],
            budget,
            |id| {
                calls.borrow_mut().push(format!("root:{id}"));
                async { Ok::<(), StorageError>(()) }
            },
            || calls.borrow_mut().push("announce".into()),
        )
        .await;
        assert_eq!(*calls.borrow(), vec!["root:app", "announce"]);

        calls.borrow_mut().clear();
        notarize_roots_then_announce(
            &["app".to_string()],
            budget,
            |_| async { Err::<(), StorageError>(StorageError::Internal("conductor down".into())) },
            || calls.borrow_mut().push("announce".into()),
        )
        .await;
        assert_eq!(*calls.borrow(), vec!["announce"]);

        calls.borrow_mut().clear();
        notarize_roots_then_announce(
            &["held".to_string(), "ordinary".to_string()],
            budget,
            |id| {
                calls.borrow_mut().push(format!("root:{id}"));
                async move {
                    if id == "held" {
                        Err(StorageError::Forbidden(format!(
                            "{ISSUER_REQUIRED}: signed action needed"
                        )))
                    } else {
                        Ok(())
                    }
                }
            },
            || calls.borrow_mut().push("announce".into()),
        )
        .await;
        assert_eq!(
            *calls.borrow(),
            vec!["root:held", "root:ordinary", "announce"]
        );

        calls.borrow_mut().clear();
        let seed: Vec<String> = (0..=INLINE_ROOT_NOTARIZE_MAX)
            .map(|i| format!("s{i}"))
            .collect();
        notarize_roots_then_announce(
            &seed,
            budget,
            |id| {
                calls.borrow_mut().push(format!("root:{id}"));
                async { Ok::<(), StorageError>(()) }
            },
            || calls.borrow_mut().push("announce".into()),
        )
        .await;
        assert_eq!(calls.borrow().len(), INLINE_ROOT_NOTARIZE_MAX + 1);
        assert_eq!(calls.borrow().last().unwrap(), "announce");

        calls.borrow_mut().clear();
        notarize_roots_then_announce(
            &["app".to_string()],
            std::time::Duration::ZERO,
            |id| {
                calls.borrow_mut().push(format!("root:{id}"));
                async { Ok::<(), StorageError>(()) }
            },
            || calls.borrow_mut().push("announce".into()),
        )
        .await;
        assert_eq!(
            *calls.borrow(),
            vec!["announce"],
            "zero budget roots nothing"
        );
    }
}
