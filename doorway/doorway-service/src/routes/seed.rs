//! Admin Seed Routes - Blob upload for seeding operations
//!
//! Provides endpoints for uploading blobs during initial seeding:
//! - `PUT /admin/seed/blob` - Upload a blob, forwarded to elohim-storage
//!
//! ## Security
//!
//! These endpoints require seed authority: this doorway's own admin identity
//! (API key or JWT) at any stage, or — while the DECLARED network stage is
//! still pre-coordination — an on-the-box (loopback) caller or the fleet's
//! declared seed-authority key (`API_KEY_SEED`). Authority is never derived
//! from `DEV_MODE`; see [`require_seed_authority`].
//!
//! ## Flow
//!
//! ```text
//! Seeder → PUT /admin/seed/blob → Doorway
//!                                   ├── Local cache (fast, write-through)
//!                                   └── Forward to elohim-storage (authoritative)
//! ```
//!
//! Doorway acts as a write-cache (like SSD cache for HDD).
//! elohim-storage is the authoritative blob store.

use bytes::Bytes;
use elohim_address::{compute_bytes_cid, ByteCid};
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::{Request, Response, StatusCode};
use serde::Serialize;
use std::sync::Arc;
use tracing::{debug, error, info, warn};

use seam_contracts::freshness::NetworkStage;

use crate::auth::{extract_http_permission, ApiKeyValidator, PermissionLevel};
use crate::server::AppState;
use crate::services::caller_statement::{self, Voucher};

// =============================================================================
// Authorization gate — Stage A (CI seed authority)
// =============================================================================

/// Require seed/cache-mutation authority for an incoming request.
///
/// Stage A — resolves to the `seed-content` operator capability at Stage C
/// (`auth/operator.rs`); transition-window Admin check per `operator.rs`
/// sanction. Until the capability-scoped resolver is wired for the seed path,
/// this gate accepts any request that resolves to [`PermissionLevel::Admin`]
/// (legacy Admin JWT or admin API key) at ANY stage, plus two affordances that
/// exist only while the DECLARED stage is pre-coordination: an on-the-box
/// (loopback) caller, and the fleet's declared seed-authority key
/// (`API_KEY_SEED`). Authority is derived from the declared stage, never from
/// `DEV_MODE` — see the body for why that swap preserves deployed behaviour.
///
/// Returns:
/// - `Ok(())` if authorized (pre-coordination loopback, pre-coordination fleet
///   seed key, or resolved level >= Admin).
/// - `Err(401)` if no/invalid bearer resolved to [`PermissionLevel::Public`].
/// - `Err(403)` if authenticated but below Admin.
///
/// Generic over the request body type so the gate runs on request **headers
/// only** — a rejected request never has its blob body consumed.
// Matches the established `require_admin`/`get_jwt_validator` pattern in
// admin_users.rs: rejection responses carry a full `Response` in the Err arm.
pub(crate) fn require_seed_authority<B>(
    state: &AppState,
    req: &Request<B>,
    peer_is_loopback: bool,
) -> Result<(), Box<Response<Full<Bytes>>>> {
    // ── How seed authority is decided ───────────────────────────────────────
    //
    // Seed authority is priced against the network's DECLARED operating stage
    // (`ELOHIM_NETWORK_STAKES`, resolved once at boot into
    // `AppState::network_stage`, fail-closed to `Bootstrap`) — NEVER against
    // `DEV_MODE`. That is the discipline elohim-storage states in
    // `trust/stage.rs`, naming this very file's neighbour: "`NetworkStage` must
    // never derive from any `DEV_MODE` flag — neither elohim-storage's inert one
    // nor doorway's live, auth-permissive one (`config.rs`)." This gate was the
    // last place in the doorway still deriving a posture from that flag.
    //
    // WHY THE SWAP IS NOT A WIDENING: every deployed doorway manifest sets
    // `DEV_MODE: "true"` (alpha, alpha-b, prod, staging, staging-read) and NONE
    // declares `ELOHIM_NETWORK_STAKES`, so every one of them resolves to
    // `Bootstrap`. `Bootstrap < Coordinated` holds in exactly the places
    // `dev_mode` held, so deployed behaviour is preserved — while a doorway that
    // declares `coordinated`/`enforced` switches BOTH pre-coordination
    // affordances off by itself. That expiry is designed, not accidental: past
    // coordination the deploy pipeline is expected to carry a bounded, revocable
    // authority (the REA compute-commitment path already shadow-running behind
    // `DELEGATES_COMPUTE_OP_GATE`) instead of a standing key.
    let pre_coordination = state.network_stage < NetworkStage::Coordinated;

    // (1) THE CALLER IS ON THE BOX. `peer_is_loopback` is derived from the
    // ACCEPTED SOCKET's peer address, never from `X-Forwarded-For` — an attacker
    // sets headers, not the kernel's notion of who connected. Behind a cluster
    // ingress the peer is the ingress pod (not loopback), so the fleet
    // authenticates; on a developer's box the peer is 127.0.0.1, so
    // `pnpm run hc:start:seed` and the local mesh keep working with no
    // credential and nothing to configure.
    //
    // This is the conjunct commit 62b658784 added, and it carries the security
    // property: the flag ALONE used to pass, and since every deployed manifest
    // sets it, this gate and the four `/admin/cache/*` mutation routes were
    // reachable with no credential from the open web (proven 2026-08-24 on the
    // local mesh — an anonymous PUT with a deliberately wrong blob address
    // answered `409 Hash mismatch`, i.e. it passed the gate and was stopped only
    // by content addressing).
    if pre_coordination && peer_is_loopback {
        return Ok(());
    }

    // (2) THE FLEET'S DECLARED SEED AUTHORITY. One deploy pipeline operates
    // several doorways whose own operator identities are DELIBERATELY distinct
    // (`alpha-b.yaml`), so "may this caller seed?" is not the same question as
    // "is this caller MY admin?" — `API_KEY_SEED` answers the first,
    // `API_KEY_ADMIN` the second. Conflating them is what stranded the apex:
    // CI holds one key, doorway-B has another, and `DEV_MODE: "true"` stood in
    // for the missing per-host credential until (1) closed that bypass.
    //
    // Presence-keyed: a doorway declaring no seed key has NO fleet seed
    // authority (prod declares none), so this cannot become a production posture
    // by accident. Scoped to THIS gate — the key never enters
    // `extract_http_permission`'s ladder, so it authorizes seeding and cache
    // mutation and nothing else: it cannot read a user, mint a token, promote an
    // account, or reach the conductor.
    if seed_key_presented(state, req) {
        return Ok(());
    }

    // (3) THIS DOORWAY'S OWN OPERATOR IDENTITY — valid at EVERY stage.

    let level = extract_http_permission(state, req, peer_is_loopback);
    if level >= PermissionLevel::Admin {
        Ok(())
    } else if level >= PermissionLevel::Authenticated {
        // Real identity, but not operator-grade: distinguish from anonymous.
        Err(Box::new(error_response(
            StatusCode::FORBIDDEN,
            "Admin permission required to seed content",
        )))
    } else {
        Err(Box::new(error_response(
            StatusCode::UNAUTHORIZED,
            "Authentication required to seed content",
        )))
    }
}

/// Does this request carry the seed key, at a stage that still accepts it?
pub(crate) fn seed_key_presented<B>(state: &AppState, req: &Request<B>) -> bool {
    state.network_stage < NetworkStage::Coordinated && fleet_seed_authority_presented(state, req)
}

/// Does this request carry the fleet's declared seed-authority key?
///
/// Header-only, like the gate that calls it, so a rejected request never has its
/// blob body consumed.
///
/// Returns `false` when no seed key is configured, when the request carries no
/// `X-API-Key`, or when the presented value does not match. The explicit
/// `Some(presented)` guard is LOAD-BEARING, not defensive:
/// [`ApiKeyValidator::validate`] answers `Some(PermissionLevel::Public)` for a
/// MISSING key, so matching on the level alone without that guard would be a
/// bug the moment the match arm widened.
///
/// `ApiKeyValidator` is used purely to reuse its constant-time comparison; the
/// level it yields is local to this function and never reaches a caller, which
/// is what keeps the fleet key strictly narrower than Admin.
fn fleet_seed_authority_presented<B>(state: &AppState, req: &Request<B>) -> bool {
    let Some(seed_key) = state.args.configured_seed_key() else {
        return false;
    };
    let Some(presented) = req.headers().get("x-api-key").and_then(|v| v.to_str().ok()) else {
        return false;
    };
    matches!(
        ApiKeyValidator::new(None, Some(seed_key.to_string())).validate(Some(presented)),
        Some(PermissionLevel::Admin)
    )
}

// =============================================================================
// Types
// =============================================================================

/// Response from blob upload
#[derive(Debug, Serialize)]
pub struct BlobUploadResponse {
    pub success: bool,
    /// The byte CID the upload was addressed by.
    pub cid: String,
    /// Whether the blob was already present (in doorway cache)
    pub already_cached: bool,
    /// Whether blob was forwarded to elohim-storage
    pub forwarded_to_storage: bool,
    /// Size in bytes
    pub size: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

// =============================================================================
// Route Handler
// =============================================================================

/// Handle `PUT /admin/seed/blob` and `PUT /admin/seed/blob/{cid}`
///
/// Expects:
/// - Body: Raw blob data
/// - The blob's byte CID (`bafkr4i…`), in the path (`/admin/seed/blob/{cid}`) or in
///   the `X-Content-Address` header (the seeder's form); when both are given they
///   must name the same CID. Admitted by full decode only.
/// - Header `Content-Type`: MIME type of the blob
/// - Header `X-Blob-Size`: Optional size hint
///
/// Flow:
/// 1. Hash the body under the byte profile and compare it to the claimed CID
/// 2. Cache locally (fast write-through cache)
/// 3. Forward to elohim-storage (`PUT /blob/{cid}`, the authoritative store)
///
/// Returns:
/// - 200 OK with BlobUploadResponse on success
/// - 400 Bad Request: no address, or `{"error":"invalid-byte-cid",…}` for one that is
///   not a byte CID
/// - 409 Conflict if the body does not hash to the claimed CID (nothing cached)
pub async fn handle_seed_blob(
    req: Request<Incoming>,
    state: Arc<AppState>,
    peer_is_loopback: bool,
) -> Response<Full<Bytes>> {
    // Stage A authorization — gate BEFORE reading the body so a rejected
    // request never streams the blob to cache/storage. Headers-only check.
    if let Err(resp) = require_seed_authority(&state, &req, peer_is_loopback) {
        return *resp;
    }

    let voucher = state.vouch_for(&req);
    let claimed = match claimed_seed_cid(&req) {
        Ok(cid) => cid,
        Err(resp) => return *resp,
    };
    let expected_hash = claimed.to_string();

    let content_type = req
        .headers()
        .get("Content-Type")
        .and_then(|h| h.to_str().ok())
        .unwrap_or("application/octet-stream")
        .to_string();

    debug!(
        hash = %expected_hash,
        content_type = %content_type,
        "Processing seed blob upload"
    );

    // Check if already cached locally
    if let Some(cached_size) = state.cache.blob_size(&expected_hash) {
        info!(cid = %expected_hash, "Blob already in local cache");

        // Still try to forward to storage in case it's missing there
        let forwarded = forward_to_storage(&state, &claimed, None, voucher.as_ref()).await;

        return json_response(
            StatusCode::OK,
            &BlobUploadResponse {
                success: true,
                cid: expected_hash,
                already_cached: true,
                forwarded_to_storage: forwarded.is_ok(),
                size: cached_size,
                // A caller that reads `forwarded_to_storage:false` must not have
                // to open the doorway's logs to learn WHICH leg refused — the
                // deploy leg that reds on this field is often the only observer.
                error: forwarded.err(),
            },
        );
    }

    // Read request body
    let body = match req.collect().await {
        Ok(collected) => collected.to_bytes(),
        Err(e) => {
            warn!(error = %e, "Failed to read blob body");
            return error_response(StatusCode::BAD_REQUEST, "Failed to read request body");
        }
    };

    let blob_size = body.len();
    debug!(hash = %expected_hash, size = blob_size, "Received blob data");

    // Verify the body is the bytes the CID names (byte profile: raw + BLAKE3-256)
    let computed = compute_bytes_cid(&body);
    if computed != claimed {
        warn!(
            expected = %expected_hash,
            computed = %computed,
            "Blob CID mismatch"
        );
        let error_msg = format!("CID mismatch: expected {expected_hash}, got {computed}");
        return json_response(
            StatusCode::CONFLICT,
            &BlobUploadResponse {
                success: false,
                cid: expected_hash,
                already_cached: false,
                forwarded_to_storage: false,
                size: blob_size,
                error: Some(error_msg),
            },
        );
    }

    // Store in local cache (1 hour TTL - acts as write-through cache)
    let seed_blob_ttl = std::time::Duration::from_secs(3600);
    state
        .cache
        .set(&expected_hash, body.to_vec(), &content_type, seed_blob_ttl);
    info!(hash = %expected_hash, size = blob_size, "Blob cached locally");

    // Forward to elohim-storage (authoritative store)
    let forwarded = forward_to_storage(&state, &claimed, Some(&body), voucher.as_ref()).await;

    match &forwarded {
        Ok(()) => info!(hash = %expected_hash, "Blob forwarded to elohim-storage"),
        Err(reason) => warn!(
            hash = %expected_hash,
            reason = %reason,
            "Failed to forward blob to elohim-storage (will retry on read)"
        ),
    }

    json_response(
        StatusCode::OK,
        &BlobUploadResponse {
            success: true,
            cid: expected_hash,
            already_cached: false,
            forwarded_to_storage: forwarded.is_ok(),
            size: blob_size,
            error: forwarded.err(),
        },
    )
}

/// The byte CID a seed upload claims: the path segment of `/admin/seed/blob/{cid}`
/// and/or the `X-Content-Address` header, each admitted by full decode; when both
/// are present they must agree. Any other spelling is the typed 400 storage answers.
fn claimed_seed_cid<B>(req: &Request<B>) -> Result<ByteCid, Box<Response<Full<Bytes>>>> {
    let from_path = req
        .uri()
        .path()
        .strip_prefix("/admin/seed/blob/")
        .filter(|segment| !segment.is_empty())
        .map(crate::routes::BlobAddress::parse);
    let from_header = match req.headers().get(crate::routes::CONTENT_ADDRESS_HEADER) {
        Some(value) => match value.to_str() {
            Ok(text) => Some(crate::routes::BlobAddress::parse(text.trim())),
            Err(_) => {
                return Err(Box::new(error_response(
                    StatusCode::BAD_REQUEST,
                    "Invalid X-Content-Address header",
                )))
            }
        },
        None => None,
    };
    let admit = |admitted: Result<ByteCid, elohim_address::AddressError>| {
        admitted.map_err(|error| Box::new(crate::routes::invalid_byte_cid_response(&error)))
    };
    match (
        from_path.map(admit).transpose()?,
        from_header.map(admit).transpose()?,
    ) {
        (Some(path), Some(header)) if path != header => Err(Box::new(error_response(
            StatusCode::BAD_REQUEST,
            &format!("path names {path} but X-Content-Address names {header}"),
        ))),
        (Some(cid), _) | (None, Some(cid)) => Ok(cid),
        (None, None) => Err(Box::new(error_response(
            StatusCode::BAD_REQUEST,
            "Missing blob address: PUT /admin/seed/blob/{cid} or X-Content-Address",
        ))),
    }
}

/// Base seed-blob forward timeout in seconds, before size scaling.
///
/// A fixed 30s budget was observed insufficient for a large blob (2026-08-23
/// local mesh: a 71,763,974-byte landing bundle exceeded it — storage shards
/// a blob that size slower than 30s on a debug build — so the forward
/// reported `forwarded_to_storage:false` for bytes that were, in fact, still
/// landing). See [`compute_forward_timeout_secs`] for the scaling.
const DEFAULT_SEED_FORWARD_TIMEOUT_BASE_SECS: u64 = 30;

/// Additional forward/read-back budget per MiB of blob size.
const DEFAULT_SEED_FORWARD_TIMEOUT_SECS_PER_MIB: u64 = 1;

/// Read the forward-timeout base, honoring `SEED_FORWARD_TIMEOUT_BASE_SECS`
/// the same way [`crate::services::zome_caller::zome_call_timeout`] reads
/// `DOORWAY_ZOME_CALL_TIMEOUT_MS`.
fn seed_forward_timeout_base_secs() -> u64 {
    std::env::var("SEED_FORWARD_TIMEOUT_BASE_SECS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(DEFAULT_SEED_FORWARD_TIMEOUT_BASE_SECS)
}

/// Read the per-MiB forward-timeout increment, honoring
/// `SEED_FORWARD_TIMEOUT_SECS_PER_MIB`.
fn seed_forward_timeout_secs_per_mib() -> u64 {
    std::env::var("SEED_FORWARD_TIMEOUT_SECS_PER_MIB")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(DEFAULT_SEED_FORWARD_TIMEOUT_SECS_PER_MIB)
}

/// Compute the size-scaled forward timeout budget: `base + per_mib *
/// ceil(bytes / MiB)`. Pure arithmetic, kept separate from env/network so it
/// is unit-testable on its own (see `tests::` below).
fn compute_forward_timeout_secs(bytes: usize, base_secs: u64, secs_per_mib: u64) -> u64 {
    const MIB: u64 = 1024 * 1024;
    let mib = (bytes as u64).div_ceil(MIB);
    base_secs + secs_per_mib * mib
}

/// The forward/read-back timeout budget (seconds) for a blob of `bytes` size,
/// reading the env overrides described on [`seed_forward_timeout_base_secs`]
/// and [`seed_forward_timeout_secs_per_mib`].
fn seed_forward_timeout_secs(bytes: usize) -> u64 {
    compute_forward_timeout_secs(
        bytes,
        seed_forward_timeout_base_secs(),
        seed_forward_timeout_secs_per_mib(),
    )
}

/// How many times a forward re-offers itself when storage answers BACKPRESSURE.
///
/// Not a general retry ladder — `stage-spa-blob.sh` owns that, and this must not
/// silently stretch a deploy's per-attempt budget. Three offers inside one
/// `seed_forward_timeout_secs` window is enough to ride out the seconds-long
/// shed windows measured on alpha, and no more.
const FORWARD_BACKPRESSURE_ATTEMPTS: u32 = 3;

/// Seconds to wait when storage sheds but names no `Retry-After`.
const FORWARD_BACKPRESSURE_DEFAULT_WAIT_SECS: u64 = 2;

/// Ceiling on an honoured `Retry-After`, so a storage node advertising its
/// 30s catching-up window cannot park a deploy leg for half a minute per hop.
const FORWARD_BACKPRESSURE_MAX_WAIT_SECS: u64 = 5;

/// Is this storage answer "come back" rather than "these bytes are not here"?
///
/// Storage sheds at TWO gates and both answer the same way: its own
/// request-admission ceiling and the conductor-admission gate
/// (`services::response::admission_shed_backpressure`) each return 503
/// `{"status":"catching-up","retryAfter":N}` (or 429) with `Retry-After`.
///
/// The distinction is load-bearing on the READ-BACK leg below. A shed there
/// establishes NOTHING about durability — storage declined to answer, it did
/// not report the blob missing — so folding it into `forwarded_to_storage:false`
/// tells the deploy its bytes are gone when they are merely unreachable for two
/// seconds. That is what `elohim/dev` #1683 met: a 3,081,219-byte `lamad-spa`
/// bundle reported `forwarded_to_storage:false` twice and `true` on the third
/// identical re-PUT, on BOTH doorways, while the same fleet was demonstrably
/// shedding (fp f8003a16a985, the conductor-admission shed in the same stage).
///
/// Returns the wait to honour, clamped.
fn backpressure_wait(response: &reqwest::Response) -> Option<std::time::Duration> {
    let status = response.status();
    if status.as_u16() != 503 && status.as_u16() != 429 {
        return None;
    }
    let secs = response
        .headers()
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(FORWARD_BACKPRESSURE_DEFAULT_WAIT_SECS)
        .clamp(1, FORWARD_BACKPRESSURE_MAX_WAIT_SECS);
    Some(std::time::Duration::from_secs(secs))
}

/// Render a transport failure with its CAUSE, not only its wrapper.
///
/// `reqwest::Error`'s `Display` stops at the wrapper — `error sending request
/// for url (http://…)` — and deliberately says nothing about *why*. That is the
/// exact string `elohim/dev` #1704/#1705 put in front of CI: the apex doorway
/// could not reach `elohim-adam-alpha…:8090`, the staging leg reported it
/// faithfully, and the one fact needed to route the finding — DNS failure vs
/// connection-refused vs timeout vs TLS — was reachable only from the doorway
/// pod's own logs.
///
/// This is the 2026-09-02 lesson applied one layer deeper. That fix made every
/// refusal name the LEG that refused; a transport refusal must also name the
/// CAUSE, because "could not reach storage" is a routing question (operator:
/// network/DNS) and its answer decides who owns the finding.
///
/// The chain is walked with `std::error::Error::source()` and joined with
/// `: `, bounded at [`TRANSPORT_CAUSE_CHAIN_MAX`] links so a pathological
/// nesting cannot inflate a JSON response CI reads in full.
fn transport_reason(prefix: &str, err: &(dyn std::error::Error + 'static)) -> String {
    let mut parts = vec![err.to_string()];
    let mut source = err.source();
    while let Some(cause) = source {
        if parts.len() >= TRANSPORT_CAUSE_CHAIN_MAX {
            break;
        }
        let rendered = cause.to_string();
        // hyper/reqwest repeat the wrapper text at the next link often enough
        // that an unfiltered walk reads as stutter rather than as a cause.
        if parts.last().is_some_and(|last| last == &rendered) {
            source = cause.source();
            continue;
        }
        parts.push(rendered);
        source = cause.source();
    }
    format!("{prefix}: {}", parts.join(": "))
}

/// Maximum links rendered by [`transport_reason`].
const TRANSPORT_CAUSE_CHAIN_MAX: usize = 4;

/// Forward a blob to elohim-storage.
///
/// If body is None, reads from local cache.
///
/// `Ok(())` means storage SERVES the blob (see the read-back below), never
/// merely that a PUT returned 200. `Err(reason)` carries the sentence the
/// caller should show: `forwarded_to_storage:false` on its own has twice sent a
/// human to the doorway's logs to learn WHICH leg refused (2026-08-16 read-back
/// drop, 2026-09-02 shed), so the reason now rides the response.
async fn forward_to_storage(
    state: &AppState,
    cid: &ByteCid,
    body: Option<&Bytes>,
    voucher: Option<&Voucher<'_>>,
) -> Result<(), String> {
    let key = cid.to_string();
    let hash = key.as_str();
    let storage_url = match &state.args.storage_url {
        Some(url) => url.clone(),
        None => {
            debug!("No storage_url configured, skipping forward");
            return Err("no storage_url is configured on this doorway".to_string());
        }
    };

    // Get body from cache if not provided
    let data = match body {
        Some(b) => b.to_vec(),
        None => match state.cache.get(hash) {
            Some(entry) => entry.data.clone(),
            None => {
                warn!(hash = %hash, "Blob not in cache, cannot forward");
                return Err("blob is not in the doorway cache; nothing to forward".to_string());
            }
        },
    };

    // Build URL: PUT /blob/{cid}
    let url = format!("{}/blob/{}", storage_url.trim_end_matches('/'), hash);

    let timeout_secs = seed_forward_timeout_secs(data.len());
    debug!(
        url = %url,
        size = data.len(),
        timeout_secs,
        "Forwarding blob to elohim-storage"
    );

    // Use reqwest client from state or create one
    let client = reqwest::Client::new();

    let mut attempt = 1u32;
    loop {
        match forward_once(&client, &url, &data, timeout_secs, hash, voucher).await {
            Ok(()) => return Ok(()),
            Err((reason, retry_after)) => match retry_after {
                Some(wait) if attempt < FORWARD_BACKPRESSURE_ATTEMPTS => {
                    warn!(
                        hash = %hash,
                        attempt,
                        wait_secs = wait.as_secs(),
                        reason = %reason,
                        "storage shed the blob forward — re-offering; a shed says \
                         nothing about durability"
                    );
                    tokio::time::sleep(wait).await;
                    attempt += 1;
                }
                _ => return Err(reason),
            },
        }
    }
}

/// One PUT + read-back attempt.
///
/// `Err((reason, Some(wait)))` is BACKPRESSURE — storage declined to answer and
/// asked us back; `Err((reason, None))` is a real refusal.
async fn forward_once(
    client: &reqwest::Client,
    url: &str,
    data: &[u8],
    timeout_secs: u64,
    hash: &str,
    voucher: Option<&Voucher<'_>>,
) -> Result<(), (String, Option<std::time::Duration>)> {
    let put = client
        .put(url)
        .header("Content-Type", "application/octet-stream")
        .body(data.to_vec())
        .timeout(std::time::Duration::from_secs(timeout_secs));
    match caller_statement::forward(put, voucher).await {
        Ok(response) => {
            if let Some(wait) = backpressure_wait(&response) {
                return Err((
                    format!(
                        "storage shed the blob PUT ({}) — nothing was stored, come back",
                        response.status()
                    ),
                    Some(wait),
                ));
            }
            if response.status().is_success() {
                // Read-back verification: a 2xx PUT alone has been observed
                // reporting `forwarded_to_storage: true` while the bytes never
                // became durably servable (2026-08-16 local mesh: an 18MB SPA
                // bundle vanished while three sibling blobs from the same run
                // survived; storage accepts the same bytes fine when PUT
                // directly). Until that class has a root cause, "forwarded"
                // means storage SERVES the blob, not that a PUT returned 200.
                //
                // The read-back is also the leg that MUST separate shed from
                // absence: the PUT succeeded, so the bytes are as durable as
                // storage said they were, and a 503 here means only that
                // storage would not answer a read right now.
                match client
                    .get(url)
                    .timeout(std::time::Duration::from_secs(timeout_secs))
                    .send()
                    .await
                {
                    Ok(check) if check.status().is_success() => Ok(()),
                    Ok(check) => {
                        if let Some(wait) = backpressure_wait(&check) {
                            let status = check.status();
                            warn!(
                                hash = %hash,
                                status = %status,
                                "seed-blob read-back SHED — the PUT succeeded and storage \
                                 declined to answer a read; this says nothing about \
                                 durability, so it is not a forward failure yet"
                            );
                            return Err((
                                format!(
                                    "storage shed the read-back ({status}) after accepting \
                                     the PUT — durability unknown, come back"
                                ),
                                Some(wait),
                            ));
                        }
                        let status = check.status();
                        error!(
                            hash = %hash,
                            status = %status,
                            "seed-blob forward read-back FAILED — storage accepted the PUT \
                             but does not serve the blob; reporting forwarded=false"
                        );
                        Err((
                            format!(
                                "storage accepted the PUT but does not serve the blob \
                                 (read-back {status})"
                            ),
                            None,
                        ))
                    }
                    Err(e) => {
                        error!(
                            hash = %hash,
                            error = %e,
                            "seed-blob forward read-back unreachable — reporting forwarded=false"
                        );
                        Err((
                            transport_reason("read-back to storage was unreachable", &e),
                            None,
                        ))
                    }
                }
            } else {
                let status = response.status();
                let body = response.text().await.unwrap_or_default();
                error!(
                    hash = %hash,
                    status = %status,
                    body = %body,
                    "elohim-storage returned error"
                );
                Err((
                    format!("storage refused the blob PUT ({status}): {body}"),
                    None,
                ))
            }
        }
        Err(e) => {
            error!(hash = %hash, error = %e, "Failed to connect to elohim-storage");
            Err((
                transport_reason("could not reach storage to forward the blob", &e),
                None,
            ))
        }
    }
}

/// Check if a blob exists in the cache (`HEAD /admin/seed/blob/{cid}`). The address
/// is admitted by full decode; any other spelling is the typed 400.
pub async fn handle_check_blob(address: &str, state: Arc<AppState>) -> Response<Full<Bytes>> {
    let cid = match crate::routes::BlobAddress::parse(address) {
        Ok(cid) => cid,
        Err(error) => return crate::routes::invalid_byte_cid_response(&error),
    };
    if state.cache.blob_size(&cid.to_string()).is_some() {
        Response::builder()
            .status(StatusCode::OK)
            .body(Full::new(Bytes::new()))
            .unwrap()
    } else {
        Response::builder()
            .status(StatusCode::NOT_FOUND)
            .body(Full::new(Bytes::new()))
            .unwrap()
    }
}

// =============================================================================
// Helpers
// =============================================================================

/// Create JSON response
fn json_response<T: Serialize>(status: StatusCode, data: &T) -> Response<Full<Bytes>> {
    let body = serde_json::to_string(data)
        .unwrap_or_else(|_| r#"{"error":"Serialization failed"}"#.to_string());

    Response::builder()
        .status(status)
        .header("Content-Type", "application/json")
        .body(Full::new(Bytes::from(body)))
        .unwrap()
}

/// Create error response
fn error_response(status: StatusCode, message: &str) -> Response<Full<Bytes>> {
    let body = serde_json::json!({
        "success": false,
        "error": message,
    });

    Response::builder()
        .status(status)
        .header("Content-Type", "application/json")
        .body(Full::new(Bytes::from(body.to_string())))
        .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::{JwtValidator, TokenInput};
    use crate::config::Args;
    use clap::Parser;
    use http_body_util::Empty;

    const TEST_JWT_SECRET: &str = "test-secret-that-is-at-least-32-characters-long";

    /// The kernel vector: the byte CID of "hello world".
    const HELLO_CID: &str = "bafkr4igxjga67jykbseaxdmmdgc5a5o3zp3htom2l6mrjznk7fvyggu6eq";

    #[test]
    fn seed_body_is_hashed_under_the_byte_profile() {
        assert_eq!(compute_bytes_cid(b"hello world").to_string(), HELLO_CID);
    }

    /// The claimed address comes from the path or `X-Content-Address`, is admitted by
    /// full decode, and two claims must agree.
    #[test]
    fn seed_claims_are_admitted_by_full_decode() {
        let req = |uri: &str, header: Option<&str>| {
            let mut b = Request::builder().method("PUT").uri(uri);
            if let Some(h) = header {
                b = b.header("X-Content-Address", h);
            }
            b.body(Empty::<Bytes>::new()).unwrap()
        };
        let hello = ByteCid::parse(HELLO_CID).unwrap();
        assert_eq!(
            claimed_seed_cid(&req(&format!("/admin/seed/blob/{HELLO_CID}"), None)).unwrap(),
            hello
        );
        assert_eq!(
            claimed_seed_cid(&req("/admin/seed/blob", Some(HELLO_CID))).unwrap(),
            hello
        );
        assert_eq!(
            claimed_seed_cid(&req(
                &format!("/admin/seed/blob/{HELLO_CID}"),
                Some(HELLO_CID)
            ))
            .unwrap(),
            hello
        );
        let abc = "bafkr4ideg6z2yocgkez77nr3outtvdnvjdcvqrs5phnqh7jvtrwnlpm5qu";
        assert_eq!(
            claimed_seed_cid(&req(&format!("/admin/seed/blob/{HELLO_CID}"), Some(abc)))
                .unwrap_err()
                .status(),
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            claimed_seed_cid(&req("/admin/seed/blob", None))
                .unwrap_err()
                .status(),
            StatusCode::BAD_REQUEST
        );
        let legacy = format!("sha256-{}", "ab".repeat(32));
        let bafkrei = elohim_address::compute_raw_sha2_cid(b"hello world").to_string();
        for refused in [legacy.as_str(), bafkrei.as_str()] {
            assert_eq!(
                claimed_seed_cid(&req("/admin/seed/blob", Some(refused)))
                    .unwrap_err()
                    .status(),
                StatusCode::BAD_REQUEST,
                "{refused}"
            );
        }
    }

    /// Build an AppState with the given dev_mode and a configured prod JWT
    /// secret so non-dev JWT validation works.
    fn test_state(dev_mode: bool) -> AppState {
        let mut args = Args::parse_from(["doorway", "--listen", "127.0.0.1:0"]);
        args.dev_mode = dev_mode;
        args.api_key_admin = Some("test-admin-key".to_string());
        args.jwt_secret = Some(TEST_JWT_SECRET.to_string());
        AppState::new(args)
    }

    /// Bearer JWT signed with the same prod secret, carrying `level`.
    fn bearer_jwt(level: PermissionLevel) -> String {
        let validator = JwtValidator::new(TEST_JWT_SECRET.into(), 3600).unwrap();
        let input = TokenInput {
            human_id: "human-123".into(),
            agent_pub_key: "uhCAk...".into(),
            identifier: "ci@example.com".into(),
            permission_level: level,
            session_id: None,
            doorway_id: None,
            doorway_url: None,
            conductor_id: None,
            installed_app_id: None,
            is_steward: false,
            has_local_conductor: false,
        };
        validator.generate_token(input).unwrap()
    }

    fn seed_req(bearer: Option<&str>) -> Request<Empty<Bytes>> {
        let mut builder = Request::builder()
            .method("PUT")
            .uri("/admin/seed/blob")
            .header("X-Content-Address", HELLO_CID);
        if let Some(t) = bearer {
            builder = builder.header(hyper::header::AUTHORIZATION, format!("Bearer {t}"));
        }
        builder.body(Empty::<Bytes>::new()).unwrap()
    }

    /// (a) PROVE FIRST: a pre-coordination LOOPBACK caller passes the gate with
    /// NO auth header — the local-stack seeding safety invariant
    /// (`pnpm run hc:start:seed`, the local mesh). Trusted because the caller is
    /// ON THE BOX, not because a flag is set.
    #[test]
    fn pre_coordination_loopback_no_auth_passes_gate() {
        let state = test_state(true);
        let req = seed_req(None);
        assert!(
            require_seed_authority(&state, &req, true).is_ok(),
            "a pre-coordination LOOPBACK caller must pass the seed gate with no credential"
        );
    }

    /// Build a seed request carrying an `X-API-Key`.
    fn seed_req_with_api_key(key: &str) -> Request<Empty<Bytes>> {
        Request::builder()
            .method("PUT")
            .uri("/admin/seed/blob")
            .header("X-API-Key", key)
            .body(Empty::<Bytes>::new())
            .unwrap()
    }

    const FLEET_SEED_KEY: &str = "fleet-seed-authority-key";

    /// THE APEX FIX. One deploy pipeline, several doorways with deliberately
    /// distinct admin identities: a REMOTE caller (behind the cluster ingress,
    /// so never loopback) presenting the fleet's declared seed key must be
    /// admitted even though that key is NOT this doorway's `API_KEY_ADMIN`.
    /// Before this, doorway-B answered 403 to every App-pipeline seed leg and
    /// elohim.host served a stale bundle by construction.
    #[test]
    fn fleet_seed_key_admits_the_remote_deploy_caller() {
        let mut state = test_state(true);
        state.args.api_key_seed = Some(FLEET_SEED_KEY.to_string());
        let req = seed_req_with_api_key(FLEET_SEED_KEY);
        assert!(
            require_seed_authority(&state, &req, false).is_ok(),
            "the fleet's declared seed key must admit a remote deploy caller"
        );
    }

    /// Presence-keyed, not flag-keyed: a doorway that declares NO seed key has
    /// no fleet seed authority at all. This is what keeps the affordance out of
    /// production posture by construction rather than by remembering.
    #[test]
    fn an_undeclared_fleet_seed_key_admits_nobody() {
        let state = test_state(true);
        assert!(state.args.configured_seed_key().is_none());
        let req = seed_req_with_api_key(FLEET_SEED_KEY);
        let err = require_seed_authority(&state, &req, false)
            .expect_err("no declared seed key must mean no fleet seed authority");
        assert!(err.status().is_client_error());
    }

    #[test]
    fn a_wrong_fleet_seed_key_is_refused() {
        let mut state = test_state(true);
        state.args.api_key_seed = Some(FLEET_SEED_KEY.to_string());
        let req = seed_req_with_api_key("not-the-fleet-key");
        let err = require_seed_authority(&state, &req, false)
            .expect_err("a mismatched fleet seed key must be refused");
        assert!(err.status().is_client_error());
    }

    /// A blank declaration is NOT an empty credential that an empty header
    /// matches — it is the absence of a declaration. Pins
    /// `Args::configured_seed_key`'s trim/reject rule at the gate.
    #[test]
    fn a_blank_fleet_seed_key_is_not_an_authority() {
        let mut state = test_state(true);
        state.args.api_key_seed = Some("   ".to_string());
        let req = seed_req_with_api_key("   ");
        let err = require_seed_authority(&state, &req, false)
            .expect_err("a blank seed-key declaration must not authorize anything");
        assert!(err.status().is_client_error());
    }

    /// LEAST PRIVILEGE, PINNED. The fleet seed key authorizes seeding and cache
    /// mutation and NOTHING else — it must never climb the permission ladder to
    /// Admin, or it would silently become a second total-admin credential on
    /// every doorway that declares it.
    #[test]
    fn fleet_seed_key_never_grants_general_admin() {
        let mut state = test_state(false);
        state.args.api_key_seed = Some(FLEET_SEED_KEY.to_string());
        let req = seed_req_with_api_key(FLEET_SEED_KEY);
        assert!(
            extract_http_permission(&state, &req, false) < PermissionLevel::Admin,
            "the fleet seed key must not resolve to Admin on the shared ladder"
        );
    }

    /// THE DESIGNED EXPIRY. Both pre-coordination affordances switch off by
    /// themselves once a doorway declares `coordinated` — no flag to remember to
    /// unset. Past coordination the deploy pipeline must carry a bounded,
    /// revocable authority instead of a standing key.
    #[test]
    fn coordinated_stage_retires_both_pre_coordination_affordances() {
        let mut state = test_state(true);
        state.args.api_key_seed = Some(FLEET_SEED_KEY.to_string());
        state.network_stage = NetworkStage::Coordinated;

        let err = require_seed_authority(&state, &seed_req(None), true)
            .expect_err("loopback must not seed at Coordinated");
        assert!(err.status().is_client_error());

        let err = require_seed_authority(&state, &seed_req_with_api_key(FLEET_SEED_KEY), false)
            .expect_err("the fleet seed key must not seed at Coordinated");
        assert!(err.status().is_client_error());
    }

    /// ...but this doorway's own operator identity still seeds at ANY stage.
    #[test]
    fn admin_identity_still_seeds_at_coordinated_stage() {
        let mut state = test_state(false);
        state.network_stage = NetworkStage::Coordinated;
        let token = bearer_jwt(PermissionLevel::Admin);
        assert!(
            require_seed_authority(&state, &seed_req(Some(&token)), false).is_ok(),
            "an Admin identity is stage-independent"
        );
    }

    /// (a2) THE REGRESSION THIS GATE EXISTS FOR. `dev_mode` is true on EVERY
    /// deployed doorway manifest (alpha, alpha-b, prod, staging, staging-read),
    /// so before the loopback conjunct a remote, credential-free caller passed
    /// this gate — proven 2026-08-24 against the local mesh, where an anonymous
    /// `PUT /admin/seed/blob` with a wrong blob address answered `409 Hash
    /// mismatch` (gate passed; only content addressing refused the write).
    /// A NON-loopback peer must now be REFUSED even with `dev_mode` on.
    ///
    /// Status is asserted only as "a refusal" (4xx), deliberately not 401-vs-403,
    /// and that tolerance has now earned its keep. When this test was written,
    /// `extract_http_permission` granted any caller `Authenticated` under
    /// `dev_mode`, so a remote anonymous caller resolved to 403 (below Admin).
    /// That grant was CLOSED on 2026-08-27 — the ladder now derives from
    /// `network_stage < Coordinated && peer_is_loopback` — so the same caller
    /// resolves to `Public` and this gate answers 401 instead. The assertion did
    /// not need to change, because it pins the property that is this gate's job:
    /// the remote caller does not SUCCEED.
    #[test]
    fn pre_coordination_remote_caller_without_credential_is_refused() {
        let state = test_state(true);
        let req = seed_req(None);
        let err = require_seed_authority(&state, &req, false)
            .expect_err("dev_mode must NOT admit a remote caller with no credential");
        assert!(
            err.status().is_client_error(),
            "a remote no-credential seed must be refused, got {}",
            err.status()
        );
    }

    /// (b) non-dev + no bearer ⇒ 401. The gate returns before the body is read,
    /// so the blob is never forwarded to cache/storage.
    #[test]
    fn non_dev_no_bearer_is_unauthorized() {
        let state = test_state(false);
        let req = seed_req(None);
        let err = require_seed_authority(&state, &req, false)
            .expect_err("no bearer in prod must be rejected");
        assert_eq!(err.status(), StatusCode::UNAUTHORIZED);
    }

    /// (c) non-dev + Admin JWT ⇒ passes the gate.
    #[test]
    fn non_dev_admin_jwt_passes_gate() {
        let state = test_state(false);
        let token = bearer_jwt(PermissionLevel::Admin);
        let req = seed_req(Some(&token));
        assert!(
            require_seed_authority(&state, &req, false).is_ok(),
            "Admin JWT must pass the seed gate"
        );
    }

    /// (d) non-dev + Authenticated (non-admin) JWT ⇒ 403 (real identity, but
    /// below operator grade).
    #[test]
    fn non_dev_authenticated_jwt_is_forbidden() {
        let state = test_state(false);
        let token = bearer_jwt(PermissionLevel::Authenticated);
        let req = seed_req(Some(&token));
        let err = require_seed_authority(&state, &req, false)
            .expect_err("non-admin identity must be forbidden from seeding");
        assert_eq!(err.status(), StatusCode::FORBIDDEN);
    }

    /// Admin API key (X-API-Key) also passes — the operator credential CI uses
    /// during the transition window before per-cap commitments land.
    #[test]
    fn non_dev_admin_api_key_passes_gate() {
        let state = test_state(false);
        let req = Request::builder()
            .method("PUT")
            .uri("/admin/seed/blob")
            .header("X-Content-Address", HELLO_CID)
            .header("x-api-key", "test-admin-key")
            .body(Empty::<Bytes>::new())
            .unwrap();
        assert!(
            require_seed_authority(&state, &req, false).is_ok(),
            "Admin API key must pass the seed gate"
        );
    }

    // ── size-scaled forward timeout budget (2026-08-23 71MB local-mesh miss) ─

    #[test]
    fn compute_forward_timeout_secs_zero_bytes_is_base() {
        assert_eq!(
            compute_forward_timeout_secs(
                0,
                DEFAULT_SEED_FORWARD_TIMEOUT_BASE_SECS,
                DEFAULT_SEED_FORWARD_TIMEOUT_SECS_PER_MIB
            ),
            30,
            "an empty blob gets exactly the base budget"
        );
    }

    #[test]
    fn compute_forward_timeout_secs_64_mib() {
        let sixty_four_mib = 64 * 1024 * 1024;
        assert_eq!(
            compute_forward_timeout_secs(
                sixty_four_mib,
                DEFAULT_SEED_FORWARD_TIMEOUT_BASE_SECS,
                DEFAULT_SEED_FORWARD_TIMEOUT_SECS_PER_MIB
            ),
            94,
            "64 MiB at 1s/MiB + 30s base == 94s"
        );
    }

    #[test]
    fn compute_forward_timeout_secs_rounds_partial_mib_up() {
        // 1 byte over 1 MiB must still buy the second MiB's second, not be
        // truncated away by integer division — a truncating budget is exactly
        // the kind of size-blind gap that lost the 71,763,974-byte bundle.
        let just_over_one_mib = 1024 * 1024 + 1;
        assert_eq!(
            compute_forward_timeout_secs(just_over_one_mib, 30, 1),
            32,
            "a byte past 1 MiB must round the budget up to 2 whole MiB-seconds"
        );
    }

    #[test]
    fn seed_forward_timeout_secs_env_override_is_honored() {
        // Serialized via a process-local lock so the temporary set_var cannot
        // bleed into a parallel test (the env-flake class; mirrors
        // `zome_call_timeout`'s ENV_LOCK convention in services/zome_caller.rs).
        use std::sync::Mutex;
        static ENV_LOCK: Mutex<()> = Mutex::new(());
        let _g = ENV_LOCK.lock().unwrap();

        std::env::remove_var("SEED_FORWARD_TIMEOUT_BASE_SECS");
        std::env::remove_var("SEED_FORWARD_TIMEOUT_SECS_PER_MIB");
        assert_eq!(
            seed_forward_timeout_secs(64 * 1024 * 1024),
            94,
            "unset env falls back to the 30s base + 1s/MiB default"
        );

        std::env::set_var("SEED_FORWARD_TIMEOUT_BASE_SECS", "60");
        std::env::set_var("SEED_FORWARD_TIMEOUT_SECS_PER_MIB", "2");
        assert_eq!(
            seed_forward_timeout_secs(64 * 1024 * 1024),
            60 + 2 * 64,
            "a valid env override on both knobs is honored"
        );

        std::env::remove_var("SEED_FORWARD_TIMEOUT_BASE_SECS");
        std::env::remove_var("SEED_FORWARD_TIMEOUT_SECS_PER_MIB");
    }

    // ── a cache hit re-attempts the forward instead of short-circuiting ──────

    /// Locks the fix for the 2026-08-23 incident: a retry PUT that hits the
    /// pantry (`already_cached:true`) must still call the real
    /// `forward_to_storage` and report ITS result — never a hardcoded/assumed
    /// `true` that leaves the blob missing from storage while the response
    /// claims success. Exercised directly at `forward_to_storage` (the
    /// established pattern here — see `fixture_only_gate` in admin_users.rs —
    /// is to test the pure/testable helper rather than synthesize a hyper
    /// `Request<Incoming>`, which `handle_seed_blob` cannot be constructed
    /// with in a unit test).
    #[tokio::test]
    async fn cache_hit_forward_reads_cache_and_reports_real_result_not_hardcoded_true() {
        let mut state = test_state(true);
        // No reachable storage: any real attempt to forward MUST fail, so a
        // `true` result here could only mean the cache-hit path short-circuited
        // to a hardcoded success instead of actually forwarding.
        state.args.storage_url = None;

        let bytes = b"seed blob bytes already in the pantry";
        let cid = compute_bytes_cid(bytes);
        let hash = cid.to_string();
        let hash = hash.as_str();
        state.cache.set(
            hash,
            bytes.to_vec(),
            "application/octet-stream",
            std::time::Duration::from_secs(3600),
        );
        assert!(
            state.cache.blob_size(hash).is_some(),
            "precondition: blob must be cache-resident (already_cached:true path)"
        );

        // Mirrors the `already_cached` branch in `handle_seed_blob`: body=None
        // forces forward_to_storage to read the bytes back out of the cache.
        let forwarded = forward_to_storage(&state, &cid, None, None).await;
        assert!(
            forwarded.is_err(),
            "no storage_url is configured, so the real forward must fail — \
             `already_cached:true` may never be paired with an unverified \
             `forwarded_to_storage:true`"
        );
    }

    #[tokio::test]
    async fn forward_to_storage_returns_false_when_hash_absent_from_cache_and_no_body() {
        let mut state = test_state(true);
        state.args.storage_url = Some("http://127.0.0.1:1".to_string());

        let forwarded =
            forward_to_storage(&state, &compute_bytes_cid(b"never cached"), None, None).await;
        assert!(
            forwarded.is_err(),
            "a hash with no cache entry and no supplied body has nothing to forward"
        );
    }

    /// Every refusal names itself. `forwarded_to_storage:false` alone sent two
    /// separate investigations into the doorway's logs to learn which leg
    /// refused (2026-08-16 read-back drop, 2026-09-02 shed); the reason now
    /// rides the response the deploy leg already reads.
    #[tokio::test]
    async fn a_refused_forward_names_the_leg_that_refused() {
        let mut state = test_state(true);
        state.args.storage_url = None;

        let reason = forward_to_storage(&state, &compute_bytes_cid(b"anything"), None, None)
            .await
            .expect_err("no storage_url must refuse");
        assert!(
            !reason.is_empty(),
            "a refusal with an empty reason is the bare boolean again"
        );
        assert!(
            reason.contains("storage_url"),
            "the reason must name the leg that refused, got: {reason}"
        );
    }

    /// A transport refusal must name its CAUSE, not only the wrapper.
    ///
    /// `elohim/dev` #1704/#1705 reported, verbatim and three times per host,
    /// `could not reach storage to forward the blob: error sending request for
    /// url (http://elohim-adam-alpha…:8090/blob/<address>)`. That sentence names
    /// the leg (the 2026-09-02 cure) and withholds the one fact that routes the
    /// finding: whether the apex doorway could not RESOLVE adam, could not
    /// CONNECT to it, or waited and gave up. The cause chain is where that
    /// lives, and `reqwest::Error`'s Display drops it.
    #[test]
    fn a_transport_refusal_names_its_cause_not_only_the_wrapper() {
        #[derive(Debug)]
        struct Wrapper(Inner);
        #[derive(Debug)]
        struct Inner(Leaf);
        #[derive(Debug)]
        struct Leaf;

        impl std::fmt::Display for Wrapper {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "error sending request for url (http://adam:8090/blob/x)")
            }
        }
        impl std::fmt::Display for Inner {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "client error (Connect)")
            }
        }
        impl std::fmt::Display for Leaf {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "dns error: failed to lookup address information")
            }
        }
        impl std::error::Error for Wrapper {
            fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
                Some(&self.0)
            }
        }
        impl std::error::Error for Inner {
            fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
                Some(&self.0)
            }
        }
        impl std::error::Error for Leaf {}

        let reason = transport_reason(
            "could not reach storage to forward the blob",
            &Wrapper(Inner(Leaf)),
        );
        assert!(
            reason.contains("error sending request for url"),
            "the wrapper the deploy leg already recognises must survive: {reason}"
        );
        assert!(
            reason.contains("dns error"),
            "the ROOT cause is the fact that routes the finding: {reason}"
        );
    }

    /// A stuttering chain must not be rendered twice, and a pathological one
    /// must not inflate the JSON body CI reads in full.
    #[test]
    fn the_cause_chain_is_deduplicated_and_bounded() {
        #[derive(Debug)]
        struct Repeat;
        impl std::fmt::Display for Repeat {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "same text")
            }
        }
        impl std::error::Error for Repeat {
            fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
                None
            }
        }

        #[derive(Debug)]
        struct Deep(u32, Option<Box<Deep>>);
        impl std::fmt::Display for Deep {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "link{}", self.0)
            }
        }
        impl std::error::Error for Deep {
            fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
                self.1.as_deref().map(|d| d as &dyn std::error::Error)
            }
        }

        let mut deep = Deep(9, None);
        for i in (0..9).rev() {
            deep = Deep(i, Some(Box::new(deep)));
        }
        let rendered = transport_reason("p", &deep);
        assert_eq!(
            rendered.matches("link").count(),
            TRANSPORT_CAUSE_CHAIN_MAX,
            "the chain must stop at the declared bound: {rendered}"
        );

        let repeated = transport_reason("p", &Repeat);
        assert_eq!(repeated, "p: same text", "got: {repeated}");
    }

    /// Build a `reqwest::Response` from a raw `http::Response` so the
    /// classifier can be tested without a live storage node.
    fn as_reqwest(status: u16, retry_after: Option<&str>) -> reqwest::Response {
        let mut builder = Response::builder().status(status);
        if let Some(v) = retry_after {
            builder = builder.header(hyper::header::RETRY_AFTER, v);
        }
        reqwest::Response::from(builder.body(String::new()).unwrap())
    }

    /// The classification that separates "come back" from "your bytes are
    /// gone". Both storage gates — its request-admission ceiling and the
    /// conductor-admission gate — shed as 503/429 with Retry-After.
    #[test]
    fn a_shed_is_backpressure_and_a_real_refusal_is_not() {
        assert!(
            backpressure_wait(&as_reqwest(503, Some("30"))).is_some(),
            "503 catching-up is backpressure"
        );
        assert!(
            backpressure_wait(&as_reqwest(429, None)).is_some(),
            "429 is backpressure even with no Retry-After"
        );
        assert!(
            backpressure_wait(&as_reqwest(404, None)).is_none(),
            "404 means storage does not serve these bytes — a real refusal"
        );
        assert!(
            backpressure_wait(&as_reqwest(500, None)).is_none(),
            "500 is a failure, not a request to come back"
        );
    }

    /// A storage node advertising its 30s catching-up window must not park a
    /// deploy leg for 30s per hop — `stage-spa-blob.sh` owns the long ladder.
    #[test]
    fn an_advertised_retry_after_is_clamped() {
        let wait = backpressure_wait(&as_reqwest(503, Some("30"))).unwrap();
        assert_eq!(wait.as_secs(), FORWARD_BACKPRESSURE_MAX_WAIT_SECS);

        let defaulted = backpressure_wait(&as_reqwest(503, None)).unwrap();
        assert_eq!(defaulted.as_secs(), FORWARD_BACKPRESSURE_DEFAULT_WAIT_SECS);
    }
}
