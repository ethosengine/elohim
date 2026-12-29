//! Content CRUD operations using Diesel with app scoping
//!
//! All operations require an AppContext for multi-tenant isolation.

use diesel::prelude::*;
use diesel::r2d2::{ConnectionManager, Pool, PooledConnection};
use serde::{Deserialize, Serialize};

use super::context::AppContext;
use super::diesel_schema::{content, content_local_authorship, content_tags};
use super::models::{Content, ContentWithTags, NewContent, NewContentTag};
use crate::error::StorageError;

pub type DbPool = Pool<ConnectionManager<SqliteConnection>>;
pub type DbConn = PooledConnection<ConnectionManager<SqliteConnection>>;

// ============================================================================
// Trust gate
// ============================================================================

/// Minimum trust tier a read admits — the "HTTP vs HTTPS" serving gate.
/// (CRDT:HTTP :: CRDT+DHT-notary:HTTPS — amber serves like HTTP "Not secure".)
///
/// This replaces the earlier binary `require_provenance: bool` on the content
/// read fns. The fixed migration mapping is `true → Amber`, `false → Invisible`
/// — behaviour-preserving for all current data because `crdt_converged_at` is
/// NULL on every row until the deploy-producer (A3) lands, so `Amber` equals
/// the old `dht_anchor_hash OR p2p_published_at` gate today while additionally
/// admitting future amber (converged-only) rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MinTrust {
    /// No trust filter — internal callers (drain/sync/replication) see all rows.
    Invisible,
    /// Serving floor: converged OR published OR notarized (admits the amber tier).
    Amber,
    /// Peer-attested custody or notarized (no bare-converged).
    Blue,
    /// Notarized only — authority/attribution/economic reads.
    Green,
}

// ============================================================================
// Anchor liveness (the DEAD-anchor class)
// ============================================================================

/// Liveness verdict for a row's `dht_anchor_hash`, taken against the CURRENT
/// local conductor incarnation.
///
/// `dht_anchor_hash` present/absent is a ONE-bit test — "was this ever
/// authored?" — and that is the only test `reanchor_backfill` applied. After a
/// conductor re-key (chain + keystore deleted, storage projection deliberately
/// kept) the column still holds action hashes signed by an agent key no living
/// chain can present. A DEAD anchor is indistinguishable from a LIVE one under
/// present/absent, so those rows were skipped as healthy forever while the read
/// surface went on calling them `notarized` — the strongest provenance claim
/// this system makes, asserted about a signature nobody can produce
/// (2026-08-21 RCA, `genesis/data/timeline/backlog/`
/// `rekeyed-peer-serves-dead-key-anchors-as-notarized.md`).
///
/// The verdict is written by the reconcile SWEEP (which already pays the
/// conductor round-trip that produces it — see
/// `p2p::projection_reconcile::witness_ghost_anchors`) and READ from SQL. It
/// must never be computed per-read: a per-read conductor call is exactly the
/// cost this projection exists to avoid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnchorState {
    /// The local conductor resolved this id — the anchor is backed.
    Live,
    /// The row IS anchored and the local conductor answered ABSENT for it. The
    /// re-adoption candidate class: re-author under the live key, never
    /// silently rewrite.
    Dead,
    /// Not asked, or the ask was inconclusive (transport failure, backpressure,
    /// or the row carries no anchor to judge). The honest default — absence of
    /// an answer must never do the work of evidence (cf. the ghost-declaration
    /// deadlock, 2026-08-10).
    Unverified,
}

impl AnchorState {
    /// Column form. `Unverified` persists as NULL, not a literal, so an
    /// un-swept row and an inconclusive sweep are the SAME state on disk
    /// (there is no third thing to distinguish, and a literal would make the
    /// default look like a measurement).
    pub fn as_column(self) -> Option<&'static str> {
        match self {
            AnchorState::Live => Some("live"),
            AnchorState::Dead => Some("dead"),
            AnchorState::Unverified => None,
        }
    }

    /// Read the column back. Any unrecognized literal degrades to
    /// `Unverified` — a value this build does not understand is not evidence
    /// of death, and must never be laundered into one.
    pub fn from_column(raw: Option<&str>) -> Self {
        match raw {
            Some("live") => AnchorState::Live,
            Some("dead") => AnchorState::Dead,
            _ => AnchorState::Unverified,
        }
    }

    /// Wire form for the read surface — `ContentView::dht_anchor_state`.
    /// Unlike [`Self::as_column`], `Unverified` is NAMED here: a reader asking
    /// "can you prove this?" deserves "I have not checked" rather than a
    /// missing key that reads as an older server.
    pub fn as_wire(self) -> &'static str {
        match self {
            AnchorState::Live => "live",
            AnchorState::Dead => "dead",
            AnchorState::Unverified => "unverified",
        }
    }

    /// True when this verdict revokes the row's claim to notarized provenance.
    pub fn is_dead(self) -> bool {
        matches!(self, AnchorState::Dead)
    }
}

/// The local conductor's answer for one content id, reduced to the three
/// outcomes that bear on anchor liveness.
///
/// Mirrors `seam_contracts::Answer` as consumed by
/// `p2p::projection_reconcile::heal_content`, but stays a LOCAL leaf type: the
/// classifier is pure and unit-testable without the p2p layer, and
/// `db::content_diesel` must not take a dependency UP on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConductorAnswer {
    /// The conductor resolved a head for this id.
    Present,
    /// The conductor has NO record — both the canonical link and the per-root
    /// chain are locally absent.
    Absent,
    /// The question could not be put (transport failure, backpressure, budget
    /// exhausted). NOT an answer.
    Unreachable,
}

/// Classify one row's anchor liveness. Pure + total.
///
/// The two load-bearing refusals:
/// - A row with **no anchor** is `Unverified`, NEVER `Dead`. The NULL-anchor
///   class belongs to `reanchor_backfill`'s bootstrap arm; collapsing the two
///   would let a never-authored row enter the re-adoption path twice.
/// - An **unreachable** conductor is `Unverified`, NEVER `Dead`. Downgrading a
///   row's provenance because the transport hiccuped would make silence into
///   evidence — the precise failure the ghost-declaration deadlock taught.
pub fn classify_anchor_state(anchor: Option<&str>, answer: ConductorAnswer) -> AnchorState {
    match (anchor, answer) {
        (None, _) => AnchorState::Unverified,
        (Some(a), _) if a.trim().is_empty() => AnchorState::Unverified,
        (Some(_), ConductorAnswer::Present) => AnchorState::Live,
        (Some(_), ConductorAnswer::Absent) => AnchorState::Dead,
        (Some(_), ConductorAnswer::Unreachable) => AnchorState::Unverified,
    }
}

/// Record the liveness verdict for a set of ids, stamping `dht_anchor_checked_at`.
///
/// Bulk (ONE statement per call) because the caller is a sweep: the whole point
/// of persisting the verdict is that the READ path never pays for it.
/// Deliberately scoped to `dht_anchor_hash IS NOT NULL` — a NULL-anchor row has
/// no anchor to judge, and marking one would hand `reanchor_backfill` the same
/// row on both of its arms.
///
/// NOTE: same `SQLITE_MAX_VARIABLE_NUMBER` caveat as [`content_ids_present`] —
/// chunk large id sets.
pub fn mark_anchor_state(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    ids: &[String],
    state: AnchorState,
) -> Result<usize, StorageError> {
    use diesel::dsl::sql;
    use diesel::sql_types::Text;

    if ids.is_empty() {
        return Ok(0);
    }
    diesel::update(
        content::table
            .filter(content::h_app_id.eq(&ctx.h_app_id))
            .filter(content::id.eq_any(ids))
            .filter(content::dht_anchor_hash.is_not_null()),
    )
    .set((
        content::dht_anchor_state.eq(state.as_column()),
        content::dht_anchor_checked_at.eq(sql::<Text>("CURRENT_TIMESTAMP").nullable()),
    ))
    .execute(conn)
    .map_err(|e| StorageError::Internal(format!("mark_anchor_state failed: {e}")))
}

/// Record `live` for ONE row, only while its anchor is exactly the action hash
/// the own conductor just resolved. The hash filter is the witness made
/// literal: the verdict is about that action, so a row anchored to any other
/// hash is not touched. Private — the only caller is the own-conductor stamp
/// ([`stamp_own_conductor_canonical_head`]), inside its transaction.
fn mark_anchor_live_for_resolved_head(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    id: &str,
    resolved_action_hash: &str,
) -> Result<usize, StorageError> {
    use diesel::dsl::sql;
    use diesel::sql_types::Text;

    diesel::update(
        content::table
            .filter(content::h_app_id.eq(&ctx.h_app_id))
            .filter(content::id.eq(id))
            .filter(content::dht_anchor_hash.eq(resolved_action_hash)),
    )
    .set((
        content::dht_anchor_state.eq(AnchorState::Live.as_column()),
        content::dht_anchor_checked_at.eq(sql::<Text>("CURRENT_TIMESTAMP").nullable()),
    ))
    .execute(conn)
    .map_err(|e| StorageError::Internal(format!("mark anchor live for resolved head: {e}")))
}

/// Forget the liveness verdict for ONE row whose anchor just moved without a
/// witness. Private — only the stamp transaction calls it.
fn clear_anchor_verdict(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    id: &str,
) -> Result<usize, StorageError> {
    diesel::update(
        content::table
            .filter(content::h_app_id.eq(&ctx.h_app_id))
            .filter(content::id.eq(id))
            .filter(content::dht_anchor_state.is_not_null()),
    )
    .set((
        content::dht_anchor_state.eq(None::<&str>),
        content::dht_anchor_checked_at.eq(None::<String>),
    ))
    .execute(conn)
    .map_err(|e| StorageError::Internal(format!("clear anchor verdict: {e}")))
}

/// The own conductor resolved `resolved_action_hash` as this id's CANONICAL
/// head: record `live` if — and only if — that is the hash the row is anchored
/// to. Returns whether a row was marked.
///
/// The verify-only twin of [`stamp_own_conductor_canonical_head`] for a caller
/// that must not touch the head (the anchor-verify pass,
/// `p2p::anchor_verify`): it writes the verdict and nothing else — no head, no
/// patch, no `updated_at` — so it cannot move, fill or refresh anything. The
/// same witness rule applies: the hash MUST come from this node's own
/// conductor's canonical answer, never from peer input.
pub fn confirm_anchor_live(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    id: &str,
    resolved_action_hash: &str,
) -> Result<bool, StorageError> {
    mark_anchor_live_for_resolved_head(conn, ctx, id, resolved_action_hash).map(|n| n > 0)
}

/// One anchored row no own-conductor read has judged yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnverifiedAnchorRow {
    pub id: String,
    pub dht_anchor_hash: String,
    pub updated_at: String,
}

/// Anchored rows with no liveness verdict (`dht_anchor_state IS NULL`), NEWEST
/// `updated_at` first, strictly after the `(updated_at, id)` keyset cursor.
/// Newest first because the rows people are reading are the recent ones, and a
/// long-lived node's oldest unverified rows are mostly anchors its conductor
/// can no longer resolve (alpha, 2026-10-05: matthew held 3,048 unverified rows
/// and confirmed none of the oldest ~400 in 100 minutes while a head adopted
/// that morning waited at the far end of the lap).
///
/// bounded-work: one indexed-order scan, `limit` rows.
pub fn list_unverified_anchored(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    after: Option<(&str, &str)>,
    limit: i64,
) -> Result<Vec<UnverifiedAnchorRow>, StorageError> {
    if limit <= 0 {
        return Ok(Vec::new());
    }
    let mut q = content::table
        .filter(content::h_app_id.eq(&ctx.h_app_id))
        .filter(content::dht_anchor_hash.is_not_null())
        .filter(content::dht_anchor_state.is_null())
        .into_boxed();
    if let Some((updated_at, id)) = after {
        q = q.filter(
            content::updated_at
                .lt(updated_at.to_string())
                .or(content::updated_at
                    .eq(updated_at.to_string())
                    .and(content::id.lt(id.to_string()))),
        );
    }
    let rows: Vec<(String, Option<String>, String)> = q
        .select((content::id, content::dht_anchor_hash, content::updated_at))
        .order((content::updated_at.desc(), content::id.desc()))
        .limit(limit)
        .load(conn)
        .map_err(|e| StorageError::Internal(format!("list_unverified_anchored failed: {e}")))?;
    Ok(rows
        .into_iter()
        .filter_map(|(id, anchor, updated_at)| {
            anchor
                .filter(|a| !a.trim().is_empty())
                .map(|dht_anchor_hash| UnverifiedAnchorRow {
                    id,
                    dht_anchor_hash,
                    updated_at,
                })
        })
        .collect())
}

/// How many anchored rows still carry no liveness verdict.
pub fn count_unverified_anchored(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
) -> Result<i64, StorageError> {
    content::table
        .filter(content::h_app_id.eq(&ctx.h_app_id))
        .filter(content::dht_anchor_hash.is_not_null())
        .filter(content::dht_anchor_state.is_null())
        .count()
        .get_result(conn)
        .map_err(|e| StorageError::Internal(format!("count_unverified_anchored failed: {e}")))
}

/// Heal candidates for the DEAD-anchor class — the second arm
/// `reanchor_backfill` was missing.
///
/// The deliberate twin of [`list_unanchored_content_ids`], and DISJOINT from it
/// by construction (`dht_anchor_hash IS NOT NULL` here, `IS NULL` there), so no
/// row can enter the sweep on both arms. Same `(id, reach, content_type)` shape
/// so the caller's re-author loop is shared, and the same
/// `(created_at, id)` ordering so a capped sweep drains oldest-first
/// deterministically.
pub fn list_dead_anchor_content_ids(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    limit: i64,
) -> Result<Vec<(String, String, String)>, StorageError> {
    if limit <= 0 {
        return Ok(Vec::new());
    }
    content::table
        .filter(content::h_app_id.eq(&ctx.h_app_id))
        .filter(content::dht_anchor_hash.is_not_null())
        .filter(content::dht_anchor_state.eq("dead"))
        // A new root cannot restore the signature on an attestation.
        .filter(content::content_type.not_like(format!("{ATTESTATION_KIND_PREFIX}%")))
        // Same receiver guard as the NULL arm: re-authoring a dead anchor
        // mints a root under this peer's key, which only a local author may do.
        .filter(
            content::id.eq_any(
                content_local_authorship::table
                    .filter(content_local_authorship::h_app_id.eq(&ctx.h_app_id))
                    .select(content_local_authorship::content_id),
            ),
        )
        .select((content::id, content::reach, content::content_type))
        .order((content::created_at.asc(), content::id.asc()))
        .limit(limit)
        .load::<(String, String, String)>(conn)
        .map_err(|e| StorageError::Internal(format!("list_dead_anchor_content_ids failed: {e}")))
}

/// Count rows standing in the DEAD-anchor class — rows this node is currently
/// serving under an anchor its own conductor cannot resolve. Counted INTO the
/// `pending` the sweep publishes to `/p2p/status` (see
/// `services::reanchor_backfill::run_once`), so `caughtUp` cannot read green
/// while a dead population stands; the two arms stay separately legible in
/// `ReanchorReport` and the sweep's log line.
pub fn count_dead_anchor_content(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
) -> Result<i64, StorageError> {
    content::table
        .filter(content::h_app_id.eq(&ctx.h_app_id))
        .filter(content::dht_anchor_hash.is_not_null())
        .filter(content::dht_anchor_state.eq("dead"))
        .count()
        .get_result(conn)
        .map_err(|e| StorageError::Internal(format!("count_dead_anchor_content failed: {e}")))
}

/// Heal candidates for the pointer-audit sweep (story 1.4d) — declared rows
/// (`declared_head_action_hash IS NOT NULL`) that also carry a blob pointer
/// (`blob_cid IS NOT NULL`). Only app bundles carry blob pointers in practice
/// (the 1.4a design pass sampled 3,770 content items with none), so this set
/// is small by construction, not by a LIMIT alone.
///
/// `after_id` is the round-robin keyset cursor, same contract as
/// [`list_half_blob_row_ids`]: `Some(id)` resumes strictly AFTER that id
/// (`content::id.gt`), `None` starts from the beginning. The caller wraps to
/// `None` when a page returns fewer than `limit` rows, so every candidate is
/// visited over successive sweeps rather than the same head of the id space
/// every time.
///
/// This ONLY selects candidates — it does not read or compare pointer values.
/// The per-row decision of whether a candidate's pointer actually needs
/// healing is [`head_adoption::pointer_heal_patch`], run by the sweep after a
/// fresh conductor resolve.
pub fn list_declared_blob_pointer_candidates(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    limit: i64,
    after_id: Option<&str>,
) -> Result<Vec<String>, StorageError> {
    if limit <= 0 {
        return Ok(Vec::new());
    }
    let mut q = content::table
        .filter(content::h_app_id.eq(&ctx.h_app_id))
        .filter(content::declared_head_action_hash.is_not_null())
        .filter(content::blob_cid.is_not_null())
        .into_boxed();
    if let Some(after) = after_id {
        q = q.filter(content::id.gt(after));
    }
    q.order(content::id.asc())
        .limit(limit)
        .select(content::id)
        .load::<String>(conn)
        .map_err(|e| {
            StorageError::Internal(format!("list_declared_blob_pointer_candidates failed: {e}"))
        })
}

/// Apply the trust gate as a per-row WHERE filter on a boxed `content` query.
///
/// REQ-N7: this is a per-row WHERE filter, never a fail-closed collect. The
/// boxed query is returned so callers keep their `.into_boxed()` chain intact.
fn apply_min_trust<'a>(
    q: content::BoxedQuery<'a, diesel::sqlite::Sqlite>,
    min_trust: MinTrust,
) -> content::BoxedQuery<'a, diesel::sqlite::Sqlite> {
    match min_trust {
        MinTrust::Invisible => q,
        MinTrust::Amber => q.filter(
            content::dht_anchor_hash
                .is_not_null()
                .or(content::p2p_published_at.is_not_null())
                .or(content::crdt_converged_at.is_not_null()),
        ),
        MinTrust::Blue => q.filter(
            content::dht_anchor_hash
                .is_not_null()
                .or(content::p2p_published_at.is_not_null()),
        ),
        MinTrust::Green => q.filter(content::dht_anchor_hash.is_not_null()),
    }
}

// ============================================================================
// Query Types
// ============================================================================

/// Input for creating content
#[derive(Debug, Clone, Deserialize)]
pub struct CreateContentInput {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default = "default_content_type")]
    pub content_type: String,
    #[serde(default = "default_content_format")]
    pub content_format: String,
    /// The payload's byte CID (`bafkr4i…`).
    #[serde(default)]
    pub blob_cid: Option<String>,
    #[serde(default)]
    pub content_size_bytes: Option<i32>,
    #[serde(default)]
    pub metadata_json: Option<String>,
    #[serde(default = "default_reach")]
    pub reach: String,
    #[serde(default)]
    pub created_by: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub content_body: Option<String>,
    /// Content-derived provenance anchor written at ingest. See
    /// `CreateContentInputView::dht_anchor_hash`. None → column stays NULL
    /// (the peered drain or `ContentCommitted` projection stamps it later).
    #[serde(default)]
    pub dht_anchor_hash: Option<String>,
}

/// Input for partially updating a content item (PATCH semantics).
/// All fields are `Option` — `None` means "no change".
#[derive(Debug, Default)]
pub struct UpdateContentInput {
    pub id: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub content_body: Option<String>,
    pub content_format: Option<String>,
    /// Content type patch (F17). None preserves the existing type.
    pub content_type: Option<String>,
    /// Already-serialized JSON string. If provided, replaces metadata_json in the row.
    /// The caller (ContentService) is responsible for shallow-merging before calling this.
    pub metadata_json: Option<String>,
    /// If provided, replaces all existing tags (delete all + insert new).
    pub tags: Option<Vec<String>>,
    pub reach: Option<String>,
    /// Byte CID (`bafkr4i…`) of the bundle this row projects. Written by
    /// Jenkinsfile:stageSpaBlob at deploy time. None
    /// means "no change" — preserves existing blob_cid on the row.
    pub blob_cid: Option<String>,
    /// Byte CID of the Angular SSR *server* bundle this row
    /// projects (the browser bundle is `blob_cid`). Written by the Jenkins SSR
    /// PATCH at deploy time. None means "no change" — preserves the existing
    /// `server_blob_cid` on the row (no-clobber, mirrors `blob_cid`).
    pub server_blob_cid: Option<String>,
    /// RFC-3339 timestamp marking DHT publication. The drain loop is the
    /// canonical writer (see `mark_published`); this PATCH-path field lets the
    /// genesis seeder stamp it directly so household/local stacks with no DHT
    /// peers still satisfy the `require_provenance` read gate. None means
    /// "no change" — preserves the existing value on the row.
    pub p2p_published_at: Option<String>,
    /// RFC-3339 timestamp marking the "amber" tier — `blob_cid` populated by
    /// the deploy-time non-notarized producer (A3) or CRDT convergence, NOT by
    /// DHT notarization. `Some(_)` switches this update into the AMBER path,
    /// which additionally applies no-clobber precedence to `blob_cid`: the
    /// amber `blob_cid` is written ONLY if the existing row's `blob_cid` is
    /// NULL/empty, so a later notarized (green) `blob_cid` is never overwritten
    /// by amber. `None` = normal update path (no amber stamp, blob_cid
    /// coalesces as usual). NEVER pair this with a `dht_anchor_hash` write —
    /// amber must not launder into notarized provenance (Content is not in
    /// `is_integrity_kind`, so this diesel-direct write authors no DHT entry and
    /// is not reverted by the reconcile controller).
    pub crdt_converged_at: Option<String>,
}

fn default_content_type() -> String {
    "concept".to_string()
}
fn default_content_format() -> String {
    "markdown".to_string()
}
fn default_reach() -> String {
    "public".to_string()
}

/// Deserialize a comma-separated string into a Vec<String>.
/// Handles `?tags=a,b,c` (Angular convention) via serde_urlencoded.
fn deserialize_comma_separated<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let s: Option<String> = Option::deserialize(deserializer)?;
    Ok(s.map(|s| {
        s.split(',')
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect()
    })
    .unwrap_or_default())
}

/// Query parameters for listing content - camelCase for URL params.
/// Deserialized via `serde_urlencoded::from_str()` in the HTTP handler.
///
/// This struct carries ONLY client-controllable filter criteria. The
/// provenance gate is a separate server-side parameter on `list_content` /
/// `count_content` so that clients cannot disable it via URL params.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentQuery {
    #[serde(default)]
    pub content_type: Option<String>,
    #[serde(default)]
    pub content_format: Option<String>,
    #[serde(default, deserialize_with = "deserialize_comma_separated")]
    pub tags: Vec<String>,
    #[serde(default)]
    pub search: Option<String>,
    #[serde(default)]
    pub reach: Option<String>,
    #[serde(default = "default_limit")]
    pub limit: i64,
    #[serde(default)]
    pub offset: i64,
}

fn default_limit() -> i64 {
    100
}

/// Result of bulk operation
#[derive(Debug, Clone, Serialize)]
pub struct BulkResult {
    pub inserted: u64,
    pub skipped: u64,
    pub errors: Vec<String>,
}

// ============================================================================
// Read Operations
// ============================================================================

/// Get content by ID - scoped by app
///
/// `min_trust`: the trust gate. Rows below the tier are filtered out —
/// returning `Ok(None)` as if the row did not exist. External HTTP handlers
/// pass `MinTrust::Amber` (the serving floor); internal drain and replication
/// paths pass `MinTrust::Invisible`. See [`MinTrust`].
pub fn get_content(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    content_id: &str,
    min_trust: MinTrust,
) -> Result<Option<Content>, StorageError> {
    let q = content::table
        .filter(content::h_app_id.eq(&ctx.h_app_id))
        .filter(content::id.eq(content_id))
        .into_boxed();
    let q = apply_min_trust(q, min_trust);

    q.first(conn)
        .optional()
        .map_err(|e| StorageError::Internal(format!("Query failed: {}", e)))
}

/// Get content with tags - scoped by app
///
/// `min_trust`: see [`get_content`]. External HTTP handlers (e.g.
/// `/epr-head/{id}`) pass `MinTrust::Amber`; internal replication/sync paths in
/// `p2p/mod.rs` pass `MinTrust::Invisible` so unpublished rows remain visible to
/// the drain loop and shard inventory.
pub fn get_content_with_tags(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    content_id: &str,
    min_trust: MinTrust,
) -> Result<Option<ContentWithTags>, StorageError> {
    let q = content::table
        .filter(content::h_app_id.eq(&ctx.h_app_id))
        .filter(content::id.eq(content_id))
        .into_boxed();
    let q = apply_min_trust(q, min_trust);

    let content_opt: Option<Content> = q
        .first(conn)
        .optional()
        .map_err(|e| StorageError::Internal(format!("Query failed: {}", e)))?;

    match content_opt {
        Some(c) => {
            let tags: Vec<String> = content_tags::table
                .filter(content_tags::h_app_id.eq(&ctx.h_app_id))
                .filter(content_tags::content_id.eq(content_id))
                .select(content_tags::tag)
                .load(conn)
                .map_err(|e| StorageError::Internal(format!("Tags query failed: {}", e)))?;

            Ok(Some(ContentWithTags { content: c, tags }))
        }
        None => Ok(None),
    }
}

/// Get tags for a content item - scoped by app
pub fn get_content_tags(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    content_id: &str,
) -> Result<Vec<String>, StorageError> {
    content_tags::table
        .filter(content_tags::h_app_id.eq(&ctx.h_app_id))
        .filter(content_tags::content_id.eq(content_id))
        .select(content_tags::tag)
        .load(conn)
        .map_err(|e| StorageError::Internal(format!("Tags query failed: {}", e)))
}

/// List content with filters - scoped by app
///
/// `require_provenance`: when true, rows lacking both `dht_anchor_hash` and
/// `p2p_published_at` are filtered out. External HTTP handlers MUST pass
/// `true`; internal drain/replication/sync paths pass `false`. This is a
/// server-side parameter — NOT part of `ContentQuery` — so that clients
/// cannot disable the gate via URL params.
/// Page ALL content rows across every app scope, provenance-ungated.
///
/// Used ONLY by the Automerge DocStore corpus back-fill
/// (`crate::sync::projector::backfill_content_docs`) — a projection REBUILD over
/// already-notarized content, NOT an HTTP read surface, hence no `h_app_id`
/// scoping and no provenance gate. Ordered by `id` for stable pagination across
/// pages. `offset`/`limit` are clamped to sane values.
pub fn list_all_content_rows(
    conn: &mut SqliteConnection,
    offset: i64,
    limit: i64,
) -> Result<Vec<Content>, StorageError> {
    content::table
        .order(content::id.asc())
        .offset(offset.max(0))
        .limit(limit.max(1))
        .load::<Content>(conn)
        .map_err(|e| StorageError::Internal(format!("list_all_content_rows failed: {}", e)))
}

pub fn list_content(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    query: &ContentQuery,
    min_trust: MinTrust,
) -> Result<Vec<ContentWithTags>, StorageError> {
    // Prepare search pattern if needed (must outlive the query)
    let search_pattern = query.search.as_ref().map(|s| format!("%{}%", s));

    // Build base query with app scoping
    let mut base_query = content::table
        .filter(content::h_app_id.eq(&ctx.h_app_id))
        .into_boxed();

    // Apply filters
    if let Some(ref ct) = query.content_type {
        base_query = base_query.filter(content::content_type.eq(ct));
    }

    if let Some(ref cf) = query.content_format {
        base_query = base_query.filter(content::content_format.eq(cf));
    }

    if let Some(ref pattern) = search_pattern {
        base_query = base_query.filter(
            content::title
                .like(pattern)
                .or(content::description.like(pattern)),
        );
    }

    if let Some(ref reach) = query.reach {
        base_query = base_query.filter(content::reach.eq(reach));
    }

    // Trust gate: exclude rows below the requested tier. `Amber` (the serving
    // floor) admits rows notarized on Holochain (dht_anchor_hash), published to
    // libp2p Kad (p2p_published_at), OR CRDT-converged (crdt_converged_at) —
    // any one marker suffices. External HTTP reads pass `Amber`; internal
    // drain-loop queries pass `Invisible` so the loop can see unpublished rows.
    base_query = apply_min_trust(base_query, min_trust);

    // Execute query
    let contents: Vec<Content> = base_query
        .order(content::created_at.desc())
        .limit(query.limit)
        .offset(query.offset)
        .load(conn)
        .map_err(|e| StorageError::Internal(format!("Query failed: {}", e)))?;

    // Load tags for each content item
    // Note: This could be optimized with a single query and grouping
    let mut results = Vec::with_capacity(contents.len());
    for c in contents {
        let tags = get_content_tags(conn, ctx, &c.id)?;
        results.push(ContentWithTags { content: c, tags });
    }

    // If filtering by tags, filter results
    if !query.tags.is_empty() {
        results.retain(|c| query.tags.iter().any(|t| c.tags.contains(t)));
    }

    Ok(results)
}

/// Check which content IDs exist - scoped by app
pub fn check_content_exists(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    ids: &[String],
) -> Result<Vec<String>, StorageError> {
    if ids.is_empty() {
        return Ok(vec![]);
    }

    content::table
        .filter(content::h_app_id.eq(&ctx.h_app_id))
        .filter(content::id.eq_any(ids))
        .select(content::id)
        .load(conn)
        .map_err(|e| StorageError::Internal(format!("Query failed: {}", e)))
}

// ============================================================================
// Write Operations
// ============================================================================

/// Create a single content item - scoped by app
pub fn create_content(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    input: CreateContentInput,
) -> Result<ContentWithTags, StorageError> {
    conn.transaction(|conn| {
        // Insert content
        let new_content = NewContent {
            id: &input.id,
            h_app_id: &ctx.h_app_id,
            title: &input.title,
            description: input.description.as_deref(),
            content_type: &input.content_type,
            content_format: &input.content_format,
            blob_cid: input.blob_cid.as_deref(),
            content_size_bytes: input.content_size_bytes,
            metadata_json: input.metadata_json.as_deref(),
            reach: &input.reach,
            created_by: input.created_by.as_deref(),
            content_body: input.content_body.as_deref(),
            dht_anchor_hash: input.dht_anchor_hash.as_deref(),
            // SSR server bundle hash is deploy-PATCH populated, never at create time.
            server_blob_cid: None,
        };

        diesel::insert_into(content::table)
            .values(&new_content)
            .execute(conn)
            .map_err(|e| StorageError::Internal(format!("Insert failed: {}", e)))?;

        // Insert tags
        for tag in &input.tags {
            let new_tag = NewContentTag {
                h_app_id: &ctx.h_app_id,
                content_id: &input.id,
                tag,
            };
            diesel::insert_or_ignore_into(content_tags::table)
                .values(&new_tag)
                .execute(conn)
                .map_err(|e| StorageError::Internal(format!("Tag insert failed: {}", e)))?;
        }

        // Return created content with tags
        let content = content::table
            .filter(content::h_app_id.eq(&ctx.h_app_id))
            .filter(content::id.eq(&input.id))
            .first(conn)
            .map_err(|e| StorageError::Internal(format!("Fetch failed: {}", e)))?;

        Ok(ContentWithTags {
            content,
            tags: input.tags,
        })
    })
}

/// Bulk create content items (for seeding) - scoped by app
pub fn bulk_create_content(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    items: Vec<CreateContentInput>,
) -> Result<BulkResult, StorageError> {
    let mut inserted = 0u64;
    let mut skipped = 0u64;
    let mut errors = vec![];

    crate::db::read_then_write_transaction(conn, |conn| {
        for input in items {
            // Check if exists
            let exists: bool = content::table
                .filter(content::h_app_id.eq(&ctx.h_app_id))
                .filter(content::id.eq(&input.id))
                .select(diesel::dsl::count_star())
                .first::<i64>(conn)
                .map(|c| c > 0)
                .unwrap_or(false);

            if exists {
                skipped += 1;
                continue;
            }

            // Insert content
            let new_content = NewContent {
                id: &input.id,
                h_app_id: &ctx.h_app_id,
                title: &input.title,
                description: input.description.as_deref(),
                content_type: &input.content_type,
                content_format: &input.content_format,
                blob_cid: input.blob_cid.as_deref(),
                content_size_bytes: input.content_size_bytes,
                metadata_json: input.metadata_json.as_deref(),
                reach: &input.reach,
                created_by: input.created_by.as_deref(),
                content_body: input.content_body.as_deref(),
                dht_anchor_hash: input.dht_anchor_hash.as_deref(),
                // SSR server bundle hash is deploy-PATCH populated, never at seed time.
                server_blob_cid: None,
            };

            match diesel::insert_into(content::table)
                .values(&new_content)
                .execute(conn)
            {
                Ok(_) => {
                    // Insert tags
                    for tag in &input.tags {
                        let new_tag = NewContentTag {
                            h_app_id: &ctx.h_app_id,
                            content_id: &input.id,
                            tag,
                        };
                        let _ = diesel::insert_or_ignore_into(content_tags::table)
                            .values(&new_tag)
                            .execute(conn);
                    }
                    inserted += 1;
                }
                Err(e) => {
                    errors.push(format!("{}: {}", input.id, e));
                }
            }
        }

        Ok(BulkResult {
            inserted,
            skipped,
            errors,
        })
    })
}

/// Update a content item with partial (PATCH) semantics — scoped by app.
///
/// Only fields present in `input` are applied. Tags, if provided, replace all existing tags.
/// Returns the updated `ContentWithTags`.
pub fn update_content(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    input: UpdateContentInput,
) -> Result<ContentWithTags, StorageError> {
    use super::models::current_timestamp;

    let id = &input.id;

    // Verify the row exists in this app scope. Internal update path — always
    // `MinTrust::Invisible` so we can update rows pre-drain.
    let existing = get_content_with_tags(conn, ctx, id, MinTrust::Invisible)?
        .ok_or_else(|| StorageError::NotFound(format!("Content not found: {}", id)))?;

    // Apply scalar field updates — use provided value or fall back to existing
    let new_title = input.title.as_deref().unwrap_or(&existing.content.title);
    let new_description = input
        .description
        .as_deref()
        .or(existing.content.description.as_deref());
    let new_content_body = input
        .content_body
        .as_deref()
        .or(existing.content.content_body.as_deref());
    let new_content_format = input
        .content_format
        .as_deref()
        .unwrap_or(&existing.content.content_format);
    let new_content_type = input
        .content_type
        .as_deref()
        .unwrap_or(&existing.content.content_type);
    let new_reach = input.reach.as_deref().unwrap_or(&existing.content.reach);
    let new_metadata_json = input
        .metadata_json
        .as_deref()
        .or(existing.content.metadata_json.as_deref());
    // blob_cid resolution. Normal path: coalesce (provided value wins, else
    // keep existing). AMBER path (`crdt_converged_at.is_some()`): GREEN is
    // inviolable — an amber write never overwrites a notarized blob_cid
    // (`dht_anchor_hash` present); only the reverse (green overwrites amber).
    // Amber MAY replace a non-green blob_cid: re-stages and CRDT heals must
    // converge set→set, else a peer holding a stale hash re-asserts it (and
    // re-serves a possibly-dead blob) forever. (Earlier write-iff-empty
    // semantics made the very first heal permanent — 2026-07-02 review
    // MAJOR-1, stale-restarter case.)
    let existing_is_green = existing.content.dht_anchor_hash.is_some();
    let is_amber_write = input.crdt_converged_at.is_some();
    // A NULL is not a notarized hash: a green row whose blob_cid is absent (a
    // half row — declared blob_cid, bytes never derived here) is FILLED by an
    // amber heal, never guarded. Measured 2026-08-29 (household mesh): 72 green
    // half rows on matthew re-"healed" every sync round without changing because
    // this guard kept the NULL; jessica's warm recovery plateaued on the same
    // shape. Guarding an absent value is empty-wins, the inverse of the rule.
    let green_hash_present = existing_is_green && existing.content.blob_cid.is_some();
    // A slug a release channel owns takes its pointer from that channel's
    // vehicle alone (`crate::release_channel`); any other update keeps the
    // row's pointer, whatever it carries. Same guard the head stamp applies.
    let bound_to_release_channel =
        crate::release_channel::binding_in_metadata(existing.content.metadata_json.as_deref());
    if let (Some(channel), Some(_)) = (&bound_to_release_channel, &input.blob_cid) {
        tracing::debug!(
            content_id = %id, channel = %channel,
            "update_content: the slug is bound to a release channel, which owns its serving \
             pointer — the update's blob_cid is not applied"
        );
    }
    let new_blob_cid = if bound_to_release_channel.is_some() {
        existing.content.blob_cid.as_deref()
    } else if is_amber_write && green_hash_present {
        // Amber must not clobber a notarized (green) blob_cid.
        existing.content.blob_cid.as_deref()
    } else {
        input
            .blob_cid
            .as_deref()
            .or(existing.content.blob_cid.as_deref())
    };
    // crdt_converged_at: no-clobber preserve on the normal path; stamp on the
    // amber path. Never touches dht_anchor_hash (this UPDATE has no anchor set).
    let new_crdt_converged_at = input
        .crdt_converged_at
        .as_deref()
        .or(existing.content.crdt_converged_at.as_deref());
    // No-clobber: a serverBlobCid-only PATCH falls back to the existing
    // server_blob_cid; a blob_cid-only PATCH leaves server_blob_cid untouched.
    let new_server_blob_cid = input
        .server_blob_cid
        .as_deref()
        .or(existing.content.server_blob_cid.as_deref());
    let new_p2p_published_at = input
        .p2p_published_at
        .as_deref()
        .or(existing.content.p2p_published_at.as_deref());

    let now = current_timestamp();

    conn.transaction(|conn| {
        diesel::update(
            content::table
                .filter(content::h_app_id.eq(&ctx.h_app_id))
                .filter(content::id.eq(id)),
        )
        .set((
            content::title.eq(new_title),
            content::description.eq(new_description),
            content::content_body.eq(new_content_body),
            content::content_format.eq(new_content_format),
            content::content_type.eq(new_content_type),
            content::metadata_json.eq(new_metadata_json),
            content::reach.eq(new_reach),
            content::blob_cid.eq(new_blob_cid),
            content::server_blob_cid.eq(new_server_blob_cid),
            content::p2p_published_at.eq(new_p2p_published_at),
            content::crdt_converged_at.eq(new_crdt_converged_at),
            content::updated_at.eq(&now),
        ))
        .execute(conn)
        .map_err(|e| StorageError::Internal(format!("Update failed: {}", e)))?;

        // An edge is never more open than the atom that authored it: a reach
        // change narrows the atom's stored edges in this same transaction.
        if new_reach != existing.content.reach {
            super::authored_edges::narrow_edges_of_source(conn, ctx, id, new_reach)?;
        }

        // Replace tags if provided
        if let Some(ref new_tags) = input.tags {
            diesel::delete(
                content_tags::table
                    .filter(content_tags::h_app_id.eq(&ctx.h_app_id))
                    .filter(content_tags::content_id.eq(id)),
            )
            .execute(conn)
            .map_err(|e| StorageError::Internal(format!("Tag delete failed: {}", e)))?;

            for tag in new_tags {
                let new_tag = NewContentTag {
                    h_app_id: &ctx.h_app_id,
                    content_id: id,
                    tag,
                };
                diesel::insert_or_ignore_into(content_tags::table)
                    .values(&new_tag)
                    .execute(conn)
                    .map_err(|e| StorageError::Internal(format!("Tag insert failed: {}", e)))?;
            }
        }

        // Return updated record — internal fetch, no trust gate.
        get_content_with_tags(conn, ctx, id, MinTrust::Invisible)?
            .ok_or_else(|| StorageError::Internal("Failed to fetch updated content".into()))
    })
}

/// Delete content by ID - scoped by app
pub fn delete_content(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    content_id: &str,
) -> Result<bool, StorageError> {
    let deleted = diesel::delete(
        content::table
            .filter(content::h_app_id.eq(&ctx.h_app_id))
            .filter(content::id.eq(content_id)),
    )
    .execute(conn)
    .map_err(|e| StorageError::Internal(format!("Delete failed: {}", e)))?;

    Ok(deleted > 0)
}

/// Internal-only: lists content rows tagged with `tag`. Internal helper —
/// always `MinTrust::Invisible` (this function has no external HTTP route as of
/// 2026-04-08).
pub fn get_content_by_tag(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    tag: &str,
    limit: i64,
) -> Result<Vec<ContentWithTags>, StorageError> {
    // Internal helper — ContentService exposes this only through internal
    // methods. External HTTP handlers do not route through this path.
    list_content(
        conn,
        ctx,
        &ContentQuery {
            tags: vec![tag.to_string()],
            limit,
            ..Default::default()
        },
        MinTrust::Invisible,
    )
}

// ============================================================================
// Substrate projection — DNA-anchored upsert
// ============================================================================

/// Patch applied to a content row by the projection signal handler.
///
/// Mirrors the DHT Content entry's mutable fields. `None` means "absent
/// from the entry" (the entry's field was null/missing) — the upsert
/// preserves the existing SQL column unless the entry carried a value.
#[derive(Debug, Clone, Default)]
pub struct ContentProjectionPatch {
    pub blob_cid: Option<String>,
    /// SQL column is i32; DNA entry is u64 — caller downcasts.
    pub content_size_bytes: Option<i32>,
    pub title: Option<String>,
    pub description: Option<String>,
    pub content_type: Option<String>,
    pub content_format: Option<String>,
    pub reach: Option<String>,
    pub metadata_json: Option<String>,
    /// The entry's inline body (`Content.content`). Fill it ONLY from a
    /// conductor-verified entry — [`body_from_verified_entry`] — never from an
    /// unauthenticated sync-doc field (the CRDT reverse projection leaves it
    /// `None`). Tri-state: `None` preserves the `content_body` column,
    /// `Some(None)` clears it (the version moved its bytes behind a blob),
    /// `Some(Some(body))` writes it.
    pub content_body: Option<Option<String>>,
    /// The entry's tags. `Some` REPLACES the row's `content_tags`; fill it only
    /// from a conductor-verified entry (F17 — tags travel with the version).
    pub tags: Option<Vec<String>>,
    /// The authored edges the entry states in `metadata.relationships` (F16).
    /// `Some` REPLACES this source atom's authored rows in `relationships` at
    /// the row's reach; `None` leaves them alone. Fill it only through
    /// [`ContentProjectionPatch::carry_verified_version`] /
    /// [`super::authored_edges::edges_from_verified_metadata`].
    pub relationships: Option<Vec<super::authored_edges::AuthoredEdge>>,
}

impl ContentProjectionPatch {
    /// Attach the VERSION fields of a conductor-verified entry — its inline
    /// body, its tags and the authored edges its metadata states — to this
    /// patch. Every projection / adoption arm that fills a row from a verified
    /// entry calls this, so the version travels whole; nothing calls it with
    /// unauthenticated input (sync documents, request bodies, SQL rows).
    pub fn carry_verified_version(
        mut self,
        id: &str,
        body: &str,
        blob_cid: Option<&str>,
        tags: &[String],
        metadata_json: &str,
    ) -> Self {
        self.content_body = body_from_verified_entry(body, blob_cid);
        self.tags = Some(tags.to_vec());
        self.relationships = super::authored_edges::edges_from_verified_metadata(id, metadata_json);
        self
    }
}

/// The projection value of a conductor-verified entry's inline body.
///
/// - A non-empty body writes it.
/// - An EMPTY body on an entry that carries a blob pointer CLEARS the column:
///   the version keeps its bytes behind `blob_cid`, and an inline body left on
///   the row would keep serving stale text for a row that moved to a blob.
/// - An EMPTY body with NO blob pointer preserves the column. The case it
///   protects: an entry whose create carried no inline body (structure-only
///   creates, `feedback_operations`' `body.unwrap_or("")`, entries authored
///   before content-body-travels) while this peer's row holds a diesel-seeded
///   inline body — adopting that entry must not erase the only copy of the
///   body the peer holds. Clearing an inline-only body to empty is therefore
///   not expressible through adoption (an empty inline-only body is not a
///   meaningful version).
pub fn body_from_verified_entry(content: &str, blob_cid: Option<&str>) -> Option<Option<String>> {
    if !content.is_empty() {
        return Some(Some(content.to_owned()));
    }
    blob_cid.filter(|cid| !cid.trim().is_empty()).map(|_| None)
}

/// Replace a content row's tags (clear + insert), skipping the write when the
/// stored set already equals `tags`.
fn replace_content_tags(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    id: &str,
    tags: &[String],
) -> Result<(), StorageError> {
    let current: std::collections::BTreeSet<String> =
        get_content_tags(conn, ctx, id)?.into_iter().collect();
    let wanted: std::collections::BTreeSet<String> = tags.iter().cloned().collect();
    if current == wanted {
        return Ok(());
    }
    diesel::delete(
        content_tags::table
            .filter(content_tags::h_app_id.eq(&ctx.h_app_id))
            .filter(content_tags::content_id.eq(id)),
    )
    .execute(conn)
    .map_err(|e| StorageError::Internal(format!("Tag clear failed: {}", e)))?;
    for tag in &wanted {
        diesel::insert_or_ignore_into(content_tags::table)
            .values(&NewContentTag {
                h_app_id: &ctx.h_app_id,
                content_id: id,
                tag,
            })
            .execute(conn)
            .map_err(|e| StorageError::Internal(format!("Tag insert failed: {}", e)))?;
    }
    Ok(())
}

/// Move an EXISTING row to the reach its conductor just committed, narrowing
/// the atom's stored edges with it (never widening one) on the caller's
/// connection — so inside the caller's transaction. The request-borne
/// re-notarize path (`content_service::project_own_commit`) runs it BEFORE the
/// verified version's projection, which then re-states the authored edges at
/// exactly this reach.
pub fn mirror_committed_reach(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    id: &str,
    reach: &str,
) -> Result<(), StorageError> {
    set_row_reach(conn, ctx, id, reach)?;
    super::authored_edges::narrow_edges_of_source(conn, ctx, id, reach)?;
    Ok(())
}

/// The one write that moves a content row's reach. Shared by the own-commit
/// mirror above and the earned-adoption widening below, so "a row's reach
/// changed" is one statement whichever channel moved it; each caller re-states
/// the row's edges in the same transaction.
fn set_row_reach(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    id: &str,
    reach: &str,
) -> Result<(), StorageError> {
    use super::models::current_timestamp;
    diesel::update(
        content::table
            .filter(content::h_app_id.eq(&ctx.h_app_id))
            .filter(content::id.eq(id)),
    )
    .set((
        content::reach.eq(reach),
        content::updated_at.eq(current_timestamp()),
    ))
    .execute(conn)
    .map_err(|e| StorageError::Internal(format!("Set row reach failed: {e}")))?;
    Ok(())
}

/// F19 — WIDEN an existing row to the reach its adopted EARNED head states on
/// the caller's connection — so inside the caller's transaction. Returns
/// whether the row widened. Authored edges widen only when the adopted head
/// re-states them: [`apply_content_patch_fields`] replaces those rows from
/// `patch.relationships` after this write, at the row's new reach. A legacy
/// head with no `relationships` key leaves every existing edge untouched.
///
/// Called only by [`stamp_declared_head_mode`] for a `HealCanonical` stamp that
/// APPLIED under an EARNED election (root author, a device carrying the root
/// author's delegation, or the bootstrap steward — `declare_earned_canonical_head`),
/// with `reach` read off the conductor-verified entry. That is the peer
/// adopting the steward's signed grade: a row stamped `private` long ago by an
/// old seeder default opens when the steward publishes it at `commons`.
///
/// Widen-only, deliberately. NARROWING is not applied by adoption: a narrower
/// reach arriving on a heal would evict the row from the distribution-safe
/// inventory (RC-4, `projection_reconcile::reach_patch_would_narrow`), and the
/// own-commit channel (`mirror_committed_reach`) owns legitimate narrowing.
/// Both words must be RECOGNIZED tiers: an unknown word cannot be ordered, so it
/// moves nothing in either direction.
pub(crate) fn widen_to_adopted_earned_reach(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    id: &str,
    reach: &str,
) -> Result<bool, StorageError> {
    use crate::epr_service::recognized_reach_level_index as level;
    let Some(incoming) = level(reach) else {
        return Ok(false);
    };
    let stored: Option<String> = content::table
        .filter(content::h_app_id.eq(&ctx.h_app_id))
        .filter(content::id.eq(id))
        .select(content::reach)
        .first(conn)
        .optional()
        .map_err(|e| StorageError::Internal(format!("Adopted reach read failed: {e}")))?;
    let Some(stored_level) = stored.as_deref().and_then(level) else {
        return Ok(false);
    };
    // Lower index = more open (`commons` 0 … `private` 5).
    if incoming >= stored_level {
        return Ok(false);
    }
    set_row_reach(conn, ctx, id, reach)?;
    Ok(true)
}

/// Replace `id`'s authored edges with the verified list, at the row's CURRENT
/// reach (edge reach = source reach), stamped with the row's anchor.
fn project_authored_edges(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    id: &str,
    edges: &[super::authored_edges::AuthoredEdge],
) -> Result<(), StorageError> {
    let row: Option<(String, Option<String>)> = content::table
        .filter(content::h_app_id.eq(&ctx.h_app_id))
        .filter(content::id.eq(id))
        .select((content::reach, content::dht_anchor_hash))
        .first(conn)
        .optional()
        .map_err(|e| StorageError::Internal(format!("edge source read failed: {e}")))?;
    let Some((reach, anchor)) = row else {
        return Ok(());
    };
    super::authored_edges::replace_authored_edges(conn, ctx, id, edges, &reach, anchor.as_deref())?;
    Ok(())
}

/// Derive only from conductor-verified Content metadata. An absent key clears
/// obsolete executable identity; CRDT reverse projection never calls this.
pub(crate) fn server_bundle_from_metadata(metadata: &str) -> Option<String> {
    serde_json::from_str::<serde_json::Value>(metadata)
        .ok()?
        .get("serverBlobCid")?
        .as_str()
        .filter(|hash| !hash.is_empty())
        .map(str::to_owned)
}

/// Apply the present fields of a `ContentProjectionPatch` to an EXISTING content
/// row via targeted per-field UPDATEs (`None` fields preserve the existing
/// column). `blob_cid` is the row's one serving pointer (the byte CID).
///
/// Shared by [`upsert_with_anchor`] and [`stamp_declared_head`] so the per-field
/// projection semantics stay byte-identical between the two write paths — and,
/// crate-visible, by the release-adoption `AppBundleVehicle`, which points an
/// app slug's row at a verified release's bytes WITHOUT an anchor or a head
/// stamp (the slug's release channel, not its own head, elects its pointer).
pub(crate) fn apply_content_patch_fields(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    id: &str,
    patch: &ContentProjectionPatch,
) -> Result<(), StorageError> {
    if let Some(ref v) = patch.blob_cid {
        diesel::update(
            content::table
                .filter(content::h_app_id.eq(&ctx.h_app_id))
                .filter(content::id.eq(id)),
        )
        .set(content::blob_cid.eq(v))
        .execute(conn)
        .map_err(|e| StorageError::Internal(format!("Update blob_cid failed: {}", e)))?;
    }
    if let Some(v) = patch.content_size_bytes {
        diesel::update(
            content::table
                .filter(content::h_app_id.eq(&ctx.h_app_id))
                .filter(content::id.eq(id)),
        )
        .set(content::content_size_bytes.eq(v))
        .execute(conn)
        .map_err(|e| StorageError::Internal(format!("Update size failed: {}", e)))?;
    }
    if let Some(ref v) = patch.title {
        diesel::update(
            content::table
                .filter(content::h_app_id.eq(&ctx.h_app_id))
                .filter(content::id.eq(id)),
        )
        .set(content::title.eq(v))
        .execute(conn)
        .map_err(|e| StorageError::Internal(format!("Update title failed: {}", e)))?;
    }
    if let Some(ref v) = patch.description {
        diesel::update(
            content::table
                .filter(content::h_app_id.eq(&ctx.h_app_id))
                .filter(content::id.eq(id)),
        )
        .set(content::description.eq(v))
        .execute(conn)
        .map_err(|e| StorageError::Internal(format!("Update description failed: {}", e)))?;
    }
    if let Some(ref v) = patch.metadata_json {
        diesel::update(
            content::table
                .filter(content::h_app_id.eq(&ctx.h_app_id))
                .filter(content::id.eq(id)),
        )
        .set((
            content::metadata_json.eq(v),
            content::server_blob_cid.eq(server_bundle_from_metadata(v)),
        ))
        .execute(conn)
        .map_err(|e| StorageError::Internal(format!("Update metadata failed: {}", e)))?;
    }
    if let Some(ref v) = patch.content_body {
        diesel::update(
            content::table
                .filter(content::h_app_id.eq(&ctx.h_app_id))
                .filter(content::id.eq(id)),
        )
        .set(content::content_body.eq(v.as_deref()))
        .execute(conn)
        .map_err(|e| StorageError::Internal(format!("Update content_body failed: {}", e)))?;
    }
    // F17: the version's TYPE and FORMAT travel with it. Every arm that fills
    // these reads them off a conductor-verified entry (the CRDT reverse
    // projection and the release vehicle leave them `None`), so a retyped atom
    // is retyped on every peer that adopts its head. Reach stays insert-only
    // here (see `reach_mirror_after_renotarize`); the one adoption that moves
    // it — an EARNED head, widen-only — is `stamp_declared_head_mode`'s
    // (`widen_to_adopted_earned_reach`, F19).
    if let Some(ref v) = patch.content_type {
        diesel::update(
            content::table
                .filter(content::h_app_id.eq(&ctx.h_app_id))
                .filter(content::id.eq(id))
                .filter(content::content_type.ne(v)),
        )
        .set(content::content_type.eq(v))
        .execute(conn)
        .map_err(|e| StorageError::Internal(format!("Update content_type failed: {}", e)))?;
    }
    if let Some(ref v) = patch.content_format {
        diesel::update(
            content::table
                .filter(content::h_app_id.eq(&ctx.h_app_id))
                .filter(content::id.eq(id))
                .filter(content::content_format.ne(v)),
        )
        .set(content::content_format.eq(v))
        .execute(conn)
        .map_err(|e| StorageError::Internal(format!("Update content_format failed: {}", e)))?;
    }
    if let Some(ref tags) = patch.tags {
        replace_content_tags(conn, ctx, id, tags)?;
    }
    if let Some(ref edges) = patch.relationships {
        project_authored_edges(conn, ctx, id, edges)?;
    }
    Ok(())
}

/// Whether an own-conductor anchor projection also ELECTS the row's
/// notary-declared head.
///
/// The two acts were fused (every commit crowned itself); splitting them is the
/// substrate half of adopt-before-author. Callers pick explicitly — this is
/// deliberately NOT inferable from the row, because "the row already has a
/// declaration" is true both for a head this peer legitimately adopted and for
/// one it wrongly self-elected on a previous boot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeadElection {
    /// Deliberate, request-borne (or otherwise authority-bearing) write: the
    /// committed action BECOMES the declared head. `declared_head_at` is NULLed
    /// because a commit signal carries no declaration `Timestamp`. The last
    /// authenticated canonical ordering is deliberately preserved as a floor:
    /// an author may have narrowed reach while its new staging declaration was
    /// refused beneath an earned head, and an older earned answer must not
    /// reopen that row. A successful author election replaces the floor.
    ///
    /// Reserved for channels whose whole job is to MOVE the head: the HTTP
    /// re-notarize PATCH, and the declare routes' own eager stamps.
    Declare,
    /// Heal-class write: stamp the ANCHOR, leave the DECLARATION exactly as it
    /// was — including leaving it ABSENT. A row with no declaration stays
    /// undeclared (a self-authored root is not an election, so any later
    /// canonical declaration wins outright); a row that already carries one
    /// keeps BOTH `declared_head_action_hash` and `declared_head_at` untouched.
    ///
    /// Every re-author path uses this: the boot re-anchor sweep, the ghost-anchor
    /// witness, and the `ContentCommitted` projection those sweeps trigger. Without
    /// the last one the fix would be cosmetic — the async signal would re-crown the
    /// row moments after the eager write preserved it.
    PreserveExistingDeclaration,
}

/// Upsert a content row with a DHT anchor hash. Used by the post-commit
/// signal handler in rea_projection to project ContentCommitted signals
/// from the lamad DNA into local SQL.
///
/// Behaviour:
/// - If the row exists: UPDATE the columns present in `patch` (None →
///   preserve existing) AND set `dht_anchor_hash`.
/// - If the row does not exist: INSERT the minimum row using whatever the
///   patch provides, defaulting required-non-null columns. The substrate
///   should normally hit the "update existing" branch since seeded content
///   pre-existed in SQL via `bulk_create_content`; the insert path is the
///   defensive fallback for content that was authored on a peer that hadn't
///   yet seeded.
///
/// Anchor invariant: `dht_anchor_hash` is always set to the value passed,
/// even on the update branch, so re-projection after entry-update
/// (post update_content zome fn) advances the anchor to the new ActionHash.
///
/// HEAD-election rule: an own-conductor commit is NOT automatically a
/// declaration — the caller elects, via [`HeadElection`].
///
/// ## Why this is a parameter and not a rule (the adopt-before-author fix)
///
/// This path used to ALWAYS self-declare: every own-conductor commit set
/// `declared_head_action_hash = dht_anchor_hash` and NULLed `declared_head_at`.
/// The justification was a "single-author model" — the author's latest commit
/// IS the head. That justification is FALSE for cross-root ids: two peers can
/// each hold a root for `elohim-host-landing`, and each restart's re-anchor /
/// ghost-witness sweep re-authored a fresh root and immediately crowned it,
/// clobbering a canonical head the peer had already adopted. The peer could
/// never converge because its own heal loop kept re-electing itself.
///
/// The cure is to make authoring and declaring separate acts. A heal-class
/// author (re-anchor, ghost witness, projection of a commit those sweeps
/// caused) stamps the ANCHOR only and leaves the declaration alone; a
/// deliberate, request-borne channel declares. Which one applies is decided
/// EXPLICITLY at the call site — never inferred from row state, because the row
/// state is exactly what the bug corrupted.
///
/// The reconcile leg's verified-stamp entrypoint stays [`stamp_declared_head`];
/// the HEAD is NEVER written from CRDT/gossip input on any election.
pub fn upsert_with_anchor(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    id: &str,
    patch: ContentProjectionPatch,
    dht_anchor_hash: &str,
    election: HeadElection,
) -> Result<(), StorageError> {
    project_committed_anchor(conn, ctx, id, patch, dht_anchor_hash, election, None)?
        .require_applied(id, dht_anchor_hash)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AnchorProjection {
    Applied,
    KeptDeclaredAttestation,
}

impl AnchorProjection {
    pub(crate) fn require_applied(self, id: &str, action: &str) -> Result<(), StorageError> {
        match self {
            Self::Applied => Ok(()),
            Self::KeptDeclaredAttestation => Err(StorageError::Validation(format!(
                "cannot project attestation anchor {action} over a different declared head for {id}"
            ))),
        }
    }
}

/// Project a committed version. A staged attestation can be a successful
/// conductor write while the SQL row continues to serve its elected version.
pub(crate) fn project_committed_anchor(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    id: &str,
    patch: ContentProjectionPatch,
    dht_anchor_hash: &str,
    election: HeadElection,
    mirror_reach: Option<&str>,
) -> Result<AnchorProjection, StorageError> {
    // Keep the declaration read and serving-field writes in one transaction.
    // A concurrent declaration cannot land between the guard and the patch.
    // Read-then-write: take the write lock up front (see
    // `read_then_write_transaction`) so a concurrent writer makes this wait
    // under the busy timeout instead of failing the lock upgrade at once.
    super::read_then_write_transaction(conn, |conn| {
        upsert_with_anchor_transaction(
            conn,
            ctx,
            id,
            patch,
            dht_anchor_hash,
            election,
            mirror_reach,
        )
    })
}

fn upsert_with_anchor_transaction(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    id: &str,
    mut patch: ContentProjectionPatch,
    dht_anchor_hash: &str,
    election: HeadElection,
    mirror_reach: Option<&str>,
) -> Result<AnchorProjection, StorageError> {
    use diesel::dsl::sql;
    use diesel::sql_types::Text;

    let existing = content::table
        .filter(content::h_app_id.eq(&ctx.h_app_id))
        .filter(content::id.eq(id))
        .select((content::declared_head_action_hash, content::content_type))
        .first::<(Option<String>, String)>(conn)
        .optional()
        .map_err(|e| StorageError::Internal(format!("Read projection for {id}: {e}")))?;

    if let Some((declared, stored_type)) = existing {
        if election == HeadElection::PreserveExistingDeclaration
            && declared
                .as_deref()
                .is_some_and(|head| head != dht_anchor_hash)
        {
            // A signature backs one version. Stamping a different action as
            // its live anchor would attach that action to the elected body.
            if stored_type.starts_with(ATTESTATION_KIND_PREFIX)
                || patch
                    .content_type
                    .as_deref()
                    .is_some_and(|t| t.starts_with(ATTESTATION_KIND_PREFIX))
            {
                return Ok(AnchorProjection::KeptDeclaredAttestation);
            }
            // A late local snapshot is provenance, not permission to choose a
            // different browser or server executable under the preserved head.
            patch.blob_cid = None;
            patch.content_size_bytes = None;
            patch.metadata_json = None;
            patch.content_body = None;
            // The rest of the version is the preserved head's, too.
            patch.content_type = None;
            patch.content_format = None;
            patch.tags = None;
            patch.relationships = None;
        }
        if let Some(reach) = mirror_reach {
            // Stamp edges at the committed reach only when this version projects.
            mirror_committed_reach(conn, ctx, id, reach)?;
        }
        // Build a single UPDATE that touches anchor + whichever patch fields
        // are present. Diesel doesn't generate dynamic SET clauses cleanly,
        // so we run targeted updates per field. Each diesel::update is
        // wrapped in the same transaction by the caller (the signal handler
        // takes a pooled connection; this fn runs inside a single statement
        // sequence).
        //
        // Two SET shapes rather than one dynamic clause: `PreserveExistingDeclaration`
        // must not NAME the declaration columns at all, so an in-flight declare
        // landing between these statements can never be clobbered by a stale value
        // this heal read a moment ago.
        match election {
            HeadElection::Declare => {
                diesel::update(
                    content::table
                        .filter(content::h_app_id.eq(&ctx.h_app_id))
                        .filter(content::id.eq(id)),
                )
                .set((
                    content::dht_anchor_hash.eq(dht_anchor_hash),
                    content::declared_head_action_hash.eq(dht_anchor_hash),
                    content::declared_head_at.eq(None::<i64>),
                    // Preserve the last authenticated election as the ordering
                    // floor for this author declaration. The request may have
                    // narrowed reach while the staging declaration is refused
                    // beneath an earned head; clearing the floor here would let
                    // an older earned answer reopen the newly-private row. A
                    // successful author election is recorded immediately after
                    // this upsert by `project_own_commit`.
                    content::updated_at.eq(sql::<Text>("CURRENT_TIMESTAMP")),
                ))
                .execute(conn)
                .map_err(|e| StorageError::Internal(format!("Update anchor failed: {}", e)))?;
            }
            HeadElection::PreserveExistingDeclaration => {
                diesel::update(
                    content::table
                        .filter(content::h_app_id.eq(&ctx.h_app_id))
                        .filter(content::id.eq(id)),
                )
                .set((
                    content::dht_anchor_hash.eq(dht_anchor_hash),
                    content::updated_at.eq(sql::<Text>("CURRENT_TIMESTAMP")),
                ))
                .execute(conn)
                .map_err(|e| StorageError::Internal(format!("Update anchor failed: {}", e)))?;
            }
        }

        apply_content_patch_fields(conn, ctx, id, &patch)?;
    } else {
        // Defensive insert path. Seeded content normally exists in SQL
        // before its first DHT projection; this branch handles content
        // authored on a peer that hadn't yet received the seed.
        let default_ct = default_content_type();
        let default_cf = default_content_format();
        let default_re = default_reach();
        let title = patch.title.as_deref().unwrap_or("");
        let content_type = patch.content_type.as_deref().unwrap_or(&default_ct);
        let content_format = patch.content_format.as_deref().unwrap_or(&default_cf);
        let reach = patch.reach.as_deref().unwrap_or(&default_re);
        let server_blob_cid = patch
            .metadata_json
            .as_deref()
            .and_then(server_bundle_from_metadata);
        let new_content = NewContent {
            id,
            h_app_id: &ctx.h_app_id,
            title,
            description: patch.description.as_deref(),
            content_type,
            content_format,
            blob_cid: patch.blob_cid.as_deref(),
            content_size_bytes: patch.content_size_bytes,
            metadata_json: patch.metadata_json.as_deref(),
            reach,
            created_by: None,
            content_body: patch.content_body.as_ref().and_then(|b| b.as_deref()),
            dht_anchor_hash: None,
            server_blob_cid: server_blob_cid.as_deref(),
        };

        diesel::insert_into(content::table)
            .values(&new_content)
            .execute(conn)
            .map_err(|e| StorageError::Internal(format!("Insert failed: {}", e)))?;

        // Set the anchor on the just-inserted row, and the declared HEAD only
        // when the caller's election says so. A freshly-inserted row has no
        // declaration to preserve, but `PreserveExistingDeclaration` still
        // leaves it UNDECLARED on purpose: an anchor this node authored during
        // a heal is not an election, and leaving the slot empty is what lets a
        // later canonical declaration win outright instead of being refused as
        // "row already declared".
        match election {
            HeadElection::Declare => {
                diesel::update(
                    content::table
                        .filter(content::h_app_id.eq(&ctx.h_app_id))
                        .filter(content::id.eq(id)),
                )
                .set((
                    content::dht_anchor_hash.eq(dht_anchor_hash),
                    content::declared_head_action_hash.eq(dht_anchor_hash),
                ))
                .execute(conn)
                .map_err(|e| {
                    StorageError::Internal(format!("Set anchor on insert failed: {}", e))
                })?;
            }
            HeadElection::PreserveExistingDeclaration => {
                diesel::update(
                    content::table
                        .filter(content::h_app_id.eq(&ctx.h_app_id))
                        .filter(content::id.eq(id)),
                )
                .set(content::dht_anchor_hash.eq(dht_anchor_hash))
                .execute(conn)
                .map_err(|e| {
                    StorageError::Internal(format!("Set anchor on insert failed: {}", e))
                })?;
            }
        }
        // The version's tags and authored edges land with the inserted row
        // (after the anchor, so the edges carry it).
        if let Some(ref tags) = patch.tags {
            replace_content_tags(conn, ctx, id, tags)?;
        }
        if let Some(ref edges) = patch.relationships {
            project_authored_edges(conn, ctx, id, edges)?;
        }
    }

    // REVIVE. Every path above reached here by the conductor RETURNING an
    // action hash for this id, which is a live observation of exactly the thing
    // `dht_anchor_state` records. Stamp it `live` in ONE statement rather than
    // threading the column through four SET clauses — and, load-bearing, this
    // is what retires a row from the DEAD-anchor heal arm once it has been
    // re-authored under the current key. Without it a healed row would be
    // re-selected every sweep forever (the same perpetual-retry shape the
    // already-anchored recovery fixed on the NULL arm).
    mark_anchor_state(conn, ctx, &[id.to_string()], AnchorState::Live)?;

    Ok(AnchorProjection::Applied)
}

/// The `content_type` prefix every attestation kind is minted under
/// (`attestation:gate-decision`, `attestation:statement-vote`, ...). One
/// definition for the filters that must agree on it.
pub const ATTESTATION_KIND_PREFIX: &str = "attestation:";

/// One row of the cross-peer content anchor inventory (see
/// [`list_content_anchor_inventory`]). Named rather than a 4-tuple because the
/// anchor and the declaration are semantically different claims that read
/// identically as `String`s — a positional swap between them would be a silent
/// authority bug, not a compile error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentAnchorInventoryRow {
    pub id: String,
    /// "the action my projection last saw" — never empty here (the query filters
    /// `IS NOT NULL`), though `""` is admitted as a legal non-divergent value.
    pub dht_anchor_hash: String,
    /// "the action a canonical channel elected", when this peer has one.
    /// `None` on a peer that has only ever anchored, never declared.
    pub declared_head_action_hash: Option<String>,
    /// Ordering the declaration carried. NOT comparable across peers — see
    /// `ProjectionInventoryEntry::declared_head_at`.
    pub declared_head_at: Option<i64>,
    /// The ordering behind the declaration (`canonical_*` columns, decoded).
    /// LOCAL ONLY: never put on the wire (`ProjectionInventoryEntry` does not
    /// carry it) - the retained-hint pass compares a doc's carried ordering
    /// against it.
    pub canonical_ordering: Option<CanonicalOrdering>,
}

/// What a row locally declares: its head and the ordering behind it, read
/// together from one row so the pair cannot go inconsistent under a concurrent
/// stamp. `head` is `None` for an undeclared row (an empty-string declaration is
/// a corrupt write, not a declaration). `ordering` is `Some` only when the row
/// records an election (the `canonical_*` columns are written together).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LocalDeclaration {
    pub head: Option<String>,
    pub ordering: Option<CanonicalOrdering>,
}

/// Read the notary-declared HEAD this row currently carries, if any.
///
/// `Ok(None)` covers BOTH "no such row" and "row exists but is undeclared" —
/// the adopt-before-author decision treats them identically (nothing local to
/// preserve), so collapsing them keeps the caller's rule a pure three-input
/// function instead of a four-state one.
pub fn declared_head_for(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    id: &str,
) -> Result<Option<String>, StorageError> {
    let found: Option<Option<String>> = content::table
        .filter(content::h_app_id.eq(&ctx.h_app_id))
        .filter(content::id.eq(id))
        .select(content::declared_head_action_hash)
        .first::<Option<String>>(conn)
        .optional()
        .map_err(|e| StorageError::Internal(format!("declared head lookup failed: {e}")))?;
    // An empty-string declaration is a corrupt write, not a declaration.
    Ok(found.flatten().filter(|h| !h.trim().is_empty()))
}

/// Read the reference and its reach in one snapshot. A queued shard placement
/// can outlive the content version that requested it.
pub(crate) fn placement_target(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    id: &str,
) -> Result<Option<(Option<String>, String)>, StorageError> {
    content::table
        .filter(content::h_app_id.eq(&ctx.h_app_id))
        .filter(content::id.eq(id))
        .select((content::blob_cid, content::reach))
        .first(conn)
        .optional()
        .map_err(|e| StorageError::Internal(format!("placement lookup failed: {e}")))
}

/// Read the content row's CURRENT blob pointer (`blob_cid`), if the row exists.
///
/// The T7 pointer-heal's one read (`head_adoption::pointer_heal_patch`). Kept as
/// a targeted single-column SELECT rather than a `get_content` because the heal
/// sweep runs it per candidate per sweep and needs nothing else off the row —
/// and because an idempotency check that costs a full row load is one that a
/// future sweep will be tempted to skip.
///
/// `Ok(None)` covers BOTH "no such row" and "row exists with a NULL/empty
/// pointer". The caller treats them identically: neither can be the value the
/// heal is trying to converge FROM, and a heal is existing-row-only anyway.
pub fn blob_cid_for(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    id: &str,
) -> Result<Option<String>, StorageError> {
    let found: Option<Option<String>> = content::table
        .filter(content::h_app_id.eq(&ctx.h_app_id))
        .filter(content::id.eq(id))
        .select(content::blob_cid)
        .first::<Option<String>>(conn)
        .optional()
        .map_err(|e| StorageError::Internal(format!("blob hash lookup failed: {e}")))?;
    Ok(found.flatten().filter(|h| !h.trim().is_empty()))
}

/// Read the content row's CURRENT `reach` tier, if the row exists.
///
/// Used by the projection-reconcile heal path's non-narrowing reach guard
/// (RC-4, `p2p::projection_reconcile::reach_patch_would_narrow`): heal must
/// know the row's LOCAL reach before deciding whether an incoming conductor
/// answer's reach would narrow it. `Ok(None)` means no such row (heal is
/// existing-row-only anyway, so this reads as "nothing to protect").
pub fn reach_for(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    id: &str,
) -> Result<Option<String>, StorageError> {
    content::table
        .filter(content::h_app_id.eq(&ctx.h_app_id))
        .filter(content::id.eq(id))
        .select(content::reach)
        .first::<String>(conn)
        .optional()
        .map_err(|e| StorageError::Internal(format!("reach lookup failed: {e}")))
}

/// The row's declared HEAD plus the ORDERING (election) behind it, as one
/// [`LocalDeclaration`] - and `None` when the row does not exist.
///
/// Head and ordering are read together because the adopt-before-author rule and
/// the head-adoption trigger need both: the first to tell a CONTESTABLE stalemate
/// (this row declared on its own authority; no election has run) from a SETTLED
/// one, the second to tell whether a doc's carried ordering advances the row's.
/// Two queries would let the pair go inconsistent under a concurrent stamp.
///
/// The distinction the collapsed form ([`declared_head_with_election`]) cannot
/// make: it answers "undeclared" both for "this node holds the row and it
/// declares nothing" and for "this node has never heard of this id". Those are
/// the same answer to a sweep - which only ever iterates rows it already holds -
/// and wildly different answers to anything driven by REMOTE input, where "never
/// heard of it" means a peer just named an id out of thin air.
pub fn declared_head_for_existing_row(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    id: &str,
) -> Result<Option<LocalDeclaration>, StorageError> {
    type Cols = (Option<String>, Option<i64>, Option<i32>, Option<String>);
    let found: Option<Cols> = content::table
        .filter(content::h_app_id.eq(&ctx.h_app_id))
        .filter(content::id.eq(id))
        .select((
            content::declared_head_action_hash,
            content::canonical_declared_at,
            content::canonical_earned,
            content::canonical_link_hash,
        ))
        .first::<Cols>(conn)
        .optional()
        .map_err(|e| StorageError::Internal(format!("declared head lookup failed: {e}")))?;
    Ok(found.map(|(declared, at, earned, link)| LocalDeclaration {
        // An empty-string declaration is a corrupt write, not a declaration
        // (same filter as `declared_head_for`).
        head: declared.filter(|h| !h.trim().is_empty()),
        ordering: canonical_ordering_from_columns(at, earned, link.as_deref()),
    }))
}

/// [`declared_head_for_existing_row`] collapsed: a missing row reads as an
/// undeclared one with no ordering.
pub fn declared_head_with_election(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    id: &str,
) -> Result<LocalDeclaration, StorageError> {
    Ok(declared_head_for_existing_row(conn, ctx, id)?.unwrap_or_default())
}

/// Batch form of [`declared_head_for`]: the declared HEAD for every id in `ids`
/// that carries one, as `id → head`.
///
/// Ids with no row, a NULL declaration, or an empty-string declaration are
/// ABSENT from the map — the same "nothing local to preserve" collapse
/// [`declared_head_for`] makes, so a caller can read presence-in-map as "a
/// canonical channel owns this row's head".
///
/// Exists so the reconcile discovery leg can classify a whole sweep's divergence
/// set with ONE query instead of a per-id round trip (the divergent set is
/// thousands of rows on a seeded peer). Chunked under SQLite's bound-variable
/// limit exactly as [`content_ids_present`] is.
pub fn declared_heads_for(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    ids: &[String],
) -> Result<std::collections::HashMap<String, String>, StorageError> {
    const CHUNK: usize = 500;
    let mut out = std::collections::HashMap::new();
    for chunk in ids.chunks(CHUNK) {
        let rows: Vec<(String, Option<String>)> = content::table
            .filter(content::h_app_id.eq(&ctx.h_app_id))
            .filter(content::id.eq_any(chunk))
            .select((content::id, content::declared_head_action_hash))
            .load(conn)
            .map_err(|e| StorageError::Internal(format!("declared head batch lookup: {e}")))?;
        for (id, declared) in rows {
            if let Some(head) = declared.filter(|h| !h.trim().is_empty()) {
                out.insert(id, head);
            }
        }
    }
    Ok(out)
}

/// Stamp the notary-declared HEAD onto an EXISTING content row — the reconcile
/// leg's conductor-VERIFIED stamp entrypoint (HEAD-election projection, Plan C3).
///
/// Behaviour:
/// - EXISTING-row only: returns `Ok(false)` when no row exists for `id` (NO insert
///   — the reconcile leg never fabricates content; a missing row means there is
///   nothing to stamp).
/// - On an existing row: sets BOTH `declared_head_action_hash` AND `dht_anchor_hash`
///   to `head_action_hash`. A verified stamp is a green write — it advances the
///   notary anchor, so green-overwrites-amber precedence holds for the value fields
///   supplied in `patch` (same per-field semantics as [`upsert_with_anchor`], via
///   the shared [`apply_content_patch_fields`]).
/// - Bumps `updated_at`.
/// - Idempotent: re-stamping the same head with a no-change patch is a cheap
///   UPDATE that still returns `Ok(true)` (no no-op detection needed).
///
/// This is a conductor-VERIFIED path (the caller resolves the head via the
/// conductor before stamping) — it MUST NEVER be called from CRDT/gossip input,
/// which would launder un-witnessed peer state into the notary-authority HEAD.
pub fn stamp_declared_head(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    id: &str,
    head_action_hash: &str,
    declared_at: Option<i64>,
    patch: Option<ContentProjectionPatch>,
) -> Result<bool, StorageError> {
    stamp_declared_head_mode(
        conn,
        ctx,
        id,
        head_action_hash,
        declared_at,
        patch,
        StampMode::Declare,
        // A deliberate declare channel has written a canonical link but has NOT
        // read back its notarized timestamp, so it carries no election to
        // record. The row keeps its last authenticated ordering as a rollback
        // floor until a canonical heal resolves the election this declaration
        // just created (or confirms that the older earned election still wins).
        None,
    )
    // `true` means "there was a row and we wrote it" — BOTH a converging stamp and
    // a same-head refresh qualify (this bool predates the Stamped/Refreshed split
    // and its callers only ask "was there a row to stamp?"). Callers that need to
    // know whether the HEAD actually MOVED must use `stamp_declared_head_mode`.
    .map(|o| matches!(o, StampOutcome::Stamped | StampOutcome::Refreshed))
}

/// How a declared-head stamp may interact with an already-declared row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StampMode {
    /// Deliberate canonical-channel stamp (declare route and canonical-head
    /// propagation): always writes. These channels carry a deliberate
    /// declaration or a verified authority answer — moving a
    /// declared head (including deliberately BACKWARDS: revert is a
    /// legitimate authority act on a version DAG) is exactly their job.
    Declare,
    /// An asynchronous declaration signal carrying no election ordering.
    /// Legacy rows with no stored ordering retain their historical behavior,
    /// while a delayed signal cannot move a head already backed by an ordered
    /// canonical election. The request path remains the deliberate `Declare`;
    /// modern cross-root signals carry ordering and use `HealCanonical`.
    ///
    /// Also declines to MOVE an already-declared row when the stamp carries no
    /// patch at all (`StaleReason::PointerAbsent` — story 1.4a T-2, the
    /// backstop for T-1 `77cf2ba48`). A declined move is dropped, not queued,
    /// at this call site (the conductor signal is consumed and nothing retries
    /// it); it is re-driven by a pointer-bearing channel instead — fast, by the
    /// event-driven head-adoption trigger's 1/2/4/8/15/30 s retry ladder (which
    /// calls `adopt_local`, pointer-bearing after T-1), with the
    /// projection-reconcile sweep's 300 s cadence as backstop. See
    /// `genesis/a2o/reports/recovery/serving-edge-20260919/story-1.4a-design.md`
    /// §(c).
    LegacySignal,
    /// Heal stamp for a CANONICAL conductor answer (projection-reconcile with
    /// `ContentHeadWire.canonical == true`): fills an undeclared row,
    /// refreshes the same head, and may MOVE a declared row only when the
    /// answer's `declared_at` is provably NEWER than the stored ordering. A
    /// conductor that has not yet integrated a newer cross-root canonical
    /// link answers with the OLD canonical record — canonical, yet stale —
    /// and an unconditional Declare-mode stamp moved the head BACKWARDS
    /// (live regression 2026-07-12: elohim-host-landing converged at edge
    /// #1187's seam-smoke, healed back to the superseded head by #1188).
    /// Unknown ordering (either side NULL) refuses the move: heal converges
    /// rows forward; deliberate channels do everything else.
    ///
    /// Also declines to MOVE an already-declared row (after the ordering
    /// verdict above has already ALLOWED the move) when the stamp carries no
    /// patch at all (`StaleReason::PointerAbsent` — story 1.4a T-2). Same
    /// re-drive as `LegacySignal` above: the declined move is not queued at
    /// this call site, and converges via the pointer-bearing 1/2/4/8/15/30 s
    /// event-driven trigger ladder or the 300 s reconcile-sweep backstop. See
    /// `genesis/a2o/reports/recovery/serving-edge-20260919/story-1.4a-design.md`
    /// §(c).
    HealCanonical,
    /// Heal stamp for a FALLBACK conductor answer (root-author election on a
    /// cold conductor while the canonical link is not yet retrievable): fills
    /// an UNDECLARED row only. In Declare semantics this RESURRECTED a
    /// superseded head over a previously-adopted canonical one (live
    /// regression 2026-07-11 20:42:40, two minutes after the first
    /// cross-conductor adoption). Heal fills absence; only canonical channels
    /// move a declared head.
    GapFill,
}

/// Outcome of [`stamp_declared_head_mode`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StampOutcome {
    /// Row updated AND the declared HEAD actually MOVED — an undeclared row was
    /// filled, or a declared row was advanced to a different action. This is the
    /// only outcome that represents CONVERGENCE.
    Stamped,
    /// Row updated but the declared HEAD did NOT move: the row already carried
    /// this exact action. The write still did real work (value-field patch
    /// refresh, and — load-bearing — recording `declared_head_at` on a row whose
    /// ordering was NULL), but nothing converged.
    ///
    /// Distinguished from [`StampOutcome::Stamped`] because conflating them made
    /// the heal plane illegible: a peer whose own conductor answers with the head
    /// the row ALREADY holds re-stamps it every sweep and reported each one as
    /// `HEALED` (live 2026-07-26: matthew logged 1578 `HEALED content anchor`
    /// lines in 12h while `elohim-host-landing`'s head never moved —
    /// `updated_at` advanced 05:33:54 → 05:49:00 on an unchanged
    /// `uhCkkh_Gb…`). Cross-peer divergence cannot be healed from the OWN
    /// conductor when the two peers hold genuinely different roots; counting the
    /// no-op as a cure hid that permanently.
    Refreshed,
    /// GapFill mode: row already carries a DIFFERENT declared head — left
    /// untouched (canonical channels own moving it).
    SkippedDeclared,
    /// HealCanonical mode: row already carries a DIFFERENT declared head and
    /// the incoming answer is not provably newer (stale canonical record, or
    /// ordering unknown on either side) — left untouched. The deliberate
    /// canonical channels own any non-forward move.
    SkippedStale,
    /// No local row for this id (stamp is existing-row-only by design).
    NoRow,
}

/// The DHT election standing behind a canonical head answer: the winning
/// declaration LINK's notarized timestamp, whether it was EARNED, and the link's
/// own hash.
///
/// This is the whole key `content_store::select_canonical_winner` arbitrated on
/// — tier, clock, tiebreak — carried verbatim to the projection.
/// `Option<CanonicalOrdering>::None` = the answer carries no election.
///
/// `link` is `None` for an election recorded before the tiebreak travelled (an
/// older coordinator, or a row stamped before the column existed). Such an
/// election still orders by tier and clock; it simply cannot win or lose an
/// exact tie, which is the pre-tiebreak behaviour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CanonicalOrdering {
    pub declared_at: i64,
    pub earned: bool,
    pub link: Option<ElectionLink>,
}

impl CanonicalOrdering {
    /// An election known only by tier and clock.
    pub const fn new(declared_at: i64, earned: bool) -> Self {
        Self {
            declared_at,
            earned,
            link: None,
        }
    }

    pub fn with_link(self, link: Option<ElectionLink>) -> Self {
        Self { link, ..self }
    }

    /// Same tier and clock: the two can differ only in the tiebreak.
    pub fn same_clock(&self, other: &Self) -> bool {
        self.declared_at == other.declared_at && self.earned == other.earned
    }
}

/// The election's effective tiebreak (legacy type name): a root-accepted head
/// action for delegates, otherwise the declaration link hash. These are 39 raw
/// bytes, compared lexicographically — `HoloHash`'s own `Ord`, which is what
/// `select_arbitrated_winner` sorts on in the zome. Comparing the base64 text
/// instead would not agree with it (the alphabet `-`/`_` does not sort in
/// byte order), so the column is decoded before any comparison.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ElectionLink([u8; 39]);

impl ElectionLink {
    pub fn from_raw(raw: &[u8]) -> Option<Self> {
        raw.try_into().ok().map(Self)
    }

    /// Parse the `u`-prefixed URL-safe base64 form Holochain prints and this
    /// crate stores. Anything else reads as no tiebreak, never as a guess.
    pub fn from_b64(text: &str) -> Option<Self> {
        use base64::Engine as _;
        let body = text.strip_prefix('u')?;
        let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(body)
            .ok()?;
        Self::from_raw(&raw)
    }

    pub fn to_b64(self) -> String {
        use base64::Engine as _;
        format!(
            "u{}",
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(self.0)
        )
    }
}

/// The ordering behind a row's declared head, in the shape the sync document
/// carries it (`headOrdering`, one JSON string so a head and its ordering can
/// never be merged apart by concurrent puts).
///
/// HINT ONLY. It routes a peer's attention to its OWN conductor, which verifies
/// the declaration in wasm; it is never written to a head or anchor column.
/// `tiebreak` is the effective tiebreak exactly as the row stores it (`u`-base64,
/// the legacy `canonical_link_hash` column) - not a proof locator.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocHeadOrdering {
    pub head: String,
    pub canonical_declared_at: i64,
    pub earned: bool,
    pub tiebreak: Option<String>,
}

impl DocHeadOrdering {
    /// The ordering as the stamp guard takes it. A malformed tiebreak reads as
    /// no tiebreak, never as an error.
    pub fn ordering(&self) -> Option<CanonicalOrdering> {
        Some(
            CanonicalOrdering::new(self.canonical_declared_at, self.earned)
                .with_link(self.tiebreak.as_deref().and_then(ElectionLink::from_b64)),
        )
    }

    /// Serialised form carried in the doc (`headOrdering`).
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("DocHeadOrdering serialises")
    }
}

impl From<&Content> for Option<DocHeadOrdering> {
    fn from(content: &Content) -> Self {
        let head = content
            .declared_head_action_hash
            .as_deref()
            .filter(|h| !h.trim().is_empty())?;
        let canonical_declared_at = content.canonical_declared_at?;
        Some(DocHeadOrdering {
            head: head.to_string(),
            canonical_declared_at,
            earned: content.canonical_earned.is_some_and(|e| e != 0),
            tiebreak: content
                .canonical_link_hash
                .as_deref()
                .filter(|t| !t.is_empty())
                .map(str::to_string),
        })
    }
}

/// A conductor election answer, in doc shape. Lossy in one field: the wire's
/// `staging_candidate*` pair has no doc counterpart and is dropped. The wire
/// tiebreak is normalised through [`ElectionLink`] (so it matches what the row
/// would store); an undecodable one becomes `None`.
impl From<&crate::services::conductor_writes::CanonicalElectionWire> for DocHeadOrdering {
    fn from(wire: &crate::services::conductor_writes::CanonicalElectionWire) -> Self {
        Self {
            head: wire.winner_target.0.clone(),
            canonical_declared_at: wire.canonical_declared_at,
            earned: wire.canonical_earned,
            // One decode site: `ordering()` owns the precedence (the ordering
            // hash beats the link hash; a malformed one does NOT fall back).
            tiebreak: wire.ordering().link.map(ElectionLink::to_b64),
        }
    }
}

fn canonical_ordering_from_columns(
    declared_at: Option<i64>,
    earned: Option<i32>,
    link: Option<&str>,
) -> Option<CanonicalOrdering> {
    declared_at.zip(earned).map(|(timestamp, tier)| {
        CanonicalOrdering::new(timestamp, tier != 0)
            .with_link(link.and_then(ElectionLink::from_b64))
    })
}

/// Why a [`StampMode::HealCanonical`] stamp declined to move an already-declared
/// row. Label values for `elohim_projection_heal_refused_stale_total{reason}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StaleReason {
    /// The INCOMING answer carries no election, and the stored row does. An
    /// un-elected answer never displaces an elected declaration.
    StoredNull,
    /// Both sides carry an election and the incoming one is not strictly newer.
    /// The converged steady state.
    NotNewer,
    /// Incoming is STAGING; the row holds an EARNED declaration. Earned is never
    /// displaced by the scaffold tier.
    Tier,
    /// The stamp would MOVE an already-declared row but carries no patch at all
    /// (`patch.is_none()`) — a bare declaration with no content evidence behind
    /// it (story 1.4a T-2, the backstop for T-1 `77cf2ba48`).
    ///
    /// THE RULE IS PATCH-PRESENCE, NEVER `patch.blob_cid.is_some()`: 3 770 of
    /// 3 770 sampled corpus items carry no blob pointer, and on
    /// `ContentProjectionPatch`, `blob_cid: None` means "preserve the existing
    /// column" — not "no blob exists" (see that struct's doc comment above). A
    /// guard keyed on `blob_cid.is_some()` would therefore refuse the head move
    /// for ~100% of the corpus and permanently freeze convergence for every
    /// concept, path and assessment. Distinguished from `StoredNull` (which
    /// fires when the row itself has an election with nothing to compare
    /// against) so the two stuck states are never conflated on the metric that
    /// exists to tell them apart — see [`StampOutcome::Refreshed`]'s doc for the
    /// 2026-07-26 false-`HEALED` history this discipline protects.
    ///
    /// `LegacySignal` and `HealCanonical` only. `Declare` is the deliberate
    /// authority channel and is exempt (its one production caller always
    /// carries a full patch); `GapFill` never reaches this check because it
    /// already refuses every move before the patch is consulted. Full design:
    /// `genesis/a2o/reports/recovery/serving-edge-20260919/story-1.4a-design.md`
    /// §(b) R1/R4, §(f) Task 2.
    PointerAbsent,
    /// A canonical heal carries a version whose declared reach is narrower
    /// than the row's current reach (or cannot be ordered against it). Applying
    /// that version while retaining the wider SQL reach would serve its private
    /// bytes anonymously. Heal therefore keeps serving the existing version;
    /// the own-commit channel performs legitimate narrowing atomically.
    ReachNarrowing,
}

impl StaleReason {
    pub fn label(self) -> &'static str {
        match self {
            StaleReason::StoredNull => "stored_null",
            StaleReason::NotNewer => "not_newer",
            StaleReason::Tier => "tier",
            StaleReason::PointerAbsent => "pointer_absent",
            StaleReason::ReachNarrowing => "reach_narrowing",
        }
    }
}

/// May a CANONICAL heal answer MOVE an already-declared row? Pure and total, so
/// the rule that decides cross-peer head convergence is readable and testable
/// without a conductor, a pool, or a peer.
///
/// ## This obeys the DHT; it does not invent an ordering
///
/// The substrate trust contract says canonical channels alone move declared
/// heads, and heal FILLS or converges FORWARD — never backwards. Both hold here,
/// because this function only ever runs on an answer that already proved
/// `canonical == true`, i.e. one that came through
/// `select_canonical_winner`. What it replays is that selector's OWN ordering:
/// tier first, then the notarized link clock. It is emphatically NOT
/// newest-wins on a wall clock — the rejected design that made heads flap.
///
/// Three tiers, in order:
///
/// 1. **TIER.** An EARNED election beats an unearned/absent one outright, and a
///    STAGING answer never displaces an EARNED row. Mirrors
///    `select_canonical_winner` rule 1 exactly, so a gossip-lagged peer cannot
///    launder a staging declaration over an earned head via the heal path.
/// 2. **ELECTION PRESENCE.** An answer carrying an election beats a row carrying
///    NONE. This is the tier that unsticks the live two-way-declared class: those
///    rows were declared by channels that record no election at all (the deploy
///    PATCH's `HeadElection::Declare`, the timestamp-less `ContentHeadDeclared`
///    signal), so under the old `provably_newer` test — which refused on NULL
///    either side — a genuinely DHT-elected head could never be adopted. Moving
///    here is forward in AUTHORITY: notarized election over un-elected
///    self-declaration. It is the invariant's "key it on the authority the write
///    CARRIES", applied literally.
/// 3. **CLOCK.** Both sides elected ⇒ strictly-newer link timestamp wins; older
///    refuses. This is what keeps a stale-canonical conductor (one that
///    has not yet integrated a newer link, answering with the OLD canonical
///    record) from moving the head BACKWARDS — the 2026-07-12 regression. Note
///    the comparison is now between two ELECTION clocks, which are the same
///    notarized values on every peer, so it is globally consistent in a way the
///    old head-action-timestamp comparison never was.
/// 4. **TIEBREAK.** Same tier, same clock ⇒ the higher declaration-link hash
///    wins, compared on raw bytes exactly as the selector does. Without it two
///    peers that projected different winners of an exact tie each refused the
///    other's as not newer, forever. A side whose link is unknown (recorded
///    before the tiebreak travelled) takes no part in a tie and refuses.
///
/// Returns `Ok(())` to move, `Err(reason)` to keep the adopted head.
pub fn canonical_move_verdict(
    incoming: Option<CanonicalOrdering>,
    stored: Option<CanonicalOrdering>,
) -> Result<(), StaleReason> {
    match (incoming, stored) {
        // (1) TIER — checked before anything else, both directions.
        (Some(inc), Some(sto)) if inc.earned && !sto.earned => Ok(()),
        (Some(inc), Some(sto)) if !inc.earned && sto.earned => Err(StaleReason::Tier),
        // (2) ELECTION PRESENCE.
        (Some(_), None) => Ok(()),
        (None, Some(_)) => Err(StaleReason::StoredNull),
        // (3) CLOCK, then (4) TIEBREAK — same tier on both sides.
        (Some(inc), Some(sto)) => match inc.declared_at.cmp(&sto.declared_at) {
            std::cmp::Ordering::Greater => Ok(()),
            std::cmp::Ordering::Less => Err(StaleReason::NotNewer),
            // An exact tie on tier and clock: the higher link hash won in the
            // zome, so it wins here. A side that carries no link cannot take
            // part — it neither displaces nor is displaced on a tie.
            std::cmp::Ordering::Equal => match (inc.link, sto.link) {
                (Some(a), Some(b)) if a > b => Ok(()),
                _ => Err(StaleReason::NotNewer),
            },
        },
        // Neither side carries an election: nothing authorizes a move. This is
        // the pre-cure world, preserved exactly — the old guard refused on NULL
        // either side, and with no election anywhere there is still nothing to
        // order by. An EARNED answer with no clock cannot occur (the zome sets
        // both fields together or neither).
        (None, None) => Err(StaleReason::StoredNull),
    }
}

impl CanonicalOrdering {
    /// Would this ordering ADVANCE a row that stores `stored` for the SAME head?
    /// The receiver-side replay of the stamp's same-head verdict, so a probe is
    /// only spent where the stamp could write something.
    ///
    /// - stored `None`, self carries an ordering: advances (election presence).
    /// - both `Some`, same tier and clock, either tiebreak unknown: the SAME
    ///   ordering seen with or without its tiebreak - a refresh, not an advance
    ///   (the stamp's same-ordering rule).
    /// - otherwise [`canonical_move_verdict`] decides.
    ///
    /// Never struct `==`: two orderings that differ only in a missing tiebreak
    /// are equal for this purpose.
    pub fn advances(&self, stored: Option<CanonicalOrdering>) -> bool {
        match stored {
            None => true,
            Some(stored) => {
                if self.same_clock(&stored) && (self.link.is_none() || stored.link.is_none()) {
                    return false;
                }
                canonical_move_verdict(Some(*self), Some(stored)).is_ok()
            }
        }
    }
}

/// `canonical_ordering` is the DHT election behind a CANONICAL answer (see
/// [`CanonicalOrdering`]). `None` means the caller's answer carries no election:
/// every non-canonical channel and legacy declaration paths that did not read
/// back their notarized link timestamp. It is consulted ONLY by
/// [`StampMode::HealCanonical`]; the other modes ignore it for the move decision
/// but still PERSIST it when present, so the column backfills.
///
/// `patch` gates a second, independent refusal (story 1.4a T-2): in
/// `LegacySignal` and `HealCanonical`, a MOVE of an already-declared row that
/// carries no patch at all (`patch.is_none()`) is declined as
/// `StampOutcome::SkippedStale` with reason `StaleReason::PointerAbsent`,
/// rather than crowning a new head while continuing to serve the previous
/// occupant's bytes under its name. `Declare` is exempt (the deliberate
/// authority channel); `GapFill` never reaches this check (it already refuses
/// every move). A declined move is dropped at the call site, not queued — it
/// converges via a different, pointer-bearing channel instead: the
/// event-driven head-adoption trigger's 1/2/4/8/15/30 s retry ladder (fast
/// path, `adopt_local` after T-1 `77cf2ba48`), with the projection-reconcile
/// sweep's 300 s cadence as backstop. Full design:
/// `genesis/a2o/reports/recovery/serving-edge-20260919/story-1.4a-design.md`.
///
/// Eight parameters, one over the clippy threshold. Deliberately NOT bundled
/// into a params struct: every call site names these arguments explicitly, and
/// the two that decide authority — `mode` and `canonical_ordering` — are exactly
/// the ones a reader must be able to see at the call site without following a
/// struct literal somewhere else. Hiding them behind a builder is how a heal
/// path quietly acquires `Declare` semantics. Same `#[allow]` the crate already
/// uses for `rea_commitment_service`, `economic_events`, and `api::mod`.
#[expect(
    clippy::too_many_arguments,
    reason = "Preserve the public stamp API for existing callers while the transaction uses HeadStamp"
)]
pub fn stamp_declared_head_mode(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    id: &str,
    head_action_hash: &str,
    declared_at: Option<i64>,
    patch: Option<ContentProjectionPatch>,
    mode: StampMode,
    canonical_ordering: Option<CanonicalOrdering>,
) -> Result<StampOutcome, StorageError> {
    stamp_declared_head_witnessed(
        conn,
        ctx,
        id,
        HeadStamp {
            head_action_hash,
            declared_at,
            patch,
            mode,
            canonical_ordering,
        },
        AnchorWitness::None,
    )
}

/// Who, if anyone, stands behind the action hash a stamp is about to write —
/// the one thing that decides whether the stamp may also record
/// `dht_anchor_state = live`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AnchorWitness {
    /// The stamp carries no liveness observation of its own (a courier's
    /// evidence, the legacy unordered signal arm, a declare route). It can
    /// never CLAIM a verdict; when it moves the anchor to a different hash it
    /// clears the standing one (which was about the previous action), and a
    /// same-hash stamp leaves the verdict alone.
    None,
    /// THIS node's own conductor resolved exactly this action hash as the id's
    /// canonical head, in the call that produced the stamp's arguments.
    OwnConductorCanonical,
}

/// [`stamp_declared_head_mode`] in [`StampMode::HealCanonical`], for a head
/// THIS node's own conductor just resolved as canonical — and, in the SAME
/// transaction, the liveness verdict that resolve is.
///
/// [`AnchorState::Live`] means "the local conductor resolved this id — the
/// anchor is backed" ([`classify_anchor_state`]: anchored + `Present`). A
/// canonical `resolve_content_head` answer naming `head_action_hash` is that
/// observation for exactly the hash the stamp writes into `dht_anchor_hash`,
/// so a `Stamped` or `Refreshed` outcome records it. Before this, only
/// [`upsert_with_anchor`] ever wrote `live`: a row a peer authored and this
/// node ADOPTED carried a conductor-confirmed anchor and still read
/// `unverified` forever (fleet 2026-10-05).
///
/// `Refreshed` is included on purpose: it is the own conductor answering with
/// the head the row already holds, which is what heals rows stamped before
/// this function existed the next time any own-conductor path revisits them.
/// A refusal (`SkippedStale`, `SkippedDeclared`, `NoRow`) writes nothing, the
/// verdict included — the row's anchor is then NOT the hash that was resolved.
///
/// The mode is fixed rather than a parameter: the liveness claim is only true
/// of a canonical answer, and a canonical answer from a heal path stamps
/// `HealCanonical` (rule `heal-fills-never-moves`). Callers holding a fallback
/// answer, or a head that arrived as peer input (a courier's record, a doc
/// hint, a gossiped declaration), MUST use [`stamp_declared_head_mode`], which
/// never claims `live` (and clears a verdict left over from a different hash).
///
/// The own cell's ORDERED `ContentHeadDeclared` arm counts as this witness —
/// not because the signal is own-cell, but because that arm re-resolves the
/// head through the own conductor and refuses unless the answer is canonical
/// and names the signalled action (`rea_projection::validate_ordered_content_head`).
/// The LEGACY unordered arm does not: it stamps the hash the signal carries
/// with no resolve, and "this cell declared X" is not "the conductor resolves
/// X as canonical". On the authoring node that arm re-stamps the hash
/// `upsert_with_anchor` already marked live, which is a same-hash stamp.
///
/// Contract tests: `own_conductor_canonical_stamp_marks_the_anchor_live`,
/// `a_stamp_without_the_own_conductor_witness_leaves_anchor_state_alone`,
/// `own_conductor_stamp_refused_as_stale_does_not_mark_live`.
pub fn stamp_own_conductor_canonical_head(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    id: &str,
    head_action_hash: &str,
    declared_at: Option<i64>,
    patch: Option<ContentProjectionPatch>,
    canonical_ordering: Option<CanonicalOrdering>,
) -> Result<StampOutcome, StorageError> {
    stamp_declared_head_witnessed(
        conn,
        ctx,
        id,
        HeadStamp {
            head_action_hash,
            declared_at,
            patch,
            mode: StampMode::HealCanonical,
            canonical_ordering,
        },
        AnchorWitness::OwnConductorCanonical,
    )
}

struct HeadStamp<'a> {
    head_action_hash: &'a str,
    declared_at: Option<i64>,
    patch: Option<ContentProjectionPatch>,
    mode: StampMode,
    canonical_ordering: Option<CanonicalOrdering>,
}

fn stamp_declared_head_witnessed(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    id: &str,
    stamp: HeadStamp<'_>,
    witness: AnchorWitness,
) -> Result<StampOutcome, StorageError> {
    let head_action_hash = stamp.head_action_hash;
    let carries_pointer = stamp.patch.as_ref().is_some_and(|p| p.blob_cid.is_some());
    let (outcome, widened, ordering_changed) = super::read_then_write_transaction(conn, |conn| {
        // The anchor BEFORE the stamp — read inside the transaction, so the
        // "did the hash change?" test below cannot race another writer.
        let prior_anchor: Option<String> = content::table
            .filter(content::h_app_id.eq(&ctx.h_app_id))
            .filter(content::id.eq(id))
            .select(content::dht_anchor_hash)
            .first::<Option<String>>(conn)
            .optional()
            .map_err(|e| StorageError::Internal(format!("Stamp anchor lookup: {e}")))?
            .flatten();
        let stamped = stamp_declared_head_mode_transaction(conn, ctx, id, stamp)?;
        let ordering_changed = stamped.0 == StampOutcome::Refreshed && stamped.2;
        if matches!(stamped.0, StampOutcome::Stamped | StampOutcome::Refreshed) {
            match witness {
                AnchorWitness::OwnConductorCanonical => {
                    mark_anchor_live_for_resolved_head(conn, ctx, id, head_action_hash)?;
                }
                // The liveness verdict is ABOUT an action hash. A stamp that
                // moves the anchor to a different hash without bringing its own
                // observation leaves a verdict about the PREVIOUS action
                // standing beside the new one — `live` for a hash nobody here
                // resolved (or `dead` for one nobody here judged). Clear it:
                // the honest state of an unjudged anchor is `unverified`, and
                // the anchor-verify pass re-earns `live` from the own conductor.
                // A SAME-hash stamp never clears: the verdict is still about
                // the anchor the row holds (the authoring node's
                // `upsert_with_anchor` → `ContentHeadDeclared` order relies on it).
                AnchorWitness::None if prior_anchor.as_deref() != Some(head_action_hash) => {
                    clear_anchor_verdict(conn, ctx, id)?;
                }
                AnchorWitness::None => {}
            }
        }
        Ok::<_, StorageError>((stamped.0, stamped.1, ordering_changed))
    })?;
    let moved =
        outcome == StampOutcome::Stamped || (outcome == StampOutcome::Refreshed && carries_pointer);
    if moved {
        bump_pointer_generation();
    }
    // Announce the move to everything outside this process that follows
    // content: the doorway's live tail (`content.updated`) and this row's sync
    // doc. Without it a head adopted by the trigger, courier or sweep stays
    // invisible to the doorway until a poll or a doorbell, and the visitor is
    // served the previous version's page. A widened reach (F19) is announced
    // too: the row's audience grew even when its head and pointer stayed put.
    // A same-head refresh that changed only the election's tier, clock or
    // tiebreak is announced too: the sync doc carries that ordering
    // (`headOrdering`), so the doc is no longer current even though the head
    // and pointer stayed put.
    if moved || widened || ordering_changed {
        crate::rea_projection::notify_content_touched(id);
    }
    Ok(outcome)
}

/// Bumped each time a stamp moves a declared head or rewrites a row's blob
/// pointer. In-process readers that cache pointers (the `/apps` resolver's
/// slug index) compare it against the generation they loaded at and reload
/// when it moved — so a head adopted by ANY channel (the adoption trigger, the
/// courier path, the sweep, the pointer audit) is served without each channel
/// having to know about the cache.
static POINTER_GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn pointer_generation() -> u64 {
    POINTER_GENERATION.load(std::sync::atomic::Ordering::Acquire)
}

pub fn bump_pointer_generation() {
    POINTER_GENERATION.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
}

fn stamp_declared_head_mode_transaction(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    id: &str,
    stamp: HeadStamp<'_>,
) -> Result<(StampOutcome, bool, bool), StorageError> {
    use diesel::dsl::sql;
    use diesel::sql_types::Text;

    let HeadStamp {
        head_action_hash,
        declared_at,
        patch,
        mode,
        canonical_ordering,
    } = stamp;
    let existing = content::table
        .filter(content::h_app_id.eq(&ctx.h_app_id))
        .filter(content::id.eq(id))
        .select((
            content::declared_head_action_hash,
            content::declared_head_at,
            content::canonical_declared_at,
            content::canonical_earned,
            content::canonical_link_hash,
            content::reach,
            content::blob_cid,
            content::metadata_json,
        ))
        .first::<(
            Option<String>,
            Option<i64>,
            Option<i64>,
            Option<i32>,
            Option<String>,
            String,
            Option<String>,
            Option<String>,
        )>(conn)
        .optional()
        .map_err(|e| StorageError::Internal(format!("Stamp declared head lookup: {e}")))?;

    let (
        declared,
        _stored_declared_at,
        stored_canonical_at,
        stored_canonical_earned,
        stored_canonical_link,
        stored_reach,
        stored_blob_cid,
        stored_metadata_json,
    ) = match existing {
        None => return Ok((StampOutcome::NoRow, false, false)),
        Some(row) => row,
    };

    // A slug a release channel owns takes its pointer from that channel's
    // vehicle alone (`crate::release_channel`). A head stamp — a heal, an
    // adoption, a legacy declare — may still record the head and every other
    // field it carries, but its pointer and length are dropped here, at the
    // one layer every stamp passes, rather than at each sweep that might
    // forget to ask. Alpha, 2026-10-07: the pointer-audit sweep put a
    // sixteen-day-old build back fifty seconds after the vehicle moved it.
    let patch = patch.map(|mut p| {
        if p.blob_cid.is_some() || p.content_size_bytes.is_some() {
            if let Some(channel) =
                crate::release_channel::binding_in_metadata(stored_metadata_json.as_deref())
            {
                tracing::debug!(
                    content_id = %id, head = %head_action_hash, channel = %channel,
                    "head stamp: the slug is bound to a release channel, which owns its \
                     serving pointer — the stamp's pointer and length are not applied"
                );
                p.blob_cid = None;
                p.content_size_bytes = None;
            }
        }
        p
    });

    // The stored election, reassembled. The columns are written together, so a
    // half-populated pair cannot occur; a defensive `zip` treats one as none.
    let stored_ordering = canonical_ordering_from_columns(
        stored_canonical_at,
        stored_canonical_earned,
        stored_canonical_link.as_deref(),
    );

    let moving_declared_row = matches!(
        declared.as_deref(),
        Some(current) if !current.is_empty() && current != head_action_hash
    );

    // The row already carries EXACTLY this head — the write below is a refresh
    // (patch fields + ordering backfill), not a convergence. Captured BEFORE the
    // update so the outcome can tell the caller which of the two happened.
    let same_declared_head = matches!(
        declared.as_deref(),
        Some(current) if current == head_action_hash
    );

    // A heal may not install a version whose own reach is narrower than the
    // reach under which SQL would serve it. Adoption deliberately does not
    // narrow (RC-4), so applying the patch would expose the new private bytes
    // under the old public grade. An unknown incoming word is equally unsafe
    // when the stored word is recognized: it cannot prove compatibility.
    if mode == StampMode::HealCanonical {
        if let Some(incoming_reach) = patch.as_ref().and_then(|p| p.reach.as_deref()) {
            use crate::epr_service::recognized_reach_level_index as level;
            let incompatible = match (level(&stored_reach), level(incoming_reach)) {
                (Some(stored), Some(incoming)) => incoming > stored,
                (Some(_), None) => true,
                _ => false,
            };
            if incompatible {
                crate::metrics::inc_projection_refused_stale(StaleReason::ReachNarrowing.label());
                return Ok((StampOutcome::SkippedStale, false, false));
            }
        }
    }

    match mode {
        StampMode::Declare => {}
        StampMode::LegacySignal => {
            if moving_declared_row && stored_ordering.is_some() {
                crate::metrics::inc_projection_refused_stale(StaleReason::StoredNull.label());
                return Ok((StampOutcome::SkippedStale, false, false));
            }
            // T-2 (story 1.4a): decline a MOVE that carries no patch at all — a
            // bare declaration with no content evidence behind it. THE RULE IS
            // PATCH-PRESENCE, NEVER `patch.blob_cid.is_some()`: 3 770 of 3 770
            // sampled corpus items carry no blob pointer and `blob_cid: None`
            // means "preserve the column" — a blob-keyed guard would freeze
            // head convergence for the whole corpus. See
            // `StaleReason::PointerAbsent`.
            if moving_declared_row && patch.is_none() {
                crate::metrics::inc_projection_refused_stale(StaleReason::PointerAbsent.label());
                return Ok((StampOutcome::SkippedStale, false, false));
            }
        }
        StampMode::GapFill => {
            if moving_declared_row {
                return Ok((StampOutcome::SkippedDeclared, false, false));
            }
        }
        StampMode::HealCanonical => {
            if moving_declared_row {
                // Monotonic move, arbitrated by the DHT's OWN election — tier,
                // then election presence, then the notarized link clock. See
                // `canonical_move_verdict`: this replays `select_canonical_winner`
                // rather than inventing an ordering, and it never widens
                // `Declare`. A refusal is counted by reason so the two very
                // different stuck states (no election anywhere vs. lost the
                // clock comparison) stop being indistinguishable.
                if let Err(reason) = canonical_move_verdict(canonical_ordering, stored_ordering) {
                    crate::metrics::inc_projection_refused_stale(reason.label());
                    return Ok((StampOutcome::SkippedStale, false, false));
                }
                // T-2 (story 1.4a): the ordering verdict just ALLOWED this move,
                // but a move that carries no patch at all is still declined —
                // same rule and same rationale as the LegacySignal arm above
                // (PATCH-PRESENCE, never `blob_cid.is_some()`).
                if patch.is_none() {
                    crate::metrics::inc_projection_refused_stale(
                        StaleReason::PointerAbsent.label(),
                    );
                    return Ok((StampOutcome::SkippedStale, false, false));
                }
            } else if same_declared_head {
                // A delayed signal for this SAME head must not downgrade the
                // row's stronger/newer election clock and thereby reopen a
                // rollback window. Equal ordering is an idempotent refresh;
                // a genuinely newer/tier-stronger election may advance the
                // bookkeeping. An unordered same-head legacy refresh keeps
                // the ordering already known.
                if let (Some(incoming), Some(stored)) = (canonical_ordering, stored_ordering) {
                    // Same tier and clock with the link known on only one
                    // side is the SAME election seen by a coordinator that did
                    // or did not report its tiebreak: a refresh (which fills
                    // the link in, or keeps it), not a contest.
                    let same_election = incoming.same_clock(&stored)
                        && (incoming.link.is_none() || stored.link.is_none());
                    if incoming != stored && !same_election {
                        if let Err(reason) = canonical_move_verdict(Some(incoming), Some(stored)) {
                            crate::metrics::inc_projection_refused_stale(reason.label());
                            return Ok((StampOutcome::SkippedStale, false, false));
                        }
                    }
                }
            }
        }
    }

    diesel::update(
        content::table
            .filter(content::h_app_id.eq(&ctx.h_app_id))
            .filter(content::id.eq(id)),
    )
    .set((
        content::declared_head_action_hash.eq(head_action_hash),
        content::dht_anchor_hash.eq(head_action_hash),
        content::updated_at.eq(sql::<Text>("CURRENT_TIMESTAMP")),
    ))
    .execute(conn)
    .map_err(|e| StorageError::Internal(format!("Stamp declared head failed: {}", e)))?;

    // Ordering bookkeeping: a stamp that carries the declaration's zome
    // Timestamp records it; a stamp that MOVES the head without one must NULL
    // the stored ordering (it belongs to the prior declaration — keeping it
    // would misorder every later monotonicity check). Same-head stamps
    // without a timestamp keep whatever ordering is already known.
    if let Some(incoming) = declared_at {
        diesel::update(
            content::table
                .filter(content::h_app_id.eq(&ctx.h_app_id))
                .filter(content::id.eq(id)),
        )
        .set(content::declared_head_at.eq(Some(incoming)))
        .execute(conn)
        .map_err(|e| StorageError::Internal(format!("Stamp declared_head_at failed: {e}")))?;
    } else if moving_declared_row {
        diesel::update(
            content::table
                .filter(content::h_app_id.eq(&ctx.h_app_id))
                .filter(content::id.eq(id)),
        )
        .set(content::declared_head_at.eq(None::<i64>))
        .execute(conn)
        .map_err(|e| StorageError::Internal(format!("Clear declared_head_at failed: {e}")))?;
    }

    // ELECTION bookkeeping — a stamp that CARRIES an election records it so the
    // row can later be compared clock-to-clock. An unordered HEAL/SIGNAL move
    // clears an election that belongs to the replaced declaration. An explicit
    // Declare instead preserves the last authenticated election as a floor:
    // the author may have just narrowed reach, and clearing the clock would let
    // an older earned election beat `None` and reopen it (F19). A newer election
    // can still win normally. Same-head stamps carrying nothing also keep what
    // is known (a refresh must not erase an election).
    let mut columns_changed = false;
    if let Some(incoming) = canonical_ordering {
        // A same-head refresh of the same election that happens to carry no
        // link (an older coordinator answering) keeps the tiebreak already
        // known rather than erasing it.
        let link = incoming.link.or_else(|| {
            stored_ordering
                .filter(|stored| same_declared_head && stored.same_clock(&incoming))
                .and_then(|stored| stored.link)
        });
        columns_changed = stored_ordering != Some(CanonicalOrdering { link, ..incoming });
        diesel::update(
            content::table
                .filter(content::h_app_id.eq(&ctx.h_app_id))
                .filter(content::id.eq(id)),
        )
        .set((
            content::canonical_declared_at.eq(Some(incoming.declared_at)),
            content::canonical_earned.eq(Some(i32::from(incoming.earned))),
            content::canonical_link_hash.eq(link.map(ElectionLink::to_b64)),
        ))
        .execute(conn)
        .map_err(|e| StorageError::Internal(format!("Stamp canonical ordering failed: {e}")))?;
    } else if moving_declared_row && mode != StampMode::Declare {
        diesel::update(
            content::table
                .filter(content::h_app_id.eq(&ctx.h_app_id))
                .filter(content::id.eq(id)),
        )
        .set((
            content::canonical_declared_at.eq(None::<i64>),
            content::canonical_earned.eq(None::<i32>),
            content::canonical_link_hash.eq(None::<String>),
        ))
        .execute(conn)
        .map_err(|e| StorageError::Internal(format!("Clear canonical ordering failed: {e}")))?;
    }

    // F19: adopting an EARNED head carries its verified reach — widen-only (see
    // `widen_to_adopted_earned_reach`) and only when that version carries its
    // OWN bytes. An empty/no-blob entry keeps the previous row's private body
    // (and a null blob keeps its old pointer), so opening it would disclose bytes
    // the adopted head did not carry. Before the patch fields, so ONLY authored
    // edges the patch re-states land at the widened reach. A staging or absent
    // election, every other mode (`GapFill` fallback, `LegacySignal`, `Declare`),
    // and a legacy version with no body/blob keep reach insert-only.
    let mut widened = false;
    let carries_complete_version = patch.as_ref().is_some_and(|p| {
        let carries_own_bytes = p
            .blob_cid
            .as_deref()
            .is_some_and(|cid| !cid.trim().is_empty())
            || p.content_body
                .as_ref()
                .and_then(|body| body.as_deref())
                .is_some_and(|body| !body.is_empty());
        let would_keep_old_blob = p.blob_cid.is_none()
            && stored_blob_cid
                .as_deref()
                .is_some_and(|cid| !cid.trim().is_empty());
        carries_own_bytes
            && !would_keep_old_blob
            && p.title.is_some()
            && p.description.is_some()
            && p.content_type.is_some()
            && p.content_format.is_some()
            && p.metadata_json.is_some()
            && p.tags.is_some()
    });
    if mode == StampMode::HealCanonical
        && canonical_ordering.is_some_and(|o| o.earned)
        && carries_complete_version
    {
        if let Some(reach) = patch.as_ref().and_then(|p| p.reach.as_deref()) {
            widened = widen_to_adopted_earned_reach(conn, ctx, id, reach)?;
        }
    }

    if let Some(patch) = patch {
        apply_content_patch_fields(conn, ctx, id, &patch)?;
    }

    // `columns_changed` rides back so the caller can announce a same-head
    // refresh that moved only the ordering, without re-reading the columns.
    if same_declared_head {
        Ok((StampOutcome::Refreshed, widened, columns_changed))
    } else {
        Ok((StampOutcome::Stamped, widened, columns_changed))
    }
}

/// What [`heal_election_columns`] did with a live election answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElectionColumnHeal {
    /// The row's election columns now record the live election.
    Healed,
    /// The row already records this election's tier (nothing to heal), or the
    /// ordering guard refused the write (a recorded EARNED tier is never
    /// lowered by an unearned answer for the same head).
    Unchanged,
    /// The row no longer carries the head the election was read against (it
    /// moved between the read and this write, or never held it). Nothing is
    /// written: moving heads is the canonical channels' job, not this one's.
    HeadMismatch,
    /// No local row for this id.
    NoRow,
}

/// Record a LIVE canonical election for the head a row ALREADY carries —
/// the election columns only (`canonical_declared_at`, `canonical_earned`,
/// `canonical_link_hash`), never `declared_head_action_hash`, the DHT anchor,
/// the body or `updated_at`.
///
/// Why this exists (F26): `stamp_declared_head_mode` records an election only
/// when the stamp carries one, so a peer that adopted a steward's head through
/// an unordered channel keeps `canonical_earned` at NULL/0 forever, and every
/// `/head` read on that peer reports `earned: false` for a head its own
/// conductor elects EARNED. The live `/head?election=live` read already holds
/// the conductor's answer; this lets it correct the projection in the same
/// request instead of lying on every later plain read.
///
/// Fills, never moves (C2): a compare-and-set on `expected_head` inside one
/// transaction — a row whose head moved since the read is left alone
/// ([`ElectionColumnHeal::HeadMismatch`]). The write only happens when the
/// recorded tier differs from the live one, or no election is recorded, AND
/// [`canonical_move_verdict`] admits the live election over the stored one — so
/// the ordering the heal plane obeys (contract test
/// `canonical_move_verdict_is_antisymmetric_and_total`) is the one this obeys:
/// an unearned answer never lowers a recorded earned tier. The three columns
/// are written together, which is the invariant
/// `canonical_ordering_from_columns` relies on.
pub fn heal_election_columns(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    id: &str,
    expected_head: &str,
    live: CanonicalOrdering,
) -> Result<ElectionColumnHeal, StorageError> {
    let outcome = crate::db::read_then_write_transaction(
        conn,
        |conn| -> Result<ElectionColumnHeal, StorageError> {
            let existing = content::table
                .filter(content::h_app_id.eq(&ctx.h_app_id))
                .filter(content::id.eq(id))
                .select((
                    content::declared_head_action_hash,
                    content::canonical_declared_at,
                    content::canonical_earned,
                    content::canonical_link_hash,
                ))
                .first::<(Option<String>, Option<i64>, Option<i32>, Option<String>)>(conn)
                .optional()
                .map_err(|e| StorageError::Internal(format!("Election heal lookup: {e}")))?;
            let Some((declared, stored_at, stored_earned, stored_link)) = existing else {
                return Ok(ElectionColumnHeal::NoRow);
            };
            if declared.as_deref() != Some(expected_head) {
                return Ok(ElectionColumnHeal::HeadMismatch);
            }
            // A recorded earned bit is never lowered, even on a (defensively
            // impossible) half-populated row the ordering reads as "no election".
            if stored_earned == Some(1) && !live.earned {
                return Ok(ElectionColumnHeal::Unchanged);
            }
            let stored =
                canonical_ordering_from_columns(stored_at, stored_earned, stored_link.as_deref());
            if stored.is_some_and(|stored| stored.earned == live.earned) {
                return Ok(ElectionColumnHeal::Unchanged);
            }
            if canonical_move_verdict(Some(live), stored).is_err() {
                return Ok(ElectionColumnHeal::Unchanged);
            }
            diesel::update(
                content::table
                    .filter(content::h_app_id.eq(&ctx.h_app_id))
                    .filter(content::id.eq(id))
                    .filter(content::declared_head_action_hash.eq(expected_head)),
            )
            .set((
                content::canonical_declared_at.eq(Some(live.declared_at)),
                content::canonical_earned.eq(Some(i32::from(live.earned))),
                content::canonical_link_hash.eq(live.link.map(ElectionLink::to_b64)),
            ))
            .execute(conn)
            .map_err(|e| StorageError::Internal(format!("Election heal write: {e}")))?;
            Ok(ElectionColumnHeal::Healed)
        },
    )?;
    // The sync doc carries this ordering (`headOrdering`); a healed row's doc is
    // stale until it is reprojected. Announced AFTER the transaction returns,
    // never inside the closure (the listener reads the row).
    if outcome == ElectionColumnHeal::Healed {
        crate::rea_projection::notify_content_touched(id);
    }
    Ok(outcome)
}

// ============================================================================
// Stats
// ============================================================================

/// Which of `ids` exist in the local content projection (acquisition presence diff).
///
/// Returns a HashSet of ids that are already present locally. Used by
/// `run_acquisition_reconcile` to diff the pin's desired set against what the
/// node already holds, so only genuine gaps are enqueued for fetch.
///
/// NOTE: callers must keep ids.len() under SQLITE_MAX_VARIABLE_NUMBER (~999 on
/// older SQLite); chunk the query if cluster-pin closures bring large id sets.
pub fn content_ids_present(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    ids: &[String],
) -> QueryResult<std::collections::HashSet<String>> {
    let mut found = std::collections::HashSet::new();
    // Chunked: one `IN (…)` per PRESENCE_CHUNK ids, so no caller's list can
    // reach SQLite's bound-variable limit.
    for chunk in ids.chunks(PRESENCE_CHUNK) {
        let present: Vec<String> = content::table
            .filter(content::h_app_id.eq(&ctx.h_app_id))
            .filter(content::id.eq_any(chunk))
            .select(content::id)
            .load(conn)?;
        found.extend(present);
    }
    Ok(found)
}

/// Most ids [`content_ids_present`] puts in one `IN (…)` list — far under
/// SQLite's bound-variable limit (32766 on current builds, 999 on old ones).
const PRESENCE_CHUNK: usize = 500;

/// Ids of HALF rows — a row naming no `blob_cid` (its doc may already carry one a
/// peer converged) — in id order after `after`, at most `limit`. The level-triggered
/// heal sweep (`sync::projector::heal_half_rows_from_docs`) pages through these
/// with a keyset cursor so a corpus-sized set is visited round-robin, a bounded
/// slice per tick, and the tail is never starved by the head.
///
/// bounded-work: one indexed range scan, `limit` rows.
pub fn list_half_blob_row_ids(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    after: Option<&str>,
    limit: i64,
) -> QueryResult<Vec<String>> {
    let mut q = content::table
        .filter(content::h_app_id.eq(&ctx.h_app_id))
        .filter(content::blob_cid.is_null())
        .into_boxed();
    if let Some(after) = after {
        q = q.filter(content::id.gt(after));
    }
    q.order(content::id.asc())
        .limit(limit.max(1))
        .select(content::id)
        .load(conn)
}

/// Which of `ids` exist locally AND carry the given `reach` (provide-loop gate).
///
/// The provide reconciler must only offer to the commons what is GENUINELY
/// commons-reach: a non-commons locally-present item must NOT mint a spurious
/// `replicates-commons` commitment. `content_ids_present` answers "do I hold
/// it?"; this answers "do I hold it AND is it commons?" — the desired-set gate.
///
/// NOTE: same SQLITE_MAX_VARIABLE_NUMBER caveat as [`content_ids_present`] —
/// chunk large id sets.
pub fn content_ids_with_reach(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    ids: &[String],
    reach: &str,
) -> QueryResult<std::collections::HashSet<String>> {
    if ids.is_empty() {
        return Ok(Default::default());
    }
    let found: Vec<String> = content::table
        .filter(content::h_app_id.eq(&ctx.h_app_id))
        .filter(content::id.eq_any(ids))
        .filter(content::reach.eq(reach))
        .select(content::id)
        .load(conn)?;
    Ok(found.into_iter().collect())
}

/// For each of `ids` that exists locally, return `(id, reach)` — the content's
/// own declared reach.
///
/// The reach-general provide-eligibility path needs per-content reach (NOT a
/// single fixed reach filter): a node may provide a household-reach record
/// only if it has embodied responsibility for that scope, and commons is the
/// only openly-providable reach. The caller builds the topic
/// `elohim/<pillar>/<reach>[/<collective>]` from each pair and runs
/// `classify_pre_authorization`. The pillar is supplied caller-side (there is
/// no `pillar` column on `content`); Stage-1 classification ignores everything
/// past the reach segment, so caller-side pillar derivation is sufficient and
/// the seam tightens with the graph walk in Stage 2/3.
///
/// NOTE: same SQLITE_MAX_VARIABLE_NUMBER caveat as [`content_ids_present`] —
/// chunk large id sets.
pub fn content_reaches_for_ids(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    ids: &[String],
) -> QueryResult<Vec<(String, String)>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    content::table
        .filter(content::h_app_id.eq(&ctx.h_app_id))
        .filter(content::id.eq_any(ids))
        .select((content::id, content::reach))
        .load(conn)
}

/// `(id, reach, content_type)` for the subset of `ids` that are locally
/// present AND carry a NON-NULL `dht_anchor_hash` — the GHOST-ANCHOR
/// candidate query.
///
/// A row in this set claims notarized provenance in SQL. When this node's OWN
/// conductor cannot resolve the same id (`resolve_content_head` → `Ok(None)`),
/// the claim is a ghost: the anchor string outlived the conductor incarnation
/// that authored it (a DHT reset / reinstall / re-key wipes conductor state
/// while the SQLite projection persists on its PVC). The row then sits in a
/// blind spot: `reanchor_backfill`'s witness sweep only selects
/// `dht_anchor_hash IS NULL`, so an anchored-but-unwitnessed row is never a
/// candidate and can never green — while every canonical-head declaration
/// against it is refused by the zome (`no content found for id`, because
/// `gather_content_chain`'s `IdToContent` link does not exist locally either).
///
/// `content_type` rides along (widened alongside `reach`) so the caller can
/// apply the same non-canonical-vocabulary skip guard content_type gets in
/// [`list_unanchored_content_ids`] — a row whose `content_type` the conductor's
/// `validate()` would reject is not re-authorable either.
///
/// Deliberately a FOCUSED query, not a filter bolted onto
/// [`content_reaches_for_ids`]: the anchored predicate is the whole point of
/// this candidate class, and conflating the two would let a NULL-anchor row
/// (which the witness sweep already owns) enter the ghost path twice.
///
/// NOTE: same SQLITE_MAX_VARIABLE_NUMBER caveat as [`content_ids_present`] —
/// chunk large id sets.
pub fn anchored_content_reaches_for_ids(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    ids: &[String],
) -> QueryResult<Vec<(String, String, String)>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    content::table
        .filter(content::h_app_id.eq(&ctx.h_app_id))
        .filter(content::id.eq_any(ids))
        .filter(content::dht_anchor_hash.is_not_null())
        .select((content::id, content::reach, content::content_type))
        .load(conn)
}

/// Reach tiers admitted into a CROSS-PEER content inventory — the broadcast
/// family only.
///
/// This is the SAME rule as `crate::sync::projector::reach_is_distribution_safe`
/// (`community` | `public` | `commons`): the content-anchor inventory advertised
/// over `/elohim/view-federation/1.0.0` is a cross-peer surface, so a scoped-tier
/// row (`private`/`self`/`intimate`/`trusted`/`familiar`) — or any UNKNOWN reach
/// value — must NEVER leak into it. The three literals are duplicated here rather
/// than imported from `sync::projector` deliberately: `db::content_diesel` is a
/// leaf persistence module and taking a dependency UP on the `sync` layer would
/// invert the module graph (a module-layer smell). The rule's canonical home is
/// `reach_is_distribution_safe`; this co-located mirror is guarded by the
/// `content_anchor_inventory_excludes_scoped_reach` test below.
const DISTRIBUTION_SAFE_REACH: [&str; 3] = ["community", "public", "commons"];

/// True when `reach` may cross a peer boundary.
///
/// The Rust-side twin of the `reach.eq_any(DISTRIBUTION_SAFE_REACH)` SQL filter
/// in [`list_content_anchor_inventory`], for cross-peer surfaces that resolve a
/// row by id rather than by query — currently the `ContentHeadRecord`
/// view-federation responder, which serves an action hash plus full serialized
/// DHT `Record` bytes and so carries exactly the same obligation.
///
/// Deliberately reads the SAME constant rather than restating the tiers: two
/// copies of a reach whitelist is precisely how a scoped tier eventually leaks
/// out of one of them.
pub fn is_distribution_safe_reach(reach: &str) -> bool {
    DISTRIBUTION_SAFE_REACH.contains(&reach)
}

/// `(id, dht_anchor_hash)` pairs for the CROSS-PEER content-anchor inventory
/// (notary-authority Leg 4 — the cross-peer reconcile arm).
///
/// Returns only rows that are BOTH:
/// - **anchored** (`dht_anchor_hash IS NOT NULL`) — an un-anchored bulk-seed row
///   carries no notary provenance to advertise; and
/// - **distribution-safe reach** (`community`/`public`/`commons`, per
///   [`DISTRIBUTION_SAFE_REACH`]) — scoped tiers must never enter a cross-peer
///   surface. This reach filter is a REQUIREMENT, not an optimization.
///
/// Ordered by `updated_at` DESCENDING, with `id` ascending as a deterministic
/// tiebreak; capped at `cap` (LIMIT). The ordering makes truncation — whether by
/// this `cap`, by the projection-inventory entry cap, or by the responder's
/// byte-budget trim — surface the **reconcile hot set first**: the
/// most-recently-updated anchors are the ones a peer is most likely still
/// missing. Precisely: a stamped (updated) row is exactly the row that just
/// LEFT the requester's gap set after a prior heal, so the advertised tail is
/// only ever needed for rows the requester still lacks — the stable tail
/// converges over later sweeps once its rows stop being gaps. (`updated_at` is
/// bumped by every anchor/HEAD stamp — see `upsert_with_anchor` /
/// `stamp_declared_head` — so "recently updated" tracks "recently (re)anchored".)
///
/// **Discovery-only (the notary invariant).** A peer consuming this inventory
/// learns WHICH content ids have a DHT anchor somewhere; the anchor VALUE it
/// writes into its own projection comes EXCLUSIVELY from its OWN conductor
/// (`content_store::resolve_content_head`), never from the advertised pair. Peer
/// bytes are never laundered into notary provenance — the same P1 discipline as
/// `rea_commitments::inventory_for_reconcile`. The `declared_head_*` columns
/// this now also carries are subject to the SAME rule with no exception: they
/// are a HINT that a peer HAS a declaration, which triggers a verified
/// conductor-side declare — never a value stamped into a row.
pub fn list_content_anchor_inventory(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    offset: i64,
    cap: i64,
) -> Result<(Vec<ContentAnchorInventoryRow>, i64), StorageError> {
    list_content_anchor_inventory_scoped(conn, ctx, offset, cap, false)
}

/// [`list_content_anchor_inventory`] with an optional scope narrowing, on the SAME
/// query. `exclude_attestations` drops rows whose `content_type` starts with
/// [`ATTESTATION_KIND_PREFIX`] from both the count and the page (so a caller's
/// offset arithmetic stays honest): attestations are immutable Creates that carry
/// no election, so a head-ordering hint pass has nothing to say about them. The
/// served inventory (`false`) is unchanged.
pub fn list_content_anchor_inventory_scoped(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    offset: i64,
    cap: i64,
    exclude_attestations: bool,
) -> Result<(Vec<ContentAnchorInventoryRow>, i64), StorageError> {
    let attestation_like = format!("{ATTESTATION_KIND_PREFIX}%");
    // Honest total: the TRUE count of anchored + distribution-safe rows (the same
    // predicates the page query below filters on), NOT the served page length.
    // A responder that reports served-count as total makes truncation invisible on
    // the wire — the requester cannot tell a full window from the whole corpus, so
    // the cold tail past the cap stays permanently undiscovered.
    let mut total_query = content::table
        .filter(content::h_app_id.eq(&ctx.h_app_id))
        .filter(content::dht_anchor_hash.is_not_null())
        .filter(content::reach.eq_any(DISTRIBUTION_SAFE_REACH))
        .into_boxed();
    if exclude_attestations {
        total_query = total_query.filter(content::content_type.not_like(attestation_like.clone()));
    }
    let total: i64 = total_query.count().get_result(conn).map_err(|e| {
        StorageError::Internal(format!("content anchor inventory count failed: {e}"))
    })?;

    type InventoryTuple = (
        String,
        Option<String>,
        Option<String>,
        Option<i64>,
        Option<i64>,
        Option<i32>,
        Option<String>,
    );
    let mut page_query = content::table
        .filter(content::h_app_id.eq(&ctx.h_app_id))
        .filter(content::dht_anchor_hash.is_not_null())
        .filter(content::reach.eq_any(DISTRIBUTION_SAFE_REACH))
        .into_boxed();
    if exclude_attestations {
        page_query = page_query.filter(content::content_type.not_like(attestation_like));
    }
    let rows: Vec<InventoryTuple> = page_query
        .order((content::updated_at.desc(), content::id.asc()))
        .offset(offset.max(0))
        .limit(cap)
        .select((
            content::id,
            content::dht_anchor_hash,
            content::declared_head_action_hash,
            content::declared_head_at,
            content::canonical_declared_at,
            content::canonical_earned,
            content::canonical_link_hash,
        ))
        .load(conn)
        .map_err(|e| {
            StorageError::Internal(format!("content anchor inventory load failed: {e}"))
        })?;

    // `IS NOT NULL` guarantees `Some`; `filter_map` discards defensively rather
    // than unwrap. An empty-string anchor (`""`, distinct from NULL) is admitted
    // as-is — the consumer's diff treats an empty peer anchor as non-divergence.
    let entries = rows
        .into_iter()
        .filter_map(
            |(id, anchor, declared_head, declared_at, canon_at, canon_earned, canon_link)| {
                anchor.map(|dht_anchor_hash| ContentAnchorInventoryRow {
                    id,
                    dht_anchor_hash,
                    // An empty-string declaration is a corrupt write, not a
                    // declaration — never advertise one as a hint.
                    declared_head_action_hash: declared_head.filter(|h| !h.trim().is_empty()),
                    declared_head_at: declared_at,
                    canonical_ordering: canonical_ordering_from_columns(
                        canon_at,
                        canon_earned,
                        canon_link.as_deref(),
                    ),
                })
            },
        )
        .collect();
    Ok((entries, total))
}

/// The projection facts ONE content id contributes to a trust-pricing decision
/// (Q7, `trust::adoption_pricing`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentHeadPricingRow {
    pub id: String,
    /// Raw reach string — parsed by
    /// `services::floor_protections::content_head_floor_class`, never here. An
    /// unparseable value must reach the classifier so it can decline to price
    /// the id; swallowing it in this layer would fail OPEN.
    pub reach: String,
    /// The row's current declaration. `None` (undeclared) is the ONLY state in
    /// which a peer-advertised head can be adopted directly — see
    /// `head_adoption::decide_head_action`'s `AdoptPeer` corner.
    pub declared_head_action_hash: Option<String>,
}

/// Batch-read the pricing inputs for a sweep's adopt slice — ONE local SQL
/// read for the whole slice, ZERO conductor or peer round-trips.
///
/// This is deliberately a batch, not a per-id helper: the pricing decision
/// exists to REMOVE round-trips, so buying one query per candidate to decide
/// whether to skip one RPC per candidate would be self-defeating.
///
/// Ids absent from the result (no row for this `h_app_id`) are absent from the
/// returned vec — the caller must treat an absent id as UNPRICEABLE (full
/// verification), never as "no floor applies."
///
/// Chunked at 500 bound parameters, comfortably under SQLite's 999 default
/// `SQLITE_MAX_VARIABLE_NUMBER`; the caller's slice is capped at
/// `WITNESS_MAX_PER_TICK` (200) today, so this is defensive rather than load-
/// bearing — but a future cap raise must not turn into a runtime bind error.
pub fn content_head_pricing_inputs(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    ids: &[String],
) -> Result<Vec<ContentHeadPricingRow>, StorageError> {
    const CHUNK: usize = 500;
    let mut out = Vec::with_capacity(ids.len());
    for chunk in ids.chunks(CHUNK) {
        let rows: Vec<(String, String, Option<String>)> = content::table
            .filter(content::h_app_id.eq(&ctx.h_app_id))
            .filter(content::id.eq_any(chunk))
            .select((
                content::id,
                content::reach,
                content::declared_head_action_hash,
            ))
            .load(conn)
            .map_err(|e| {
                StorageError::Internal(format!("content head pricing inputs load failed: {e}"))
            })?;
        out.extend(rows.into_iter().map(|(id, reach, declared)| {
            ContentHeadPricingRow {
                id,
                reach,
                // An empty-string declaration is a corrupt write, not a
                // declaration — the same normalization
                // `list_content_anchor_inventory` applies to the advertised
                // hint, so the two sides of the AdoptPeer corner agree.
                declared_head_action_hash: declared.filter(|h| !h.trim().is_empty()),
            }
        }));
    }
    Ok(out)
}

/// Head-plane corpus digest (T4, head-plane trust-gradient program plan §3
/// L2): a stable fingerprint of every anchored, distribution-safe content
/// row's `(id, dhtAnchorHash)` pair — the SAME relation
/// [`list_content_anchor_inventory`] serves, unpaginated and hashed instead of
/// paged.
///
/// Reuses [`DISTRIBUTION_SAFE_REACH`] — never restates the reach tiers; a
/// second copy is exactly how a scoped tier eventually leaks into a
/// cross-peer digest. Hashed via the SAME fold
/// [`crate::p2p::reconcile_rails::digest_of_entry_lines`] the sync-round
/// corpus digest (`p2p::sync_round::corpus_digest`) uses, so two independent
/// corpora (the DocStore-backed sync round vs. this SQL content table) share
/// one sort+hash implementation rather than two that could silently drift
/// apart.
///
/// **Derived on demand, never stored.** Sub-ms over ~3.5k rows (the 2026-08-08
/// evidence pass), so there is no dirty-flag or cache to invalidate — a
/// staleness bug in a cache would be strictly worse than the query cost it
/// would save. If profiling ever proves otherwise, the cache key MUST be
/// `(count(*), max(updated_at))` over this same relation, never a dirty flag.
///
/// This is the L2 join key: a peer whose OWN `head_corpus_digest` equals the
/// digest another peer advertises (on `ViewFederationRequest.head_corpus_digest`,
/// or inside a signed `HeadSetSnapshot`) is already in sync with that peer's
/// head plane at zero verification cost — see `trust::snapshot::HeadSetSnapshot`.
fn load_head_corpus_rows(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
) -> Result<Vec<(String, Option<String>)>, StorageError> {
    content::table
        .filter(content::h_app_id.eq(&ctx.h_app_id))
        .filter(content::reach.eq_any(DISTRIBUTION_SAFE_REACH))
        .select((content::id, content::dht_anchor_hash))
        .load(conn)
        .map_err(|e| StorageError::Internal(format!("head corpus digest load failed: {e}")))
}

/// Whether the distribution-safe head corpus is stable enough to advertise as
/// a cross-peer equality shortcut.
///
/// `Amber` is derived from the presence of distribution-safe rows that the DHT
/// has not witnessed yet (`dht_anchor_hash IS NULL`). During a bulk-seed witness
/// sweep that set shrinks on every tick, so hashing only the anchored subset
/// would produce a sequence of technically-correct but predictably mismatching
/// digests. Callers must abstain until the relation is `Ready`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeadCorpusDigestReadiness {
    /// At least one cross-peer-visible row is still awaiting DHT witness.
    Amber { pending: usize },
    /// Every cross-peer-visible row is witnessed; the digest names the whole
    /// stable relation at this database snapshot.
    Ready { digest: String, total: usize },
}

/// Read digest eligibility and, when eligible, the digest itself from ONE SQL
/// snapshot. A count query followed by a digest query would leave a race where
/// a newly inserted amber row could arrive between the two and turn a partial
/// relation into an advertised "whole corpus" fingerprint.
pub fn head_corpus_digest_readiness(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
) -> Result<HeadCorpusDigestReadiness, StorageError> {
    let rows = load_head_corpus_rows(conn, ctx)?;
    let pending = rows.iter().filter(|(_, anchor)| anchor.is_none()).count();
    if pending > 0 {
        return Ok(HeadCorpusDigestReadiness::Amber { pending });
    }

    let total = rows.len();
    let entries = rows
        .into_iter()
        .filter_map(|(id, anchor)| anchor.map(|a| format!("{id}={a}")))
        .collect();
    Ok(HeadCorpusDigestReadiness::Ready {
        digest: crate::p2p::reconcile_rails::digest_of_entry_lines(entries),
        total,
    })
}

pub fn head_corpus_digest(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
) -> Result<String, StorageError> {
    let rows = load_head_corpus_rows(conn, ctx)?;

    // The raw digest remains useful for diagnostics and snapshot verification
    // during the amber window. Cross-peer requesters MUST use
    // `head_corpus_digest_readiness` and abstain while it reports Amber.
    let entries: Vec<String> = rows
        .into_iter()
        .filter_map(|(id, anchor)| anchor.map(|a| format!("{id}={a}")))
        .collect();
    Ok(crate::p2p::reconcile_rails::digest_of_entry_lines(entries))
}

/// Get content count for an app
pub fn content_count(conn: &mut SqliteConnection, ctx: &AppContext) -> Result<i64, StorageError> {
    content::table
        .filter(content::h_app_id.eq(&ctx.h_app_id))
        .count()
        .get_result(conn)
        .map_err(|e| StorageError::Internal(format!("Count query failed: {}", e)))
}

/// Count content matching a query (respects filters, ignores limit/offset).
/// Used for pagination total counts.
///
/// `min_trust`: see [`list_content`]. External paginators MUST pass
/// `MinTrust::Amber` so totals stay consistent with the gated row set.
pub fn count_content(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    query: &ContentQuery,
    min_trust: MinTrust,
) -> Result<i64, StorageError> {
    let search_pattern = query.search.as_ref().map(|s| format!("%{}%", s));

    let mut base_query = content::table
        .filter(content::h_app_id.eq(&ctx.h_app_id))
        .into_boxed();

    if let Some(ref ct) = query.content_type {
        base_query = base_query.filter(content::content_type.eq(ct));
    }
    if let Some(ref cf) = query.content_format {
        base_query = base_query.filter(content::content_format.eq(cf));
    }
    if let Some(ref pattern) = search_pattern {
        base_query = base_query.filter(
            content::title
                .like(pattern)
                .or(content::description.like(pattern)),
        );
    }
    if let Some(ref reach) = query.reach {
        base_query = base_query.filter(content::reach.eq(reach));
    }

    // Trust gate: mirrors list_content. External paginators must pass
    // `MinTrust::Amber` so totals stay consistent with the filtered row set.
    base_query = apply_min_trust(base_query, min_trust);

    base_query
        .count()
        .get_result(conn)
        .map_err(|e| StorageError::Internal(format!("Count query failed: {}", e)))
}

/// Get unique tag count for an app
pub fn tag_count(conn: &mut SqliteConnection, ctx: &AppContext) -> Result<i64, StorageError> {
    content_tags::table
        .filter(content_tags::h_app_id.eq(&ctx.h_app_id))
        .select(diesel::dsl::count(content_tags::tag).aggregate_distinct())
        .first(conn)
        .map_err(|e| StorageError::Internal(format!("Count query failed: {}", e)))
}

/// Drain-loop query: return IDs of content rows that have not yet been
/// published to the libp2p Kad DHT. Scoped by app context. Internal use
/// only — does not apply the provenance gate (the drain loop IS the thing
/// that produces provenance). A non-positive limit returns an empty vec.
pub fn list_unpublished_content_ids(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    limit: i64,
) -> Result<Vec<String>, StorageError> {
    if limit <= 0 {
        return Ok(Vec::new());
    }
    content::table
        .filter(content::h_app_id.eq(&ctx.h_app_id))
        .filter(content::p2p_published_at.is_null())
        .select(content::id)
        .order((content::created_at.asc(), content::id.asc()))
        .limit(limit)
        .load::<String>(conn)
        .map_err(|e| StorageError::Internal(format!("list_unpublished_content_ids failed: {}", e)))
}

/// Re-anchor backfill query: return IDs of content rows that were never
/// DHT-authored (`dht_anchor_hash IS NULL`). These are the rows a cold-conductor
/// seed left provenance-only: the seeder's reach-stamp PATCH routed through the
/// conductor while its cells were `CellDisabled`, so the entry never landed in
/// the DHT and reach was never notarized → no `content:<reach>` provide rows →
/// the resilience card stays dark.
///
/// The re-anchor backfill re-authors each of these via the conductor's
/// `create_content` (the same null-anchor path `update_via_conductor` uses),
/// which on `ContentCommitted` projection stamps `dht_anchor_hash`. Internal
/// use only — does NOT apply the provenance read gate (this query IS part of
/// the machinery that produces provenance). A non-positive limit returns empty.
///
/// `created_at` ascending so the oldest un-anchored rows heal first and the
/// ordering is stable across sweeps (restart-safe, idempotent: an id that
/// gained an anchor on a prior sweep is no longer a candidate).
/// Returns `(id, reach, content_type)` for each NULL-anchor row so the
/// re-anchor sweep can skip rows whose stored reach OR content_type is
/// non-canonical (the conductor's `Content::validate()` would reject either
/// on every sweep — see `generated_enums::ALL_CONTENT_TYPES` and the
/// `attestation:`/`governance-action:` prefix exception). Only the
/// reanchor_backfill service calls this.
pub fn list_unanchored_content_ids(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    limit: i64,
) -> Result<Vec<(String, String, String)>, StorageError> {
    if limit <= 0 {
        return Ok(Vec::new());
    }
    content::table
        .filter(content::h_app_id.eq(&ctx.h_app_id))
        .filter(content::dht_anchor_hash.is_null())
        .filter(content::content_type.not_like(format!("{ATTESTATION_KIND_PREFIX}%")))
        // Receiver guard: only rows this peer holds local authoring authority
        // for. A row that arrived from a peer is the author's to root; the
        // sweep that re-authors it would make THIS peer the DHT root author
        // (the 2026-10-17 household defect). Filtered in SQL, not after the
        // LIMIT, so a standing received population can never starve the
        // budget this peer's own rows need.
        .filter(
            content::id.eq_any(
                content_local_authorship::table
                    .filter(content_local_authorship::h_app_id.eq(&ctx.h_app_id))
                    .select(content_local_authorship::content_id),
            ),
        )
        .select((content::id, content::reach, content::content_type))
        .order((content::created_at.asc(), content::id.asc()))
        .limit(limit)
        .load::<(String, String, String)>(conn)
        .map_err(|e| StorageError::Internal(format!("list_unanchored_content_ids failed: {}", e)))
}

/// Ids of locally-present content rows that carry a DHT anchor — REACH-AGNOSTIC.
///
/// The deliberately UNFILTERED twin of [`list_content_anchor_inventory`]'s id
/// set, and LOCAL-ONLY: this never becomes a cross-peer surface (the advertised
/// inventory keeps its [`DISTRIBUTION_SAFE_REACH`] filter, which is a
/// requirement, not an optimization).
///
/// It exists so the cross-peer gap classifier can ask its two questions
/// SEPARATELY — "is this row anchored at all?" (this query) and "may it cross a
/// peer boundary?" (the reach filter). Collapsing them is what froze alpha:
/// probing presence reach-agnostically while probing anchoredness through the
/// distribution-safe map classifies every anchored-but-scoped row as an
/// un-anchored gap. That gap is unhealable by construction — heal stamps
/// anchors and never widens reach — so the population is permanent and
/// self-renewing. See `projection_reconcile::ContentGap::ReachScoped`.
pub fn anchored_content_ids_any_reach(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
) -> Result<std::collections::HashSet<String>, StorageError> {
    let ids: Vec<String> = content::table
        .filter(content::h_app_id.eq(&ctx.h_app_id))
        .filter(content::dht_anchor_hash.is_not_null())
        .select(content::id)
        .load(conn)
        .map_err(|e| {
            StorageError::Internal(format!("anchored_content_ids_any_reach failed: {e}"))
        })?;
    Ok(ids.into_iter().collect())
}

/// Count content rows that were never DHT-authored (`dht_anchor_hash IS NULL`),
/// scoped by app context. The re-anchor backfill uses this to report the
/// remaining `pending` count on `/p2p/status` after a bounded sweep.
pub fn count_unanchored_content(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
) -> Result<i64, StorageError> {
    content::table
        .filter(content::h_app_id.eq(&ctx.h_app_id))
        .filter(content::dht_anchor_hash.is_null())
        .count()
        .get_result(conn)
        .map_err(|e| StorageError::Internal(format!("count_unanchored_content failed: {}", e)))
}

// ============================================================================
// Local authoring authority (receiver guard)
// ============================================================================

/// How a row came to be locally authored — the `authored_via` column of
/// `content_local_authorship`. Diagnostic only; every value grants the same
/// authority.
pub const AUTHORED_VIA_LOCAL_CREATE: &str = "local-create";
/// See [`AUTHORED_VIA_LOCAL_CREATE`].
pub const AUTHORED_VIA_LOCAL_BULK: &str = "local-bulk";
/// See [`AUTHORED_VIA_LOCAL_CREATE`].
pub const AUTHORED_VIA_OWN_COMMIT: &str = "own-commit";

/// Record that THIS peer authored `ids` (idempotent; the first mark's
/// `authored_via` stands). Called only by local write paths — never by a path
/// that stores a row received from a peer. Returns rows newly marked.
pub fn mark_locally_authored(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    ids: &[String],
    authored_via: &str,
) -> Result<usize, StorageError> {
    let now = chrono::Utc::now().to_rfc3339();
    let mut marked = 0;
    for id in ids {
        marked += diesel::insert_or_ignore_into(content_local_authorship::table)
            .values((
                content_local_authorship::h_app_id.eq(&ctx.h_app_id),
                content_local_authorship::content_id.eq(id),
                content_local_authorship::authored_via.eq(authored_via),
                content_local_authorship::marked_at.eq(&now),
            ))
            .execute(conn)
            .map_err(|e| StorageError::Internal(format!("mark_locally_authored failed: {e}")))?;
    }
    Ok(marked)
}

/// Drop the local-authorship mark for a deleted row, so a later arrival of the
/// same id from a peer does not inherit this peer's old authority.
pub fn clear_locally_authored(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    id: &str,
) -> Result<(), StorageError> {
    diesel::delete(
        content_local_authorship::table
            .filter(content_local_authorship::h_app_id.eq(&ctx.h_app_id))
            .filter(content_local_authorship::content_id.eq(id)),
    )
    .execute(conn)
    .map(|_| ())
    .map_err(|e| StorageError::Internal(format!("clear_locally_authored failed: {e}")))
}

/// The subset of `ids` this peer holds local authoring authority for.
pub fn locally_authored_ids(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    ids: &[String],
) -> Result<std::collections::HashSet<String>, StorageError> {
    let mut found = std::collections::HashSet::new();
    for chunk in ids.chunks(500) {
        let rows: Vec<String> = content_local_authorship::table
            .filter(content_local_authorship::h_app_id.eq(&ctx.h_app_id))
            .filter(content_local_authorship::content_id.eq_any(chunk))
            .select(content_local_authorship::content_id)
            .load(conn)
            .map_err(|e| StorageError::Internal(format!("locally_authored_ids failed: {e}")))?;
        found.extend(rows);
    }
    Ok(found)
}

/// True when this peer holds local authoring authority for `id`.
pub fn is_locally_authored(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    id: &str,
) -> Result<bool, StorageError> {
    Ok(locally_authored_ids(conn, ctx, &[id.to_string()])?.contains(id))
}

/// NULL-anchor rows the re-anchor sweep HOLDS because this peer is not their
/// author: they wait for the author's root to be adopted. Counted so the hold
/// is legible on the sweep's log line and metric; they stay in
/// [`count_unanchored_content`]'s `remaining` (they are not healed).
pub fn count_unanchored_not_locally_authored(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
) -> Result<i64, StorageError> {
    content::table
        .filter(content::h_app_id.eq(&ctx.h_app_id))
        .filter(content::dht_anchor_hash.is_null())
        .filter(
            content::id.ne_all(
                content_local_authorship::table
                    .filter(content_local_authorship::h_app_id.eq(&ctx.h_app_id))
                    .select(content_local_authorship::content_id),
            ),
        )
        .count()
        .get_result(conn)
        .map_err(|e| {
            StorageError::Internal(format!("count_unanchored_not_locally_authored failed: {e}"))
        })
}

/// DEAD-anchor rows this peer did not author — the dead-arm twin of
/// [`count_unanchored_not_locally_authored`]. [`list_dead_anchor_content_ids`]
/// never selects them (the receiver guard), yet [`count_dead_anchor_content`]
/// counts them, so without this count they sat in the re-anchor sweep's dead
/// residue with no arm naming them (adam, 2026-10-23: 12 dead, 4 selected).
/// They stay dead and stay counted in `dead_remaining`; this only names them.
pub fn count_dead_anchor_not_locally_authored(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
) -> Result<i64, StorageError> {
    content::table
        .filter(content::h_app_id.eq(&ctx.h_app_id))
        .filter(content::dht_anchor_hash.is_not_null())
        .filter(content::dht_anchor_state.eq("dead"))
        .filter(
            content::id.ne_all(
                content_local_authorship::table
                    .filter(content_local_authorship::h_app_id.eq(&ctx.h_app_id))
                    .select(content_local_authorship::content_id),
            ),
        )
        .count()
        .get_result(conn)
        .map_err(|e| {
            StorageError::Internal(format!(
                "count_dead_anchor_not_locally_authored failed: {e}"
            ))
        })
}

/// Locally marked attestations still require the issuer's signed action. Received
/// rows already have their own hold counter. Return the NULL and dead subsets.
pub fn count_local_attestations_awaiting_issuer(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
) -> Result<(usize, usize), StorageError> {
    use diesel::dsl::sql;
    use diesel::sql_types::BigInt;

    let (unanchored, dead) = content::table
        .filter(content::h_app_id.eq(&ctx.h_app_id))
        .filter(content::content_type.like(format!("{ATTESTATION_KIND_PREFIX}%")))
        .filter(
            content::id.eq_any(
                content_local_authorship::table
                    .filter(content_local_authorship::h_app_id.eq(&ctx.h_app_id))
                    .select(content_local_authorship::content_id),
            ),
        )
        .select((
            sql::<BigInt>("COUNT(*) FILTER (WHERE dht_anchor_hash IS NULL)"),
            sql::<BigInt>(
                "COUNT(*) FILTER (WHERE dht_anchor_hash IS NOT NULL AND dht_anchor_state = 'dead')",
            ),
        ))
        .get_result::<(i64, i64)>(conn)
        .map_err(|e| {
            StorageError::Internal(format!("count local attestations awaiting issuer: {e}"))
        })?;
    Ok((unanchored as usize, dead as usize))
}

/// Drain-loop write: mark a content row as p2p_published at the current time.
/// Operates on the operational projection column only — does not touch
/// dht_anchor_hash or any notarized state. Idempotent — re-publishing an
/// already-published row just bumps the timestamp.
///
/// Note: the drain query (list_unpublished_content_ids) filters only on
/// p2p_published_at IS NULL, so this function also runs on content that
/// has a dht_anchor_hash set (Holochain-notarized content that was never
/// drained through the libp2p path). That is the intended behaviour —
/// Kademlia publish and Holochain notarization are independent provenance
/// markers.
///
/// Returns `Ok(true)` if the row was marked, `Ok(false)` if the row was
/// concurrently deleted (e.g. by a purge between the caller's list query
/// and this call) — the latter is NOT an error; the DHT publish already
/// succeeded and there is nothing to mark.
pub fn mark_published(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
    content_id: &str,
) -> Result<bool, StorageError> {
    let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let rows = diesel::update(
        content::table
            .filter(content::h_app_id.eq(&ctx.h_app_id))
            .filter(content::id.eq(content_id)),
    )
    .set(content::p2p_published_at.eq(now))
    .execute(conn)
    .map_err(|e| StorageError::Internal(format!("mark_published failed: {}", e)))?;
    Ok(rows > 0)
}

/// Drain debug: count total, published rows scoped by app.
/// Reads only the operational projection (content table) — no DHT lookup.
/// Uses a single SQL query with FILTER (SQLite 3.30+) so the two counts
/// are atomic against a concurrent drain tick. Returns (total, published);
/// callers compute `pending = total - published` and clamp to i32 for wire.
pub fn count_publish_state(
    conn: &mut SqliteConnection,
    ctx: &AppContext,
) -> Result<(i64, i64), StorageError> {
    use diesel::sql_types::{BigInt, Text};

    #[derive(diesel::QueryableByName)]
    struct PublishCounts {
        #[diesel(sql_type = BigInt)]
        total: i64,
        #[diesel(sql_type = BigInt)]
        published: i64,
    }

    let row: PublishCounts = diesel::sql_query(
        "SELECT COUNT(*) AS total, \
         COUNT(*) FILTER (WHERE p2p_published_at IS NOT NULL) AS published \
         FROM content WHERE h_app_id = ?",
    )
    .bind::<Text, _>(&ctx.h_app_id)
    .get_result(conn)
    .map_err(|e| StorageError::Internal(format!("count_publish_state failed: {}", e)))?;

    Ok((row.total, row.published))
}

#[cfg(test)]
mod tests {
    use super::*;
    use diesel::sqlite::SqliteConnection;
    use diesel::Connection;

    // ── head-ordering: the producer shape and the receiver's replay ──────────
    #[test]
    fn doc_head_ordering_round_trips_through_json() {
        let link = ElectionLink::from_raw(&[7u8; 39]).unwrap();
        let d = DocHeadOrdering {
            head: "uhCkk-head".to_string(),
            canonical_declared_at: 1_700_000_000_000_000,
            earned: true,
            tiebreak: Some(link.to_b64()),
        };
        let json = d.to_json();
        assert!(!json.to_lowercase().contains("election"), "{json}");
        assert!(json.contains("canonicalDeclaredAt"), "{json}");
        let back: DocHeadOrdering = serde_json::from_str(&json).unwrap();
        assert_eq!(back, d);
        let ord = back.ordering().unwrap();
        assert_eq!(ord.declared_at, 1_700_000_000_000_000);
        assert!(ord.earned);
        assert_eq!(ord.link, Some(link));
    }

    #[test]
    fn doc_head_ordering_with_malformed_tiebreak_has_no_link() {
        for bad in ["not-base64", "uAAAA", "", "u"] {
            let d = DocHeadOrdering {
                head: "h".to_string(),
                canonical_declared_at: 5,
                earned: false,
                tiebreak: Some(bad.to_string()),
            };
            let ord = d.ordering().unwrap();
            assert_eq!(ord.link, None, "tiebreak {bad:?}");
            assert_eq!(ord.declared_at, 5);
        }
    }

    fn dho_wire(
        ordering_hash: Option<&str>,
        link_hash: Option<&str>,
    ) -> crate::services::conductor_writes::CanonicalElectionWire {
        serde_json::from_value(serde_json::json!({
            "winner_target": "uhCkk-winner",
            "canonical_declared_at": 5,
            "canonical_earned": true,
            "canonical_ordering_hash": ordering_hash,
            "canonical_link_hash": link_hash,
        }))
        .expect("election wire fixture")
    }

    #[test]
    fn wire_ordering_hash_beats_link_hash_and_a_malformed_one_does_not_fall_back() {
        let a = ElectionLink::from_raw(&[1u8; 39]).unwrap().to_b64();
        let b = ElectionLink::from_raw(&[2u8; 39]).unwrap().to_b64();
        // The ordering hash wins over the link hash.
        let d = DocHeadOrdering::from(&dho_wire(Some(&b), Some(&a)));
        assert_eq!(d.tiebreak.as_deref(), Some(b.as_str()));
        // The link hash serves when there is no ordering hash.
        let d = DocHeadOrdering::from(&dho_wire(None, Some(&a)));
        assert_eq!(d.tiebreak.as_deref(), Some(a.as_str()));
        // A malformed ordering hash does NOT fall back to a valid link hash.
        let d = DocHeadOrdering::from(&dho_wire(Some("not-a-hash"), Some(&a)));
        assert_eq!(d.tiebreak, None);
        // And the doc agrees with the stamp's own decode of the same wire.
        let wire = dho_wire(Some(&b), Some(&a));
        assert_eq!(
            DocHeadOrdering::from(&wire).ordering(),
            Some(wire.ordering())
        );
    }

    #[test]
    fn ordering_advances_replays_the_stamp_verdict() {
        let at = |t: i64, earned: bool| CanonicalOrdering::new(t, earned);
        let linked = |t: i64, earned: bool, byte: u8| {
            at(t, earned).with_link(ElectionLink::from_raw(&[byte; 39]))
        };
        // (incoming, stored, advances)
        let cases = [
            // equal: a refresh, not an advance
            (at(10, false), Some(at(10, false)), false),
            (linked(10, false, 3), Some(linked(10, false, 3)), false),
            // an ordering where the row has none advances it
            (at(10, false), None, true),
            // newer clock / stronger tier
            (at(20, false), Some(at(10, false)), true),
            (at(5, true), Some(at(10, false)), true),
            // older clock / lower tier
            (at(5, false), Some(at(10, false)), false),
            (at(99, false), Some(at(10, true)), false),
            // same clock, either tiebreak unknown: the same ordering, not an advance
            (linked(10, false, 9), Some(at(10, false)), false),
            (at(10, false), Some(linked(10, false, 1)), false),
            // same clock, both tiebreaks known: whatever the verdict says
            (linked(10, false, 2), Some(linked(10, false, 1)), true),
            (linked(10, false, 1), Some(linked(10, false, 2)), false),
        ];
        for (incoming, stored, want) in cases {
            assert_eq!(
                incoming.advances(stored),
                want,
                "advances({incoming:?}, {stored:?})"
            );
            if let Some(stored) = stored {
                let same_election = incoming.same_clock(&stored)
                    && (incoming.link.is_none() || stored.link.is_none());
                if !same_election {
                    assert_eq!(
                        incoming.advances(Some(stored)),
                        canonical_move_verdict(Some(incoming), Some(stored)).is_ok()
                    );
                }
            }
        }
    }

    fn setup_test_db() -> SqliteConnection {
        let mut conn =
            SqliteConnection::establish(":memory:").expect("Failed to create in-memory database");

        // Create content table
        diesel::sql_query(
            r#"
            CREATE TABLE content (
                id TEXT PRIMARY KEY NOT NULL,
                h_app_id TEXT NOT NULL DEFAULT 'lamad',
                title TEXT NOT NULL,
                description TEXT,
                content_type TEXT NOT NULL DEFAULT 'concept',
                content_format TEXT NOT NULL DEFAULT 'markdown',
                content_body TEXT,
                blob_cid TEXT,
                server_blob_cid TEXT,
                content_size_bytes INTEGER,
                metadata_json TEXT,
                reach TEXT NOT NULL DEFAULT 'public',
                validation_status TEXT NOT NULL DEFAULT 'valid',
                created_by TEXT,
                dht_anchor_hash TEXT,
                p2p_published_at TEXT,
                crdt_converged_at TEXT,
                declared_head_action_hash TEXT,
                declared_head_at BIGINT,
                canonical_declared_at BIGINT,
                canonical_earned INTEGER,
                dht_anchor_state TEXT,
                dht_anchor_checked_at TEXT,
                canonical_link_hash TEXT,
                created_at TEXT NOT NULL DEFAULT (datetime('now')),
                updated_at TEXT NOT NULL DEFAULT (datetime('now'))
            )
            "#,
        )
        .execute(&mut conn)
        .expect("Failed to create content table");

        // Create content_tags table
        diesel::sql_query(
            r#"
            CREATE TABLE content_tags (
                h_app_id TEXT NOT NULL DEFAULT 'lamad',
                content_id TEXT NOT NULL,
                tag TEXT NOT NULL,
                PRIMARY KEY (h_app_id, content_id, tag)
            )
            "#,
        )
        .execute(&mut conn)
        .expect("Failed to create content_tags table");

        diesel::sql_query(
            r#"
            CREATE TABLE content_local_authorship (
                h_app_id TEXT NOT NULL,
                content_id TEXT NOT NULL,
                authored_via TEXT NOT NULL,
                marked_at TEXT NOT NULL,
                PRIMARY KEY (h_app_id, content_id)
            )
            "#,
        )
        .execute(&mut conn)
        .expect("Failed to create content_local_authorship table");

        conn
    }

    #[test]
    fn test_app_isolation() {
        let mut conn = setup_test_db();

        let lamad_ctx = AppContext::new("lamad");
        let elohim_ctx = AppContext::new("elohim");

        // Create content in lamad app
        let lamad_content = CreateContentInput {
            id: "manifesto".to_string(),
            title: "Lamad Manifesto".to_string(),
            description: None,
            content_type: "concept".to_string(),
            content_format: "markdown".to_string(),
            blob_cid: None,
            content_size_bytes: None,
            metadata_json: None,
            reach: "public".to_string(),
            created_by: None,
            tags: vec!["core".to_string()],
            content_body: None,
            dht_anchor_hash: None,
        };
        create_content(&mut conn, &lamad_ctx, lamad_content).unwrap();

        // Create content in elohim app
        let elohim_content = CreateContentInput {
            id: "resources".to_string(),
            title: "Elohim Resources".to_string(),
            description: None,
            content_type: "resource".to_string(),
            content_format: "json".to_string(),
            blob_cid: None,
            content_size_bytes: None,
            metadata_json: None,
            reach: "public".to_string(),
            created_by: None,
            tags: vec!["infrastructure".to_string()],
            content_body: None,
            dht_anchor_hash: None,
        };
        create_content(&mut conn, &elohim_ctx, elohim_content).unwrap();

        // Verify lamad app can see only its content
        let lamad_count = content_count(&mut conn, &lamad_ctx).unwrap();
        assert_eq!(lamad_count, 1, "Lamad should have 1 content item");

        let lamad_manifesto =
            get_content(&mut conn, &lamad_ctx, "manifesto", MinTrust::Invisible).unwrap();
        assert!(lamad_manifesto.is_some(), "Lamad should find manifesto");

        let lamad_resources =
            get_content(&mut conn, &lamad_ctx, "resources", MinTrust::Invisible).unwrap();
        assert!(
            lamad_resources.is_none(),
            "Lamad should NOT find elohim's resources"
        );

        // Verify elohim app can see only its content
        let elohim_count = content_count(&mut conn, &elohim_ctx).unwrap();
        assert_eq!(elohim_count, 1, "Elohim should have 1 content item");

        let elohim_resources =
            get_content(&mut conn, &elohim_ctx, "resources", MinTrust::Invisible).unwrap();
        assert!(elohim_resources.is_some(), "Elohim should find resources");

        let elohim_manifesto =
            get_content(&mut conn, &elohim_ctx, "manifesto", MinTrust::Invisible).unwrap();
        assert!(
            elohim_manifesto.is_none(),
            "Elohim should NOT find lamad's manifesto"
        );
    }

    #[test]
    fn content_ids_with_reach_excludes_non_commons_present_item() {
        // Provide-loop gate: a locally-present item that is NOT commons-reach must
        // be excluded from the desired set, so it never mints a spurious
        // replicates-commons commitment.
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");

        let mk = |id: &str, reach: &str| CreateContentInput {
            id: id.to_string(),
            title: id.to_string(),
            description: None,
            content_type: "concept".to_string(),
            content_format: "markdown".to_string(),
            blob_cid: None,
            content_size_bytes: None,
            metadata_json: None,
            reach: reach.to_string(),
            created_by: None,
            tags: vec![],
            content_body: None,
            dht_anchor_hash: None,
        };
        create_content(&mut conn, &ctx, mk("epr:commons-1", "commons")).unwrap();
        create_content(&mut conn, &ctx, mk("epr:private-1", "private")).unwrap();
        create_content(&mut conn, &ctx, mk("epr:public-1", "public")).unwrap();

        let ids = vec![
            "epr:commons-1".to_string(),
            "epr:private-1".to_string(),
            "epr:public-1".to_string(),
            "epr:absent".to_string(), // not present at all
        ];

        // Presence (reach-agnostic) sees the three present items.
        let present = content_ids_present(&mut conn, &ctx, &ids).unwrap();
        assert_eq!(present.len(), 3, "three of four ids are locally present");

        // The commons gate sees ONLY the commons item — the private/public
        // present items are excluded.
        let commons = content_ids_with_reach(&mut conn, &ctx, &ids, "commons").unwrap();
        assert_eq!(
            commons.len(),
            1,
            "only the commons-reach item passes the gate"
        );
        assert!(commons.contains("epr:commons-1"));
        assert!(
            !commons.contains("epr:private-1"),
            "a non-commons present item must be excluded from the commons gate"
        );
        assert!(!commons.contains("epr:public-1"));
        assert!(!commons.contains("epr:absent"));

        // Empty ids → empty set (no all-rows leak).
        let empty = content_ids_with_reach(&mut conn, &ctx, &[], "commons").unwrap();
        assert!(empty.is_empty());
    }

    #[test]
    fn content_reaches_for_ids_returns_per_content_reach() {
        // The reach-aware eligibility path needs per-content reach (not a fixed
        // filter): each present id maps to its own declared reach so the caller
        // can classify reach-aware.
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");
        let mk = |id: &str, reach: &str| CreateContentInput {
            id: id.to_string(),
            title: id.to_string(),
            description: None,
            content_type: "concept".to_string(),
            content_format: "markdown".to_string(),
            blob_cid: None,
            content_size_bytes: None,
            metadata_json: None,
            reach: reach.to_string(),
            created_by: None,
            tags: vec![],
            content_body: None,
            dht_anchor_hash: None,
        };
        create_content(&mut conn, &ctx, mk("epr:commons-2", "commons")).unwrap();
        create_content(&mut conn, &ctx, mk("epr:household-2", "household")).unwrap();

        let ids = vec![
            "epr:commons-2".to_string(),
            "epr:household-2".to_string(),
            "epr:absent-2".to_string(), // not present
        ];
        let pairs = content_reaches_for_ids(&mut conn, &ctx, &ids).unwrap();
        let map: std::collections::HashMap<String, String> = pairs.into_iter().collect();
        assert_eq!(map.len(), 2, "only present ids are returned");
        assert_eq!(
            map.get("epr:commons-2").map(String::as_str),
            Some("commons")
        );
        assert_eq!(
            map.get("epr:household-2").map(String::as_str),
            Some("household"),
            "household content reports its own reach, not commons"
        );
        assert!(!map.contains_key("epr:absent-2"));

        // Empty ids → empty.
        assert!(content_reaches_for_ids(&mut conn, &ctx, &[])
            .unwrap()
            .is_empty());
    }

    #[test]
    fn anchored_content_reaches_for_ids_selects_only_the_ghost_candidate_class() {
        // The ghost-anchor witness class is EXACTLY "present + anchored". A
        // NULL-anchor row belongs to `reanchor_backfill`'s existing sweep and
        // must NOT be double-claimed here; an absent row is the acquisition
        // plane's business and must never be fabricated.
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");
        let mk = |id: &str, reach: &str, anchor: Option<&str>| CreateContentInput {
            id: id.to_string(),
            title: id.to_string(),
            description: None,
            content_type: "concept".to_string(),
            content_format: "markdown".to_string(),
            blob_cid: None,
            content_size_bytes: None,
            metadata_json: None,
            reach: reach.to_string(),
            created_by: None,
            tags: vec![],
            content_body: None,
            dht_anchor_hash: anchor.map(str::to_string),
        };
        create_content(
            &mut conn,
            &ctx,
            mk("ghost-1", "commons", Some("uhCkk-ghost")),
        )
        .unwrap();
        create_content(&mut conn, &ctx, mk("unanchored-1", "commons", None)).unwrap();

        let ids = vec![
            "ghost-1".to_string(),
            "unanchored-1".to_string(),
            "absent-1".to_string(),
        ];
        let rows = anchored_content_reaches_for_ids(&mut conn, &ctx, &ids).unwrap();
        let map: std::collections::HashMap<String, (String, String)> = rows
            .into_iter()
            .map(|(id, reach, content_type)| (id, (reach, content_type)))
            .collect();
        assert_eq!(
            map.len(),
            1,
            "only the present+anchored row is a ghost candidate"
        );
        assert_eq!(
            map.get("ghost-1")
                .map(|(reach, ct)| (reach.as_str(), ct.as_str())),
            Some(("commons", "concept"))
        );
        assert!(
            !map.contains_key("unanchored-1"),
            "a NULL-anchor row is the existing witness sweep's candidate, not a ghost"
        );
        assert!(
            !map.contains_key("absent-1"),
            "an absent id must never enter the authoring path"
        );

        // Empty ids → empty (no all-rows leak).
        assert!(anchored_content_reaches_for_ids(&mut conn, &ctx, &[])
            .unwrap()
            .is_empty());
    }

    #[test]
    fn content_anchor_inventory_excludes_scoped_reach() {
        // Notary-authority Leg 4: the cross-peer content-anchor inventory must
        // advertise ONLY anchored, distribution-safe (community/public/commons)
        // rows. Two exclusions are REQUIREMENTS, not optimizations:
        //   - un-anchored rows (no notary provenance to advertise); and
        //   - scoped-tier rows (must never leak into a cross-peer surface).
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");

        let mk = |id: &str, reach: &str, anchor: Option<&str>| CreateContentInput {
            id: id.to_string(),
            title: id.to_string(),
            description: None,
            content_type: "concept".to_string(),
            content_format: "markdown".to_string(),
            blob_cid: None,
            content_size_bytes: None,
            metadata_json: None,
            reach: reach.to_string(),
            created_by: None,
            tags: vec![],
            content_body: None,
            dht_anchor_hash: anchor.map(str::to_string),
        };

        // Set a distinct `updated_at` on each row so the `updated_at DESC`
        // ordering is deterministic. `create_content` stamps `datetime('now')`
        // on every row (indistinguishable at test speed), so we overwrite here.
        let stamp = |conn: &mut SqliteConnection, id: &str, ts: &str| {
            diesel::update(content::table.filter(content::id.eq(id)))
                .set(content::updated_at.eq(ts))
                .execute(conn)
                .unwrap();
        };

        // Distribution-safe + anchored → INCLUDED. Distinct updated_at values
        // chosen so the hot set (most-recently-updated) is `c:public`, then
        // `c:community`, then `c:commons` — NOT their id-ascending order, so the
        // test would fail if the ORDER BY silently reverted to id-asc.
        create_content(
            &mut conn,
            &ctx,
            mk("c:public", "public", Some("anc-public")),
        )
        .unwrap();
        create_content(
            &mut conn,
            &ctx,
            mk("c:commons", "commons", Some("anc-commons")),
        )
        .unwrap();
        create_content(
            &mut conn,
            &ctx,
            mk("c:community", "community", Some("anc-community")),
        )
        .unwrap();
        stamp(&mut conn, "c:public", "2026-01-03T00:00:00Z"); // newest
        stamp(&mut conn, "c:community", "2026-01-02T00:00:00Z");
        stamp(&mut conn, "c:commons", "2026-01-01T00:00:00Z"); // oldest
                                                               // Distribution-safe but UN-anchored → EXCLUDED (no provenance).
        create_content(&mut conn, &ctx, mk("c:public-noanchor", "public", None)).unwrap();
        // Scoped-tier reach, even though anchored → EXCLUDED (must not leak).
        create_content(
            &mut conn,
            &ctx,
            mk("c:private", "private", Some("anc-private")),
        )
        .unwrap();
        create_content(&mut conn, &ctx, mk("c:self", "self", Some("anc-self"))).unwrap();
        create_content(
            &mut conn,
            &ctx,
            mk("c:trusted", "trusted", Some("anc-trusted")),
        )
        .unwrap();

        let (inv, total) = list_content_anchor_inventory(&mut conn, &ctx, 0, i64::MAX).unwrap();
        let ids: Vec<&str> = inv.iter().map(|r| r.id.as_str()).collect();

        // Exactly the three anchored distribution-safe rows, ordered updated_at
        // DESC (hot set first) — the reconcile-hot ordering, not id-asc.
        assert_eq!(
            ids,
            vec!["c:public", "c:community", "c:commons"],
            "only anchored distribution-safe rows, ordered by updated_at desc (hot set first)"
        );
        // Honest total counts exactly the anchored distribution-safe rows.
        assert_eq!(total, 3, "total counts the anchored distribution-safe rows");
        // Anchor value carried through verbatim (discovery pair).
        let map: std::collections::HashMap<String, String> =
            inv.into_iter().map(|r| (r.id, r.dht_anchor_hash)).collect();
        assert_eq!(map.get("c:public").map(String::as_str), Some("anc-public"));
        // Scoped-tier ids must NEVER appear in a cross-peer inventory.
        assert!(!map.contains_key("c:private"));
        assert!(!map.contains_key("c:self"));
        assert!(!map.contains_key("c:trusted"));
        // Un-anchored distribution-safe id is excluded (no provenance).
        assert!(!map.contains_key("c:public-noanchor"));

        // Cap is respected (LIMIT) AND truncation surfaces the hot set: capping
        // at 2 keeps the two most-recently-updated rows, drops the cold tail —
        // but the honest `total` still reports the full 3 so truncation is
        // visible on the wire (the structural non-convergence fix).
        let (capped, capped_total) = list_content_anchor_inventory(&mut conn, &ctx, 0, 2).unwrap();
        let capped_ids: Vec<&str> = capped.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(
            capped_ids,
            vec!["c:public", "c:community"],
            "cap limits the rows AND surfaces the hot set (drops the coldest tail)"
        );
        assert_eq!(
            capped_total, 3,
            "honest total exceeds the served page count under a cap (truncation is visible)"
        );

        // Offset advances a rotating window: page (offset=2, cap=2) covers the
        // cold tail the first page dropped — so successive sweeps see the whole
        // corpus, not just the perpetual hot set.
        let (windowed, windowed_total) =
            list_content_anchor_inventory(&mut conn, &ctx, 2, 2).unwrap();
        let windowed_ids: Vec<&str> = windowed.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(
            windowed_ids,
            vec!["c:commons"],
            "offset window reaches the cold tail beyond the first page"
        );
        assert_eq!(
            windowed_total, 3,
            "total is offset-invariant (whole-corpus count)"
        );
    }

    #[test]
    fn content_anchor_inventory_tiebreaks_by_id_when_updated_at_equal() {
        // When updated_at ties, the `id` ASC tiebreak makes the order
        // deterministic (no arbitrary row shuffling under truncation).
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");

        let mk = |id: &str| CreateContentInput {
            id: id.to_string(),
            title: id.to_string(),
            description: None,
            content_type: "concept".to_string(),
            content_format: "markdown".to_string(),
            blob_cid: None,
            content_size_bytes: None,
            metadata_json: None,
            reach: "commons".to_string(),
            created_by: None,
            tags: vec![],
            content_body: None,
            dht_anchor_hash: Some(format!("anc-{id}")),
        };
        create_content(&mut conn, &ctx, mk("c:zeta")).unwrap();
        create_content(&mut conn, &ctx, mk("c:alpha")).unwrap();
        create_content(&mut conn, &ctx, mk("c:mid")).unwrap();
        // Identical updated_at across all three → the id-asc tiebreak decides.
        for id in ["c:zeta", "c:alpha", "c:mid"] {
            diesel::update(content::table.filter(content::id.eq(id)))
                .set(content::updated_at.eq("2026-02-01T00:00:00Z"))
                .execute(&mut conn)
                .unwrap();
        }

        let (inv, _total) = list_content_anchor_inventory(&mut conn, &ctx, 0, i64::MAX).unwrap();
        let ids: Vec<&str> = inv.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(
            ids,
            vec!["c:alpha", "c:mid", "c:zeta"],
            "equal updated_at falls back to id ascending"
        );
    }

    #[test]
    fn head_corpus_digest_is_stable_and_order_independent() {
        // T4 (head-plane trust-gradient program): two identical corpora must
        // produce the SAME digest regardless of insertion order — the sort
        // step in `digest_of_entry_lines` is what the whole `in_sync`
        // shortcut rests on. Mirrors
        // `p2p::sync_round::tests::corpus_digest_matches_the_pre_refactor_pinned_value`
        // for the OTHER corpus this fold now serves.
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");
        let mk = |id: &str, anchor: &str| CreateContentInput {
            id: id.to_string(),
            title: id.to_string(),
            description: None,
            content_type: "concept".to_string(),
            content_format: "markdown".to_string(),
            blob_cid: None,
            content_size_bytes: None,
            metadata_json: None,
            reach: "public".to_string(),
            created_by: None,
            tags: vec![],
            content_body: None,
            dht_anchor_hash: Some(anchor.to_string()),
        };
        create_content(&mut conn, &ctx, mk("c:a", "anc-a")).unwrap();
        create_content(&mut conn, &ctx, mk("c:b", "anc-b")).unwrap();
        let digest_ab = head_corpus_digest(&mut conn, &ctx).unwrap();
        assert!(digest_ab.starts_with("sha256:"));

        let mut conn2 = setup_test_db();
        let ctx2 = AppContext::new("lamad");
        // Reverse insertion order.
        create_content(&mut conn2, &ctx2, mk("c:b", "anc-b")).unwrap();
        create_content(&mut conn2, &ctx2, mk("c:a", "anc-a")).unwrap();
        let digest_ba = head_corpus_digest(&mut conn2, &ctx2).unwrap();
        assert_eq!(
            digest_ab, digest_ba,
            "insertion order must not affect the digest — both peers hashing the \
             same logical corpus must agree regardless of row-arrival order"
        );
    }

    #[test]
    fn head_corpus_digest_excludes_scoped_and_unanchored_rows_and_changes_on_anchor_change() {
        // Reuses the SAME DISTRIBUTION_SAFE_REACH gate as
        // `list_content_anchor_inventory` — a scoped-tier or un-anchored row
        // must never perturb the cross-peer digest either way.
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");
        let mk = |id: &str, reach: &str, anchor: Option<&str>| CreateContentInput {
            id: id.to_string(),
            title: id.to_string(),
            description: None,
            content_type: "concept".to_string(),
            content_format: "markdown".to_string(),
            blob_cid: None,
            content_size_bytes: None,
            metadata_json: None,
            reach: reach.to_string(),
            created_by: None,
            tags: vec![],
            content_body: None,
            dht_anchor_hash: anchor.map(str::to_string),
        };
        create_content(&mut conn, &ctx, mk("c:pub", "public", Some("anc-pub"))).unwrap();
        let baseline = head_corpus_digest(&mut conn, &ctx).unwrap();

        create_content(&mut conn, &ctx, mk("c:priv", "private", Some("anc-priv"))).unwrap();
        create_content(&mut conn, &ctx, mk("c:noanchor", "public", None)).unwrap();
        let after_noise = head_corpus_digest(&mut conn, &ctx).unwrap();
        assert_eq!(
            baseline, after_noise,
            "a scoped-tier row and an un-anchored row must not change the digest — \
             neither is eligible for the cross-peer inventory this digest fingerprints"
        );

        // Changing the eligible row's anchor DOES change the digest.
        diesel::update(content::table.filter(content::id.eq("c:pub")))
            .set(content::dht_anchor_hash.eq("anc-pub-CHANGED"))
            .execute(&mut conn)
            .unwrap();
        let after_change = head_corpus_digest(&mut conn, &ctx).unwrap();
        assert_ne!(
            baseline, after_change,
            "a changed anchor on an eligible row MUST change the digest — this is the \
             signal the in_sync shortcut relies on to catch divergence"
        );
    }

    /// The SQL half of the alpha-freeze cure: the three predicates the cross-peer
    /// gap classifier consumes must disagree in exactly the diagnosed way, so a
    /// row that is present AND anchored but scoped is never mistakable for an
    /// un-anchored one.
    ///
    /// Live shape this pins (matthew, 2026-08-19): `gaps{content}=2585` against
    /// `reanchorPending=1`. Reading "not in the distribution-safe map" as
    /// "un-anchored" turned ~2584 scoped rows into a permanent gap population.
    #[test]
    fn the_anchored_id_set_is_reach_agnostic_while_the_advertised_inventory_is_not() {
        let mut conn = setup_test_db();
        let ctx = AppContext::default_lamad();
        let mk = |id: &str, reach: &str, anchor: Option<&str>| CreateContentInput {
            id: id.to_string(),
            title: id.to_string(),
            description: None,
            content_type: "concept".to_string(),
            content_format: "markdown".to_string(),
            blob_cid: None,
            content_size_bytes: None,
            metadata_json: None,
            reach: reach.to_string(),
            created_by: None,
            tags: vec![],
            content_body: None,
            dht_anchor_hash: anchor.map(str::to_string),
        };
        // scoped + ANCHORED — the class that froze the fleet.
        create_content(&mut conn, &ctx, mk("c:scoped", "trusted", Some("anc-s"))).unwrap();
        // distribution-safe + anchored — advertisable.
        create_content(&mut conn, &ctx, mk("c:safe", "public", Some("anc-p"))).unwrap();
        // distribution-safe + UN-anchored — the genuine anchor gap (scenario 2).
        create_content(&mut conn, &ctx, mk("c:null", "public", None)).unwrap();

        let ids: Vec<String> = ["c:scoped", "c:safe", "c:null"]
            .iter()
            .map(|s| s.to_string())
            .collect();

        let present = content_ids_present(&mut conn, &ctx, &ids).unwrap();
        assert!(
            present.contains("c:scoped"),
            "presence is reach-agnostic — the scoped row IS held locally"
        );

        let (advertised, _total) =
            list_content_anchor_inventory(&mut conn, &ctx, 0, i64::MAX).unwrap();
        let advertised: std::collections::HashSet<String> =
            advertised.into_iter().map(|r| r.id).collect();
        assert!(
            !advertised.contains("c:scoped"),
            "the advertised inventory MUST stay distribution-safe filtered — this is a \
             requirement, not an optimization"
        );

        let anchored = anchored_content_ids_any_reach(&mut conn, &ctx).unwrap();
        assert!(
            anchored.contains("c:scoped"),
            "the scoped row is ANCHORED; only a reach-agnostic set can say so, and without \
             it the classifier reads the row as un-anchored forever"
        );
        assert!(
            !anchored.contains("c:null"),
            "a genuinely un-anchored row must stay OUT of the anchored set, or the fix \
             would silence the real scenario-2 heal"
        );
        assert!(advertised.contains("c:safe") && anchored.contains("c:safe"));
    }

    #[test]
    fn head_corpus_digest_readiness_abstains_until_distribution_safe_rows_are_witnessed() {
        let mut conn = setup_test_db();
        let ctx = AppContext::default_lamad();
        let mk = |id: &str, reach: &str, anchor: Option<&str>| CreateContentInput {
            id: id.to_string(),
            title: id.to_string(),
            description: None,
            content_type: "concept".to_string(),
            content_format: "markdown".to_string(),
            blob_cid: None,
            content_size_bytes: None,
            metadata_json: None,
            reach: reach.to_string(),
            created_by: None,
            tags: vec![],
            content_body: None,
            dht_anchor_hash: anchor.map(str::to_string),
        };
        create_content(&mut conn, &ctx, mk("c:green", "public", Some("anc-green"))).unwrap();
        create_content(&mut conn, &ctx, mk("c:amber", "commons", None)).unwrap();
        create_content(&mut conn, &ctx, mk("c:private", "private", None)).unwrap();

        assert_eq!(
            head_corpus_digest_readiness(&mut conn, &ctx).unwrap(),
            HeadCorpusDigestReadiness::Amber { pending: 1 },
            "only a distribution-safe NULL-anchor row holds the digest in amber; scoped rows never cross this peer boundary"
        );

        diesel::update(content::table.filter(content::id.eq("c:amber")))
            .set(content::dht_anchor_hash.eq("anc-amber"))
            .execute(&mut conn)
            .unwrap();

        let expected = head_corpus_digest(&mut conn, &ctx).unwrap();
        assert_eq!(
            head_corpus_digest_readiness(&mut conn, &ctx).unwrap(),
            HeadCorpusDigestReadiness::Ready {
                digest: expected,
                total: 2,
            },
            "the shortcut becomes eligible exactly when the whole distribution-safe relation is witnessed"
        );
    }

    #[test]
    fn test_bulk_create_app_scoped() {
        let mut conn = setup_test_db();
        let lamad_ctx = AppContext::new("lamad");

        let items = vec![
            CreateContentInput {
                id: "content-1".to_string(),
                title: "Content 1".to_string(),
                description: None,
                content_type: "concept".to_string(),
                content_format: "markdown".to_string(),
                blob_cid: None,
                content_size_bytes: None,
                metadata_json: None,
                reach: "public".to_string(),
                created_by: None,
                tags: vec![],
                content_body: None,
                dht_anchor_hash: None,
            },
            CreateContentInput {
                id: "content-2".to_string(),
                title: "Content 2".to_string(),
                description: None,
                content_type: "concept".to_string(),
                content_format: "markdown".to_string(),
                blob_cid: None,
                content_size_bytes: None,
                metadata_json: None,
                reach: "public".to_string(),
                created_by: None,
                tags: vec![],
                content_body: None,
                dht_anchor_hash: None,
            },
        ];

        let result = bulk_create_content(&mut conn, &lamad_ctx, items).unwrap();
        assert_eq!(result.inserted, 2, "Should insert 2 items");
        assert_eq!(result.skipped, 0, "Should skip 0 items");

        // Try to insert same items again - should skip
        let items2 = vec![CreateContentInput {
            id: "content-1".to_string(),
            title: "Content 1 Duplicate".to_string(),
            description: None,
            content_type: "concept".to_string(),
            content_format: "markdown".to_string(),
            blob_cid: None,
            content_size_bytes: None,
            metadata_json: None,
            reach: "public".to_string(),
            created_by: None,
            tags: vec![],
            content_body: None,
            dht_anchor_hash: None,
        }];

        let result2 = bulk_create_content(&mut conn, &lamad_ctx, items2).unwrap();
        assert_eq!(result2.inserted, 0, "Should insert 0 items (duplicate)");
        assert_eq!(result2.skipped, 1, "Should skip 1 item");
    }

    #[test]
    fn test_list_content_respects_require_provenance() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");

        // Insert two rows: one will be marked published, one not.
        let published = CreateContentInput {
            id: "cid-published".to_string(),
            title: "Published".to_string(),
            description: None,
            content_type: "concept".to_string(),
            content_format: "markdown".to_string(),
            blob_cid: None,
            content_size_bytes: None,
            metadata_json: None,
            reach: "commons".to_string(),
            created_by: None,
            tags: vec![],
            content_body: None,
            dht_anchor_hash: None,
        };
        let unpublished = CreateContentInput {
            id: "cid-unpublished".to_string(),
            ..published.clone()
        };
        create_content(&mut conn, &ctx, published).unwrap();
        create_content(&mut conn, &ctx, unpublished).unwrap();

        // Mark only the first as p2p_published.
        diesel::sql_query(
            "UPDATE content SET p2p_published_at = datetime('now') WHERE id = 'cid-published'",
        )
        .execute(&mut conn)
        .unwrap();

        // Default query (no provenance filter) — returns BOTH rows. Regression guard.
        let unrestricted = list_content(
            &mut conn,
            &ctx,
            &ContentQuery {
                limit: 10,
                offset: 0,
                ..Default::default()
            },
            MinTrust::Invisible,
        )
        .unwrap();
        assert_eq!(
            unrestricted.len(),
            2,
            "unrestricted list should return all rows"
        );

        // Gated query — returns ONLY the published row.
        let gated = list_content(
            &mut conn,
            &ctx,
            &ContentQuery {
                limit: 10,
                offset: 0,
                ..Default::default()
            },
            MinTrust::Amber,
        )
        .unwrap();
        assert_eq!(
            gated.len(),
            1,
            "gated list should filter out unpublished rows"
        );
        assert_eq!(gated[0].content.id, "cid-published");
    }

    #[test]
    fn test_count_content_respects_require_provenance() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");

        let published = CreateContentInput {
            id: "cid-published".to_string(),
            title: "Published".to_string(),
            description: None,
            content_type: "concept".to_string(),
            content_format: "markdown".to_string(),
            blob_cid: None,
            content_size_bytes: None,
            metadata_json: None,
            reach: "commons".to_string(),
            created_by: None,
            tags: vec![],
            content_body: None,
            dht_anchor_hash: None,
        };
        let unpublished = CreateContentInput {
            id: "cid-unpublished".to_string(),
            ..published.clone()
        };
        create_content(&mut conn, &ctx, published).unwrap();
        create_content(&mut conn, &ctx, unpublished).unwrap();

        diesel::sql_query(
            "UPDATE content SET p2p_published_at = datetime('now') WHERE id = 'cid-published'",
        )
        .execute(&mut conn)
        .unwrap();

        let unrestricted = count_content(
            &mut conn,
            &ctx,
            &ContentQuery::default(),
            MinTrust::Invisible,
        )
        .unwrap();
        assert_eq!(unrestricted, 2, "unrestricted count should see both rows");

        let gated =
            count_content(&mut conn, &ctx, &ContentQuery::default(), MinTrust::Amber).unwrap();
        assert_eq!(gated, 1, "gated count should filter out unpublished rows");
    }

    #[test]
    fn test_get_content_respects_require_provenance() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");

        let row = CreateContentInput {
            id: "cid-unpublished".to_string(),
            title: "Unpublished".to_string(),
            description: None,
            content_type: "concept".to_string(),
            content_format: "markdown".to_string(),
            blob_cid: None,
            content_size_bytes: None,
            metadata_json: None,
            reach: "commons".to_string(),
            created_by: None,
            tags: vec![],
            content_body: None,
            dht_anchor_hash: None,
        };
        create_content(&mut conn, &ctx, row).unwrap();

        // Gated fetch: row has no dht_anchor_hash and no p2p_published_at →
        // external reads must see None, as if the row did not exist.
        let gated = get_content(&mut conn, &ctx, "cid-unpublished", MinTrust::Amber).unwrap();
        assert!(
            gated.is_none(),
            "gated get_content must hide unpublished rows from external readers"
        );

        // Ungated fetch: internal callers (drain loop) must still see it.
        let ungated = get_content(&mut conn, &ctx, "cid-unpublished", MinTrust::Invisible).unwrap();
        assert!(
            ungated.is_some(),
            "ungated get_content must still return unpublished rows for internal callers"
        );
        assert_eq!(ungated.unwrap().id, "cid-unpublished");
    }

    #[test]
    fn test_create_content_with_dht_anchor_passes_provenance_at_ingest() {
        // The seed/ingest fix (seed-provenance-anchor-gap): content created WITH
        // a content-derived `dht_anchor_hash` must satisfy the
        // `require_provenance=true` read gate IMMEDIATELY — no libp2p publish
        // drain round-trip — so hub-optional / peer-starved seed stacks can serve
        // it. Content created WITHOUT an anchor (and never published) stays hidden.
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");

        let anchored = CreateContentInput {
            id: "cid-anchored".to_string(),
            title: "Anchored at ingest".to_string(),
            description: None,
            content_type: "concept".to_string(),
            content_format: "markdown".to_string(),
            blob_cid: None,
            content_size_bytes: None,
            metadata_json: None,
            reach: "commons".to_string(),
            created_by: None,
            tags: vec![],
            content_body: Some("hello".to_string()),
            dht_anchor_hash: Some("bafy-content-derived-anchor".to_string()),
        };
        let unanchored = CreateContentInput {
            id: "cid-unanchored".to_string(),
            dht_anchor_hash: None,
            ..anchored.clone()
        };
        create_content(&mut conn, &ctx, anchored).unwrap();
        create_content(&mut conn, &ctx, unanchored).unwrap();

        // Gated (external) read: the ingest-anchored row is visible WITHOUT any
        // p2p_published_at stamp; the un-anchored row is hidden.
        let anchored_read = get_content(&mut conn, &ctx, "cid-anchored", MinTrust::Amber).unwrap();
        assert!(
            anchored_read.is_some(),
            "ingest dht_anchor_hash must satisfy the Amber trust gate at create time"
        );
        let unanchored_read =
            get_content(&mut conn, &ctx, "cid-unanchored", MinTrust::Amber).unwrap();
        assert!(
            unanchored_read.is_none(),
            "content with neither anchor nor publish must stay hidden from external reads"
        );
    }

    /// Regression guard for the A4 critical fix: the external HTTP handler
    /// `handle_db_content_list` MUST pass `require_provenance=true` so that
    /// unpublished rows never leak through `GET /db/content`. This test
    /// exercises the exact call pattern the handler uses.
    #[test]
    fn test_list_content_external_call_pattern_excludes_unpublished() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");

        let row = CreateContentInput {
            id: "cid-unpublished".to_string(),
            title: "Unpublished".to_string(),
            description: None,
            content_type: "concept".to_string(),
            content_format: "markdown".to_string(),
            blob_cid: None,
            content_size_bytes: None,
            metadata_json: None,
            reach: "commons".to_string(),
            created_by: None,
            tags: vec![],
            content_body: None,
            dht_anchor_hash: None,
        };
        create_content(&mut conn, &ctx, row).unwrap();

        let q = ContentQuery {
            limit: 10,
            ..Default::default()
        };

        // External call pattern — what handle_db_content_list will invoke.
        let external = list_content(&mut conn, &ctx, &q, MinTrust::Amber).unwrap();
        assert!(
            external.is_empty(),
            "external list must not leak unpublished content"
        );

        // Internal call pattern — what p2p replication/drain paths invoke.
        let internal = list_content(&mut conn, &ctx, &q, MinTrust::Invisible).unwrap();
        assert_eq!(
            internal.len(),
            1,
            "internal list must still see unpublished content"
        );
    }

    /// Regression guard for the A4 critical fix: the external HTTP handler
    /// `handle_db_content_by_id` MUST call `get_content_with_tags` with
    /// `require_provenance=true` so that `GET /db/content/{id}` never leaks
    /// unpublished rows.
    #[test]
    fn test_get_content_external_call_pattern_excludes_unpublished() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");

        let row = CreateContentInput {
            id: "cid-unpublished".to_string(),
            title: "Unpublished".to_string(),
            description: None,
            content_type: "concept".to_string(),
            content_format: "markdown".to_string(),
            blob_cid: None,
            content_size_bytes: None,
            metadata_json: None,
            reach: "commons".to_string(),
            created_by: None,
            tags: vec![],
            content_body: None,
            dht_anchor_hash: None,
        };
        create_content(&mut conn, &ctx, row).unwrap();

        // External call pattern — what handle_db_content_by_id will invoke.
        let external =
            get_content_with_tags(&mut conn, &ctx, "cid-unpublished", MinTrust::Amber).unwrap();
        assert!(
            external.is_none(),
            "external get must not leak unpublished content"
        );

        // Internal call pattern.
        let internal =
            get_content_with_tags(&mut conn, &ctx, "cid-unpublished", MinTrust::Invisible).unwrap();
        assert!(
            internal.is_some(),
            "internal get must still see unpublished content"
        );
    }

    #[test]
    fn test_list_unpublished_content_ids_returns_only_unpublished() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");

        // Three rows: A unpublished, B published, C unpublished.
        for id in ["a", "b", "c"] {
            create_content(
                &mut conn,
                &ctx,
                CreateContentInput {
                    id: id.into(),
                    title: id.to_uppercase(),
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
                },
            )
            .unwrap();
        }

        diesel::sql_query("UPDATE content SET p2p_published_at = datetime('now') WHERE id = 'b'")
            .execute(&mut conn)
            .unwrap();

        let pending = list_unpublished_content_ids(&mut conn, &ctx, 100).unwrap();
        assert_eq!(pending.len(), 2);
        assert!(pending.contains(&"a".to_string()));
        assert!(pending.contains(&"c".to_string()));
    }

    #[test]
    fn test_mark_published_sets_timestamp() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");
        create_content(
            &mut conn,
            &ctx,
            CreateContentInput {
                id: "x".into(),
                title: "X".into(),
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
            },
        )
        .unwrap();

        let pending_before = list_unpublished_content_ids(&mut conn, &ctx, 10).unwrap();
        assert_eq!(pending_before.len(), 1);

        let marked = mark_published(&mut conn, &ctx, "x").unwrap();
        assert!(
            marked,
            "mark_published should return true for an existing row"
        );

        let pending_after = list_unpublished_content_ids(&mut conn, &ctx, 10).unwrap();
        assert!(pending_after.is_empty());

        // Verify the timestamp column was actually written with the canonical RFC 3339 Zulu format.
        let ts_opt: Option<String> = content::table
            .filter(content::h_app_id.eq(&ctx.h_app_id))
            .filter(content::id.eq("x"))
            .select(content::p2p_published_at)
            .first(&mut conn)
            .unwrap();
        let ts = ts_opt.expect("p2p_published_at should be set");
        assert!(
            ts.ends_with('Z'),
            "expected Zulu-suffixed RFC 3339, got: {}",
            ts
        );
        chrono::DateTime::parse_from_rfc3339(&ts)
            .expect("p2p_published_at should parse as RFC 3339");

        // Also verify mark_published on a non-existent row returns false (not an error).
        let missing = mark_published(&mut conn, &ctx, "nonexistent").unwrap();
        assert!(
            !missing,
            "mark_published should return false for a missing row"
        );
    }

    #[test]
    fn test_count_publish_state_returns_correct_counts() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");

        // Empty table: (0, 0)
        let (total, published) = count_publish_state(&mut conn, &ctx).unwrap();
        assert_eq!((total, published), (0, 0));

        // Insert 2 rows, mark 1 as published.
        for id in ["row1", "row2"] {
            create_content(
                &mut conn,
                &ctx,
                CreateContentInput {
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
                },
            )
            .unwrap();
        }
        mark_published(&mut conn, &ctx, "row1").unwrap();

        let (total, published) = count_publish_state(&mut conn, &ctx).unwrap();
        assert_eq!((total, published), (2, 1));

        // All published: (2, 2) — this is the E2 seeder's termination condition.
        mark_published(&mut conn, &ctx, "row2").unwrap();
        let (total, published) = count_publish_state(&mut conn, &ctx).unwrap();
        assert_eq!((total, published), (2, 2));
    }

    #[test]
    fn test_update_content_input_struct_exists() {
        let input = UpdateContentInput {
            id: "test-id".to_string(),
            title: None,
            description: None,
            content_body: None,
            content_format: None,
            content_type: None,
            metadata_json: None,
            tags: None,
            reach: None,
            blob_cid: None,
            server_blob_cid: None,
            p2p_published_at: None,
            crdt_converged_at: None,
        };
        assert_eq!(input.id, "test-id");
    }

    /// PATCH semantics: stamping only `p2p_published_at` satisfies the
    /// provenance read gate (`dht_anchor_hash OR p2p_published_at`) without
    /// touching any other field. This is the genesis-seeder path for
    /// household/local stacks with no DHT peers — see the local-stack
    /// DHT-anchor gap.
    #[test]
    fn test_update_content_p2p_published_at_only_satisfies_provenance() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");

        // Seed a row with NO provenance markers (the bulk-seed state).
        let create = CreateContentInput {
            id: "patch-prov-test".to_string(),
            title: "Seeded".to_string(),
            description: None,
            content_type: "concept".to_string(),
            content_format: "markdown".to_string(),
            blob_cid: None,
            content_size_bytes: None,
            metadata_json: None,
            reach: "public".to_string(),
            created_by: None,
            content_body: None,
            dht_anchor_hash: None,
            tags: vec![],
        };
        bulk_create_content(&mut conn, &ctx, vec![create]).unwrap();

        // Provenance gate hides it: require_provenance=true → None.
        assert!(
            get_content_with_tags(&mut conn, &ctx, "patch-prov-test", MinTrust::Amber)
                .unwrap()
                .is_none(),
            "pre-stamp: provenance gate must hide an unpublished row"
        );

        // PATCH only p2p_published_at.
        let stamp = "2026-06-04T00:00:00Z";
        let update = UpdateContentInput {
            id: "patch-prov-test".to_string(),
            p2p_published_at: Some(stamp.to_string()),
            ..Default::default()
        };
        let result = update_content(&mut conn, &ctx, update).unwrap();
        assert_eq!(result.content.p2p_published_at.as_deref(), Some(stamp));
        assert_eq!(result.content.title, "Seeded");

        // Provenance gate now passes — the row is visible to external reads.
        assert!(
            get_content_with_tags(&mut conn, &ctx, "patch-prov-test", MinTrust::Amber)
                .unwrap()
                .is_some(),
            "post-stamp: provenance gate must reveal a stamped row"
        );
    }

    /// PATCH semantics: setting only blob_cid leaves other fields untouched.
    /// This is the deploy-time stageSpaBlob path — see
    /// genesis/docs/superpowers/plans/2026-05-23-spa-blob-deploy-drift.md.
    #[test]
    fn test_update_content_blob_cid_only_preserves_other_fields() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");

        // Seed a row with a known title + blob_cid="".
        let create = CreateContentInput {
            id: "patch-bh-test".to_string(),
            title: "Original Title".to_string(),
            description: Some("Original Description".to_string()),
            content_type: "concept".to_string(),
            content_format: "markdown".to_string(),
            blob_cid: None,
            content_size_bytes: None,
            metadata_json: None,
            reach: "public".to_string(),
            created_by: None,
            content_body: None,
            dht_anchor_hash: None,
            tags: vec![],
        };
        bulk_create_content(&mut conn, &ctx, vec![create]).unwrap();

        // PATCH only blob_cid.
        let update = UpdateContentInput {
            id: "patch-bh-test".to_string(),
            blob_cid: Some(
                "bafkr4igzdylhmq4rythogpcv6upov3znvbufxh6dbjd3rh5cb6iyqvli4u".to_string(),
            ),
            ..Default::default()
        };
        let result = update_content(&mut conn, &ctx, update).unwrap();

        assert_eq!(
            result.content.blob_cid.as_deref(),
            Some("bafkr4igzdylhmq4rythogpcv6upov3znvbufxh6dbjd3rh5cb6iyqvli4u")
        );
        // Other fields unchanged.
        assert_eq!(result.content.title, "Original Title");
        assert_eq!(
            result.content.description.as_deref(),
            Some("Original Description")
        );
    }

    /// PATCH semantics (SSR row collapse T2): setting only `server_blob_cid`
    /// persists it, returns it on the subsequent read, and does NOT clobber
    /// `blob_cid` or other fields — and vice-versa, a later `blob_cid`-only
    /// PATCH retains the previously-set `server_blob_cid`. This is the deploy-time
    /// SSR PATCH path (browser bundle → blob_cid, server bundle → server_blob_cid,
    /// patched independently per host).
    #[test]
    fn test_update_content_server_blob_cid_only_preserves_and_no_clobber() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");

        // Seed the one landing row with a browser blob_cid already set; no SSR yet.
        let create = CreateContentInput {
            id: "elohim-host-landing".to_string(),
            title: "Landing".to_string(),
            description: Some("Landing desc".to_string()),
            content_type: "concept".to_string(),
            content_format: "spa-bundle".to_string(),
            blob_cid: Some(
                "bafkr4ibmdgpenv3fqaejon6uhzwxkret72mezrxhn356k7eogjqjzaaimi".to_string(),
            ),
            content_size_bytes: None,
            metadata_json: None,
            reach: "commons".to_string(),
            created_by: None,
            content_body: None,
            dht_anchor_hash: None,
            tags: vec![],
        };
        bulk_create_content(&mut conn, &ctx, vec![create]).unwrap();
        // Pre-state: server_blob_cid absent (the normal pre-deploy state).
        let pre =
            get_content_with_tags(&mut conn, &ctx, "elohim-host-landing", MinTrust::Invisible)
                .unwrap()
                .unwrap();
        assert_eq!(pre.content.server_blob_cid, None);

        // PATCH only server_blob_cid — must persist it and leave blob_cid/title alone.
        let update = UpdateContentInput {
            id: "elohim-host-landing".to_string(),
            server_blob_cid: Some(
                "bafkr4icc4kmp2xgro7kh2l4p4eav2r6jiz5nhwgz4raph3dkcmq2b5buem".to_string(),
            ),
            ..Default::default()
        };
        let result = update_content(&mut conn, &ctx, update).unwrap();
        assert_eq!(
            result.content.server_blob_cid.as_deref(),
            Some("bafkr4icc4kmp2xgro7kh2l4p4eav2r6jiz5nhwgz4raph3dkcmq2b5buem"),
            "serverBlobCid-only PATCH persists serverBlobCid"
        );
        assert_eq!(
            result.content.blob_cid.as_deref(),
            Some("bafkr4ibmdgpenv3fqaejon6uhzwxkret72mezrxhn356k7eogjqjzaaimi"),
            "serverBlobCid-only PATCH must NOT clobber blob_cid"
        );
        assert_eq!(result.content.title, "Landing");

        // GET-equivalent re-read returns serverBlobCid (round-trip).
        let got =
            get_content_with_tags(&mut conn, &ctx, "elohim-host-landing", MinTrust::Invisible)
                .unwrap()
                .unwrap();
        assert_eq!(
            got.content.server_blob_cid.as_deref(),
            Some("bafkr4icc4kmp2xgro7kh2l4p4eav2r6jiz5nhwgz4raph3dkcmq2b5buem")
        );

        // Now PATCH only blob_cid — must update blob_cid AND retain serverBlobCid.
        let update2 = UpdateContentInput {
            id: "elohim-host-landing".to_string(),
            blob_cid: Some(
                "bafkr4id2xjdxrq4dkfu3cicwchbvdz4rvvwp6qkydx2bein522s4e7lpfe".to_string(),
            ),
            ..Default::default()
        };
        let result2 = update_content(&mut conn, &ctx, update2).unwrap();
        assert_eq!(
            result2.content.blob_cid.as_deref(),
            Some("bafkr4id2xjdxrq4dkfu3cicwchbvdz4rvvwp6qkydx2bein522s4e7lpfe"),
            "blob_cid-only PATCH updates blob_cid"
        );
        assert_eq!(
            result2.content.server_blob_cid.as_deref(),
            Some("bafkr4icc4kmp2xgro7kh2l4p4eav2r6jiz5nhwgz4raph3dkcmq2b5buem"),
            "blob_cid-only PATCH must retain the previously-set serverBlobCid (no clobber)"
        );
    }

    /// A2 proof (RED before the tri-state gate): a row with ONLY
    /// `crdt_converged_at` set — no `dht_anchor_hash`, no `p2p_published_at` —
    /// is the "amber" tier. `MinTrust::Amber` (the serving floor) must admit it;
    /// `MinTrust::Green` (notarized-only, for authority/attribution/economic
    /// reads) must exclude it. A `dht_anchor_hash`-bearing row is admitted by
    /// BOTH. The old binary provenance gate could not express this distinction.
    #[test]
    fn amber_admitted_green_excluded() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");

        let mk = |id: &str| CreateContentInput {
            id: id.to_string(),
            title: id.to_string(),
            description: None,
            content_type: "concept".to_string(),
            content_format: "markdown".to_string(),
            blob_cid: None,
            content_size_bytes: None,
            metadata_json: None,
            reach: "commons".to_string(),
            created_by: None,
            tags: vec![],
            content_body: None,
            dht_anchor_hash: None,
        };

        // Amber row: converged only (no anchor, no publish stamp).
        create_content(&mut conn, &ctx, mk("cid-amber")).unwrap();
        diesel::sql_query(
            "UPDATE content SET crdt_converged_at = datetime('now') WHERE id = 'cid-amber'",
        )
        .execute(&mut conn)
        .unwrap();

        // Green row: DHT-notarized (dht_anchor_hash set at ingest).
        let mut anchored = mk("cid-green");
        anchored.dht_anchor_hash = Some("bafy-notarized-anchor".to_string());
        create_content(&mut conn, &ctx, anchored).unwrap();

        let q = ContentQuery {
            limit: 10,
            ..Default::default()
        };

        // Amber tier admits BOTH the converged row and the notarized row.
        let amber = list_content(&mut conn, &ctx, &q, MinTrust::Amber).unwrap();
        let amber_ids: std::collections::HashSet<&str> =
            amber.iter().map(|c| c.content.id.as_str()).collect();
        assert!(
            amber_ids.contains("cid-amber"),
            "Amber must admit a converged-only row"
        );
        assert!(
            amber_ids.contains("cid-green"),
            "Amber must admit a notarized row"
        );

        // Green tier excludes the bare-converged amber row, admits only notarized.
        let green = list_content(&mut conn, &ctx, &q, MinTrust::Green).unwrap();
        let green_ids: std::collections::HashSet<&str> =
            green.iter().map(|c| c.content.id.as_str()).collect();
        assert!(
            !green_ids.contains("cid-amber"),
            "Green must EXCLUDE a bare-converged (non-notarized) row"
        );
        assert!(
            green_ids.contains("cid-green"),
            "Green must admit a notarized row"
        );

        // Cross-check the same distinction on get_content (single-row path).
        assert!(
            get_content(&mut conn, &ctx, "cid-amber", MinTrust::Amber)
                .unwrap()
                .is_some(),
            "Amber get_content admits the converged row"
        );
        assert!(
            get_content(&mut conn, &ctx, "cid-amber", MinTrust::Green)
                .unwrap()
                .is_none(),
            "Green get_content hides the converged row"
        );
    }

    /// Build a bare SPA-bundle content row (no blob_cid, no provenance) — the
    /// exact pre-deploy state that 404s on the live host today.
    fn mk_bundle(id: &str) -> CreateContentInput {
        CreateContentInput {
            id: id.to_string(),
            title: id.to_string(),
            description: None,
            content_type: "app".to_string(),
            content_format: "spa-bundle".to_string(),
            blob_cid: None,
            content_size_bytes: None,
            metadata_json: None,
            reach: "commons".to_string(),
            created_by: None,
            tags: vec![],
            content_body: None,
            dht_anchor_hash: None,
        }
    }

    /// The app-bundle slug query `lookup_slug_blob_cid` runs (content_format in
    /// the app-bundle set, MinTrust::Amber). Returns the resolved blob_cid for
    /// `id`, or None if the row is below the Amber floor / has no hash.
    fn slug_lookup_amber(
        conn: &mut SqliteConnection,
        ctx: &AppContext,
        id: &str,
    ) -> Option<String> {
        let q = ContentQuery {
            content_format: Some("spa-bundle".to_string()),
            limit: 100,
            ..Default::default()
        };
        list_content(conn, ctx, &q, MinTrust::Amber)
            .unwrap()
            .into_iter()
            .find(|c| c.content.id == id)
            .and_then(|c| c.content.blob_cid.filter(|h| !h.is_empty()))
    }

    /// Amber serving floor: a row at the amber tier (blob_cid + crdt_converged_at
    /// stamped, NEVER dht_anchor_hash) resolves through the SAME query
    /// `lookup_slug_blob_cid` runs (MinTrust::Amber) — so the SPA mount serves
    /// 200 during the convergence window. Amber rows now arise ONLY from the
    /// DocStore reverse-projection drift-heal (`reverse_project_content_doc`),
    /// never from a deploy write (the per-host `deployTier=amber` write was
    /// retired in favor of one conductor-authored head). Authority reads (Green)
    /// still exclude the row — amber is a provisional, un-witnessed signal, never
    /// authoritative.
    #[test]
    fn amber_tier_row_serves_at_amber_floor() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");
        let id = "epr:elohim-host-landing";
        create_content(&mut conn, &ctx, mk_bundle(id)).unwrap();

        // RED: pre-amber the row is below the Amber floor (no provenance marker)
        // → the slug lookup resolves nothing → 404.
        assert_eq!(
            slug_lookup_amber(&mut conn, &ctx, id),
            None,
            "pre-amber: no provenance marker → slug lookup 404s"
        );

        // An amber-tier write at the db layer — what the drift-heal
        // (reverse_project_content_doc) emits: set blob_cid + stamp
        // crdt_converged_at, never dht_anchor_hash.
        let amber = UpdateContentInput {
            id: id.to_string(),
            blob_cid: Some(
                "bafkr4ih3ojcvfq3ib7a6bmqanbmmtbx2tfwjmusaxb42s7ondz53h6ybqi".to_string(),
            ),
            crdt_converged_at: Some(chrono::Utc::now().to_rfc3339()),
            ..Default::default()
        };
        update_content(&mut conn, &ctx, amber).unwrap();

        // Row state: blob_cid + crdt_converged_at set, dht_anchor_hash STILL NULL.
        let row = get_content(&mut conn, &ctx, id, MinTrust::Invisible)
            .unwrap()
            .unwrap();
        assert_eq!(
            row.blob_cid.as_deref(),
            Some("bafkr4ih3ojcvfq3ib7a6bmqanbmmtbx2tfwjmusaxb42s7ondz53h6ybqi")
        );
        assert!(row.crdt_converged_at.is_some(), "amber tier stamped");
        assert!(
            row.dht_anchor_hash.is_none(),
            "amber write must NEVER set dht_anchor_hash (no laundering into notarized)"
        );

        // GREEN: the amber row now resolves at the slug lookup → mount serves 200.
        assert_eq!(
            slug_lookup_amber(&mut conn, &ctx, id),
            Some("bafkr4ih3ojcvfq3ib7a6bmqanbmmtbx2tfwjmusaxb42s7ondz53h6ybqi".to_string()),
            "amber row resolves at the Amber-floor slug lookup → SPA mount serves 200"
        );

        // Defense-in-depth: an authority read at Green must NOT see the amber row.
        let green = list_content(
            &mut conn,
            &ctx,
            &ContentQuery {
                content_format: Some("spa-bundle".to_string()),
                limit: 100,
                ..Default::default()
            },
            MinTrust::Green,
        )
        .unwrap();
        assert!(
            green.iter().all(|c| c.content.id != id),
            "Green (authority/attribution) read must exclude the amber row"
        );
    }

    /// A3 precedence guard: once a row carries a notarized (green) blob_cid, a
    /// later amber write must NOT overwrite it — green wins, amber never the
    /// reverse. The crdt marker may still be stamped (harmless), and the existing
    /// dht_anchor_hash is preserved.
    #[test]
    fn amber_write_never_clobbers_notarized_blob_cid() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");
        let id = "epr:pinned-landing";

        let mut green = mk_bundle(id);
        green.blob_cid =
            Some("bafkr4ih3i5nbafgdpoxkcviahqln4ymai6rqz2d2c67frci5fhcy7jrzhy".to_string());
        green.dht_anchor_hash = Some("bafy-notarized-anchor".to_string());
        create_content(&mut conn, &ctx, green).unwrap();

        // Amber write tries to set a DIFFERENT blob_cid.
        let amber = UpdateContentInput {
            id: id.to_string(),
            blob_cid: Some(
                "bafkr4ih3ojcvfq3ib7a6bmqanbmmtbx2tfwjmusaxb42s7ondz53h6ybqi".to_string(),
            ),
            crdt_converged_at: Some(chrono::Utc::now().to_rfc3339()),
            ..Default::default()
        };
        update_content(&mut conn, &ctx, amber).unwrap();

        let row = get_content(&mut conn, &ctx, id, MinTrust::Invisible)
            .unwrap()
            .unwrap();
        assert_eq!(
            row.blob_cid.as_deref(),
            Some("bafkr4ih3i5nbafgdpoxkcviahqln4ymai6rqz2d2c67frci5fhcy7jrzhy"),
            "amber must NOT clobber a present (notarized) blob_cid"
        );
        assert_eq!(
            row.dht_anchor_hash.as_deref(),
            Some("bafy-notarized-anchor"),
            "existing notarized anchor preserved"
        );
    }

    /// The inverse guard: a GREEN row with NO blob_cid (a half row) is filled
    /// by an amber heal — a NULL is not a notarized hash, and keeping it is
    /// how 72 green half rows on a peer re-"healed" every round for nothing.
    #[test]
    fn amber_write_fills_a_null_blob_cid_on_a_green_row() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");
        let id = "epr:green-half";

        let mut green_half = mk_bundle(id);
        green_half.blob_cid = None;
        green_half.blob_cid =
            Some("bafkr4if364nvypcbneu7np4n7llwde4zzdyccptkkstxtq4pahmzsyusf4".to_string());
        green_half.dht_anchor_hash = Some("bafy-notarized-anchor".to_string());
        create_content(&mut conn, &ctx, green_half).unwrap();

        let amber = UpdateContentInput {
            id: id.to_string(),
            blob_cid: Some(
                "bafkr4if364nvypcbneu7np4n7llwde4zzdyccptkkstxtq4pahmzsyusf4".to_string(),
            ),
            crdt_converged_at: Some(chrono::Utc::now().to_rfc3339()),
            ..Default::default()
        };
        let updated = update_content(&mut conn, &ctx, amber).unwrap();
        assert_eq!(
            updated.content.blob_cid.as_deref(),
            Some("bafkr4if364nvypcbneu7np4n7llwde4zzdyccptkkstxtq4pahmzsyusf4"),
            "an amber heal FILLS an absent blob_cid on a green row"
        );
        assert_eq!(
            updated.content.dht_anchor_hash.as_deref(),
            Some("bafy-notarized-anchor"),
            "the anchor is untouched"
        );
    }

    /// A base plain-content input (no anchor, no provenance) for HEAD-election tests.
    fn mk_plain(id: &str) -> CreateContentInput {
        CreateContentInput {
            id: id.to_string(),
            title: id.to_string(),
            description: None,
            content_type: "concept".to_string(),
            content_format: "markdown".to_string(),
            blob_cid: None,
            content_size_bytes: None,
            metadata_json: None,
            reach: "commons".to_string(),
            created_by: None,
            tags: vec![],
            content_body: None,
            dht_anchor_hash: None,
        }
    }

    /// A slug a release channel owns (`metadata.releaseChannel`) keeps the
    /// pointer its vehicle wrote, whichever other writer comes through this
    /// layer: a converged-doc update, a legacy head's heal. Alpha,
    /// 2026-10-07: the pointer-audit sweep put `lamad-spa` back on a
    /// sixteen-day-old blob fifty seconds after the vehicle moved it. The
    /// head itself still lands — the stamp records the head and drops only
    /// the pointer and its length.
    #[test]
    fn a_slug_a_release_channel_owns_keeps_the_vehicles_pointer_through_every_other_writer() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");
        let mut bound = mk_plain("lamad-spa");
        bound.blob_cid =
            Some("bafkr4igqvctnxf4w7s6fhhqqsgqwppqkrfhysnqm5c5kokkayq5g6yhweu".to_string());
        bound.content_size_bytes = Some(3_097_083);
        bound.metadata_json =
            Some(r#"{"releaseChannel":"runtime:app-bundle:alpha:dev"}"#.to_string());
        create_content(&mut conn, &ctx, bound).unwrap();
        // The legacy head the pipeline once stamped on the slug.
        stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "lamad-spa",
            "uhCkk-legacy-head",
            None,
            None,
            StampMode::Declare,
            None,
        )
        .unwrap();

        // The pointer-audit heal: same head, the record's (old) blob and length.
        let healed = stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "lamad-spa",
            "uhCkk-legacy-head",
            None,
            Some(ContentProjectionPatch {
                blob_cid: Some(
                    "bafkr4ierhab76jbvimllc53lxeh3qikvv34tbgpwg4azc6avqiiqtfnvc4".to_string(),
                ),
                content_size_bytes: Some(42),
                ..Default::default()
            }),
            StampMode::HealCanonical,
            None,
        )
        .unwrap();
        assert_eq!(
            healed,
            StampOutcome::Refreshed,
            "the head itself is still recorded"
        );

        // The converged-doc heal: a blob_cid a peer served before it took the release up.
        update_content(
            &mut conn,
            &ctx,
            UpdateContentInput {
                id: "lamad-spa".to_string(),
                blob_cid: Some(
                    "bafkr4ieyxgutnbkk5cxfnrsac6ezdoc6gkmt3ru2dzikyaravzcs6egqim".to_string(),
                ),
                crdt_converged_at: Some("2026-10-07T21:08:41Z".to_string()),
                ..Default::default()
            },
        )
        .unwrap();

        let row = get_content(&mut conn, &ctx, "lamad-spa", MinTrust::Invisible)
            .unwrap()
            .unwrap();
        assert_eq!(
            row.blob_cid.as_deref(),
            Some("bafkr4igqvctnxf4w7s6fhhqqsgqwppqkrfhysnqm5c5kokkayq5g6yhweu")
        );
        assert_eq!(
            row.blob_cid.as_deref(),
            Some("bafkr4igqvctnxf4w7s6fhhqqsgqwppqkrfhysnqm5c5kokkayq5g6yhweu")
        );
        assert_eq!(row.content_size_bytes, Some(3_097_083));
        assert_eq!(
            row.declared_head_action_hash.as_deref(),
            Some("uhCkk-legacy-head")
        );

        // The vehicle's own write path is untouched: it points the slug at the release.
        apply_content_patch_fields(
            &mut conn,
            &ctx,
            "lamad-spa",
            &ContentProjectionPatch {
                blob_cid: Some(
                    "bafkr4ibqihh6itogjs4fibq5ajs2gr3pvfofsuq44vhc45urzo3r5wluxq".to_string(),
                ),
                content_size_bytes: Some(7),
                ..Default::default()
            },
        )
        .unwrap();
        let row = get_content(&mut conn, &ctx, "lamad-spa", MinTrust::Invisible)
            .unwrap()
            .unwrap();
        assert_eq!(
            row.blob_cid.as_deref(),
            Some("bafkr4ibqihh6itogjs4fibq5ajs2gr3pvfofsuq44vhc45urzo3r5wluxq")
        );

        // An unbound row keeps the ordinary semantics: the heal lands.
        create_content(&mut conn, &ctx, mk_plain("plain")).unwrap();
        stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "plain",
            "uhCkk-P",
            None,
            None,
            StampMode::Declare,
            None,
        )
        .unwrap();
        stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "plain",
            "uhCkk-P",
            None,
            Some(ContentProjectionPatch {
                blob_cid: Some(
                    "bafkr4iallkqy464rfgndv6mytxk25w6pewk5drke4kecszersh7kdzjqpm".to_string(),
                ),
                content_size_bytes: Some(9),
                ..Default::default()
            }),
            StampMode::HealCanonical,
            None,
        )
        .unwrap();
        let row = get_content(&mut conn, &ctx, "plain", MinTrust::Invisible)
            .unwrap()
            .unwrap();
        assert_eq!(
            row.blob_cid.as_deref(),
            Some("bafkr4iallkqy464rfgndv6mytxk25w6pewk5drke4kecszersh7kdzjqpm")
        );
    }

    /// HEAD-election (i), `Declare` mode: unchanged behavior — the committed
    /// action advances `declared_head_action_hash` alongside `dht_anchor_hash`.
    /// This is the regression guard for the DELIBERATE channels (the HTTP
    /// re-notarize PATCH); the adopt-before-author fix must not disarm them.
    #[test]
    fn accepted_content_snapshot_projects_both_bundle_heads() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");
        for id in ["new-app", "existing-app"] {
            if id == "existing-app" {
                create_content(&mut conn, &ctx, mk_plain(id)).unwrap();
            }
            upsert_with_anchor(
                &mut conn,
                &ctx,
                id,
                ContentProjectionPatch {
                    blob_cid: Some("bafkr4ibmdgpenv3fqaejon6uhzwxkret72mezrxhn356k7eogjqjzaaimi".into()),
                    metadata_json: Some(r#"{"serverBlobCid":"bafkr4iefvth2jsdt7a22dqadp4ygyw2qhs65dirv6k775is65geyeaaf4m","keep":1}"#.into()),
                    ..Default::default()
                },
                "uhCkk-canonical",
                HeadElection::Declare,
            )
            .unwrap();
            let row = get_content(&mut conn, &ctx, id, MinTrust::Invisible)
                .unwrap()
                .unwrap();
            assert_eq!(
                row.blob_cid.as_deref(),
                Some("bafkr4ibmdgpenv3fqaejon6uhzwxkret72mezrxhn356k7eogjqjzaaimi")
            );
            assert_eq!(
                row.server_blob_cid.as_deref(),
                Some("bafkr4iefvth2jsdt7a22dqadp4ygyw2qhs65dirv6k775is65geyeaaf4m")
            );
            upsert_with_anchor(
                &mut conn,
                &ctx,
                id,
                ContentProjectionPatch {
                    metadata_json: Some("{}".into()),
                    ..Default::default()
                },
                "uhCkk-next",
                HeadElection::Declare,
            )
            .unwrap();
            let row = get_content(&mut conn, &ctx, id, MinTrust::Invisible)
                .unwrap()
                .unwrap();
            assert_eq!(
                row.server_blob_cid, None,
                "canonical removal clears obsolete server code"
            );
        }
    }

    #[test]
    fn upsert_with_anchor_sets_declared_head() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");

        create_content(&mut conn, &ctx, mk_plain("cid-head")).unwrap();
        let pre = get_content(&mut conn, &ctx, "cid-head", MinTrust::Invisible)
            .unwrap()
            .unwrap();
        assert!(
            pre.declared_head_action_hash.is_none(),
            "no declared head before the first own-conductor projection"
        );

        upsert_with_anchor(
            &mut conn,
            &ctx,
            "cid-head",
            ContentProjectionPatch {
                title: Some("Head v2".to_string()),
                ..Default::default()
            },
            "uhCkk-head-action-1",
            HeadElection::Declare,
        )
        .unwrap();

        let row = get_content(&mut conn, &ctx, "cid-head", MinTrust::Invisible)
            .unwrap()
            .unwrap();
        assert_eq!(row.dht_anchor_hash.as_deref(), Some("uhCkk-head-action-1"));
        assert_eq!(
            row.declared_head_action_hash.as_deref(),
            Some("uhCkk-head-action-1"),
            "Declare mode must advance declared_head_action_hash to the committed action"
        );
        assert_eq!(row.title, "Head v2", "patch value field still applied");
    }

    /// Adopt-before-author (a): `PreserveExistingDeclaration` on a row that
    /// ALREADY carries a declaration stamps the anchor and leaves BOTH
    /// declaration columns untouched.
    ///
    /// This is the exact shape of the live defect: peer B had adopted alpha-A's
    /// canonical head for `elohim-host-landing`, then its own restart sweep
    /// re-authored a local root and the projection crowned that root — silently
    /// un-adopting A's head. The anchor may move (that IS what the sweep
    /// healed); the crown may not.
    #[test]
    fn preserve_election_leaves_an_existing_declaration_untouched() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");
        let id = "elohim-host-landing";

        create_content(&mut conn, &ctx, mk_plain(id)).unwrap();
        // Peer B adopted alpha-A's canonical head, ordering and all.
        stamp_declared_head(
            &mut conn,
            &ctx,
            id,
            "uhCkk-ALPHA-A-CANONICAL",
            Some(1_753_000_000_000_000),
            None,
        )
        .unwrap();

        // A restart's re-anchor sweep re-authors a LOCAL root.
        upsert_with_anchor(
            &mut conn,
            &ctx,
            id,
            ContentProjectionPatch {
                title: Some("Re-authored on boot".to_string()),
                ..Default::default()
            },
            "uhCkk-LOCAL-REAUTHORED-ROOT",
            HeadElection::PreserveExistingDeclaration,
        )
        .unwrap();

        let row = get_content(&mut conn, &ctx, id, MinTrust::Invisible)
            .unwrap()
            .unwrap();
        assert_eq!(
            row.dht_anchor_hash.as_deref(),
            Some("uhCkk-LOCAL-REAUTHORED-ROOT"),
            "the anchor still advances — the row IS now witnessed locally"
        );
        assert_eq!(
            row.declared_head_action_hash.as_deref(),
            Some("uhCkk-ALPHA-A-CANONICAL"),
            "the adopted canonical head must survive a local re-author"
        );
        assert_eq!(
            row.declared_head_at,
            Some(1_753_000_000_000_000),
            "declaration ORDERING must survive too — NULLing it silently disarms \
             every later heal-monotonicity check"
        );
        assert_eq!(row.title, "Re-authored on boot", "value fields still patch");
    }

    #[test]
    fn late_preserved_snapshot_cannot_replace_canonical_browser_or_server() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");
        let patch = |browser: &str, server: &str| ContentProjectionPatch {
            blob_cid: Some(browser.into()),
            metadata_json: Some(format!(r#"{{"serverBlobCid":"{server}"}}"#)),
            ..Default::default()
        };
        upsert_with_anchor(
            &mut conn,
            &ctx,
            "app",
            patch("browser-new", "server-new"),
            "head-new",
            HeadElection::Declare,
        )
        .unwrap();
        upsert_with_anchor(
            &mut conn,
            &ctx,
            "app",
            patch("browser-old", "server-old"),
            "head-old",
            HeadElection::PreserveExistingDeclaration,
        )
        .unwrap();
        let row = get_content(&mut conn, &ctx, "app", MinTrust::Invisible)
            .unwrap()
            .unwrap();
        assert_eq!(row.declared_head_action_hash.as_deref(), Some("head-new"));
        assert_eq!(row.blob_cid.as_deref(), Some("browser-new"));
        assert_eq!(row.server_blob_cid.as_deref(), Some("server-new"));
        assert!(row.metadata_json.unwrap().contains("server-new"));

        // Re-delivery of the elected snapshot may repair its projection.
        upsert_with_anchor(
            &mut conn,
            &ctx,
            "app",
            patch("browser-new", "server-new"),
            "head-new",
            HeadElection::PreserveExistingDeclaration,
        )
        .unwrap();
        // An undeclared row still accepts its first witnessed snapshot.
        upsert_with_anchor(
            &mut conn,
            &ctx,
            "fresh",
            patch("browser-first", "server-first"),
            "head-first",
            HeadElection::PreserveExistingDeclaration,
        )
        .unwrap();
        let fresh = get_content(&mut conn, &ctx, "fresh", MinTrust::Invisible)
            .unwrap()
            .unwrap();
        assert_eq!(fresh.server_blob_cid.as_deref(), Some("server-first"));
        assert_eq!(fresh.blob_cid.as_deref(), Some("browser-first"));
        assert!(fresh.declared_head_action_hash.is_none());
    }

    /// content-body-travels: the body is a serving field like the pointer. A
    /// late local snapshot under a DIFFERENT declared head cannot put its body
    /// back; the elected version's body, re-delivered, can.
    #[test]
    fn late_preserved_snapshot_cannot_replace_the_declared_body() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");
        let patch = |body: &str| ContentProjectionPatch {
            content_body: body_from_verified_entry(body, None),
            ..Default::default()
        };
        upsert_with_anchor(
            &mut conn,
            &ctx,
            "psalm",
            patch("elected body"),
            "head-new",
            HeadElection::Declare,
        )
        .unwrap();
        upsert_with_anchor(
            &mut conn,
            &ctx,
            "psalm",
            patch("stale body"),
            "head-old",
            HeadElection::PreserveExistingDeclaration,
        )
        .unwrap();
        let body = |conn: &mut SqliteConnection| {
            get_content(conn, &ctx, "psalm", MinTrust::Invisible)
                .unwrap()
                .unwrap()
                .content_body
        };
        assert_eq!(body(&mut conn).as_deref(), Some("elected body"));

        upsert_with_anchor(
            &mut conn,
            &ctx,
            "psalm",
            patch("elected body, healed"),
            "head-new",
            HeadElection::PreserveExistingDeclaration,
        )
        .unwrap();
        assert_eq!(body(&mut conn).as_deref(), Some("elected body, healed"));
    }

    #[test]
    fn a_divergent_attestation_anchor_cannot_witness_the_declared_body() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");
        for (id, stored, incoming) in [
            ("ordinary", "concept", "attestation:humanness"),
            ("attested", "attestation:humanness", "concept"),
            (
                "two-actions",
                "attestation:humanness",
                "attestation:humanness",
            ),
        ] {
            let patch = |kind: &str, body: &str| ContentProjectionPatch {
                content_type: Some(kind.into()),
                content_body: body_from_verified_entry(body, None),
                ..Default::default()
            };
            upsert_with_anchor(
                &mut conn,
                &ctx,
                id,
                patch(stored, "elected"),
                "declared",
                HeadElection::Declare,
            )
            .unwrap();
            let result = upsert_with_anchor(
                &mut conn,
                &ctx,
                id,
                patch(incoming, "other"),
                "other",
                HeadElection::PreserveExistingDeclaration,
            );
            assert!(matches!(result, Err(StorageError::Validation(_))));
            let row = get_content(&mut conn, &ctx, id, MinTrust::Invisible)
                .unwrap()
                .unwrap();
            assert_eq!(row.content_type, stored);
            assert_eq!(row.content_body.as_deref(), Some("elected"));
            assert_eq!(row.dht_anchor_hash.as_deref(), Some("declared"));
            assert_eq!(row.declared_head_action_hash.as_deref(), Some("declared"));
        }
    }

    /// A declared-head stamp (the adoption / heal channel) writes the verified
    /// entry's body; an empty verified body preserves the column when the
    /// entry has no blob pointer, and CLEARS it when the version moved its
    /// bytes behind a blob (no stale inline text keeps serving).
    #[test]
    fn declared_head_stamp_fills_the_body_and_empty_preserves() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");
        upsert_with_anchor(
            &mut conn,
            &ctx,
            "psalm",
            ContentProjectionPatch {
                content_body: Some(Some("seeded body".into())),
                ..Default::default()
            },
            "head-1",
            HeadElection::PreserveExistingDeclaration,
        )
        .unwrap();
        let stamp_body = |conn: &mut SqliteConnection, body: &str, blob: Option<&str>| {
            stamp_declared_head(
                conn,
                &ctx,
                "psalm",
                "head-1",
                None,
                Some(ContentProjectionPatch {
                    content_body: body_from_verified_entry(body, blob),
                    ..Default::default()
                }),
            )
            .unwrap();
            get_content(conn, &ctx, "psalm", MinTrust::Invisible)
                .unwrap()
                .unwrap()
                .content_body
        };
        assert_eq!(
            stamp_body(&mut conn, "adopted body", None).as_deref(),
            Some("adopted body")
        );

        assert_eq!(body_from_verified_entry("", None), None);
        assert_eq!(
            stamp_body(&mut conn, "", None).as_deref(),
            Some("adopted body"),
            "an empty inline-only body preserves the column"
        );

        assert_eq!(
            body_from_verified_entry(
                "",
                Some("bafkr4ibd7avcsuzi4eliah6f5o43qtb4de6tvdzmgfp7i6x3autnahy7sq")
            ),
            Some(None)
        );
        assert_eq!(body_from_verified_entry("", Some("  ")), None);
        assert_eq!(
            stamp_body(
                &mut conn,
                "",
                Some("bafkr4ibd7avcsuzi4eliah6f5o43qtb4de6tvdzmgfp7i6x3autnahy7sq")
            ),
            None,
            "a version whose bytes live behind a blob clears the stale inline body"
        );
    }

    /// F16 / F17: the rest of the version travels with the body — type,
    /// format, tags and the authored edges its metadata states — and a late
    /// snapshot under a different preserved head carries none of it.
    #[test]
    fn a_verified_version_carries_type_tags_and_edges() {
        use crate::db::diesel_schema::relationships;
        // The full migrated schema: this test needs `relationships` too.
        let pool = crate::test_util::test_pool();
        let mut conn = pool.get().unwrap();
        let ctx = AppContext::new("lamad");
        let version = |ct: &str, tags: &[&str], meta: serde_json::Value| {
            let tags: Vec<String> = tags.iter().map(|t| t.to_string()).collect();
            let meta = meta.to_string();
            ContentProjectionPatch {
                content_type: Some(ct.into()),
                content_format: Some("markdown".into()),
                reach: Some("intimate".into()),
                metadata_json: Some(meta.clone()),
                ..Default::default()
            }
            .carry_verified_version("atom", "body", None, &tags, &meta)
        };
        let edges = |conn: &mut SqliteConnection| -> Vec<(String, String, Option<String>)> {
            relationships::table
                .filter(relationships::source_id.eq("atom"))
                .order(relationships::target_id)
                .select((
                    relationships::target_id,
                    relationships::reach,
                    relationships::metadata_json,
                ))
                .load(conn)
                .unwrap()
        };
        // Insert branch: a first projection lands type, tags and edges.
        upsert_with_anchor(
            &mut conn,
            &ctx,
            "atom",
            version(
                "exercise",
                &["a"],
                serde_json::json!({"relationships": [
                    {"type": "RELATES_TO", "targetId": "t1", "role": "anchor"},
                    {"type": "RELATES_TO", "targetId": "t2"},
                ]}),
            ),
            "head-1",
            HeadElection::Declare,
        )
        .unwrap();
        let row = get_content_with_tags(&mut conn, &ctx, "atom", MinTrust::Invisible)
            .unwrap()
            .unwrap();
        assert_eq!(row.content.content_type, "exercise");
        assert_eq!(row.tags, vec!["a".to_string()]);
        let got = edges(&mut conn);
        assert_eq!(got.len(), 2);
        assert!(
            got.iter().all(|e| e.1 == "intimate"),
            "edge reach = source reach"
        );
        assert_eq!(got[0].2.as_deref(), Some(r#"{"role":"anchor"}"#));

        // Update branch: retyped, retagged, one edge dropped.
        upsert_with_anchor(
            &mut conn,
            &ctx,
            "atom",
            version(
                "discussion",
                &["b", "c"],
                serde_json::json!({"relationships": [
                    {"type": "RELATES_TO", "targetId": "t1", "role": "callback"},
                ]}),
            ),
            "head-2",
            HeadElection::Declare,
        )
        .unwrap();
        let row = get_content_with_tags(&mut conn, &ctx, "atom", MinTrust::Invisible)
            .unwrap()
            .unwrap();
        assert_eq!(row.content.content_type, "discussion");
        let mut tags = row.tags.clone();
        tags.sort();
        assert_eq!(tags, vec!["b".to_string(), "c".to_string()]);
        let got = edges(&mut conn);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].2.as_deref(), Some(r#"{"role":"callback"}"#));

        // A late snapshot under a different preserved head carries nothing.
        upsert_with_anchor(
            &mut conn,
            &ctx,
            "atom",
            version("exercise", &["z"], serde_json::json!({"relationships": []})),
            "head-old",
            HeadElection::PreserveExistingDeclaration,
        )
        .unwrap();
        let row = get_content_with_tags(&mut conn, &ctx, "atom", MinTrust::Invisible)
            .unwrap()
            .unwrap();
        assert_eq!(row.content.content_type, "discussion");
        assert_eq!(edges(&mut conn).len(), 1);

        // An entry that states no `relationships` key leaves the edges alone.
        upsert_with_anchor(
            &mut conn,
            &ctx,
            "atom",
            version("discussion", &["b", "c"], serde_json::json!({})),
            "head-2",
            HeadElection::Declare,
        )
        .unwrap();
        assert_eq!(edges(&mut conn).len(), 1);
    }

    /// Adopt-before-author (b): `PreserveExistingDeclaration` on an UNDECLARED
    /// row stamps the anchor and leaves the row still undeclared.
    ///
    /// Deliberate: a self-authored root is not an election. Leaving the crown
    /// empty is what lets a later canonical declaration win OUTRIGHT rather than
    /// being refused as "row already declared" (`StampOutcome::SkippedDeclared`).
    #[test]
    fn preserve_election_does_not_create_a_declaration() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");
        let id = "cid-fresh-heal";

        create_content(&mut conn, &ctx, mk_plain(id)).unwrap();
        upsert_with_anchor(
            &mut conn,
            &ctx,
            id,
            ContentProjectionPatch::default(),
            "uhCkk-HEAL-AUTHORED",
            HeadElection::PreserveExistingDeclaration,
        )
        .unwrap();

        let row = get_content(&mut conn, &ctx, id, MinTrust::Invisible)
            .unwrap()
            .unwrap();
        assert_eq!(
            row.dht_anchor_hash.as_deref(),
            Some("uhCkk-HEAL-AUTHORED"),
            "anchor stamped — the row reaches trust=green (which gates on the \
             ANCHOR, not the declaration)"
        );
        assert!(
            row.declared_head_action_hash.is_none(),
            "a heal-class author must NOT crown itself"
        );
        assert!(row.declared_head_at.is_none());

        // And the defensive INSERT branch behaves identically.
        upsert_with_anchor(
            &mut conn,
            &ctx,
            "cid-never-seeded",
            ContentProjectionPatch {
                title: Some("Authored on a peer that never seeded".to_string()),
                ..Default::default()
            },
            "uhCkk-INSERTED",
            HeadElection::PreserveExistingDeclaration,
        )
        .unwrap();
        let inserted = get_content(&mut conn, &ctx, "cid-never-seeded", MinTrust::Invisible)
            .unwrap()
            .unwrap();
        assert_eq!(inserted.dht_anchor_hash.as_deref(), Some("uhCkk-INSERTED"));
        assert!(
            inserted.declared_head_action_hash.is_none(),
            "the insert branch must respect the election too — it is the same \
             heal-class write on a row that simply did not exist yet"
        );
    }

    /// The inventory a peer advertises carries its DECLARATION alongside its
    /// anchor, and never advertises an empty-string declaration as a hint.
    #[test]
    fn anchor_inventory_advertises_the_declaration() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");

        let mut declared = mk_plain("cid-declared");
        declared.dht_anchor_hash = Some("uhCkk-anchor".to_string());
        create_content(&mut conn, &ctx, declared).unwrap();
        stamp_declared_head(
            &mut conn,
            &ctx,
            "cid-declared",
            "uhCkk-CANONICAL",
            Some(1_753_000_000_000_000),
            None,
        )
        .unwrap();

        let mut anchored_only = mk_plain("cid-anchored-only");
        anchored_only.dht_anchor_hash = Some("uhCkk-anchor-2".to_string());
        create_content(&mut conn, &ctx, anchored_only).unwrap();

        let (rows, _total) = list_content_anchor_inventory(&mut conn, &ctx, 0, 100).unwrap();

        let declared_row = rows
            .iter()
            .find(|r| r.id == "cid-declared")
            .expect("declared row advertised");
        assert_eq!(
            declared_row.declared_head_action_hash.as_deref(),
            Some("uhCkk-CANONICAL"),
            "a peer must advertise its declaration so a restarting peer can ADOPT it"
        );
        assert_eq!(declared_row.declared_head_at, Some(1_753_000_000_000_000));

        let plain_row = rows
            .iter()
            .find(|r| r.id == "cid-anchored-only")
            .expect("anchored-only row advertised");
        assert!(
            plain_row.declared_head_action_hash.is_none(),
            "anchored-but-undeclared advertises no hint — it has no crown to offer"
        );
    }

    /// HEAD-election (ii): `stamp_declared_head` stamps an EXISTING row (both hashes)
    /// and returns `Ok(false)` (no insert) for a missing row; re-stamp is idempotent.
    #[test]
    fn declared_heads_for_batches_the_skipped_declared_predicate() {
        // The reconcile discovery leg classifies a whole sweep's divergence on
        // this one query, so it must agree EXACTLY with the per-id
        // `declared_head_for` that `stamp_declared_head_mode` consults before
        // returning `SkippedDeclared` — a row in the map is a row heal is
        // forbidden to move.
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");

        create_content(&mut conn, &ctx, mk_plain("declared")).unwrap();
        create_content(&mut conn, &ctx, mk_plain("undeclared")).unwrap();
        stamp_declared_head(&mut conn, &ctx, "declared", "uhCkk-head-1", None, None).unwrap();

        let ids = vec![
            "declared".to_string(),
            "undeclared".to_string(),
            "no-such-row".to_string(),
        ];
        let map = declared_heads_for(&mut conn, &ctx, &ids).unwrap();

        assert_eq!(
            map.get("declared").map(String::as_str),
            Some("uhCkk-head-1")
        );
        assert!(
            !map.contains_key("undeclared"),
            "an undeclared row has nothing local to preserve — heal MAY fill it"
        );
        assert!(
            !map.contains_key("no-such-row"),
            "a missing row is absence, not a declaration"
        );

        // Agreement with the per-id predicate, both directions.
        for id in ["declared", "undeclared", "no-such-row"] {
            assert_eq!(
                declared_head_for(&mut conn, &ctx, id).unwrap(),
                map.get(id).cloned(),
                "batch and per-id predicates disagree on {id}"
            );
        }
    }

    #[test]
    fn stamp_declared_head_stamps_existing_and_false_for_missing() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");

        // Missing row → Ok(false), no fabrication.
        let missing =
            stamp_declared_head(&mut conn, &ctx, "cid-absent", "uhCkk-x", None, None).unwrap();
        assert!(
            !missing,
            "stamp on a missing row must return Ok(false) and NOT insert"
        );
        assert!(
            get_content(&mut conn, &ctx, "cid-absent", MinTrust::Invisible)
                .unwrap()
                .is_none(),
            "stamp must never fabricate a row"
        );

        // Existing row → Ok(true), both hashes set to the verified head.
        create_content(&mut conn, &ctx, mk_plain("cid-present")).unwrap();
        let stamped =
            stamp_declared_head(&mut conn, &ctx, "cid-present", "uhCkk-head-9", None, None)
                .unwrap();
        assert!(stamped, "stamp on an existing row must return Ok(true)");

        let row = get_content(&mut conn, &ctx, "cid-present", MinTrust::Invisible)
            .unwrap()
            .unwrap();
        assert_eq!(
            row.declared_head_action_hash.as_deref(),
            Some("uhCkk-head-9")
        );
        assert_eq!(
            row.dht_anchor_hash.as_deref(),
            Some("uhCkk-head-9"),
            "a verified stamp is a green write — it advances the notary anchor too"
        );

        // Idempotent re-stamp still returns Ok(true).
        let restamped =
            stamp_declared_head(&mut conn, &ctx, "cid-present", "uhCkk-head-9", None, None)
                .unwrap();
        assert!(restamped, "idempotent re-stamp returns Ok(true)");
    }

    /// A head THIS node's own conductor resolved as canonical is the liveness
    /// observation `AnchorState::Live` names, so the adopt stamp records it —
    /// on the fill, and again on the same-head refresh that heals a row
    /// stamped before the verdict was carried (fleet 2026-10-05: an adopted
    /// row read `unverified` forever).
    #[test]
    fn own_conductor_canonical_stamp_marks_the_anchor_live() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");
        create_content(&mut conn, &ctx, mk_plain("adopted")).unwrap();
        assert_eq!(
            anchor_state_of(&mut conn, &ctx, "adopted"),
            AnchorState::Unverified
        );

        let filled = stamp_own_conductor_canonical_head(
            &mut conn,
            &ctx,
            "adopted",
            "uhCkk-head",
            None,
            None,
            None,
        )
        .unwrap();
        assert_eq!(filled, StampOutcome::Stamped);
        assert_eq!(
            anchor_state_of(&mut conn, &ctx, "adopted"),
            AnchorState::Live
        );

        // A row stamped WITHOUT the witness (the pre-fix fleet state) is healed
        // by the next own-conductor answer for the head it already holds.
        create_content(&mut conn, &ctx, mk_plain("stamped-before")).unwrap();
        stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "stamped-before",
            "uhCkk-old-stamp",
            None,
            None,
            StampMode::HealCanonical,
            None,
        )
        .unwrap();
        assert_eq!(
            anchor_state_of(&mut conn, &ctx, "stamped-before"),
            AnchorState::Unverified
        );
        let refreshed = stamp_own_conductor_canonical_head(
            &mut conn,
            &ctx,
            "stamped-before",
            "uhCkk-old-stamp",
            None,
            None,
            None,
        )
        .unwrap();
        assert_eq!(refreshed, StampOutcome::Refreshed);
        assert_eq!(
            anchor_state_of(&mut conn, &ctx, "stamped-before"),
            AnchorState::Live
        );
    }

    /// The plain stamp carries no liveness observation — it is what a courier's
    /// evidence, a signal or a declare route writes through — so it must leave
    /// `dht_anchor_state` exactly as it found it, in every mode.
    #[test]
    fn a_stamp_without_the_own_conductor_witness_leaves_anchor_state_alone() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");
        for (id, mode) in [
            ("peer-heal", StampMode::HealCanonical),
            ("peer-gapfill", StampMode::GapFill),
            ("peer-declare", StampMode::Declare),
        ] {
            create_content(&mut conn, &ctx, mk_plain(id)).unwrap();
            let outcome = stamp_declared_head_mode(
                &mut conn,
                &ctx,
                id,
                "uhCkk-peer-named",
                None,
                None,
                mode,
                None,
            )
            .unwrap();
            assert_eq!(outcome, StampOutcome::Stamped, "{id}");
            assert_eq!(
                anchor_state_of(&mut conn, &ctx, id),
                AnchorState::Unverified,
                "{id}: a stamp with no own-conductor witness must not claim liveness"
            );
        }
    }

    /// The verdict is about an action hash. A stamp that MOVES the anchor
    /// without an own-conductor witness must not leave `live` standing for a
    /// hash nobody here resolved; a same-hash stamp must never clear it.
    #[test]
    fn a_witnessless_move_clears_the_verdict_and_a_same_hash_stamp_keeps_it() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");
        create_content(&mut conn, &ctx, mk_plain("row")).unwrap();
        stamp_own_conductor_canonical_head(&mut conn, &ctx, "row", "uhCkk-A", None, None, None)
            .unwrap();
        assert_eq!(anchor_state_of(&mut conn, &ctx, "row"), AnchorState::Live);

        // Same hash, plain stamp, every mode: still live.
        for mode in [
            StampMode::Declare,
            StampMode::LegacySignal,
            StampMode::HealCanonical,
            StampMode::GapFill,
        ] {
            assert_eq!(
                stamp_declared_head_mode(&mut conn, &ctx, "row", "uhCkk-A", None, None, mode, None)
                    .unwrap(),
                StampOutcome::Refreshed,
                "{mode:?}"
            );
            assert_eq!(
                anchor_state_of(&mut conn, &ctx, "row"),
                AnchorState::Live,
                "{mode:?}: a same-hash stamp must never clear the verdict"
            );
        }

        // A peer-sourced MOVE to a different hash: the old verdict does not
        // transfer to the new anchor.
        assert_eq!(
            stamp_declared_head_mode(
                &mut conn,
                &ctx,
                "row",
                "uhCkk-B",
                None,
                None,
                StampMode::Declare,
                None
            )
            .unwrap(),
            StampOutcome::Stamped
        );
        let row = get_content(&mut conn, &ctx, "row", MinTrust::Invisible)
            .unwrap()
            .unwrap();
        assert_eq!(row.dht_anchor_hash.as_deref(), Some("uhCkk-B"));
        assert_eq!(
            AnchorState::from_column(row.dht_anchor_state.as_deref()),
            AnchorState::Unverified
        );
        assert!(row.dht_anchor_checked_at.is_none());

        // A `dead` verdict about the old hash does not transfer either.
        mark_anchor_state(&mut conn, &ctx, &["row".to_string()], AnchorState::Dead).unwrap();
        stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "row",
            "uhCkk-C",
            None,
            None,
            StampMode::Declare,
            None,
        )
        .unwrap();
        assert_eq!(
            anchor_state_of(&mut conn, &ctx, "row"),
            AnchorState::Unverified
        );

        // A refused move changes nothing, the verdict included.
        stamp_own_conductor_canonical_head(&mut conn, &ctx, "row", "uhCkk-C", None, None, None)
            .unwrap();
        assert_eq!(
            stamp_declared_head_mode(
                &mut conn,
                &ctx,
                "row",
                "uhCkk-D",
                None,
                None,
                StampMode::GapFill,
                None
            )
            .unwrap(),
            StampOutcome::SkippedDeclared
        );
        assert_eq!(anchor_state_of(&mut conn, &ctx, "row"), AnchorState::Live);
    }

    /// THE AUTHORING NODE'S ORDER. The commit projection marks the row live
    /// (`upsert_with_anchor`); the node's own `ContentHeadDeclared` then stamps
    /// the SAME action — through the plain stamp on the legacy unordered arm,
    /// through the own-conductor stamp on the ordered arm (which re-resolves
    /// the head before stamping). Neither may cost the row its verdict.
    #[test]
    fn the_authoring_nodes_commit_then_declare_sequence_stays_live() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");
        create_content(&mut conn, &ctx, mk_plain("authored")).unwrap();
        upsert_with_anchor(
            &mut conn,
            &ctx,
            "authored",
            ContentProjectionPatch::default(),
            "uhCkk-authored-1",
            HeadElection::Declare,
        )
        .unwrap();
        assert_eq!(
            anchor_state_of(&mut conn, &ctx, "authored"),
            AnchorState::Live
        );

        // Legacy unordered signal arm: same hash, no witness of its own.
        stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "authored",
            "uhCkk-authored-1",
            None,
            None,
            StampMode::LegacySignal,
            None,
        )
        .unwrap();
        assert_eq!(
            anchor_state_of(&mut conn, &ctx, "authored"),
            AnchorState::Live
        );

        // Ordered signal arm: the own conductor re-resolved this exact head.
        stamp_own_conductor_canonical_head(
            &mut conn,
            &ctx,
            "authored",
            "uhCkk-authored-1",
            None,
            Some(ContentProjectionPatch::default()),
            Some(CanonicalOrdering::new(10, true)),
        )
        .unwrap();
        assert_eq!(
            anchor_state_of(&mut conn, &ctx, "authored"),
            AnchorState::Live
        );

        // The next version: commit projection first, then the declaration.
        upsert_with_anchor(
            &mut conn,
            &ctx,
            "authored",
            ContentProjectionPatch::default(),
            "uhCkk-authored-2",
            HeadElection::Declare,
        )
        .unwrap();
        stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "authored",
            "uhCkk-authored-2",
            None,
            None,
            StampMode::Declare,
            None,
        )
        .unwrap();
        let row = get_content(&mut conn, &ctx, "authored", MinTrust::Invisible)
            .unwrap()
            .unwrap();
        assert_eq!(row.dht_anchor_hash.as_deref(), Some("uhCkk-authored-2"));
        assert_eq!(
            AnchorState::from_column(row.dht_anchor_state.as_deref()),
            AnchorState::Live
        );
    }

    /// THE STAGING DECLARATION BENEATH AN EARNED HEAD. An author PATCH whose
    /// version is only the election's staging candidate projects with
    /// `PreserveExistingDeclaration`: the canonical projection stays on the
    /// earned winner A (its declaration, ordering and version fields), the
    /// anchor records the authored action B, re-declaring A is an idempotent
    /// same-head refresh (never the B->A move that 409'd), and promoting B to
    /// earned later moves the projection to B.
    #[test]
    fn a_staging_candidate_patch_leaves_the_earned_projection_on_the_winner() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");
        create_content(&mut conn, &ctx, mk_plain("slug")).unwrap();
        let earned_a = CanonicalOrdering::new(10, true);
        let patch = |blob: &str| ContentProjectionPatch {
            blob_cid: Some(blob.to_string()),
            ..ContentProjectionPatch::default()
        };
        stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "slug",
            "uhCkk-A",
            Some(10),
            Some(patch("blob-A")),
            StampMode::HealCanonical,
            Some(earned_a),
        )
        .unwrap();

        // B's PATCH: the election named A the winner and B the candidate.
        upsert_with_anchor(
            &mut conn,
            &ctx,
            "slug",
            patch("blob-B"),
            "uhCkk-B",
            HeadElection::PreserveExistingDeclaration,
        )
        .unwrap();
        let row = get_content(&mut conn, &ctx, "slug", MinTrust::Invisible)
            .unwrap()
            .unwrap();
        assert_eq!(row.dht_anchor_hash.as_deref(), Some("uhCkk-B"));
        assert_eq!(row.declared_head_action_hash.as_deref(), Some("uhCkk-A"));
        assert_eq!(row.blob_cid.as_deref(), Some("blob-A"));

        // The follow-up declare of the winner is a same-head refresh.
        let refresh = stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "slug",
            "uhCkk-A",
            Some(10),
            Some(patch("blob-A")),
            StampMode::HealCanonical,
            Some(earned_a),
        )
        .unwrap();
        assert_ne!(refresh, StampOutcome::SkippedStale);
        let row = get_content(&mut conn, &ctx, "slug", MinTrust::Invisible)
            .unwrap()
            .unwrap();
        assert_eq!(row.declared_head_action_hash.as_deref(), Some("uhCkk-A"));

        // Promotion: B earned later moves the projection.
        let promoted = stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "slug",
            "uhCkk-B",
            Some(20),
            Some(patch("blob-B")),
            StampMode::HealCanonical,
            Some(CanonicalOrdering::new(20, true)),
        )
        .unwrap();
        assert_ne!(promoted, StampOutcome::SkippedStale);
        let row = get_content(&mut conn, &ctx, "slug", MinTrust::Invisible)
            .unwrap()
            .unwrap();
        assert_eq!(row.declared_head_action_hash.as_deref(), Some("uhCkk-B"));
        assert_eq!(row.blob_cid.as_deref(), Some("blob-B"));
    }

    /// The verify-only mark and the unverified inventory the anchor-verify
    /// pass pages through: hash-exact, keyset-ordered, and shrinking as rows
    /// are confirmed.
    #[test]
    fn unverified_anchored_rows_are_listed_by_cursor_and_confirmed_by_exact_hash() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");
        for id in ["a", "b", "c"] {
            create_content(&mut conn, &ctx, mk_plain(id)).unwrap();
            stamp_declared_head_mode(
                &mut conn,
                &ctx,
                id,
                &format!("uhCkk-{id}"),
                None,
                None,
                StampMode::Declare,
                None,
            )
            .unwrap();
        }
        create_content(&mut conn, &ctx, mk_plain("unanchored")).unwrap();
        assert_eq!(count_unverified_anchored(&mut conn, &ctx).unwrap(), 3);

        let first = list_unverified_anchored(&mut conn, &ctx, None, 2).unwrap();
        assert_eq!(first.len(), 2);
        assert!(
            (first[0].updated_at.as_str(), first[0].id.as_str())
                > (first[1].updated_at.as_str(), first[1].id.as_str()),
            "the page walks newest first"
        );
        let last = first.last().unwrap();
        let rest = list_unverified_anchored(&mut conn, &ctx, Some((&last.updated_at, &last.id)), 2)
            .unwrap();
        assert_eq!(rest.len(), 1);
        let mut seen: Vec<_> = first.iter().chain(&rest).map(|r| r.id.clone()).collect();
        seen.sort();
        assert_eq!(seen, ["a", "b", "c"]);

        // A different hash confirms nothing; the exact hash does.
        assert!(!confirm_anchor_live(&mut conn, &ctx, "a", "uhCkk-other").unwrap());
        assert_eq!(
            anchor_state_of(&mut conn, &ctx, "a"),
            AnchorState::Unverified
        );
        assert!(confirm_anchor_live(&mut conn, &ctx, "a", "uhCkk-a").unwrap());
        assert_eq!(anchor_state_of(&mut conn, &ctx, "a"), AnchorState::Live);
        assert_eq!(count_unverified_anchored(&mut conn, &ctx).unwrap(), 2);
        assert!(list_unverified_anchored(&mut conn, &ctx, None, 0)
            .unwrap()
            .is_empty());
    }

    /// A refused move writes nothing — the verdict included. The row's anchor
    /// is then NOT the hash the conductor resolved, so calling it live would be
    /// a claim about a different action.
    #[test]
    fn own_conductor_stamp_refused_as_stale_does_not_mark_live() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");
        create_content(&mut conn, &ctx, mk_plain("held")).unwrap();
        stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "held",
            "uhCkk-current",
            None,
            None,
            StampMode::Declare,
            None,
        )
        .unwrap();

        // A different head with no ordering on either side: `HealCanonical`
        // refuses the move rather than guessing.
        let refused = stamp_own_conductor_canonical_head(
            &mut conn,
            &ctx,
            "held",
            "uhCkk-unordered-other",
            None,
            Some(ContentProjectionPatch::default()),
            None,
        )
        .unwrap();
        assert_eq!(refused, StampOutcome::SkippedStale);
        let row = get_content(&mut conn, &ctx, "held", MinTrust::Invisible)
            .unwrap()
            .unwrap();
        assert_eq!(row.dht_anchor_hash.as_deref(), Some("uhCkk-current"));
        assert_eq!(
            AnchorState::from_column(row.dht_anchor_state.as_deref()),
            AnchorState::Unverified
        );

        // No row at all: nothing is fabricated and nothing is marked.
        assert_eq!(
            stamp_own_conductor_canonical_head(
                &mut conn, &ctx, "absent", "uhCkk-x", None, None, None
            )
            .unwrap(),
            StampOutcome::NoRow
        );
    }

    /// HEAD-election (iv) — the boot-resurrection guard (2026-07-11 20:42:40
    /// regression): a GapFill stamp must NEVER move a row that already carries
    /// a DIFFERENT declared head (a fresh-boot conductor resolve falls through
    /// to the root-author election and would resurrect the superseded head);
    /// Declare mode still moves it, and GapFill still fills an undeclared row.
    #[test]
    fn gapfill_stamp_never_resurrects_over_a_declared_head() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");
        create_content(&mut conn, &ctx, mk_plain("cid-declared")).unwrap();

        // GapFill on an UNDECLARED row fills it (heal's legitimate job).
        let filled = stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "cid-declared",
            "uhCkk-canonical-NEW",
            None,
            None,
            StampMode::GapFill,
            None,
        )
        .unwrap();
        assert_eq!(filled, StampOutcome::Stamped);

        // GapFill with a DIFFERENT (older / fallback) head must skip.
        let skipped = stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "cid-declared",
            "uhCkk-superseded-OLD",
            None,
            None,
            StampMode::GapFill,
            None,
        )
        .unwrap();
        assert_eq!(skipped, StampOutcome::SkippedDeclared);
        let row = get_content(&mut conn, &ctx, "cid-declared", MinTrust::Invisible)
            .unwrap()
            .unwrap();
        assert_eq!(
            row.declared_head_action_hash.as_deref(),
            Some("uhCkk-canonical-NEW"),
            "GapFill must not resurrect a superseded head over the adopted canonical"
        );

        // Same-head GapFill re-stamp is an idempotent REFRESH — it writes, but the
        // HEAD does not move, so it is `Refreshed`, never `Stamped` (convergence).
        let same = stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "cid-declared",
            "uhCkk-canonical-NEW",
            None,
            None,
            StampMode::GapFill,
            None,
        )
        .unwrap();
        assert_eq!(same, StampOutcome::Refreshed);

        // Declare mode (canonical channels) still moves the declared head.
        let moved = stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "cid-declared",
            "uhCkk-canonical-NEWER",
            None,
            None,
            StampMode::Declare,
            None,
        )
        .unwrap();
        assert_eq!(moved, StampOutcome::Stamped);
    }

    /// HEAD-election (v) — the stale-canonical resurrection guard (2026-07-12
    /// live regression: elohim-host-landing converged at edge #1187's
    /// seam-smoke, healed BACKWARDS to the superseded head by #1188): a
    /// HealCanonical stamp may fill, refresh, or move FORWARD, but must never
    /// move a declared row backwards.
    ///
    /// RE-AUTHORED 2026-08-02. The ordering compared is now the DHT ELECTION
    /// clock (`canonical_ordering`, arg 8) rather than `declared_at` (arg 5).
    /// The guarded property is unchanged and still asserted below; what changed
    /// is that the comparison is now between two values that are the SAME on
    /// every peer, instead of between head-action timestamps that are not.
    #[test]
    fn heal_canonical_stamp_is_monotonic() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");
        create_content(&mut conn, &ctx, mk_plain("cid-mono")).unwrap();

        // Fill an undeclared row (heal's legitimate job) — records the election.
        let filled = stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "cid-mono",
            "uhCkk-old",
            Some(1_000),
            None,
            StampMode::HealCanonical,
            Some(CanonicalOrdering::new(1_000, false)),
        )
        .unwrap();
        assert_eq!(filled, StampOutcome::Stamped);

        // A NEWER election (the steward re-declared; the link gossiped in).
        let newer = stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "cid-mono",
            "uhCkk-new",
            Some(2_000),
            Some(ContentProjectionPatch {
                metadata_json: Some(r#"{"serverBlobCid":"bafkr4ifsbkykaiferu2j4dde2ee4iqpypsn4ipkj7rybyss7n4nrnksogi"}"#.into()),
                ..Default::default()
            }),
            StampMode::HealCanonical,
            Some(CanonicalOrdering::new(2_000, false)),
        )
        .unwrap();
        assert_eq!(newer, StampOutcome::Stamped);

        // THE REGRESSION: a conductor that has not integrated the newer
        // canonical link answers with the OLD canonical record — canonical, yet
        // stale. Its election clock is older, so the move is refused.
        let stale = stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "cid-mono",
            "uhCkk-old",
            Some(1_000),
            Some(ContentProjectionPatch {
                metadata_json: Some(r#"{"serverBlobCid":"bafkr4iewuqsxfcpz5pf4ss74jetw7cpnq74msupd7kbs2rg45onsebjauu"}"#.into()),
                ..Default::default()
            }),
            StampMode::HealCanonical,
            Some(CanonicalOrdering::new(1_000, false)),
        )
        .unwrap();
        assert_eq!(
            stale,
            StampOutcome::SkippedStale,
            "stale canonical answer must never move a declared head backwards"
        );
        let row = get_content(&mut conn, &ctx, "cid-mono", MinTrust::Invisible)
            .unwrap()
            .unwrap();
        assert_eq!(row.declared_head_action_hash.as_deref(), Some("uhCkk-new"));

        assert_eq!(
            row.server_blob_cid.as_deref(),
            Some("bafkr4ifsbkykaiferu2j4dde2ee4iqpypsn4ipkj7rybyss7n4nrnksogi"),
            "refused stale metadata cannot select an older server executable"
        );

        // An answer carrying NO election cannot displace a row that carries one:
        // an un-elected claim never outranks an elected declaration.
        let unelected = stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "cid-mono",
            "uhCkk-old",
            None,
            None,
            StampMode::HealCanonical,
            None,
        )
        .unwrap();
        assert_eq!(unelected, StampOutcome::SkippedStale);

        // Equal election clocks are NOT a move — the same election cannot elect
        // two different heads, so this is evidence of confusion, not progress.
        let tied = stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "cid-mono",
            "uhCkk-other",
            Some(9_999),
            None,
            StampMode::HealCanonical,
            Some(CanonicalOrdering::new(2_000, false)),
        )
        .unwrap();
        assert_eq!(tied, StampOutcome::SkippedStale);

        // Same-head refresh is idempotent, never a skip — and never `Stamped`:
        // the HEAD did not move, so it reports `Refreshed` (no convergence).
        let same = stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "cid-mono",
            "uhCkk-new",
            Some(2_000),
            None,
            StampMode::HealCanonical,
            Some(CanonicalOrdering::new(2_000, false)),
        )
        .unwrap();
        assert_eq!(same, StampOutcome::Refreshed);

        // A newer election moves the row forward — exactly how a peer converges
        // once the winning declaration link gossips in. The patch here is
        // incidental to what this test pins (the election-clock ordering);
        // since story 1.4a T-2 a canonical move carries its content evidence,
        // as every production HealCanonical caller does — see
        // genesis/a2o/reports/recovery/serving-edge-20260919/story-1.4a-design.md.
        let forward = stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "cid-mono",
            "uhCkk-newest",
            Some(3_000),
            Some(ContentProjectionPatch {
                metadata_json: Some("{}".to_string()),
                ..Default::default()
            }),
            StampMode::HealCanonical,
            Some(CanonicalOrdering::new(3_000, false)),
        )
        .unwrap();
        assert_eq!(forward, StampOutcome::Stamped);
        let row = get_content(&mut conn, &ctx, "cid-mono", MinTrust::Invisible)
            .unwrap()
            .unwrap();
        assert_eq!(
            row.declared_head_action_hash.as_deref(),
            Some("uhCkk-newest")
        );

        // TIER precedence: an EARNED election beats a staging one outright, even
        // with an OLDER clock — mirrors `select_canonical_winner` rule 1. The
        // patch here is incidental to what this test pins (tier precedence);
        // since story 1.4a T-2 a canonical move carries its content evidence,
        // as every production HealCanonical caller does — see
        // genesis/a2o/reports/recovery/serving-edge-20260919/story-1.4a-design.md.
        let earned = stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "cid-mono",
            "uhCkk-earned",
            Some(500),
            Some(ContentProjectionPatch {
                metadata_json: Some("{}".to_string()),
                ..Default::default()
            }),
            StampMode::HealCanonical,
            Some(CanonicalOrdering::new(500, true)),
        )
        .unwrap();
        assert_eq!(
            earned,
            StampOutcome::Stamped,
            "earned tier must win regardless of staging recency"
        );

        // …and staging must never displace it, however new.
        let staging_over_earned = stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "cid-mono",
            "uhCkk-newest",
            Some(9_000),
            None,
            StampMode::HealCanonical,
            Some(CanonicalOrdering::new(9_000, false)),
        )
        .unwrap();
        assert_eq!(
            staging_over_earned,
            StampOutcome::SkippedStale,
            "the scaffold tier never overrides an earned canonical"
        );
    }

    /// R2 pin, story 1.4a T-1: making `adopt_local` carry a `blob_cid` on a
    /// move (T-1) must not smuggle a write past `canonical_move_verdict`'s
    /// refusal. A `HealCanonical` move the verdict refuses (a stale canonical
    /// answer — the 2026-07-12 backwards-move regression) must write NEITHER
    /// the head NOR the pointer, even when its patch now carries `blob_cid` +
    /// `content_size_bytes` as every producer of that patch does after T-1.
    /// This is a PIN, not a new behavior: the refusal already returns before
    /// `apply_content_patch_fields` runs — see
    /// `genesis/a2o/reports/recovery/serving-edge-20260919/story-1.4a-design.md`
    /// §(b) R2, §(f) Task 0 row 4.
    #[test]
    fn a_stale_canonical_answer_with_a_pointer_still_writes_nothing() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");
        create_content(&mut conn, &ctx, mk_plain("cid-stale-pointer")).unwrap();

        // The row's current state: a NEWER canonical declaration, pointer included.
        let newer = stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "cid-stale-pointer",
            "uhCkk-new",
            Some(2_000),
            Some(ContentProjectionPatch {
                blob_cid: Some("bafkr4ifsbkykaiferu2j4dde2ee4iqpypsn4ipkj7rybyss7n4nrnksogi".into()),
                content_size_bytes: Some(20),
                metadata_json: Some(r#"{"serverBlobCid":"bafkr4ifsbkykaiferu2j4dde2ee4iqpypsn4ipkj7rybyss7n4nrnksogi"}"#.into()),
                ..Default::default()
            }),
            StampMode::HealCanonical,
            Some(CanonicalOrdering::new(2_000, false)),
        )
        .unwrap();
        assert_eq!(newer, StampOutcome::Stamped);

        // A conductor that has not integrated the newer link answers with the
        // OLD canonical record — canonical, yet stale — and its patch ALSO
        // carries a pointer, exactly as T-1 makes every HealCanonical move do.
        let stale = stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "cid-stale-pointer",
            "uhCkk-old",
            Some(1_000),
            Some(ContentProjectionPatch {
                blob_cid: Some("bafkr4iewuqsxfcpz5pf4ss74jetw7cpnq74msupd7kbs2rg45onsebjauu".into()),
                content_size_bytes: Some(10),
                metadata_json: Some(r#"{"serverBlobCid":"bafkr4iewuqsxfcpz5pf4ss74jetw7cpnq74msupd7kbs2rg45onsebjauu"}"#.into()),
                ..Default::default()
            }),
            StampMode::HealCanonical,
            Some(CanonicalOrdering::new(1_000, false)),
        )
        .unwrap();
        assert_eq!(
            stale,
            StampOutcome::SkippedStale,
            "a stale canonical answer must never move a declared head backwards, \
             even carrying its own blob pointer"
        );

        let row = get_content(&mut conn, &ctx, "cid-stale-pointer", MinTrust::Invisible)
            .unwrap()
            .unwrap();
        assert_eq!(
            row.declared_head_action_hash.as_deref(),
            Some("uhCkk-new"),
            "the refused move must not advance the declared head"
        );
        assert_eq!(
            row.blob_cid.as_deref(),
            Some("bafkr4ifsbkykaiferu2j4dde2ee4iqpypsn4ipkj7rybyss7n4nrnksogi"),
            "T-1's richer patch must not be smuggled past canonical_move_verdict's \
             refusal (R2)"
        );
        assert_eq!(
            row.content_size_bytes,
            Some(20),
            "the size travels with the pointer — neither may leak through a refused move"
        );
    }

    /// The declaration response carries the exact election that includes the
    /// link it just authored. Persisting both in the eager stamp closes the
    /// publish-before-integrate window: an older canonical answer may arrive
    /// from the same conductor before its new link reaches the read store, but
    /// it cannot roll the declared executable metadata back.
    #[test]
    fn eager_ordered_declaration_rejects_an_older_head_and_its_metadata() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");
        create_content(&mut conn, &ctx, mk_plain("ordered-declare")).unwrap();

        let declared = stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "ordered-declare",
            "uhCkk-server-head",
            Some(2_000),
            Some(ContentProjectionPatch {
                metadata_json: Some(r#"{"serverBlobCid":"bafkr4iefvth2jsdt7a22dqadp4ygyw2qhs65dirv6k775is65geyeaaf4m"}"#.into()),
                ..Default::default()
            }),
            StampMode::Declare,
            Some(CanonicalOrdering::new(2_000, false)),
        )
        .unwrap();
        assert_eq!(declared, StampOutcome::Stamped);

        let stale = stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "ordered-declare",
            "uhCkk-browser-head",
            Some(1_000),
            Some(ContentProjectionPatch {
                metadata_json: Some("{}".into()),
                ..Default::default()
            }),
            StampMode::HealCanonical,
            Some(CanonicalOrdering::new(1_000, false)),
        )
        .unwrap();
        assert_eq!(stale, StampOutcome::SkippedStale);

        let delayed_same_head = stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "ordered-declare",
            "uhCkk-server-head",
            None,
            Some(ContentProjectionPatch {
                metadata_json: Some("{}".into()),
                ..Default::default()
            }),
            StampMode::HealCanonical,
            Some(CanonicalOrdering::new(1_000, false)),
        )
        .unwrap();
        assert_eq!(delayed_same_head, StampOutcome::SkippedStale);

        let row = get_content(&mut conn, &ctx, "ordered-declare", MinTrust::Invisible)
            .unwrap()
            .unwrap();
        assert_eq!(
            row.declared_head_action_hash.as_deref(),
            Some("uhCkk-server-head")
        );
        assert_eq!(
            row.server_blob_cid.as_deref(),
            Some("bafkr4iefvth2jsdt7a22dqadp4ygyw2qhs65dirv6k775is65geyeaaf4m")
        );
        assert_eq!(row.canonical_declared_at, Some(2_000));
    }

    /// THE CURE (2026-08-02) — the two-way-declared class. A row declared by a
    /// channel that records NO election (the deploy PATCH's
    /// `HeadElection::Declare`, or a timestamp-less `ContentHeadDeclared`
    /// signal) MUST be movable by a DHT-elected canonical answer.
    ///
    /// Under the previous rule this refused forever: the guard required a
    /// non-NULL stored ordering and every such channel NULLs it, so ~11.4k rows
    /// fleet-wide were elected-but-unconsumable. Moving here is forward in
    /// AUTHORITY (notarized election over un-elected self-declaration), which is
    /// what "key it on the authority the write CARRIES" means.
    #[test]
    fn an_elected_answer_moves_a_row_whose_declaration_has_no_election() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");
        create_content(&mut conn, &ctx, mk_plain("cid-unelected")).unwrap();

        // The deploy PATCH shape: a declare channel crowns a head and records no
        // election at all.
        assert!(stamp_declared_head(
            &mut conn,
            &ctx,
            "cid-unelected",
            "uhCkk-self-declared",
            None,
            None
        )
        .unwrap());
        let row = get_content(&mut conn, &ctx, "cid-unelected", MinTrust::Invisible)
            .unwrap()
            .unwrap();
        assert!(
            row.canonical_declared_at.is_none(),
            "precondition: the declare channel records no election"
        );

        // A canonical answer carrying a real election now moves it. The patch
        // here is incidental to what this test pins (the two-way-declared
        // election cure); since story 1.4a T-2 a canonical move carries its
        // content evidence, as every production HealCanonical caller does —
        // see genesis/a2o/reports/recovery/serving-edge-20260919/story-1.4a-design.md.
        let moved = stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "cid-unelected",
            "uhCkk-elected",
            Some(42),
            Some(ContentProjectionPatch {
                metadata_json: Some("{}".to_string()),
                ..Default::default()
            }),
            StampMode::HealCanonical,
            Some(CanonicalOrdering::new(7_000, false)),
        )
        .unwrap();
        assert_eq!(
            moved,
            StampOutcome::Stamped,
            "a DHT-elected head must be consumable by an already-declared row — \
             refusing here is the live stalemate this fix exists to break"
        );

        let row = get_content(&mut conn, &ctx, "cid-unelected", MinTrust::Invisible)
            .unwrap()
            .unwrap();
        assert_eq!(
            row.declared_head_action_hash.as_deref(),
            Some("uhCkk-elected")
        );
        assert_eq!(
            row.canonical_declared_at,
            Some(7_000),
            "the election clock must persist, or the row stays contestable and \
             re-mints a link every sweep (the quiescence gate reads this column)"
        );

        // QUIESCENCE: now that an election stands behind the row, an answer
        // carrying no election cannot move it back.
        let back = stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "cid-unelected",
            "uhCkk-self-declared",
            None,
            None,
            StampMode::HealCanonical,
            None,
        )
        .unwrap();
        assert_eq!(back, StampOutcome::SkippedStale);
    }

    #[test]
    fn a_delayed_unordered_signal_cannot_roll_back_an_ordered_head() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");
        create_content(&mut conn, &ctx, mk_plain("cid-delayed-signal")).unwrap();

        let declared = stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "cid-delayed-signal",
            "uhCkk-browser-b",
            Some(2_000),
            Some(ContentProjectionPatch {
                blob_cid: Some(
                    "bafkr4ibnhf3w5rasea7gqhs5zlds6u5oq5q64vvkp2xauc2todifdfud7u".into(),
                ),
                ..Default::default()
            }),
            StampMode::HealCanonical,
            Some(CanonicalOrdering::new(2_000, true)),
        )
        .unwrap();
        assert_eq!(declared, StampOutcome::Stamped);

        let delayed = stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "cid-delayed-signal",
            "uhCkk-browser-a",
            None,
            Some(ContentProjectionPatch {
                blob_cid: Some(
                    "bafkr4ib2qbk2p7f6dwfips4pqtf4lts5ondi7sbgnmxcaukiwtsbxf2ax4".into(),
                ),
                ..Default::default()
            }),
            StampMode::LegacySignal,
            None,
        )
        .unwrap();
        assert_eq!(delayed, StampOutcome::SkippedStale);

        let row = get_content(&mut conn, &ctx, "cid-delayed-signal", MinTrust::Invisible)
            .unwrap()
            .unwrap();
        assert_eq!(
            row.declared_head_action_hash.as_deref(),
            Some("uhCkk-browser-b")
        );
        assert_eq!(
            row.blob_cid.as_deref(),
            Some("bafkr4ibnhf3w5rasea7gqhs5zlds6u5oq5q64vvkp2xauc2todifdfud7u")
        );
        assert_eq!(row.dht_anchor_hash.as_deref(), Some("uhCkk-browser-b"));
        assert_eq!(row.canonical_declared_at, Some(2_000));

        // OVERTURNED 2026-09-21 (story 1.4a T-2, backstop for T-1 `77cf2ba48`).
        // This block used to be named "backward compatibility" and asserted
        // that, before a row has an election clock, its own legacy signal
        // could move the head with NO content behind it — it literally
        // constructed a torn row (declared head B, `blob_cid` still from A)
        // and pinned that as correct. `stamp_declared_head_mode_transaction`
        // now declines a `LegacySignal`/`HealCanonical` MOVE that carries no
        // patch at all (`StaleReason::PointerAbsent`); the deliberate
        // `Declare` channel is unaffected and still moves without a patch
        // (`a_deliberate_declare_still_moves_without_a_patch`). See
        // genesis/a2o/reports/recovery/serving-edge-20260919/story-1.4a-design.md
        // §(b) R4, and `a_contentless_legacy_signal_declines_to_move_a_declared_row`
        // for the dedicated pin.
        let mut legacy = mk_plain("cid-legacy-signal");
        legacy.blob_cid =
            Some("bafkr4ib2qbk2p7f6dwfips4pqtf4lts5ondi7sbgnmxcaukiwtsbxf2ax4".into());
        create_content(&mut conn, &ctx, legacy).unwrap();
        stamp_declared_head(
            &mut conn,
            &ctx,
            "cid-legacy-signal",
            "uhCkk-browser-a",
            None,
            None,
        )
        .unwrap();
        assert_eq!(
            stamp_declared_head_mode(
                &mut conn,
                &ctx,
                "cid-legacy-signal",
                "uhCkk-browser-b",
                None,
                None,
                StampMode::LegacySignal,
                None,
            )
            .unwrap(),
            StampOutcome::SkippedStale
        );
        let legacy_row = get_content(&mut conn, &ctx, "cid-legacy-signal", MinTrust::Invisible)
            .unwrap()
            .unwrap();
        assert_eq!(
            legacy_row.declared_head_action_hash.as_deref(),
            Some("uhCkk-browser-a"),
            "a pointerless legacy signal must not move the head it cannot back"
        );
        assert_eq!(
            legacy_row.blob_cid.as_deref(),
            Some("bafkr4ib2qbk2p7f6dwfips4pqtf4lts5ondi7sbgnmxcaukiwtsbxf2ax4"),
            "a declined move must not disturb the existing pointer either"
        );
    }

    /// Story 1.4a T-2 (the backstop for T-1 `77cf2ba48`) — dedicated pin for
    /// the overturn above. A `LegacySignal` MOVE that carries no patch at all
    /// must be declined, the row's head AND `blob_cid` must be untouched, and
    /// the refusal must be counted under its own reason
    /// (`StaleReason::PointerAbsent`). Design:
    /// genesis/a2o/reports/recovery/serving-edge-20260919/story-1.4a-design.md
    /// §(f) Task 0 row 2.
    #[test]
    fn a_contentless_legacy_signal_declines_to_move_a_declared_row() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");
        let mut legacy = mk_plain("cid-pointerless-signal");
        legacy.blob_cid =
            Some("bafkr4ib2qbk2p7f6dwfips4pqtf4lts5ondi7sbgnmxcaukiwtsbxf2ax4".into());
        create_content(&mut conn, &ctx, legacy).unwrap();
        stamp_declared_head(
            &mut conn,
            &ctx,
            "cid-pointerless-signal",
            "uhCkk-browser-a",
            None,
            None,
        )
        .unwrap();

        let pointer_absent_before = crate::metrics::PROJECTION_REFUSED_STALE_REASONS
            .with_label_values(&[StaleReason::PointerAbsent.label()])
            .get();

        let outcome = stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "cid-pointerless-signal",
            "uhCkk-browser-b",
            None,
            None,
            StampMode::LegacySignal,
            None,
        )
        .unwrap();
        assert_eq!(
            outcome,
            StampOutcome::SkippedStale,
            "a naked LegacySignal move must decline — the row's own conductor \
             or the reconcile sweep is what carries the pointer"
        );

        let pointer_absent_after = crate::metrics::PROJECTION_REFUSED_STALE_REASONS
            .with_label_values(&[StaleReason::PointerAbsent.label()])
            .get();
        assert!(
            pointer_absent_after > pointer_absent_before,
            "the refusal must be counted under StaleReason::PointerAbsent"
        );

        let row = get_content(
            &mut conn,
            &ctx,
            "cid-pointerless-signal",
            MinTrust::Invisible,
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            row.declared_head_action_hash.as_deref(),
            Some("uhCkk-browser-a"),
            "head must not move without its pointer"
        );
        assert_eq!(
            row.blob_cid.as_deref(),
            Some("bafkr4ib2qbk2p7f6dwfips4pqtf4lts5ondi7sbgnmxcaukiwtsbxf2ax4"),
            "blob_cid must not be disturbed by a declined move"
        );
    }

    /// T-2 guards MOVES only. An UNDECLARED row (`moving_declared_row ==
    /// false`) is still filled by a contentless `LegacySignal`, unchanged from
    /// before this story — no existing test pinned this shape for
    /// `LegacySignal` specifically (the sibling `HealCanonical` fill is
    /// already pinned by `heal_canonical_stamp_is_monotonic`'s first
    /// assertion).
    #[test]
    fn a_contentless_legacy_signal_still_fills_an_undeclared_row() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");
        create_content(&mut conn, &ctx, mk_plain("cid-legacy-fill")).unwrap();

        let filled = stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "cid-legacy-fill",
            "uhCkk-first-head",
            None,
            None,
            StampMode::LegacySignal,
            None,
        )
        .unwrap();
        assert_eq!(
            filled,
            StampOutcome::Stamped,
            "a FILL (undeclared row) with no patch is unaffected by the T-2 guard"
        );

        let row = get_content(&mut conn, &ctx, "cid-legacy-fill", MinTrust::Invisible)
            .unwrap()
            .unwrap();
        assert_eq!(
            row.declared_head_action_hash.as_deref(),
            Some("uhCkk-first-head")
        );
    }

    /// `Declare` is the deliberate authority channel and is exempt from the
    /// T-2 guard — guards the exemption named in
    /// story-1.4a-design.md §(b) R4, and keeps
    /// `gapfill_stamp_never_resurrects_over_a_declared_head`'s final assertion
    /// (a `Declare`-mode pointerless move as `Stamped`) honest rather than
    /// accidentally green.
    #[test]
    fn a_deliberate_declare_still_moves_without_a_patch() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");
        create_content(&mut conn, &ctx, mk_plain("cid-declare-no-patch")).unwrap();
        stamp_declared_head(
            &mut conn,
            &ctx,
            "cid-declare-no-patch",
            "uhCkk-A",
            None,
            None,
        )
        .unwrap();

        let moved = stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "cid-declare-no-patch",
            "uhCkk-B",
            None,
            None,
            StampMode::Declare,
            None,
        )
        .unwrap();
        assert_eq!(
            moved,
            StampOutcome::Stamped,
            "Declare is the deliberate authority channel; T-2 must not reach it"
        );

        let row = get_content(&mut conn, &ctx, "cid-declare-no-patch", MinTrust::Invisible)
            .unwrap()
            .unwrap();
        assert_eq!(row.declared_head_action_hash.as_deref(), Some("uhCkk-B"));
    }

    /// THE CORPUS GUARD (story-1.4a-design.md §(f) Task 0 row 5, §(g) R1). A
    /// patch that is `Some(..)` but whose `blob_cid` is `None` — the shape of
    /// 3 770 of 3 770 sampled corpus items — must still MOVE the head in both
    /// `LegacySignal` and `HealCanonical`. Fails loudly if this guard is ever
    /// "tightened" from `patch.is_none()` to `patch.blob_cid.is_none()`, which
    /// would freeze head convergence for essentially the whole corpus.
    #[test]
    fn a_content_row_with_no_blob_still_converges_its_head() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");

        // LegacySignal: patch present, blob_cid absent.
        create_content(&mut conn, &ctx, mk_plain("cid-corpus-legacy")).unwrap();
        stamp_declared_head(&mut conn, &ctx, "cid-corpus-legacy", "uhCkk-A", None, None).unwrap();
        let moved = stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "cid-corpus-legacy",
            "uhCkk-B",
            None,
            Some(ContentProjectionPatch {
                title: Some("still-converges".into()),
                ..Default::default()
            }),
            StampMode::LegacySignal,
            None,
        )
        .unwrap();
        assert_eq!(
            moved,
            StampOutcome::Stamped,
            "the rule is PATCH-PRESENCE, never blob_cid-presence — a patch with \
             no blob pointer is the corpus norm, not a signal to refuse"
        );

        // HealCanonical: same shape, moving forward under an election.
        create_content(&mut conn, &ctx, mk_plain("cid-corpus-heal")).unwrap();
        stamp_declared_head(&mut conn, &ctx, "cid-corpus-heal", "uhCkk-A", None, None).unwrap();
        let moved_heal = stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "cid-corpus-heal",
            "uhCkk-B",
            Some(1_000),
            Some(ContentProjectionPatch {
                metadata_json: Some("{}".into()),
                ..Default::default()
            }),
            StampMode::HealCanonical,
            Some(CanonicalOrdering::new(1_000, false)),
        )
        .unwrap();
        assert_eq!(
            moved_heal,
            StampOutcome::Stamped,
            "HealCanonical must also converge a blob-less content row's head"
        );
    }

    /// R3 (2026-07-26, 1 578 false `HEALED` lines): a pointerless refusal must
    /// be counted under its OWN reason, never conflated with `stored_null` —
    /// those are two categorically different stuck states. Design:
    /// story-1.4a-design.md §(f) Task 0 row 6.
    #[test]
    fn a_pointerless_refusal_is_counted_under_its_own_reason() {
        assert_eq!(StaleReason::PointerAbsent.label(), "pointer_absent");

        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");
        create_content(&mut conn, &ctx, mk_plain("cid-reason-isolation")).unwrap();
        stamp_declared_head(
            &mut conn,
            &ctx,
            "cid-reason-isolation",
            "uhCkk-A",
            None,
            None,
        )
        .unwrap();

        let pointer_absent_before =
            crate::metrics::refused_stale_on_this_thread(StaleReason::PointerAbsent.label());
        let stored_null_before =
            crate::metrics::refused_stale_on_this_thread(StaleReason::StoredNull.label());

        let outcome = stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "cid-reason-isolation",
            "uhCkk-B",
            None,
            None,
            StampMode::LegacySignal,
            None,
        )
        .unwrap();
        assert_eq!(outcome, StampOutcome::SkippedStale);

        let pointer_absent_after =
            crate::metrics::refused_stale_on_this_thread(StaleReason::PointerAbsent.label());
        let stored_null_after =
            crate::metrics::refused_stale_on_this_thread(StaleReason::StoredNull.label());

        assert!(
            pointer_absent_after > pointer_absent_before,
            "a pointerless move must be counted under its own reason"
        );
        assert_eq!(
            stored_null_after, stored_null_before,
            "must not be conflated with StoredNull — the 1 578-false-HEALED class"
        );
    }

    /// A non-canonical answer (`head.canonical == false`, `adopt_local`'s
    /// `verified_patch: None` fallback shape) never reaches the T-2 pointer
    /// guard at all: it carries no election, and `canonical_move_verdict`
    /// already refuses ANY incoming ordering of `None` — `(None, Some(_))`
    /// and `(None, None)` are both `Err` — before the patch is ever consulted.
    /// This is the reasoning that lets `heal_canonical_stamp_is_monotonic`'s
    /// and `an_elected_answer_moves_a_row_whose_declaration_has_no_election`'s
    /// REFUSED calls keep `patch: None` unchanged: only their MOVE-and-expect-
    /// `Stamped` calls needed a patch. Coordinator ruling on story 1.4a T-2,
    /// genesis/a2o/reports/recovery/serving-edge-20260919/story-1.4a-design.md.
    #[test]
    fn a_non_canonical_answer_never_reaches_the_pointer_guard() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");
        create_content(&mut conn, &ctx, mk_plain("cid-non-canonical")).unwrap();
        stamp_declared_head(&mut conn, &ctx, "cid-non-canonical", "uhCkk-A", None, None).unwrap();

        let pointer_absent_before =
            crate::metrics::refused_stale_on_this_thread(StaleReason::PointerAbsent.label());
        let stored_null_before =
            crate::metrics::refused_stale_on_this_thread(StaleReason::StoredNull.label());

        let outcome = stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "cid-non-canonical",
            "uhCkk-B",
            None,
            None,
            StampMode::HealCanonical,
            None,
        )
        .unwrap();
        assert_eq!(
            outcome,
            StampOutcome::SkippedStale,
            "a non-canonical answer carries no election and is refused by the \
             verdict before the patch is ever looked at"
        );

        let pointer_absent_after =
            crate::metrics::refused_stale_on_this_thread(StaleReason::PointerAbsent.label());
        let stored_null_after =
            crate::metrics::refused_stale_on_this_thread(StaleReason::StoredNull.label());

        assert_eq!(
            pointer_absent_after, pointer_absent_before,
            "the pointer guard must be unreachable once the ordering verdict \
             has already refused the move"
        );
        assert!(
            stored_null_after > stored_null_before,
            "the refusal must be counted under the verdict's own reason, not the \
             pointer guard's"
        );
    }

    #[test]
    fn a_late_stamp_failure_rolls_back_the_head_and_pointer_together() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");
        let mut original = mk_plain("cid-atomic-stamp");
        original.blob_cid =
            Some("bafkr4ib2qbk2p7f6dwfips4pqtf4lts5ondi7sbgnmxcaukiwtsbxf2ax4".into());
        create_content(&mut conn, &ctx, original).unwrap();
        stamp_declared_head(
            &mut conn,
            &ctx,
            "cid-atomic-stamp",
            "uhCkk-browser-a",
            None,
            None,
        )
        .unwrap();

        // Fail after the head UPDATE but before election bookkeeping. Without
        // the enclosing transaction this leaves a torn B head/pointer behind.
        diesel::sql_query(
            "CREATE TRIGGER reject_ordering_update \
             BEFORE UPDATE OF canonical_declared_at ON content \
             BEGIN SELECT RAISE(ABORT, 'test ordering failure'); END",
        )
        .execute(&mut conn)
        .unwrap();
        let result = stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "cid-atomic-stamp",
            "uhCkk-browser-b",
            Some(2_000),
            Some(ContentProjectionPatch {
                blob_cid: Some(
                    "bafkr4ibnhf3w5rasea7gqhs5zlds6u5oq5q64vvkp2xauc2todifdfud7u".into(),
                ),
                ..Default::default()
            }),
            StampMode::Declare,
            Some(CanonicalOrdering::new(2_000, true)),
        );
        assert!(result.is_err(), "the injected late write must fail");

        let row = get_content(&mut conn, &ctx, "cid-atomic-stamp", MinTrust::Invisible)
            .unwrap()
            .unwrap();
        assert_eq!(
            row.declared_head_action_hash.as_deref(),
            Some("uhCkk-browser-a")
        );
        assert_eq!(
            row.blob_cid.as_deref(),
            Some("bafkr4ib2qbk2p7f6dwfips4pqtf4lts5ondi7sbgnmxcaukiwtsbxf2ax4")
        );
        assert_eq!(row.dht_anchor_hash.as_deref(), Some("uhCkk-browser-a"));
        assert!(row.canonical_declared_at.is_none());
    }

    /// Every stamp that moves a head or rewrites a pointer tells in-process
    /// pointer caches to reload; a stamp that changes neither does not.
    #[test]
    fn a_head_move_or_pointer_rewrite_advances_the_pointer_generation() {
        let pool = crate::test_util::test_pool();
        let mut conn = pool.get().unwrap();
        let ctx = AppContext::default_lamad();
        create_content(
            &mut conn,
            &ctx,
            CreateContentInput {
                id: "gen".to_string(),
                title: "gen".to_string(),
                description: None,
                content_type: "concept".to_string(),
                content_format: "html5-app".to_string(),
                blob_cid: Some(
                    "bafkr4iaxoyx53wljurjzexlfof5mh3vccmqlm22ugqx54fisrvwk6ijbl4".to_string(),
                ),
                content_size_bytes: None,
                metadata_json: None,
                reach: "commons".to_string(),
                created_by: None,
                tags: Vec::new(),
                content_body: None,
                dht_anchor_hash: None,
            },
        )
        .unwrap();
        let stamp = |conn: &mut SqliteConnection, head: &str, at: i64, blob: Option<&str>| {
            stamp_declared_head_mode(
                conn,
                &ctx,
                "gen",
                head,
                Some(at),
                blob.map(|b| ContentProjectionPatch {
                    blob_cid: Some(b.to_string()),
                    ..Default::default()
                }),
                StampMode::Declare,
                Some(CanonicalOrdering::new(at, false)),
            )
            .unwrap()
        };
        let g0 = pointer_generation();
        assert_eq!(
            stamp(
                &mut conn,
                "uhCkkA",
                1,
                Some("bafkr4iaxoyx53wljurjzexlfof5mh3vccmqlm22ugqx54fisrvwk6ijbl4")
            ),
            StampOutcome::Stamped
        );
        let g1 = pointer_generation();
        assert!(g1 > g0, "a head move advances the generation");
        assert_eq!(stamp(&mut conn, "uhCkkA", 1, None), StampOutcome::Refreshed);
        // Other tests run concurrently and may bump it; only assert what this
        // test's own stamps must have done.
        assert_eq!(
            stamp(
                &mut conn,
                "uhCkkA",
                1,
                Some("bafkr4iaq4xht2pekj6pti2gizrmo5kciskrc7ww3ygwlejaqdeaejqovkm")
            ),
            StampOutcome::Refreshed
        );
        assert!(
            pointer_generation() > g1,
            "a pointer rewrite advances the generation"
        );
    }

    fn ord(at: i64, earned: bool) -> CanonicalOrdering {
        CanonicalOrdering::new(at, earned)
    }

    fn linked(at: i64, earned: bool, seed: u8) -> CanonicalOrdering {
        CanonicalOrdering::new(at, earned).with_link(ElectionLink::from_raw(&[seed; 39]))
    }

    /// The pure rule, exhaustively — every ordered pair of (election, no
    /// election) × (earned, staging) × (link known, unknown) resolves without
    /// ambiguity, and the two directions are never both moves (which would be
    /// a flap).
    #[test]
    fn canonical_move_verdict_is_antisymmetric_and_total() {
        let cases = [
            (Some(ord(10, false)), None, true),
            (None, Some(ord(10, false)), false),
            (Some(ord(10, true)), Some(ord(99, false)), true),
            (Some(ord(99, false)), Some(ord(10, true)), false),
            (Some(ord(20, false)), Some(ord(10, false)), true),
            (Some(ord(10, false)), Some(ord(20, false)), false),
            (Some(ord(10, false)), Some(ord(10, false)), false),
            (None, None, false),
            // The tiebreak: same tier, same clock, higher link wins.
            (Some(linked(10, false, 2)), Some(linked(10, false, 1)), true),
            (
                Some(linked(10, false, 1)),
                Some(linked(10, false, 2)),
                false,
            ),
            (
                Some(linked(10, false, 1)),
                Some(linked(10, false, 1)),
                false,
            ),
            // An unknown link takes no part in a tie, on either side.
            (Some(linked(10, false, 9)), Some(ord(10, false)), false),
            (Some(ord(10, false)), Some(linked(10, false, 1)), false),
            // The link never outranks the clock or the tier.
            (
                Some(linked(10, false, 9)),
                Some(linked(20, false, 1)),
                false,
            ),
            (Some(linked(99, false, 9)), Some(linked(10, true, 1)), false),
        ];
        for (incoming, stored, expect_move) in cases {
            assert_eq!(
                canonical_move_verdict(incoming, stored).is_ok(),
                expect_move,
                "verdict for incoming={incoming:?} stored={stored:?}"
            );
        }

        // ANTISYMMETRY: for any two DIFFERENT elections, at most one direction
        // moves. If both moved, two peers would swap heads forever.
        let elections = [
            ord(10, false),
            ord(20, false),
            ord(10, true),
            ord(20, true),
            linked(10, false, 1),
            linked(10, false, 2),
            linked(10, true, 1),
            linked(10, true, 2),
        ];
        for a in elections {
            for b in elections {
                if a == b {
                    continue;
                }
                let ab = canonical_move_verdict(Some(a), Some(b)).is_ok();
                let ba = canonical_move_verdict(Some(b), Some(a)).is_ok();
                assert!(!(ab && ba), "flap: {a:?} and {b:?} each displace the other");
            }
        }
    }

    /// TOTALITY where it matters: two different elections that both carry
    /// their link always resolve — exactly one direction moves. Before the
    /// tiebreak travelled, an exact (tier, clock) tie refused both ways, and
    /// two peers holding different winners stayed split for good.
    #[test]
    fn two_linked_elections_always_resolve_one_way() {
        let elections = [
            linked(10, false, 1),
            linked(10, false, 2),
            linked(10, true, 1),
            linked(10, true, 2),
            linked(20, false, 1),
        ];
        for a in elections {
            for b in elections {
                if a == b {
                    continue;
                }
                let ab = canonical_move_verdict(Some(a), Some(b)).is_ok();
                let ba = canonical_move_verdict(Some(b), Some(a)).is_ok();
                assert!(ab ^ ba, "{a:?} vs {b:?} must resolve exactly one way");
            }
        }
    }

    /// The tiebreak orders the RAW bytes, as `HoloHash`'s `Ord` does in the
    /// zome — not the base64 text, whose alphabet does not sort in byte order
    /// (`-` sorts before `A` in ASCII but encodes 62, not 0).
    #[test]
    fn the_tiebreak_orders_raw_bytes_not_base64_text() {
        let high = ElectionLink::from_raw(&[0xF8; 39]).unwrap();
        let low = ElectionLink::from_raw(&[0x00; 39]).unwrap();
        assert!(high > low);
        assert!(
            high.to_b64() < low.to_b64(),
            "the text order disagrees — which is why the column is decoded first"
        );
        assert_eq!(ElectionLink::from_b64(&high.to_b64()), Some(high));
        assert_eq!(ElectionLink::from_b64("uhCkk-not-a-hash"), None);
        assert_eq!(
            ElectionLink::from_b64(&high.to_b64()[1..]),
            None,
            "the u prefix is required"
        );
    }

    fn tie_row(conn: &mut SqliteConnection, ctx: &AppContext, id: &str) {
        create_content(
            conn,
            ctx,
            CreateContentInput {
                id: id.to_string(),
                title: id.to_string(),
                description: None,
                content_type: "concept".to_string(),
                content_format: "markdown".to_string(),
                blob_cid: None,
                content_size_bytes: None,
                metadata_json: None,
                reach: "commons".to_string(),
                created_by: None,
                tags: Vec::new(),
                content_body: None,
                dht_anchor_hash: None,
            },
        )
        .unwrap();
    }

    fn heal(
        conn: &mut SqliteConnection,
        ctx: &AppContext,
        id: &str,
        head: &str,
        ordering: CanonicalOrdering,
    ) -> StampOutcome {
        stamp_declared_head_mode(
            conn,
            ctx,
            id,
            head,
            None,
            Some(ContentProjectionPatch::default()),
            StampMode::HealCanonical,
            Some(ordering),
        )
        .unwrap()
    }

    fn stored_link(conn: &mut SqliteConnection, id: &str) -> Option<String> {
        content::table
            .filter(content::id.eq(id))
            .select(content::canonical_link_hash)
            .first::<Option<String>>(conn)
            .unwrap()
    }

    /// Two peers that projected different winners of an exact (tier, clock)
    /// tie converge on the one the zome elects — the higher link — and the
    /// loser cannot come back.
    #[test]
    fn an_exact_tie_converges_on_the_higher_link_and_stays_there() {
        let pool = crate::test_util::test_pool();
        let mut conn = pool.get().unwrap();
        let ctx = AppContext::default_lamad();
        tie_row(&mut conn, &ctx, "tie");

        assert_eq!(
            heal(&mut conn, &ctx, "tie", "uhCkkA", linked(10, false, 1)),
            StampOutcome::Stamped
        );
        assert_eq!(
            heal(&mut conn, &ctx, "tie", "uhCkkB", linked(10, false, 2)),
            StampOutcome::Stamped
        );
        assert_eq!(
            heal(&mut conn, &ctx, "tie", "uhCkkA", linked(10, false, 1)),
            StampOutcome::SkippedStale,
            "the lower link lost the election; it must not win the row back"
        );
        let winner = linked(10, false, 2).link.unwrap().to_b64();
        assert_eq!(stored_link(&mut conn, "tie"), Some(winner.clone()));

        // An older coordinator re-answering the same election without its link
        // refreshes the row and keeps the tiebreak already known.
        assert_eq!(
            heal(&mut conn, &ctx, "tie", "uhCkkB", ord(10, false)),
            StampOutcome::Refreshed
        );
        assert_eq!(stored_link(&mut conn, "tie"), Some(winner));
    }

    /// A row stamped before the link travelled learns it from the next answer
    /// for the same election; a head that moves without one forgets it.
    #[test]
    fn the_link_is_backfilled_by_its_own_election_and_cleared_by_a_move_without_one() {
        let pool = crate::test_util::test_pool();
        let mut conn = pool.get().unwrap();
        let ctx = AppContext::default_lamad();
        tie_row(&mut conn, &ctx, "backfill");

        assert_eq!(
            heal(&mut conn, &ctx, "backfill", "uhCkkA", ord(10, false)),
            StampOutcome::Stamped
        );
        assert_eq!(stored_link(&mut conn, "backfill"), None);
        assert_eq!(
            heal(&mut conn, &ctx, "backfill", "uhCkkA", linked(10, false, 5)),
            StampOutcome::Refreshed
        );
        assert_eq!(
            stored_link(&mut conn, "backfill"),
            Some(linked(10, false, 5).link.unwrap().to_b64())
        );
        assert_eq!(
            heal(&mut conn, &ctx, "backfill", "uhCkkB", ord(20, false)),
            StampOutcome::Stamped
        );
        assert_eq!(
            stored_link(&mut conn, "backfill"),
            None,
            "the link belonged to A's election"
        );
    }

    /// Refusal reasons are distinct and stable — they are metric label values,
    /// and conflating them re-creates exactly the ambiguity ("no election
    /// anywhere" vs "lost the comparison") that made this class undiagnosable.
    #[test]
    fn stale_reasons_are_distinct_and_labelled() {
        assert_eq!(
            canonical_move_verdict(None, Some(CanonicalOrdering::new(1, false))).unwrap_err(),
            StaleReason::StoredNull
        );
        assert_eq!(
            canonical_move_verdict(
                Some(CanonicalOrdering::new(1, false)),
                Some(CanonicalOrdering::new(2, false))
            )
            .unwrap_err(),
            StaleReason::NotNewer
        );
        assert_eq!(
            canonical_move_verdict(
                Some(CanonicalOrdering::new(9, false)),
                Some(CanonicalOrdering::new(1, true))
            )
            .unwrap_err(),
            StaleReason::Tier
        );
        let labels = [
            StaleReason::StoredNull.label(),
            StaleReason::NotNewer.label(),
            StaleReason::Tier.label(),
        ];
        assert_eq!(
            labels
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len(),
            3,
            "metric label values must be distinct"
        );
    }

    /// The SPIN signature (live 2026-07-26): when two peers hold genuinely
    /// different roots for the same id, each peer's own conductor keeps answering
    /// with ITS OWN head — the head the row already holds. The stamp still writes
    /// (patch refresh + ordering backfill) and `updated_at` advances, but the HEAD
    /// never moves and the cross-peer divergence is untouched.
    ///
    /// This MUST report `Refreshed`, never `Stamped`. Conflating them is what let
    /// matthew log 1578 `HEALED content anchor` lines in 12h while
    /// `elohim-host-landing` sat on an unchanged `uhCkkh_Gb…` and elohim.host sat
    /// on a different root — a spinning heal plane that read as a working one.
    #[test]
    fn same_head_restamp_is_refreshed_not_stamped_so_spin_is_legible() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");
        let id = "epr:two-roots";
        create_content(&mut conn, &ctx, mk_bundle(id)).unwrap();

        // This peer adopts its own root (the fill — real convergence from empty).
        let filled = stamp_declared_head_mode(
            &mut conn,
            &ctx,
            id,
            "uhCkk-own-root",
            Some(1_000),
            None,
            StampMode::HealCanonical,
            None,
        )
        .unwrap();
        assert_eq!(
            filled,
            StampOutcome::Stamped,
            "filling an empty row converges"
        );

        // Every subsequent sweep: the peer advertises a DIFFERENT root, so this row
        // is re-enqueued as divergent — but the own conductor answers `uhCkk-own-root`
        // again. The write happens; the head does not move.
        for sweep in 0..3 {
            let spun = stamp_declared_head_mode(
                &mut conn,
                &ctx,
                id,
                "uhCkk-own-root",
                Some(1_000),
                None,
                StampMode::HealCanonical,
                None,
            )
            .unwrap();
            assert_eq!(
                spun,
                StampOutcome::Refreshed,
                "sweep {sweep}: a same-head re-stamp is a no-op refresh, NOT a heal"
            );
        }

        // The head is exactly where it started — nothing converged.
        let row = get_content(&mut conn, &ctx, id, MinTrust::Invisible)
            .unwrap()
            .unwrap();
        assert_eq!(
            row.declared_head_action_hash.as_deref(),
            Some("uhCkk-own-root"),
            "the peer's divergent root was never adopted — only a canonical channel can do that"
        );

        // The legacy bool wrapper still reports `true` (there WAS a row and we
        // wrote it) — the Stamped/Refreshed split must not change that contract.
        assert!(
            stamp_declared_head(&mut conn, &ctx, id, "uhCkk-own-root", Some(1_000), None).unwrap(),
            "same-head refresh still counts as 'a row was written' for the bool callers"
        );
    }

    /// HEAD-election (iii): a verified `stamp_declared_head` carrying a patch
    /// overwrites an amber row's value fields (green-over-amber preserved) and
    /// promotes the row to notarized.
    #[test]
    fn stamp_declared_head_overwrites_amber_value_fields() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");
        let id = "epr:amber-then-stamped";

        // Amber row: converged blob_cid, no anchor, no declared head.
        create_content(&mut conn, &ctx, mk_bundle(id)).unwrap();
        update_content(
            &mut conn,
            &ctx,
            UpdateContentInput {
                id: id.to_string(),
                blob_cid: Some(
                    "bafkr4ih3ojcvfq3ib7a6bmqanbmmtbx2tfwjmusaxb42s7ondz53h6ybqi".to_string(),
                ),
                crdt_converged_at: Some(chrono::Utc::now().to_rfc3339()),
                ..Default::default()
            },
        )
        .unwrap();

        let pre = get_content(&mut conn, &ctx, id, MinTrust::Invisible)
            .unwrap()
            .unwrap();
        assert_eq!(
            pre.blob_cid.as_deref(),
            Some("bafkr4ih3ojcvfq3ib7a6bmqanbmmtbx2tfwjmusaxb42s7ondz53h6ybqi")
        );
        assert!(pre.dht_anchor_hash.is_none(), "amber row is not notarized");
        assert!(pre.declared_head_action_hash.is_none());

        // Verified stamp carries a green blob_cid — green overwrites amber value fields.
        let stamped = stamp_declared_head(
            &mut conn,
            &ctx,
            id,
            "uhCkk-verified-head",
            None,
            Some(ContentProjectionPatch {
                blob_cid: Some(
                    "bafkr4ih3i5nbafgdpoxkcviahqln4ymai6rqz2d2c67frci5fhcy7jrzhy".to_string(),
                ),
                ..Default::default()
            }),
        )
        .unwrap();
        assert!(stamped);

        let row = get_content(&mut conn, &ctx, id, MinTrust::Invisible)
            .unwrap()
            .unwrap();
        assert_eq!(
            row.blob_cid.as_deref(),
            Some("bafkr4ih3i5nbafgdpoxkcviahqln4ymai6rqz2d2c67frci5fhcy7jrzhy"),
            "verified (green) stamp overwrites the amber blob_cid value field"
        );
        assert_eq!(
            row.blob_cid.as_deref(),
            Some("bafkr4ih3i5nbafgdpoxkcviahqln4ymai6rqz2d2c67frci5fhcy7jrzhy")
        );
        assert_eq!(
            row.declared_head_action_hash.as_deref(),
            Some("uhCkk-verified-head")
        );
        assert_eq!(
            row.dht_anchor_hash.as_deref(),
            Some("uhCkk-verified-head"),
            "stamp promotes the row to notarized (green)"
        );
        assert!(
            row.crdt_converged_at.is_some(),
            "amber marker is harmless residue — never cleared by the stamp"
        );
    }

    // ========================================================================
    // Anchor liveness — the DEAD-anchor class (2026-08-21 re-key RCA)
    // ========================================================================

    /// Insert an anchored row directly, so the liveness tests do not depend on
    /// the create/upsert paths they are meant to be independent of.
    fn insert_anchored_row(
        conn: &mut SqliteConnection,
        ctx: &AppContext,
        id: &str,
        anchor: Option<&str>,
    ) {
        let new = NewContent {
            id,
            h_app_id: &ctx.h_app_id,
            title: id,
            description: None,
            content_type: "concept",
            content_format: "markdown",
            blob_cid: None,
            content_size_bytes: None,
            metadata_json: None,
            reach: "public",
            created_by: None,
            content_body: None,
            dht_anchor_hash: anchor,
            server_blob_cid: None,
        };
        diesel::insert_into(content::table)
            .values(&new)
            .execute(conn)
            .expect("insert anchored row");
        // These liveness tests model this peer's OWN rows (the re-keyed-peer
        // class), which the heal arms may re-author.
        mark_locally_authored(conn, ctx, &[id.to_string()], AUTHORED_VIA_LOCAL_CREATE)
            .expect("mark locally authored");
    }

    fn anchor_state_of(conn: &mut SqliteConnection, ctx: &AppContext, id: &str) -> AnchorState {
        let raw: Option<String> = content::table
            .filter(content::h_app_id.eq(&ctx.h_app_id))
            .filter(content::id.eq(id))
            .select(content::dht_anchor_state)
            .first::<Option<String>>(conn)
            .expect("row exists");
        AnchorState::from_column(raw.as_deref())
    }

    #[test]
    fn classifier_separates_dead_from_live_from_null() {
        // THE defect in one assertion: a row that IS anchored whose own
        // conductor answers ABSENT is DEAD — a state the present/absent test
        // `reanchor_backfill` applied could not express, which is why a
        // re-keyed peer served dead-key anchors as `notarized` forever.
        assert_eq!(
            classify_anchor_state(Some("uhCkkDPLSsQyl7TDAiFAWo"), ConductorAnswer::Absent),
            AnchorState::Dead
        );
        // Live: the conductor resolved it.
        assert_eq!(
            classify_anchor_state(Some("uhCkkDPLSsQyl7TDAiFAWo"), ConductorAnswer::Present),
            AnchorState::Live
        );
        // A NULL-anchor row is NEVER dead — it belongs to reanchor_backfill's
        // bootstrap arm, and collapsing the two classes would put one row on
        // both arms of the same sweep.
        assert_eq!(
            classify_anchor_state(None, ConductorAnswer::Absent),
            AnchorState::Unverified
        );
        assert_eq!(
            classify_anchor_state(None, ConductorAnswer::Present),
            AnchorState::Unverified
        );
        // An empty-string anchor is a corrupt write, not a claim to judge —
        // same discipline `declared_head_for` applies to declarations.
        assert_eq!(
            classify_anchor_state(Some("   "), ConductorAnswer::Absent),
            AnchorState::Unverified
        );
        // LOAD-BEARING: an unreachable conductor is NOT evidence of death.
        // Downgrading provenance on a transport hiccup would make silence do
        // the work of evidence — the ghost-declaration deadlock's exact shape.
        assert_eq!(
            classify_anchor_state(Some("uhCkkDPLSsQyl7TDAiFAWo"), ConductorAnswer::Unreachable),
            AnchorState::Unverified
        );
    }

    #[test]
    fn unverified_persists_as_null_and_round_trips() {
        assert_eq!(AnchorState::Unverified.as_column(), None);
        assert_eq!(AnchorState::Dead.as_column(), Some("dead"));
        assert_eq!(AnchorState::Live.as_column(), Some("live"));
        assert_eq!(AnchorState::from_column(None), AnchorState::Unverified);
        assert_eq!(AnchorState::from_column(Some("dead")), AnchorState::Dead);
        assert_eq!(AnchorState::from_column(Some("live")), AnchorState::Live);
        // A literal this build does not understand degrades to Unverified —
        // never laundered into a death verdict.
        assert_eq!(
            AnchorState::from_column(Some("entombed")),
            AnchorState::Unverified
        );
        // The wire NAMES unverified (a missing key would read as an old server).
        assert_eq!(AnchorState::Unverified.as_wire(), "unverified");
        assert!(AnchorState::Dead.is_dead());
        assert!(!AnchorState::Live.is_dead());
        assert!(!AnchorState::Unverified.is_dead());
    }

    #[test]
    fn reanchor_sweep_leaves_attestations_for_their_issuer() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("backfill-test");
        for (id, anchor) in [
            ("att-null", None),
            ("att-dead", Some("prior-issue")),
            ("content-null", None),
            ("content-dead", Some("prior-content")),
        ] {
            insert_anchored_row(&mut conn, &ctx, id, anchor);
        }
        diesel::update(content::table.filter(content::id.eq_any(["att-null", "att-dead"])))
            .set(content::content_type.eq("attestation:humanness"))
            .execute(&mut conn)
            .unwrap();
        mark_anchor_state(
            &mut conn,
            &ctx,
            &["att-dead".into(), "content-dead".into()],
            AnchorState::Dead,
        )
        .unwrap();

        // Even with local authorship marks and one place in each sweep, only
        // ordinary content is selected. The pending counts still see all rows.
        let null = list_unanchored_content_ids(&mut conn, &ctx, 1).unwrap();
        let dead = list_dead_anchor_content_ids(&mut conn, &ctx, 1).unwrap();
        assert_eq!(null.len(), 1);
        assert_eq!(null[0].0, "content-null");
        assert_eq!(dead.len(), 1);
        assert_eq!(dead[0].0, "content-dead");
        assert_eq!(
            list_unanchored_content_ids(&mut conn, &ctx, 10).unwrap(),
            null
        );
        assert_eq!(
            list_dead_anchor_content_ids(&mut conn, &ctx, 10).unwrap(),
            dead
        );
        assert_eq!(count_unanchored_content(&mut conn, &ctx).unwrap(), 2);
        assert_eq!(count_dead_anchor_content(&mut conn, &ctx).unwrap(), 2);
        assert_eq!(
            count_local_attestations_awaiting_issuer(&mut conn, &ctx).unwrap(),
            (1, 1)
        );
        clear_locally_authored(&mut conn, &ctx, "att-dead").unwrap();
        assert_eq!(
            count_local_attestations_awaiting_issuer(&mut conn, &ctx).unwrap(),
            (1, 0)
        );
        assert_eq!(
            count_dead_anchor_not_locally_authored(&mut conn, &ctx).unwrap(),
            1
        );
    }

    #[test]
    fn dead_marking_is_anchored_only_and_selects_the_heal_candidates() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");

        insert_anchored_row(&mut conn, &ctx, "rekeyed-01", Some("uhCkkDEAD01"));
        insert_anchored_row(&mut conn, &ctx, "rekeyed-02", Some("uhCkkDEAD02"));
        insert_anchored_row(&mut conn, &ctx, "healthy-01", Some("uhCkkLIVE01"));
        insert_anchored_row(&mut conn, &ctx, "never-authored", None);

        // The sweep marks the anchored ∩ conductor-absent set. `never-authored`
        // is handed in deliberately: the writer must REFUSE it (NULL anchor),
        // or one row would enter both heal arms.
        let marked = mark_anchor_state(
            &mut conn,
            &ctx,
            &[
                "rekeyed-01".to_string(),
                "rekeyed-02".to_string(),
                "never-authored".to_string(),
            ],
            AnchorState::Dead,
        )
        .unwrap();
        assert_eq!(marked, 2, "a NULL-anchor row has no anchor to judge");
        assert_eq!(
            anchor_state_of(&mut conn, &ctx, "never-authored"),
            AnchorState::Unverified
        );

        // The heal arm sees exactly the dead rows — never the live one, never
        // the NULL-anchor one (disjoint from list_unanchored_content_ids).
        let dead = list_dead_anchor_content_ids(&mut conn, &ctx, 100).unwrap();
        let dead_ids: Vec<&str> = dead.iter().map(|(id, _, _)| id.as_str()).collect();
        assert_eq!(dead_ids, vec!["rekeyed-01", "rekeyed-02"]);
        assert_eq!(count_dead_anchor_content(&mut conn, &ctx).unwrap(), 2);

        let unanchored = list_unanchored_content_ids(&mut conn, &ctx, 100).unwrap();
        let unanchored_ids: Vec<&str> = unanchored.iter().map(|(id, _, _)| id.as_str()).collect();
        assert_eq!(
            unanchored_ids,
            vec!["never-authored"],
            "the two heal arms must partition the candidate space, not overlap"
        );

        // The verdict carries WHEN it was taken, so a stale `dead` is legible
        // as stale rather than eternal.
        let checked: Option<String> = content::table
            .filter(content::id.eq("rekeyed-01"))
            .select(content::dht_anchor_checked_at)
            .first::<Option<String>>(&mut conn)
            .unwrap();
        assert!(checked.is_some(), "the verdict must record its timestamp");

        // A bounded sweep drains oldest-first, deterministically.
        let capped = list_dead_anchor_content_ids(&mut conn, &ctx, 1).unwrap();
        assert_eq!(capped.len(), 1);
        assert_eq!(
            list_dead_anchor_content_ids(&mut conn, &ctx, 0)
                .unwrap()
                .len(),
            0
        );
    }

    #[test]
    fn a_received_dead_row_is_counted_dead_never_selected_and_named() {
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");
        insert_anchored_row(&mut conn, &ctx, "own-dead", Some("uhCkkOWN"));
        insert_anchored_row(&mut conn, &ctx, "received-dead", Some("uhCkkTHEIRS"));
        // `received-dead` arrived from a peer: no local authorship row.
        diesel::delete(
            content_local_authorship::table
                .filter(content_local_authorship::h_app_id.eq(&ctx.h_app_id))
                .filter(content_local_authorship::content_id.eq("received-dead")),
        )
        .execute(&mut conn)
        .unwrap();
        mark_anchor_state(
            &mut conn,
            &ctx,
            &["own-dead".to_string(), "received-dead".to_string()],
            AnchorState::Dead,
        )
        .unwrap();

        let selected: Vec<String> = list_dead_anchor_content_ids(&mut conn, &ctx, 100)
            .unwrap()
            .into_iter()
            .map(|(id, _, _)| id)
            .collect();
        assert_eq!(selected, vec!["own-dead".to_string()]);
        assert_eq!(count_dead_anchor_content(&mut conn, &ctx).unwrap(), 2);
        assert_eq!(
            count_dead_anchor_not_locally_authored(&mut conn, &ctx).unwrap(),
            1,
            "the received row is counted dead and named, never selected"
        );
    }

    #[test]
    fn reauthoring_a_dead_row_retires_it_from_the_heal_arm() {
        // The end of the thrash: once a dead row is re-authored under the live
        // key, `upsert_with_anchor` observes a real action hash and revives the
        // verdict. Without this the healed row would be re-selected every
        // sweep forever.
        let mut conn = setup_test_db();
        let ctx = AppContext::new("lamad");
        insert_anchored_row(&mut conn, &ctx, "rekeyed-01", Some("uhCkkDEADKEY"));
        mark_anchor_state(
            &mut conn,
            &ctx,
            &["rekeyed-01".to_string()],
            AnchorState::Dead,
        )
        .unwrap();
        assert_eq!(count_dead_anchor_content(&mut conn, &ctx).unwrap(), 1);

        upsert_with_anchor(
            &mut conn,
            &ctx,
            "rekeyed-01",
            ContentProjectionPatch::default(),
            "uhCkkFRESHLIVEKEY",
            HeadElection::PreserveExistingDeclaration,
        )
        .unwrap();

        assert_eq!(
            anchor_state_of(&mut conn, &ctx, "rekeyed-01"),
            AnchorState::Live,
            "a conductor that returned an action hash IS a live observation"
        );
        assert_eq!(
            count_dead_anchor_content(&mut conn, &ctx).unwrap(),
            0,
            "a re-authored row must leave the dead-anchor candidate set"
        );
    }

    #[test]
    fn anchor_state_is_app_scoped() {
        // The verdict is per-conductor, and a conductor serves one app scope —
        // marking must never reach across it.
        let mut conn = setup_test_db();
        let lamad = AppContext::new("lamad");
        let elohim = AppContext::new("elohim");
        insert_anchored_row(&mut conn, &lamad, "shared-id", Some("uhCkkA"));
        insert_anchored_row(&mut conn, &elohim, "shared-id-2", Some("uhCkkB"));

        mark_anchor_state(
            &mut conn,
            &lamad,
            &["shared-id".to_string(), "shared-id-2".to_string()],
            AnchorState::Dead,
        )
        .unwrap();
        assert_eq!(count_dead_anchor_content(&mut conn, &lamad).unwrap(), 1);
        assert_eq!(count_dead_anchor_content(&mut conn, &elohim).unwrap(), 0);
    }

    // ── F19: adopting an EARNED head widens reach (never narrows) ───────────

    /// A row at `reach` with one AUTHORED edge (the verified-source-head
    /// projection) and one plain explicit edge, both at `reach`.
    fn f19_row(conn: &mut SqliteConnection, ctx: &AppContext, id: &str, reach: &str) {
        create_content(
            conn,
            ctx,
            CreateContentInput {
                id: id.to_string(),
                title: id.to_string(),
                description: None,
                content_type: "concept".to_string(),
                content_format: "markdown".to_string(),
                blob_cid: None,
                content_size_bytes: None,
                metadata_json: None,
                reach: reach.to_string(),
                created_by: None,
                tags: Vec::new(),
                content_body: Some("body".to_string()),
                dht_anchor_hash: None,
            },
        )
        .unwrap();
        super::super::authored_edges::replace_authored_edges(
            conn,
            ctx,
            id,
            &[super::super::authored_edges::AuthoredEdge {
                relationship_type: "RELATES_TO".to_string(),
                target_id: format!("{id}-authored-target"),
                role: None,
            }],
            reach,
            None,
        )
        .unwrap();
        super::super::relationships_diesel::create_relationship(
            conn,
            ctx,
            super::super::relationships_diesel::CreateRelationshipInput {
                id: Some(format!("rel-posted-{id}")),
                source_id: id.to_string(),
                target_id: format!("{id}-posted-target"),
                relationship_type: "RELATES_TO".to_string(),
                confidence: 1.0,
                // A separately seeded/path edge is not part of the source's
                // signed authored-edge set and must never widen with it.
                inference_source: "path".to_string(),
                is_bidirectional: false,
                provenance_chain_json: None,
                governance_layer: None,
                reach: Some(reach.to_string()),
                metadata_json: None,
            },
        )
        .unwrap();
    }

    /// (row reach, authored edge reach, posted edge reach).
    fn f19_reaches(conn: &mut SqliteConnection, id: &str) -> (String, String, String) {
        use crate::db::diesel_schema::relationships;
        let row: String = content::table
            .filter(content::id.eq(id))
            .select(content::reach)
            .first(conn)
            .unwrap();
        let edge = |conn: &mut SqliteConnection, target: String| -> String {
            relationships::table
                .filter(relationships::source_id.eq(id))
                .filter(relationships::target_id.eq(target))
                .select(relationships::reach)
                .first(conn)
                .unwrap()
        };
        let authored = edge(conn, format!("{id}-authored-target"));
        let posted = edge(conn, format!("{id}-posted-target"));
        (row, authored, posted)
    }

    fn f19_adopt(
        conn: &mut SqliteConnection,
        ctx: &AppContext,
        id: &str,
        head: &str,
        reach: &str,
        mode: StampMode,
        ordering: CanonicalOrdering,
    ) -> StampOutcome {
        stamp_declared_head_mode(
            conn,
            ctx,
            id,
            head,
            None,
            Some(ContentProjectionPatch {
                reach: Some(reach.to_string()),
                title: Some(format!("public title for {id}")),
                description: Some(String::new()),
                content_type: Some("concept".to_string()),
                content_format: Some("markdown".to_string()),
                metadata_json: Some("{}".to_string()),
                content_body: Some(Some(format!("signed body for {id}"))),
                tags: Some(Vec::new()),
                relationships: Some(vec![super::super::authored_edges::AuthoredEdge {
                    relationship_type: "RELATES_TO".to_string(),
                    target_id: format!("{id}-authored-target"),
                    role: None,
                }]),
                ..Default::default()
            }),
            mode,
            Some(ordering),
        )
        .unwrap()
    }

    /// The FCT v2 publish: a peer holds the id at `private` (an old seeder
    /// default); adopting the steward's EARNED head at `commons` opens the row
    /// and the edges projected from its verified source head — and ONLY those:
    /// an edge that stated its own reach does not follow the source up. A
    /// same-head refresh under the earned election heals a row adopted before
    /// reach travelled.
    #[test]
    fn f19_adopting_an_earned_head_widens_the_row_and_its_authored_edges() {
        let pool = crate::test_util::test_pool();
        let mut conn = pool.get().unwrap();
        let ctx = AppContext::default_lamad();

        f19_row(&mut conn, &ctx, "fct-atom", "private");
        assert_eq!(
            f19_adopt(
                &mut conn,
                &ctx,
                "fct-atom",
                "uhCkkEarned",
                "commons",
                StampMode::HealCanonical,
                ord(10, true),
            ),
            StampOutcome::Stamped
        );
        assert_eq!(
            f19_reaches(&mut conn, "fct-atom"),
            ("commons".into(), "commons".into(), "private".into())
        );

        // Adopted before this cure: the row already obeys the earned head at
        // `private`. The same-head refresh widens it.
        f19_row(&mut conn, &ctx, "fct-adopted-early", "private");
        assert_eq!(
            heal(
                &mut conn,
                &ctx,
                "fct-adopted-early",
                "uhCkkEarly",
                ord(10, true)
            ),
            StampOutcome::Stamped
        );
        assert_eq!(f19_reaches(&mut conn, "fct-adopted-early").0, "private");
        assert_eq!(
            f19_adopt(
                &mut conn,
                &ctx,
                "fct-adopted-early",
                "uhCkkEarly",
                "commons",
                StampMode::HealCanonical,
                ord(10, true),
            ),
            StampOutcome::Refreshed
        );
        assert_eq!(
            f19_reaches(&mut conn, "fct-adopted-early"),
            ("commons".into(), "commons".into(), "private".into())
        );
    }

    /// A merely DECLARED (staging-tier) head, and a fallback answer carrying an
    /// earned-looking ordering on a non-canonical channel, keep reach
    /// insert-only.
    #[test]
    fn f19_a_non_earned_head_never_widens() {
        let pool = crate::test_util::test_pool();
        let mut conn = pool.get().unwrap();
        let ctx = AppContext::default_lamad();

        f19_row(&mut conn, &ctx, "staged", "private");
        assert_eq!(
            f19_adopt(
                &mut conn,
                &ctx,
                "staged",
                "uhCkkStaged",
                "commons",
                StampMode::HealCanonical,
                ord(10, false),
            ),
            StampOutcome::Stamped
        );
        assert_eq!(
            f19_reaches(&mut conn, "staged"),
            ("private".into(), "private".into(), "private".into())
        );

        for mode in [
            StampMode::GapFill,
            StampMode::LegacySignal,
            StampMode::Declare,
        ] {
            let id = format!("mode-{mode:?}");
            f19_row(&mut conn, &ctx, &id, "private");
            f19_adopt(
                &mut conn,
                &ctx,
                &id,
                "uhCkkOther",
                "commons",
                mode,
                ord(10, true),
            );
            assert_eq!(
                f19_reaches(&mut conn, &id).0,
                "private",
                "{mode:?} is not the earned-adoption channel"
            );
        }
    }

    /// Narrowing is not applied by adoption (deliberate — RC-4), and the new
    /// version must not land under the old wider reach. The entire heal is held
    /// so neither its private body nor its edges become public.
    #[test]
    fn f19_an_earned_head_at_a_narrower_reach_never_narrows() {
        let pool = crate::test_util::test_pool();
        let mut conn = pool.get().unwrap();
        let ctx = AppContext::default_lamad();

        f19_row(&mut conn, &ctx, "open", "commons");
        assert_eq!(
            f19_adopt(
                &mut conn,
                &ctx,
                "open",
                "uhCkkNarrow",
                "private",
                StampMode::HealCanonical,
                ord(10, true),
            ),
            StampOutcome::SkippedStale
        );
        assert_eq!(
            f19_reaches(&mut conn, "open"),
            ("commons".into(), "commons".into(), "commons".into())
        );
        let row = get_content(&mut conn, &ctx, "open", MinTrust::Invisible)
            .unwrap()
            .unwrap();
        assert_eq!(row.content_body.as_deref(), Some("body"));
    }

    /// An unrecognized reach word cannot be ordered, so it moves nothing — on
    /// either side of the comparison.
    #[test]
    fn f19_an_unknown_reach_word_never_widens() {
        let pool = crate::test_util::test_pool();
        let mut conn = pool.get().unwrap();
        let ctx = AppContext::default_lamad();

        f19_row(&mut conn, &ctx, "odd-incoming", "private");
        f19_adopt(
            &mut conn,
            &ctx,
            "odd-incoming",
            "uhCkkOdd",
            "galactic",
            StampMode::HealCanonical,
            ord(10, true),
        );
        assert_eq!(
            f19_reaches(&mut conn, "odd-incoming"),
            ("private".into(), "private".into(), "private".into())
        );

        f19_row(&mut conn, &ctx, "odd-stored", "galactic");
        f19_adopt(
            &mut conn,
            &ctx,
            "odd-stored",
            "uhCkkOdd",
            "commons",
            StampMode::HealCanonical,
            ord(10, true),
        );
        assert_eq!(f19_reaches(&mut conn, "odd-stored").0, "galactic");
    }

    /// The adopted entry must carry the bytes it opens. An empty inline body
    /// with no blob preserves the old row body (`body_from_verified_entry`), so
    /// an earned election may move the head but cannot disclose those retained
    /// bytes by widening reach.
    #[test]
    fn f19_a_head_that_keeps_the_previous_body_never_widens() {
        let pool = crate::test_util::test_pool();
        let mut conn = pool.get().unwrap();
        let ctx = AppContext::default_lamad();

        f19_row(&mut conn, &ctx, "body-kept", "private");
        let outcome = stamp_declared_head_mode(
            &mut conn,
            &ctx,
            "body-kept",
            "uhCkkEmptyEarned",
            None,
            Some(ContentProjectionPatch {
                reach: Some("commons".to_string()),
                title: Some("body-kept public title".to_string()),
                description: Some(String::new()),
                content_type: Some("concept".to_string()),
                content_format: Some("markdown".to_string()),
                metadata_json: Some("{}".to_string()),
                // The verified entry carried empty content and no blob, so
                // `body_from_verified_entry` produced None (preserve old body).
                content_body: body_from_verified_entry("", None),
                blob_cid: None,
                tags: Some(Vec::new()),
                relationships: Some(vec![super::super::authored_edges::AuthoredEdge {
                    relationship_type: "RELATES_TO".to_string(),
                    target_id: "body-kept-authored-target".to_string(),
                    role: None,
                }]),
                ..Default::default()
            }),
            StampMode::HealCanonical,
            Some(ord(10, true)),
        )
        .unwrap();
        assert_eq!(outcome, StampOutcome::Stamped);
        assert_eq!(
            f19_reaches(&mut conn, "body-kept"),
            ("private".into(), "private".into(), "private".into())
        );
        let row = get_content(&mut conn, &ctx, "body-kept", MinTrust::Invisible)
            .unwrap()
            .unwrap();
        assert_eq!(row.content_body.as_deref(), Some("body"));
    }

    /// A non-empty inline body is not enough when a null blob pointer would
    /// preserve the previous version's private blob. The row stays private
    /// until an adopted version carries a replacement blob or no old pointer
    /// remains to disclose.
    #[test]
    fn f19_a_head_that_keeps_the_previous_blob_never_widens() {
        let pool = crate::test_util::test_pool();
        let mut conn = pool.get().unwrap();
        let ctx = AppContext::default_lamad();

        f19_row(&mut conn, &ctx, "blob-kept", "private");
        diesel::update(
            content::table
                .filter(content::h_app_id.eq(&ctx.h_app_id))
                .filter(content::id.eq("blob-kept")),
        )
        .set((
            content::blob_cid.eq(Some("bafk-private-old")),
            content::blob_cid.eq(Some("bafk-private-old")),
        ))
        .execute(&mut conn)
        .unwrap();

        assert_eq!(
            f19_adopt(
                &mut conn,
                &ctx,
                "blob-kept",
                "uhCkkInlineEarned",
                "commons",
                StampMode::HealCanonical,
                ord(10, true),
            ),
            StampOutcome::Stamped
        );
        assert_eq!(f19_reaches(&mut conn, "blob-kept").0, "private");
        assert_eq!(
            blob_cid_for(&mut conn, &ctx, "blob-kept")
                .unwrap()
                .as_deref(),
            Some("bafk-private-old")
        );
    }

    /// An own commit may deliberately narrow reach after an earned election.
    /// `Declare` keeps the authenticated election ordering as a floor, so a
    /// delayed older earned election cannot beat an erased clock and reopen it.
    #[test]
    fn f19_an_older_election_cannot_reopen_an_author_narrowing() {
        let pool = crate::test_util::test_pool();
        let mut conn = pool.get().unwrap();
        let ctx = AppContext::default_lamad();

        f19_row(&mut conn, &ctx, "author-narrowed", "private");
        assert_eq!(
            f19_adopt(
                &mut conn,
                &ctx,
                "author-narrowed",
                "uhCkkEarned20",
                "commons",
                StampMode::HealCanonical,
                ord(20, true),
            ),
            StampOutcome::Stamped
        );
        mirror_committed_reach(&mut conn, &ctx, "author-narrowed", "private").unwrap();
        upsert_with_anchor(
            &mut conn,
            &ctx,
            "author-narrowed",
            ContentProjectionPatch {
                content_body: Some(Some("author's narrowed body".to_string())),
                ..Default::default()
            },
            "uhCkkAuthorNarrowing",
            HeadElection::Declare,
        )
        .unwrap();

        let stale = f19_adopt(
            &mut conn,
            &ctx,
            "author-narrowed",
            "uhCkkEarned10",
            "commons",
            StampMode::HealCanonical,
            ord(10, true),
        );
        assert_eq!(stale, StampOutcome::SkippedStale);
        assert_eq!(f19_reaches(&mut conn, "author-narrowed").0, "private");
    }

    /// A legacy adopted head with no `metadata.relationships` key does not
    /// restate any edge. The row may widen, but its previously projected edge
    /// remains private rather than inheriting authority the new head omitted.
    #[test]
    fn f19_an_unrestated_authored_edge_stays_narrow() {
        let pool = crate::test_util::test_pool();
        let mut conn = pool.get().unwrap();
        let ctx = AppContext::default_lamad();

        f19_row(&mut conn, &ctx, "legacy-edges", "private");
        assert_eq!(
            stamp_declared_head_mode(
                &mut conn,
                &ctx,
                "legacy-edges",
                "uhCkkLegacyEdges",
                None,
                Some(ContentProjectionPatch {
                    reach: Some("commons".to_string()),
                    title: Some("legacy edge title".to_string()),
                    description: Some(String::new()),
                    content_type: Some("concept".to_string()),
                    content_format: Some("markdown".to_string()),
                    metadata_json: Some("{}".to_string()),
                    content_body: Some(Some("the adopted head's body".to_string())),
                    tags: Some(Vec::new()),
                    relationships: None,
                    ..Default::default()
                }),
                StampMode::HealCanonical,
                Some(ord(10, true)),
            )
            .unwrap(),
            StampOutcome::Stamped
        );
        assert_eq!(
            f19_reaches(&mut conn, "legacy-edges"),
            ("commons".into(), "private".into(), "private".into())
        );
    }
}
