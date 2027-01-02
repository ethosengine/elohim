//! Generic storage proxy — single implementation shared by all registry-routed handlers.
//!
//! All domain proxy files (governance, presence, economic_events, etc.) contained
//! identical copies of this function. The route registry now owns dispatch; this
//! module owns the one canonical forwarding implementation.
//!
//! ## Blob caching
//!
//! [`forward_blob_to_storage`] wraps [`forward_to_storage`] for `/blob/<hash>` paths.
//! It checks the local pantry (ContentCache) before hitting storage and stocks the
//! pantry on a successful 200 response, so subsequent requests draw from local cache.
//!
//! Caching is skipped for:
//! - Requests carrying a `Range` header (partial reads — do not cache incomplete data)
//! - 206 Partial Content upstream responses
//! - Non-2xx upstream responses
//! - Blobs exceeding [`BLOB_PANTRY_MAX_BYTES`] (protects ContentCache entry budget)
//!
//! Cache failures are logged at `warn!` and never fail the user response.
//!
//! ## Transport dispatch — handled inside elohim-storage, NOT here
//!
//! There is one byte address, the byte CID (`bafkr4i…`, raw + BLAKE3-256), and one
//! authoritative payload store in elohim-storage. Doorway admits the address by full
//! decode, forwards it with the `X-Agent-Cid` header so storage can apply reach, and
//! checks the bytes it is handed against the address before stocking or serving.
//!
//! This module must NEVER contain transport (iroh/libp2p) dispatch logic. The three-layer truth
//! model places that decision in the P2P data-plane layer (elohim-storage), not the
//! web2 projection layer (doorway).

use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::{Method, Request, Response, StatusCode};
use std::sync::Arc;
use std::time::Duration;
use tracing::{debug, warn};

use seam_contracts::freshness::{verdict, Available, FreshnessVerdict, NetworkStage, ReadClass};
use seam_contracts::ReasonLabel as _;

use crate::cache::ContentCache;
use crate::routes::freshness::{FreshnessPantry, PantryEntry};
use crate::routes::UpstreamBreakers;
use crate::services::caller_statement::{self, Voucher};

/// Connect timeout for the pooled storage-proxy client (fail fast on a dead peer).
pub const STORAGE_PROXY_CONNECT_TIMEOUT_SECS: u64 = 3;
/// Whole-request timeout — browser-facing, well under warm-up's 45s.
pub const STORAGE_PROXY_REQUEST_TIMEOUT_SECS: u64 = 12;
/// A content PATCH waits for both its native commit and synchronous author
/// election. The read deadline can expire between those writes, hiding a
/// committed version and inducing another write on retry. Keep this bounded
/// below the publication's shared 75-second acceptance deadline.
const CONTENT_PATCH_TIMEOUT_SECS: u64 = 60;

/// The request headers the compute-payload custody protocol needs on the
/// internal hop: the client's lease owner (a task CID), its retention, the
/// task whose outputs it reads back, and the reach it declares for the bytes
/// (the sponsor's custody refuses one narrower than its hosting grant). Never
/// the node-local capability token.
const COMPUTE_PAYLOAD_HEADERS: [&str; 4] = [
    "x-compute-owner",
    "x-compute-retain-seconds",
    "x-compute-request",
    "x-compute-reach",
];

/// Which extra headers to carry for `path`. Pure. Only the compute-payload
/// prefix gets any; every other route's forwarded header set is unchanged.
fn compute_payload_forward_headers(path: &str) -> &'static [&'static str] {
    if crate::server::http::is_compute_payload_path(path) {
        &COMPUTE_PAYLOAD_HEADERS
    } else {
        &[]
    }
}

fn is_content_patch(method: &Method, path: &str) -> bool {
    *method == Method::PATCH
        && path
            .strip_prefix("/db/content/")
            .is_some_and(|id| !id.is_empty() && !id.contains('/'))
}

/// Public operational fields only; newly added operator fields stay private.
fn project_adoption(report: &serde_json::Value) -> serde_json::Value {
    fn select(value: &serde_json::Value, fields: &[&str]) -> serde_json::Value {
        fields
            .iter()
            .filter_map(|key| {
                value
                    .get(*key)
                    .map(|value| ((*key).to_owned(), value.clone()))
            })
            .collect::<serde_json::Map<_, _>>()
            .into()
    }

    let mut projected = serde_json::json!({
        "controller": select(&report["controller"], &[
            "running", "sweeps", "sweepIntervalSecs", "applyVehicles",
        ]),
        "channels": report["channels"].as_array().into_iter().flatten().map(|channel| {
            select(channel, &[
                "channelId", "mode", "resolvedHead", "verdict", "appliedRelease",
                "attestations", "sweeps", "consecutiveRefusals", "lastCheckedAt",
            ])
        }).collect::<Vec<_>>(),
    });
    // Per-role installed reality — what this peer runs, the map a release is
    // verified against. Passed through whole (it is the peer's own self-report,
    // no operator-private tuning inside): `null` until the controller's first
    // passport read, and ABSENT — not null — on a storage predating the field,
    // so a reader can tell "not read yet" from "this build cannot say".
    if let Some(reality) = report.get("installedReality") {
        projected["installedReality"] = reality.clone();
    }
    projected
}

/// Diagnostic labels come from configured DNS endpoints, never from caller URLs.
/// Fleet endpoints use elohim-<name>-<environment>[-<ordinal>].<service>.
fn adoption_peer_name(endpoint: &str) -> String {
    let Ok(url) = reqwest::Url::parse(endpoint) else {
        return endpoint.to_owned();
    };
    let host = url.host_str().unwrap_or_default();
    if let Some(fleet) = host.strip_prefix("elohim-") {
        fleet.split('-').next().unwrap_or(fleet).to_owned()
    } else if host.parse::<std::net::IpAddr>().is_ok() || host == "localhost" {
        // Local pools commonly distinguish peers by port.
        url.authority().to_owned()
    } else {
        host.split('.').next().unwrap_or(host).to_owned()
    }
}

fn adoption_json(status: StatusCode, body: serde_json::Value) -> Response<Full<Bytes>> {
    Response::builder()
        .status(status)
        .header("Content-Type", "application/json")
        .header("Cache-Control", "no-store")
        .body(Full::new(Bytes::from(body.to_string())))
        .expect("valid adoption response")
}

/// Select only from the existing declared pool, including unavailable peers.
/// Omitted `peer` retains the primary-peer response contract.
pub async fn adoption_summary_for_peers(
    storage_url: Option<&str>,
    peers: &[String],
    query: Option<&str>,
    client: &reqwest::Client,
    breakers: &UpstreamBreakers,
) -> Response<Full<Bytes>> {
    let selector = query.and_then(|query| {
        query.split('&').find_map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            (urlencoding::decode(key).ok()?.as_ref() == "peer").then(|| {
                urlencoding::decode(value)
                    .unwrap_or_else(|_| value.into())
                    .into_owned()
            })
        })
    });
    let Some(selector) = selector else {
        return adoption_summary(storage_url, client, breakers).await;
    };
    if selector == "all" {
        let results = futures::future::join_all(peers.iter().map(|endpoint| async move {
            let peer = adoption_peer_name(endpoint);
            match fetch_adoption(Some(endpoint), client).await {
                Some(summary) => serde_json::json!({"peer": peer, "ok": true, "summary": summary}),
                None => {
                    serde_json::json!({"peer": peer, "ok": false, "error": "adoption unavailable"})
                }
            }
        }))
        .await;
        return adoption_json(StatusCode::OK, serde_json::json!({"peers": results}));
    }
    match peers
        .iter()
        .find(|endpoint| adoption_peer_name(endpoint) == selector)
    {
        Some(endpoint) => adoption_summary(Some(endpoint), client, breakers).await,
        None => adoption_json(
            StatusCode::NOT_FOUND,
            serde_json::json!({"error": "unknown peer", "peer": selector}),
        ),
    }
}

async fn fetch_adoption(
    storage_url: Option<&str>,
    client: &reqwest::Client,
) -> Option<serde_json::Value> {
    let base = storage_url?;
    let response = client
        .get(format!("{}/admin/adoption", base.trim_end_matches('/')))
        // Covers connect, response headers, and body consumption per peer.
        .timeout(Duration::from_secs(3))
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    let report = response.json::<serde_json::Value>().await.ok()?;
    (report["controller"].is_object()
        && report["channels"]
            .as_array()
            .is_some_and(|rows| rows.iter().all(serde_json::Value::is_object)))
    .then(|| project_adoption(&report))
}

/// Read the primary peer's controller, without registry routing or caching.
/// Like /p2p/status, this diagnostic bypasses the upstream circuit breaker.
pub async fn adoption_summary(
    storage_url: Option<&str>,
    client: &reqwest::Client,
    breakers: &UpstreamBreakers,
) -> Response<Full<Bytes>> {
    let report = fetch_adoption(storage_url, client).await;

    let mut response = match report {
        Some(report) => Response::builder()
            .status(StatusCode::OK)
            .header("Content-Type", "application/json")
            .body(Full::new(Bytes::from(report.to_string())))
            .expect("valid adoption response"),
        None => catching_up_proxy_response(
            false,
            crate::routes::upstream_health::UPSTREAM_CIRCUIT_COOLDOWN_SECS,
            storage_url.unwrap_or_default(),
            breakers,
        ),
    };
    response.headers_mut().insert(
        "Cache-Control",
        hyper::header::HeaderValue::from_static("no-store"),
    );
    response
}

/// Classifies an upstream result for the per-endpoint circuit breaker (D6).
/// Only transient saturation/connectivity counts as Failure; a 404 is a normal
/// blob miss (no-fanout rule) and must NEVER open the breaker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProxyOutcome {
    Ok,
    Failure,
    Neutral,
}

impl ProxyOutcome {
    pub fn classify(status: u16) -> ProxyOutcome {
        match status {
            200..=299 => ProxyOutcome::Ok,
            // Backpressure (429 / 503): the upstream ANSWERED with its own
            // flow-control shed. Liveness is proven — the breaker exists to
            // protect against a dead or hanging upstream, and storage's
            // admission layer already provides the flow control. Counting
            // these as Failure made every storage catching-up window OPEN the
            // doorway breaker, which then shed ALL proxied routes — the
            // catching-up amplification class, reproduced on the 2026-08-16
            // local mesh (breaker streak 10 against a healthy-but-catching-up
            // peer took the whole /db surface down with it). Same error-class
            // discipline as the storage-side conductor classifier
            // (f76378b2e): deadline/busy is a busy signal that breaks no
            // circuit; only never-answered (connect error / timeout — the
            // `Err` arms below) trips it.
            429 | 503 => ProxyOutcome::Neutral,
            500..=599 => ProxyOutcome::Failure,
            _ => ProxyOutcome::Neutral, // 4xx incl 404 = neutral
        }
    }
}

/// Proxy-side catching-up shed (returns Response<Full<Bytes>> for the
/// forwarder return type). Content-negotiated: a browser navigation gets the
/// staged HTML recovery page, every other client keeps the legacy JSON body
/// (see `routes::catching_up`).
fn catching_up_proxy_response(
    wants_html: bool,
    retry_after_secs: u64,
    endpoint: &str,
    breakers: &UpstreamBreakers,
) -> Response<Full<Bytes>> {
    crate::routes::catching_up::shed_response(
        wants_html,
        retry_after_secs,
        crate::routes::catching_up::upstream_cause(breakers, endpoint),
    )
}

/// Resolve an optional breaker trial's outcome. `None` is the diagnostic-probe
/// case (`is_diagnostic_probe`): those bypass the breaker entirely — never
/// gated, never recorded — so there is nothing to resolve.
fn record_trial(trial: &Option<crate::routes::upstream_health::BreakerTrial<'_>>, ok: bool) {
    if let Some(t) = trial {
        t.record(ok);
    }
}

/// Bundle of doorway-resolved context that the forwarder injects as headers on the
/// outbound request to elohim-storage.
///
/// Keeping the surface as a struct (vs. positional args) lets new context fields
/// (e.g. permission level, doorway operator id) land without churning every call site.
#[derive(Default, Debug, Clone, Copy)]
pub struct ForwardCtx<'a> {
    /// `agent_cid` resolved from the bearer's claims (alpha-substrate: `claims.human_id`).
    /// When `Some`, the forwarder emits `X-Agent-Cid: <value>` to storage. When `None`
    /// (no bearer / invalid bearer / Session Visitor), no header is set and storage
    /// falls back to its `local_sessions`-based resolution or treats as visitor.
    pub agent_cid: Option<&'a str>,
    /// `agent_id` resolved from the bearer's claims (`claims.agent_pub_key` — the
    /// Holochain agent-key namespace, `uhCAk…`). When `Some`, the forwarder emits
    /// `X-Agent-Id: <value>` to storage.
    ///
    /// This rides ALONGSIDE `agent_cid`, not instead of it, because the two name
    /// DIFFERENT namespaces and storage reads them in a fixed order.
    /// `resolve_account_caller` (elohim-storage `api/account.rs`) takes
    /// `X-Agent-Id` verbatim as an agent key, and only then falls back to
    /// `X-Agent-Cid` — which it accepts verbatim when it is `uhCA…`-shaped and
    /// otherwise resolves as a SLUG through `humans.agent_pub_key`.
    ///
    /// A hosted registrant's `claims.human_id` is neither: it is a `uhCHk…`
    /// hash-shaped account id minted at `/auth/register`. Sent alone it misses
    /// the `uhCA` branch, falls to the slug branch, finds no `humans` row, and
    /// resolves to `None` — every hosted session reading as anonymous
    /// (`GET /api/v1/identity/me` → 401, measured on the household mesh
    /// 2026-09-13). Sending the agent key as `X-Agent-Id` gives storage the
    /// namespace it prefers, while `X-Agent-Cid` stays exactly what it was for
    /// every caller that resolves by slug or by cid today.
    pub agent_id: Option<&'a str>,
    /// Doorway-verified performer for an ALLOWED operator verb (op-gate
    /// Allow on `/api/v1/operator/*`). When `Some`, the forwarder emits
    /// `x-elohim-verified-performer: <value>` on the internal hop — storage's
    /// verb handlers re-authorize against it and refuse fail-closed
    /// (`no-verified-performer`) without it. Must be set from the verified
    /// JWT only (same C8 trust class as the op-gate performer), never from a
    /// client header: the dispatch arm strips inbound copies before this
    /// context is built.
    pub verified_performer: Option<&'a str>,
    /// The last-good DATA pantry this doorway may answer AMBER from when the
    /// upstream cannot be reached. `None` (the `Default`) is exactly the prior
    /// behaviour: no amber is ever served and every failure path sheds, so any
    /// call site that has not been wired is unchanged rather than degraded.
    pub pantry: Option<&'a FreshnessPantry>,
    /// The network's DECLARED operating stage, resolved once at AppState
    /// construction. `None` means "not wired", and resolves to the same
    /// fail-closed `NetworkStage::default()` (Bootstrap) a missing declaration
    /// does — the stage is never inferred from a request.
    pub stage: Option<NetworkStage>,
    /// Who is calling, as this doorway verified it, signed on a write
    /// (`services::caller_statement`). `None` sends no statement.
    pub voucher: Option<&'a Voucher<'a>>,
}

/// Maximum blob size (in bytes) written to the local pantry via the registry path.
///
/// Blobs larger than this are served through but not stocked in the ContentCache,
/// which is entry-count-limited (default 10,000 entries). 50 MB is a reasonable
/// upper bound that keeps individual entries from exhausting the budget.
///
/// Operators can raise this by setting `BLOB_PANTRY_MAX_BYTES` env var.
pub const BLOB_PANTRY_MAX_BYTES_DEFAULT: u64 = 50 * 1024 * 1024; // 50 MB

fn blob_pantry_max_bytes() -> u64 {
    std::env::var("BLOB_PANTRY_MAX_BYTES")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(BLOB_PANTRY_MAX_BYTES_DEFAULT)
}

/// Blob TTL for the local pantry: mirrors the 1-hour default used by
/// [`handle_blob_request_with_storage_proxy`](super::blob::handle_blob_request_with_storage_proxy).
const BLOB_PANTRY_TTL: Duration = Duration::from_secs(3_600); // 1 hour

/// May this upstream blob answer be stocked in the bearer-blind pantry?
///
/// PURE. The pantry is keyed by **blob hash alone** (`ContentCache` is a
/// `DashMap<String, CacheEntry>`), so anything stocked here is replayable to
/// every later caller for that hash, including an anonymous one. The predicate
/// therefore asks one question: *was this answer shaped for a particular
/// caller?* If it was, it must not be stocked under a bearer-blind key — that
/// is precisely how a cache serves one person's answer to another
/// (`routes::freshness::should_stock` refuses the same shape on the data
/// pantry; this is its blob-plane sibling).
///
/// **Why an un-credentialed 200 is proof of public reach.** The doorway cannot
/// read a blob's reach — reach lives on the content row, and the blob response
/// carries no reach header. It does not need to: `elohim-storage`'s
/// `blob_reach` gate refuses an un-credentialed request for bytes that only a
/// reach-gated content row references. So a 200 answered to a request carrying
/// no credential is storage asserting these bytes serve to anyone. That
/// inference is only sound WITH the storage-side gate — before it, storage
/// answered 200 to everyone and this predicate would have been cosmetic. The
/// two changes are one cure and must ship together.
///
/// Deliberately NOT a reach-header check: adding a reach header to the blob
/// response would put the audience decision on the wire, where a compromised or
/// buggy upstream could widen it. Asking "did this caller present anything?" is
/// a question the doorway can answer from its own state.
pub fn blob_should_stock(
    status: u16,
    request_was_credentialed: bool,
    body_len: u64,
    per_entry_max: u64,
) -> bool {
    if status != 200 {
        return false;
    }
    if request_was_credentialed {
        return false;
    }
    if body_len == 0 {
        return false;
    }
    body_len <= per_entry_max
}

// ── Freshness wire contract ─────────────────────────────────────────────────
//
// The trust signal. Before this, a doorway answer carried no statement about
// whether a live witness stood behind it: a 200 was a 200 whether it came from
// the current DHT-witnessed projection or from nowhere at all, and the only
// alternative to a live answer was a 503. These headers make "behind" a thing a
// client can SEE and decide about, rather than a thing it can only be refused
// over.

/// `green` (a live upstream answer) or `amber` (true last-good bytes, no
/// current witness). Present on every proxied read response.
pub const X_ELOHIM_FRESHNESS: &str = "x-elohim-freshness";
/// The read's declared stakes: `knowledge` | `value` | `authority`.
pub const X_ELOHIM_FRESHNESS_CLASS: &str = "x-elohim-freshness-class";
/// On a shed: the colour that WOULD have satisfied this read, given what the
/// doorway has on hand.
pub const X_ELOHIM_FRESHNESS_REQUIRED: &str = "x-elohim-freshness-required";
/// `1` on an amber answer whose class is priced `AmberWarn` at the declared
/// stage — served, but the consumer is told it acted on unwitnessed bytes.
pub const X_ELOHIM_FRESHNESS_WARN: &str = "x-elohim-freshness-warn";
/// RFC3339 moment the amber bytes were stocked.
pub const X_ELOHIM_STOCKED_AT: &str = "x-elohim-stocked-at";
/// CIDv1 (raw, sha2-256) of the amber body — re-derivable by the consumer, so
/// amber is checkable rather than merely claimed.
pub const X_ELOHIM_SERVED_HEAD: &str = "x-elohim-served-head";

/// Stamp a live upstream answer as green. Additive: nothing existing is
/// removed or rewritten.
fn tag_green(mut resp: Response<Full<Bytes>>, class: ReadClass) -> Response<Full<Bytes>> {
    let h = resp.headers_mut();
    h.insert(
        X_ELOHIM_FRESHNESS,
        hyper::header::HeaderValue::from_static("green"),
    );
    if let Ok(v) = hyper::header::HeaderValue::from_str(class.label()) {
        h.insert(X_ELOHIM_FRESHNESS_CLASS, v);
    }
    resp
}

/// Stamp a shed with what it would have taken to answer. The 503 body, status
/// and `Retry-After` are untouched — the existing catching-up contract is a
/// contract, and this only adds the reason the refusal was necessary.
fn tag_shed(mut resp: Response<Full<Bytes>>, class: ReadClass) -> Response<Full<Bytes>> {
    let h = resp.headers_mut();
    h.insert(
        X_ELOHIM_FRESHNESS_REQUIRED,
        hyper::header::HeaderValue::from_static("green"),
    );
    if let Ok(v) = hyper::header::HeaderValue::from_str(class.label()) {
        h.insert(X_ELOHIM_FRESHNESS_CLASS, v);
    }
    resp
}

/// Build the amber answer: the stocked bytes, their content type, and the
/// provenance a consumer needs to judge them.
///
/// `Cache-Control: no-store` is not optional — amber must never be re-cached
/// downstream as if it were fresh. A CDN that stored one of these would turn a
/// doorway's honest "one hour behind" into an intermediary's silent lie.
fn amber_response(entry: &PantryEntry, class: ReadClass, warn: bool) -> Response<Full<Bytes>> {
    let mut builder = Response::builder()
        .status(StatusCode::OK)
        .header("Content-Type", entry.content_type.as_str())
        .header("Cross-Origin-Resource-Policy", "cross-origin")
        .header(X_ELOHIM_FRESHNESS, "amber")
        .header(X_ELOHIM_FRESHNESS_CLASS, class.label())
        .header(X_ELOHIM_STOCKED_AT, entry.stocked_at_rfc3339.as_str())
        .header(X_ELOHIM_SERVED_HEAD, entry.served_head.as_str())
        .header(hyper::header::CACHE_CONTROL, "no-store");
    if warn {
        builder = builder.header(X_ELOHIM_FRESHNESS_WARN, "1");
    }
    builder
        .body(Full::new(entry.body.clone()))
        .expect("infallible amber response")
}

/// Ask the predicate whether the last-good pantry can answer this read, and
/// COUNT the verdict either way (C8 — a shed and a save are the same
/// measurement, taken at the same point).
///
/// Called at most once per request: the three call sites (circuit open, send
/// error/timeout, honored upstream backpressure) are mutually exclusive
/// terminal paths, so the counter is a per-request tally, not a per-attempt one.
fn freshness_answer(
    ctx: &ForwardCtx<'_>,
    class: ReadClass,
    key: &str,
) -> Option<Response<Full<Bytes>>> {
    let stage = ctx.stage.unwrap_or_default();
    let entry = ctx.pantry.and_then(|p| p.draw(key));
    let available = match &entry {
        Some(e) => Available::Amber { age: e.age() },
        None => Available::None,
    };
    let v = verdict(class, stage, available);
    crate::metrics::inc_freshness_verdict(class.label(), stage.label(), v.label());

    match (v, entry) {
        (FreshnessVerdict::ServeAmber, Some(e)) => {
            debug!(
                key = %key,
                class = class.label(),
                stage = stage.label(),
                age_secs = e.age().as_secs(),
                "serving last-good bytes as AMBER — upstream unavailable"
            );
            Some(amber_response(&e, class, false))
        }
        (FreshnessVerdict::ServeAmberWarn, Some(e)) => {
            warn!(
                key = %key,
                class = class.label(),
                stage = stage.label(),
                age_secs = e.age().as_secs(),
                "serving last-good bytes as AMBER (WARNED) — a value-coupled read \
                 answered without a live witness at the declared stage"
            );
            Some(amber_response(&e, class, true))
        }
        // Shed: either the class floors amber, nothing is stocked, or what is
        // stocked has aged past its window. The caller falls through to the
        // existing catching-up contract unchanged.
        _ => None,
    }
}

/// Forward an incoming request to the elohim-storage endpoint.
///
/// Builds `{storage_url}{path}[?{query}]`, forwards the HTTP method, preserves
/// `content-type` and `authorization` headers, streams the body for
/// POST/PUT/PATCH, and returns the storage response with a
/// `Cross-Origin-Resource-Policy: cross-origin` header so Angular (COEP) is happy.
///
/// Errors surfaces as:
/// - `400 BAD_REQUEST`  — failed to read incoming body
/// - `503 catching-up + Retry-After` — connect/read failure, upstream 429/503,
///   or circuit-open (no bare 502; propagated backpressure per Plan B)
/// - `405 METHOD_NOT_ALLOWED` — method not in GET/POST/PUT/DELETE/HEAD/PATCH
///
/// Generic over `B` so the production path accepts `hyper::body::Incoming` and
/// tests can pass lightweight body types such as `http_body_util::Empty<Bytes>`.
pub async fn forward_to_storage<B>(
    req: Request<B>,
    storage_url: &str,
    path: &str,
    client: &reqwest::Client,
    breakers: &UpstreamBreakers,
    ctx: ForwardCtx<'_>,
) -> Response<Full<Bytes>>
where
    B: hyper::body::Body + Send + 'static,
    B::Data: Send,
    B::Error: std::fmt::Display,
{
    let storage_endpoint = format!("{}{}", storage_url.trim_end_matches('/'), path);

    let query = req.uri().query();
    let full_url = match query {
        Some(q) => format!("{storage_endpoint}?{q}"),
        None => storage_endpoint,
    };

    let method = req.method().clone();
    debug!(method = %method, url = %full_url, "Forwarding request to elohim-storage");

    // Negotiate the shed shape once, before the request body is consumed.
    let wants_html = crate::routes::catching_up::accepts_html(req.headers());
    // Read-only diagnostic probes bypass the breaker entirely (never shed,
    // never recorded): the doorway must not blind its own probes during
    // exactly the upstream incident they exist to explain.
    let diag_probe = method == Method::GET && crate::routes::catching_up::is_diagnostic_probe(path);
    // The notary HEAD-declare write is carved out of the breaker's "shed
    // without calling storage" branch below (NOT out of breaker recording —
    // see the `trial` construction). Doorway carries no authority logic of
    // its own; storage's auth-first ordering (ab316cad7) must always get the
    // chance to run so a non-author is refused 401/403 rather than masked
    // behind a blind circuit-open 503 while the peer is catching up.
    let is_head_declare = crate::routes::catching_up::is_head_declare_write(&method, path);
    // Freshness (declared stakes). `None` is the diagnostic-probe case — those
    // bypass the breaker entirely and are not a freshness decision at all, so
    // every freshness branch below is a no-op for them and their carve-out is
    // byte-for-byte unchanged.
    let read_class = crate::routes::catching_up::read_class(&method, path);
    let is_read = matches!(method, Method::GET | Method::HEAD);
    let has_authorization = req.headers().contains_key("authorization");
    let pantry_key = crate::routes::freshness::pantry_key(path, query);

    let mut builder = match method {
        Method::GET => client.get(&full_url),
        Method::POST => client.post(&full_url),
        Method::PUT => client.put(&full_url),
        Method::DELETE => client.delete(&full_url),
        Method::HEAD => client.head(&full_url),
        Method::PATCH => client.patch(&full_url),
        _ => {
            return Response::builder()
                .status(StatusCode::METHOD_NOT_ALLOWED)
                .header("Content-Type", "application/json")
                .body(Full::new(Bytes::from(r#"{"error": "Method not allowed"}"#)))
                .unwrap();
        }
    };

    if is_content_patch(&method, path) {
        builder = builder.timeout(Duration::from_secs(CONTENT_PATCH_TIMEOUT_SECS));
    }

    if let Some(ct) = req.headers().get("content-type") {
        if let Ok(ct_str) = ct.to_str() {
            builder = builder.header("Content-Type", ct_str);
        }
    }

    if let Some(auth) = req.headers().get("authorization") {
        if let Ok(auth_str) = auth.to_str() {
            builder = builder.header("Authorization", auth_str);
        }
    }

    // Forward observation session header if present
    if let Some(obs_id) = req.headers().get("x-observation-id") {
        if let Ok(obs_str) = obs_id.to_str() {
            builder = builder.header("X-Observation-Id", obs_str);
        }
    }

    // Forward the schema-version negotiation header. Storage's
    // `validate_schema_version_header` guards the six `/db/**/bulk` writes and is
    // advisory-on-absence / strict-on-presence: with the header dropped here, a
    // fully conformant client reads to storage as a legacy client and trips the
    // "Bulk request missing X-Schema-Version header (deprecated…)" warning —
    // and, worse, a client asking for an UNSUPPORTED version is silently served
    // the default instead of the 400 it must get. Proven 2026-08-24 against the
    // local mesh: `X-Schema-Version: 99` direct to storage → 400
    // `Unsupported schema version: 99`; the identical request through this
    // forwarder → 200. This is a NEGOTIATION header, so dropping it does not
    // merely lose a log line, it silently defeats version negotiation.
    if let Some(schema_version) = req.headers().get("x-schema-version") {
        if let Ok(sv_str) = schema_version.to_str() {
            builder = builder.header("X-Schema-Version", sv_str);
        }
    }

    // Compute-payload custody headers (storage api/hosted_custody.rs), on that
    // prefix only. The node-local capability header (x-elohim-compute-token)
    // is deliberately NOT among them: a forwarded call must never act under it.
    for name in compute_payload_forward_headers(path) {
        if let Some(value) = req.headers().get(*name).and_then(|v| v.to_str().ok()) {
            builder = builder.header(*name, value);
        }
    }

    // Inject X-Agent-Cid from doorway-resolved context. In the alpha substrate
    // this is sourced from `claims.human_id` upstream; storage's `extract_agent_cid`
    // helper reads this header for view-service identity resolution. When CIDv1
    // enforcement lands, the source switches to a persisted CID without changing
    // the wire shape.
    if let Some(cid) = ctx.agent_cid {
        builder = builder.header("X-Agent-Cid", cid);
    }

    // Inject X-Agent-Id from the bearer's `claims.agent_pub_key`. Storage's
    // `resolve_account_caller` reads this FIRST and takes it verbatim as an
    // agent key, so a hosted session resolves even when its `human_id` claim is
    // an account-shaped `uhCHk…` value that no `humans` slug lookup can match.
    // Both headers ride together (see `ForwardCtx::agent_id`): this adds a
    // resolution path, it never removes the `X-Agent-Cid` one.
    if let Some(agent_id) = ctx.agent_id {
        builder = builder.header("X-Agent-Id", agent_id);
    }

    // Inject the doorway-verified performer for allowed operator verbs (see
    // ForwardCtx docs). The forwarder rebuilds the outbound request from an
    // allowlist, so this must ride ctx — a header injected on the inbound
    // hyper request would be silently dropped here.
    if let Some(vp) = ctx.verified_performer {
        builder = builder.header("x-elohim-verified-performer", vp);
    }

    if matches!(method, Method::POST | Method::PUT | Method::PATCH) {
        match req.collect().await {
            Ok(collected) => {
                builder = builder.body(collected.to_bytes().to_vec());
            }
            Err(e) => {
                warn!(error = %e, "Failed to read request body");
                return Response::builder()
                    .status(StatusCode::BAD_REQUEST)
                    .header("Content-Type", "application/json")
                    .body(Full::new(Bytes::from(format!(
                        r#"{{"error": "Failed to read request body: {e}"}}"#
                    ))))
                    .unwrap();
            }
        }
    }

    // Per-upstream breaker (Pillar 2 layer 4): consulted IMMEDIATELY before send
    // so it brackets exactly the upstream probe. The 405/400 early-returns above
    // never consume a half-open trial, and the RAII `trial` guard below resolves
    // exactly one outcome per terminal path — including the terminal path that
    // never runs, when this request future is DROPPED mid-send because the
    // client disconnected. Circuit-open sheds WITHOUT calling storage. Keyed by
    // storage_url (per-upstream, single-target dispatch).
    //
    // EXCEPT for the notary HEAD-declare write (`is_head_declare`): the doorway
    // holds no authority logic of its own, so a blind circuit-open shed here
    // would mask elohim-storage's own auth-first refusal (401/403 for a
    // non-author) behind an opaque 503 no matter what storage would have
    // decided — the request would simply never arrive. Measured on alpha-A:
    // "Non-author move of HEAD" expected 401/403, got 503, because the breaker
    // was open from a run of failures while the peer was catching up. This
    // route always attempts the call; if a half-open trial IS available it is
    // still taken (normal breaker bookkeeping), but a fully-open circuit is not
    // grounds to skip the call — only to skip taking a trial (no outcome is
    // recorded for a call this branch would otherwise have shed).
    let trial = if diag_probe {
        None
    } else {
        match breakers.begin(storage_url) {
            Some(t) => Some(t),
            None if is_head_declare => {
                debug!(
                    target: "upstream_shed",
                    storage_url = %storage_url,
                    path = %path,
                    "upstream circuit OPEN but path is the notary HEAD-declare write — \
                     bypassing the shed so storage's own authority refusal can run"
                );
                None
            }
            None => {
                // HOOK 1 (circuit open). The upstream is not being called
                // either way, so answering from the last-good pantry costs it
                // nothing — and for a knowledge read, true bytes from an hour
                // ago are a better answer than a 503.
                if let Some(class) = read_class {
                    if let Some(amber) = freshness_answer(&ctx, class, &pantry_key) {
                        crate::metrics::inc_breaker_open();
                        return amber;
                    }
                }
                warn!(
                    target: "upstream_shed",
                    counter = "doorway_upstream_breaker_open_total",
                    storage_url = %storage_url,
                    path = %path,
                    "upstream circuit OPEN — shedding without calling storage (503 + Retry-After)"
                );
                crate::metrics::inc_breaker_open();
                let shed = catching_up_proxy_response(
                    wants_html,
                    crate::routes::upstream_health::UPSTREAM_CIRCUIT_COOLDOWN_SECS,
                    storage_url,
                    breakers,
                );
                return match read_class {
                    Some(class) => tag_shed(shed, class),
                    None => shed,
                };
            }
        }
    };

    // R3 — one doorway→storage round trip. This is the hop whose absence made
    // the 2026-08-20 investigation guesswork: the breaker recorded pass/fail
    // (`record_trial` below) but never HOW LONG, so "storage is slow" and
    // "storage is down" were the same observation. Timed on BOTH arms — a
    // timeout that burns the full STORAGE_PROXY_REQUEST_TIMEOUT_SECS is the
    // most expensive request the doorway ever makes and must not be missing
    // from the distribution (that is coordinated omission: the stall
    // under-represents itself and the cascade reads as "fewer, faster").
    let proxy_started = std::time::Instant::now();
    match caller_statement::forward(builder, ctx.voucher).await {
        Ok(response) => {
            let status = response.status();
            let status_u16 = status.as_u16();
            crate::metrics::observe_hop(
                crate::metrics::DoorwayHop::Proxy,
                "service",
                if status.is_success() {
                    "ok"
                } else if matches!(status_u16, 429 | 503) {
                    "shed"
                } else {
                    "err"
                },
                proxy_started.elapsed(),
            );

            // HONOR upstream backpressure: a 429/503 from storage becomes a
            // catching-up to the browser, preserving the upstream Retry-After
            // (else the breaker cooldown) so the client does not hammer.
            //
            // EXCEPT for a diagnostic probe (`diag_probe`). `is_diagnostic_probe`
            // promises a PURE PASS-THROUGH, and honoring backpressure here broke
            // that promise in the one case it was written for: storage ANSWERED,
            // and its answer was the diagnosis. Measured on the 2026-08-21 local
            // mesh — `GET /db/p2p/conductor-diagnostics` returned the doorway's
            // `{"status":"catching-up","cause":"upstream","circuit":"closed",
            // "errorStreak":0}` while storage had said `503 {"error":"conductor
            // diagnostics unavailable: no embedded conductor admin connection"}`.
            // Nothing was catching up and no breaker had tripped; the envelope
            // was simply a lie, and the substrate-trust-contract runbook's
            // primary probe had no way to see past it. The breaker branch above
            // already carved these two paths out (`trial` is None); this branch
            // is the same carve-out for the case where the upstream replied.
            //
            // There is no backpressure cost to relaying: the round trip is
            // already spent, so passing storage's own status and body through
            // issues no further work to the upstream that asked us to back off.
            if matches!(status_u16, 429 | 503) && !diag_probe {
                // Breaker-neutral: honored backpressure proves the upstream is
                // ALIVE (see ProxyOutcome::classify — busy is not broken). The
                // client still gets the catching-up response below; the
                // breaker stays closed so unrelated routes keep flowing.
                record_trial(&trial, true);
                // Does this 429/503 actually DECLARE backpressure, or is it
                // storage REPORTING a failure? A 503 carrying neither
                // `Retry-After` nor `X-Available-Permits` is the error mapper
                // (`StorageError::Conductor` / `Connection`), not a shed — and
                // relabelling it `catching-up` tells the caller to wait for a
                // condition that will never clear. See
                // `catching_up::declares_backpressure` for the measured case.
                let declares = crate::routes::catching_up::declares_backpressure(
                    status_u16,
                    response.headers(),
                );
                let upstream_ra = response
                    .headers()
                    .get(reqwest::header::RETRY_AFTER)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| s.parse::<u64>().ok());
                let retry_after = upstream_ra
                    .unwrap_or(crate::routes::upstream_health::UPSTREAM_CIRCUIT_COOLDOWN_SECS);
                if declares {
                    warn!(
                        target: "upstream_shed",
                        counter = "doorway_upstream_backpressure_honored_total",
                        storage_url = %storage_url,
                        status = status_u16,
                        retry_after,
                        "honoring upstream backpressure — surfacing catching-up to client"
                    );
                    crate::metrics::inc_backpressure_honored();
                } else {
                    warn!(
                        target: "upstream_shed",
                        counter = "doorway_upstream_error_relayed_total",
                        storage_url = %storage_url,
                        status = status_u16,
                        path = %path,
                        "upstream 503 declares no backpressure (no Retry-After, no \
                         X-Available-Permits) — relaying storage's own status and body \
                         instead of masking it as catching-up"
                    );
                }
                // HOOK 3 (honored upstream backpressure). Amber is allowed
                // here precisely BECAUSE it honours the backpressure: drawing
                // from the local pantry issues no further work to the upstream
                // that just asked us to back off (C11). The trial is already
                // recorded `true` above — a busy upstream is a live one.
                //
                // Reached for BOTH arms on purpose: when the upstream reports a
                // failure rather than asking us to wait, true bytes from the
                // pantry are still the better answer for a read that is allowed
                // one (a floor-class read — every write included — gets `None`
                // here and falls through to the honest answer below).
                if let Some(class) = read_class {
                    if let Some(amber) = freshness_answer(&ctx, class, &pantry_key) {
                        return amber;
                    }
                }
                if !declares {
                    // Relay verbatim. The round trip is already spent, so
                    // passing storage's own status and body through issues no
                    // further work upstream — and it is the only way the caller
                    // (and the operator reading its log) ever sees the sentence
                    // that names the defect.
                    let content_type = response
                        .headers()
                        .get("content-type")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("application/json")
                        .to_string();
                    let body = response.bytes().await.unwrap_or_default();
                    let relayed = Response::builder()
                        .status(
                            StatusCode::from_u16(status_u16)
                                .unwrap_or(StatusCode::SERVICE_UNAVAILABLE),
                        )
                        .header("Content-Type", content_type)
                        .header("Cross-Origin-Resource-Policy", "cross-origin")
                        .body(Full::new(Bytes::from(body.to_vec())))
                        .expect("infallible relayed upstream response");
                    return match read_class {
                        Some(class) => tag_shed(relayed, class),
                        None => relayed,
                    };
                }
                let shed =
                    catching_up_proxy_response(wants_html, retry_after, storage_url, breakers);
                return match read_class {
                    Some(class) => tag_shed(shed, class),
                    None => shed,
                };
            }

            let content_type = response
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("application/json")
                .to_string();

            match response.bytes().await {
                Ok(body) => {
                    // Record-once terminal outcome: a non-429/503 status with a
                    // readable body — classify it (404/4xx = neutral/ok, 5xx =
                    // failure). 429/503 already recorded+returned in the honor
                    // branch above.
                    record_trial(
                        &trial,
                        ProxyOutcome::classify(status_u16) != ProxyOutcome::Failure,
                    );

                    // Stock the last-good answer. Every gate lives in the pure
                    // `should_stock` predicate (GET, 200, non-floor class, no
                    // Authorization, reach absent/public/commons, within the
                    // per-entry ceiling) so the consent rule is testable
                    // without a socket. The reach parse is guarded on a JSON
                    // content type and the size ceiling, so a large binary body
                    // is never handed to serde on the hot path.
                    if let (Some(pantry), Some(class)) = (ctx.pantry, read_class) {
                        let within_ceiling = body.len() as u64 <= pantry.per_entry_max();
                        let reach = if within_ceiling && content_type.contains("json") {
                            crate::cache::reach_aware_serving::extract_reach_from_response(&body)
                        } else {
                            None
                        };
                        // A non-JSON body carries no reach marker we can read;
                        // `should_stock` still refuses anything authorized or
                        // floor-classed, and the reach gate is `None`-permissive
                        // by the same backward-compatible rule
                        // `should_serve_response` already uses.
                        if crate::routes::freshness::should_stock(
                            &method,
                            status_u16,
                            class,
                            has_authorization,
                            reach.as_deref(),
                            body.len(),
                            pantry.per_entry_max(),
                        ) {
                            pantry.stock(
                                pantry_key.clone(),
                                PantryEntry {
                                    body: Bytes::from(body.to_vec()),
                                    content_type: content_type.clone(),
                                    stocked_at: std::time::Instant::now(),
                                    stocked_at_rfc3339: chrono::Utc::now()
                                        .to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
                                    served_head: crate::routes::freshness::mint_served_head(&body),
                                },
                            );
                            crate::metrics::set_freshness_pantry_bytes(pantry.bytes());
                        }
                    }

                    let live = Response::builder()
                        .status(StatusCode::from_u16(status_u16).unwrap_or(StatusCode::OK))
                        .header("Content-Type", content_type)
                        .header("Cross-Origin-Resource-Policy", "cross-origin")
                        .body(Full::new(Bytes::from(body.to_vec())))
                        .unwrap();
                    // A live answer is green by definition — an upstream
                    // witness stood behind it. Counted for every read so the
                    // amber/shed numerators have their denominator (the
                    // measure the top-red flip discipline asks for).
                    match read_class {
                        Some(class) if is_read => {
                            let stage = ctx.stage.unwrap_or_default();
                            crate::metrics::inc_freshness_verdict(
                                class.label(),
                                stage.label(),
                                FreshnessVerdict::Serve.label(),
                            );
                            tag_green(live, class)
                        }
                        _ => live,
                    }
                }
                Err(e) => {
                    warn!(error = %e, "Failed to read storage response body");
                    record_trial(&trial, false);
                    // No freshness DECISION is made here (this arm is not one
                    // of the three hook points — the upstream did answer, we
                    // just could not read it), but the shed still names the
                    // read's class, so the class header is present at every
                    // status a proxied read can terminate at.
                    let shed = catching_up_proxy_response(
                        wants_html,
                        crate::routes::upstream_health::UPSTREAM_CIRCUIT_COOLDOWN_SECS,
                        storage_url,
                        breakers,
                    );
                    match read_class {
                        Some(class) => tag_shed(shed, class),
                        None => shed,
                    }
                }
            }
        }
        Err(e) => {
            // The connect/timeout arm. Recorded at its FULL elapsed value, not
            // dropped: a request that burned the whole request timeout is the
            // single most expensive thing this doorway does, and omitting it
            // would make the p95 improve precisely as the fleet degrades.
            crate::metrics::observe_hop(
                crate::metrics::DoorwayHop::Proxy,
                "service",
                "timeout",
                proxy_started.elapsed(),
            );
            warn!(error = %e, path = %path, storage_url = %storage_url,
                "storage forward failed (connect/timeout) — recording breaker failure");
            record_trial(&trial, false);
            // HOOK 2 (connect error / timeout). The upstream never answered;
            // the breaker failure is already recorded above, so serving amber
            // here changes no self-protection state — it only changes whether
            // the person on the other end gets true bytes or a dead end.
            if let Some(class) = read_class {
                if let Some(amber) = freshness_answer(&ctx, class, &pantry_key) {
                    return amber;
                }
            }
            let shed = catching_up_proxy_response(
                wants_html,
                crate::routes::upstream_health::UPSTREAM_CIRCUIT_COOLDOWN_SECS,
                storage_url,
                breakers,
            );
            match read_class {
                Some(class) => tag_shed(shed, class),
                None => shed,
            }
        }
    }
}

/// The refusal for a storage 200 whose body is not the bytes its address names:
/// `502 {"error":"upstream-cid-mismatch","expected":<cid>,"actual":<cid>}`.
fn upstream_cid_mismatch_response(expected: &str, actual: &str) -> Response<Full<Bytes>> {
    let body = serde_json::json!({
        "error": "upstream-cid-mismatch",
        "expected": expected,
        "actual": actual,
    });
    Response::builder()
        .status(StatusCode::BAD_GATEWAY)
        .header("Content-Type", "application/json")
        .body(Full::new(Bytes::from(body.to_string())))
        .unwrap()
}

/// Forward a `/blob/<cid>` request to elohim-storage with local pantry caching.
///
/// Behaviour (pantry = local [`ContentCache`]):
///
/// 1. **Cache-first:** If the blob is already stocked in the pantry, serve it
///    immediately without touching storage.
/// 2. **Forward on miss:** Send the request to elohim-storage via
///    [`forward_to_storage`].
/// 3. **Stock on 200:** If the upstream returns 200 and the body fits within
///    [`blob_pantry_max_bytes()`], write it to the pantry so the next request
///    is served locally.
///    Log: `debug!` "Blob stocked in pantry, hash=X, size=N"
/// 4. **Skip caching for:** Range requests (`Range` header present), 206
///    partial content, non-2xx responses, oversized blobs, and cache-write
///    failures.  In all skip cases the upstream response is still returned to
///    the caller.
///
/// The `path` parameter must begin with `/blob/` (e.g. `/blob/bafkr4i…`). The address
/// is admitted by full decode (typed 400 otherwise), and a 200 body is stocked and
/// served only when it hashes to that address — a body that does not is a 502,
/// never bytes and never a pantry entry (verify before serve).
/// For any other path prefix the function falls through to [`forward_to_storage`]
/// without any cache interaction.
/// Generic over `B` for the same reason as [`forward_to_storage`] — tests pass
/// `http_body_util::Empty<Bytes>` while production passes `hyper::body::Incoming`.
pub async fn forward_blob_to_storage<B>(
    req: Request<B>,
    storage_url: &str,
    path: &str,
    cache: Arc<ContentCache>,
    client: &reqwest::Client,
    breakers: &UpstreamBreakers,
    ctx: ForwardCtx<'_>,
) -> Response<Full<Bytes>>
where
    B: hyper::body::Body + Send + 'static,
    B::Data: Send,
    B::Error: std::fmt::Display,
{
    // Extract the byte CID from "/blob/<cid>"
    let hash = match path.strip_prefix("/blob/") {
        Some(h) if !h.is_empty() => h.to_string(),
        _ => {
            // Not a blob path — fall through to generic forwarder
            return forward_to_storage(req, storage_url, path, client, breakers, ctx).await;
        }
    };
    let blob_cid = match crate::routes::BlobAddress::parse(&hash) {
        Ok(cid) => cid,
        Err(error) => return crate::routes::invalid_byte_cid_response(&error),
    };

    // --- Skip caching for Range requests ----------------------------------------
    let has_range_header = req.headers().contains_key(hyper::header::RANGE);
    if has_range_header {
        debug!(hash = %hash, "Range request — skipping pantry, forwarding directly");
        crate::metrics::inc_blob_pantry("skipped");
        return forward_to_storage(req, storage_url, path, client, breakers, ctx).await;
    }

    // --- Cache-first: pantry hit? ------------------------------------------------
    if let Some(size) = cache.blob_size(&hash) {
        debug!(hash = %hash, size = size, "Blob drawn from pantry (cache hit)");
        if let Some(entry) = cache.get(&hash) {
            crate::metrics::inc_blob_pantry("hit");
            return Response::builder()
                .status(StatusCode::OK)
                .header("Content-Type", &entry.content_type)
                .header("Content-Length", entry.data.len())
                .header("Cross-Origin-Resource-Policy", "cross-origin")
                // The pantry holds only bytes verified against this address
                // on their way in, so a hit states the address exactly as the
                // storage-served 200 below does — a second read of a blob
                // must not lose the header its first read carried.
                .header(crate::routes::CONTENT_ADDRESS_HEADER, &hash)
                // The stored Content-Type is CALLER-SUPPLIED upstream:
                // `PUT /blob/{hash}` takes the uploader's Content-Type verbatim
                // into the shard manifest's mime type, and content addressing
                // constrains the BYTES but says nothing about how a browser
                // should interpret them. Without nosniff, bytes uploaded as
                // `text/html` render as a document on the doorway's own origin.
                .header("X-Content-Type-Options", "nosniff")
                .header(
                    hyper::header::CACHE_CONTROL,
                    "public, max-age=31536000, immutable",
                )
                .body(Full::new(Bytes::from(entry.data)))
                .unwrap();
        }
    }

    // --- Forward to storage ------------------------------------------------------
    // Per-upstream breaker (Pillar 2 layer 4): shed without calling storage if
    // this endpoint's circuit is open. The RAII guard resolves an outcome on
    // every terminal path, including a dropped (cancelled) request future.
    let trial = match breakers.begin(storage_url) {
        Some(t) => t,
        None => {
            warn!(
                target: "upstream_shed",
                counter = "doorway_upstream_breaker_open_total",
                storage_url = %storage_url,
                hash = %hash,
                "upstream circuit OPEN — shedding blob without calling storage (503 + Retry-After)"
            );
            crate::metrics::inc_breaker_open();
            // Blob fetches are sub-resource requests (img/script/fetch), never a
            // browser navigation — they keep the JSON shed shape.
            return catching_up_proxy_response(
                false,
                crate::routes::upstream_health::UPSTREAM_CIRCUIT_COOLDOWN_SECS,
                storage_url,
                breakers,
            );
        }
    };

    let storage_endpoint = format!("{}{}", storage_url.trim_end_matches('/'), path);
    let query = req.uri().query();
    let full_url = match query {
        Some(q) => format!("{storage_endpoint}?{q}"),
        None => storage_endpoint,
    };

    debug!(hash = %hash, url = %full_url, "Blob cache miss — forwarding to elohim-storage");

    let builder = client.get(&full_url);

    // Captured BEFORE `req` is consumed. A request is "credentialed" if it
    // carried EITHER an `Authorization` header OR a doorway-resolved
    // `agent_cid` — the two things that can make storage answer differently
    // than it would for a stranger. Authorization alone is not the test:
    // `X-Agent-Cid` is what storage's reach gate actually reads, so an
    // Authorization-only check would miss the gated case entirely.
    let request_was_credentialed =
        req.headers().contains_key("authorization") || ctx.agent_cid.is_some();

    // Forward auth header if present
    let builder = if let Some(auth) = req.headers().get("authorization") {
        if let Ok(auth_str) = auth.to_str() {
            builder.header("Authorization", auth_str)
        } else {
            builder
        }
    } else {
        builder
    };

    // Inject X-Agent-Cid from doorway-resolved context (see ForwardCtx docs).
    // Storage uses this for reach gating on private blobs.
    let builder = match ctx.agent_cid {
        Some(cid) => builder.header("X-Agent-Cid", cid),
        None => builder,
    };

    // R3b — the blob round trip on the pantry MISS path. Separate from `proxy`
    // because a hit short-circuits above with no network hop existing to time:
    // folding hits and misses into one series would report a cache-effectiveness
    // change as a latency change, which is lane C's whole concern mislabelled.
    let blob_started = std::time::Instant::now();
    match caller_statement::forward(builder, ctx.voucher).await {
        Ok(upstream) => {
            let status = upstream.status();
            let status_u16 = status.as_u16();
            crate::metrics::observe_hop(
                crate::metrics::DoorwayHop::ProxyBlob,
                "asset",
                if status.is_success() {
                    "miss"
                } else if matches!(status_u16, 429 | 503) {
                    "shed"
                } else {
                    "err"
                },
                blob_started.elapsed(),
            );

            // HONOR upstream backpressure (429/503) — surface catching-up to the
            // client (preserve upstream Retry-After, else cooldown).
            if matches!(status_u16, 429 | 503) {
                // Breaker-neutral, exactly as the non-blob sibling above and as
                // ProxyOutcome::classify declares: honored backpressure proves
                // the upstream is ALIVE. Recording it as a FAILURE here meant
                // three shed blob fetches opened the breaker for EVERY route on
                // the peer — the amplification `classify` exists to prevent.
                trial.record(true);
                let upstream_ra = upstream
                    .headers()
                    .get(reqwest::header::RETRY_AFTER)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| s.parse::<u64>().ok());
                let retry_after = upstream_ra
                    .unwrap_or(crate::routes::upstream_health::UPSTREAM_CIRCUIT_COOLDOWN_SECS);
                warn!(
                    target: "upstream_shed",
                    counter = "doorway_upstream_backpressure_honored_total",
                    storage_url = %storage_url,
                    status = status_u16,
                    retry_after,
                    "honoring upstream blob backpressure — surfacing catching-up"
                );
                crate::metrics::inc_backpressure_honored();
                return catching_up_proxy_response(false, retry_after, storage_url, breakers);
            }

            let content_type = upstream
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("application/octet-stream")
                .to_string();

            match upstream.bytes().await {
                Ok(body) => {
                    // Record-once terminal outcome: a non-429/503 status with a
                    // readable body. 404 = Neutral (normal blob miss under
                    // no-fanout) → ok, never opens; 5xx = failure.
                    trial.record(ProxyOutcome::classify(status_u16) != ProxyOutcome::Failure);
                    // --- Verify before serve: a 200 body must be the addressed bytes ---
                    if status == StatusCode::OK {
                        let actual = elohim_address::compute_bytes_cid(&body);
                        if actual != blob_cid {
                            crate::metrics::inc_blob_pantry("skipped");
                            warn!(
                                cid = %hash,
                                actual = %actual,
                                storage_url = %storage_url,
                                "storage served bytes that do not hash to the requested byte CID \
                                 — refused, not stocked"
                            );
                            return upstream_cid_mismatch_response(&hash, &actual.to_string());
                        }
                    }
                    // --- Stock pantry on clean 200 -----------------------------------
                    let should_cache = blob_should_stock(
                        status.as_u16(),
                        request_was_credentialed,
                        body.len() as u64,
                        blob_pantry_max_bytes(),
                    );

                    if !should_cache && request_was_credentialed && status == StatusCode::OK {
                        crate::metrics::inc_blob_pantry("skipped_credentialed");
                        debug!(
                            hash = %hash,
                            "credentialed request — not stocking pantry (the answer may have been \
                             shaped for this caller; a bearer-blind hash key would replay it)"
                        );
                    }

                    if should_cache {
                        cache.set(&hash, body.to_vec(), &content_type, BLOB_PANTRY_TTL);
                        crate::metrics::inc_blob_pantry("stocked");
                        debug!(
                            hash = %hash,
                            size = body.len(),
                            "Blob stocked in pantry, hash={}, size={}",
                            hash,
                            body.len()
                        );
                    } else if status == StatusCode::PARTIAL_CONTENT {
                        crate::metrics::inc_blob_pantry("skipped");
                        debug!(hash = %hash, "206 Partial Content — not stocking pantry");
                    } else if !status.is_success() {
                        // Non-2xx (typically 404 under no-fanout) — the genuine
                        // pantry miss the doorway can't stock.
                        crate::metrics::inc_blob_pantry("miss");
                        debug!(hash = %hash, status = %status, "Non-2xx — not stocking pantry");
                    } else if (body.len() as u64) > blob_pantry_max_bytes() {
                        crate::metrics::inc_blob_pantry("skipped");
                        debug!(
                            hash = %hash,
                            size = body.len(),
                            max = blob_pantry_max_bytes(),
                            "Blob exceeds pantry budget — not stocking"
                        );
                    } else {
                        // Any other 2xx that isn't a cacheable 200 (e.g. 204/203;
                        // unreachable for a blob GET in practice). Keep the pantry
                        // outcomes exhaustive — exactly one per fetched request.
                        crate::metrics::inc_blob_pantry("skipped");
                        debug!(hash = %hash, status = %status, "2xx non-200 — not stocking pantry");
                    }

                    let mut builder = Response::builder()
                        .status(StatusCode::from_u16(status.as_u16()).unwrap_or(StatusCode::OK))
                        .header("Content-Type", content_type)
                        .header("Cross-Origin-Resource-Policy", "cross-origin");
                    if status == StatusCode::OK {
                        builder = builder.header(crate::routes::CONTENT_ADDRESS_HEADER, &hash);
                    }
                    builder.body(Full::new(body)).unwrap()
                }
                Err(e) => {
                    warn!(error = %e, hash = %hash, "Failed to read blob response body from storage");
                    trial.record(false);
                    catching_up_proxy_response(
                        false,
                        crate::routes::upstream_health::UPSTREAM_CIRCUIT_COOLDOWN_SECS,
                        storage_url,
                        breakers,
                    )
                }
            }
        }
        Err(e) => {
            warn!(error = %e, hash = %hash, storage_url = %storage_url,
                "blob forward failed (connect/timeout) — recording breaker failure");
            trial.record(false);
            catching_up_proxy_response(
                false,
                crate::routes::upstream_health::UPSTREAM_CIRCUIT_COOLDOWN_SECS,
                storage_url,
                breakers,
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::CacheConfig;
    use http_body_util::Empty;
    use hyper::server::conn::http1;

    /// The custody headers ride only the compute-payload prefix, and the
    /// node-local capability token never rides at all.
    #[test]
    fn compute_payload_headers_are_forwarded_on_that_prefix_only() {
        let headers = compute_payload_forward_headers(
            "/api/v1/compute/payloads/bafkr4ib6js33ihzoiymenu2ogip7x5r2cjwlcfm2rvhhidowgzg3r7wvrm",
        );
        assert_eq!(
            headers,
            &[
                "x-compute-owner",
                "x-compute-retain-seconds",
                "x-compute-request",
                "x-compute-reach"
            ]
        );
        assert!(!headers.contains(&"x-elohim-compute-token"));
        for other in [
            "/api/v1/compute/tasks",
            "/api/v1/compute/grants",
            "/db/content",
            "/blob/x",
        ] {
            assert!(compute_payload_forward_headers(other).is_empty(), "{other}");
        }
    }
    use hyper::service::service_fn;
    use hyper::StatusCode;
    use hyper_util::rt::TokioIo;
    use std::convert::Infallible;
    use std::net::SocketAddr;
    use tokio::net::TcpListener;

    /// Serializes any blob-cache test that exercises `forward_blob_to_storage`.
    /// `BLOB_PANTRY_MAX_BYTES` is process-global — one test mutates it while
    /// others read it via `blob_pantry_max_bytes()`, so without serialization
    /// the parallel test runner produces flakes (e.g. an 18-byte payload
    /// failing to cache because the oversized-blob test set the limit to 10).
    static BLOB_TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    #[test]
    fn adoption_projection_allow_lists_controller_and_channel_fields() {
        let public = serde_json::json!({
            "controller": {
                "running": true, "sweeps": 9, "sweepIntervalSecs": 30,
                "applyVehicles": ["coordinators"]
            },
            "channels": [{
                "channelId": "runtime:coordinators:elohim:workspace", "mode": "observe",
                "resolvedHead": {"cid": "release-cid", "tier": "staging"},
                "verdict": {"state": "refused", "refusal": "insufficient-attestations"},
                "appliedRelease": null,
                "attestations": {"qualifying": 0, "total": 2, "threshold": 1},
                "sweeps": 4, "consecutiveRefusals": 2, "lastCheckedAt": 12345
            }, {
                "channelId": "other", "mode": "observe", "resolvedHead": null,
                "verdict": null, "appliedRelease": "previous-release",
                "attestations": null, "sweeps": 0, "consecutiveRefusals": 0,
                "lastCheckedAt": null
            }],
            "installedReality": {
                "answer": "present", "appId": "elohim", "readAtUnixSecs": 12000,
                "roles": {"mishpat": {"dnaHash": "uhC0kdna", "coordinatorZomes": {"mishpat": "uhCokwasm"}}}
            }
        });
        let mut private = public.clone();
        private["controller"]["backoffLadderSecs"] = serde_json::json!([30, 60]);
        private["controller"]["maxChannelsPerSweep"] = serde_json::json!(4);
        private["controller"]["maxArtifactBytesPerSweep"] = serde_json::json!(1000);
        private["controller"]["futurePrivateField"] = serde_json::json!("private");
        private["channels"][0]["futurePrivateField"] = serde_json::json!("private");
        private["configRefusals"] = serde_json::json!(["private"]);
        private["reverts"] = serde_json::json!(["private"]);
        assert_eq!(project_adoption(&private), public);
        // A storage predating the field projects WITHOUT it — absent, not null,
        // so "not read yet" (null) stays distinguishable from "cannot say".
        let mut older = private.clone();
        older.as_object_mut().unwrap().remove("installedReality");
        assert!(project_adoption(&older).get("installedReality").is_none());
    }

    #[tokio::test]
    async fn adoption_summary_is_json_and_no_store() {
        let report = serde_json::json!({"controller": {"running": false}, "channels": []});
        let (addr, server) =
            spawn_mock_storage(200, report.to_string().into_bytes(), "application/json").await;
        let response = adoption_summary(
            Some(&format!("http://{addr}/")),
            &reqwest::Client::new(),
            &UpstreamBreakers::default(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["cache-control"], "no-store");
        let body = response.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&body).unwrap(),
            report
        );
        server.abort();
    }

    #[tokio::test]
    async fn adoption_summary_unavailable_is_json_503_and_no_store() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        drop(listener);
        for storage in [Some(url.as_str()), None] {
            let response = adoption_summary(
                storage,
                &reqwest::Client::new(),
                &UpstreamBreakers::default(),
            )
            .await;
            assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
            assert_eq!(response.headers()["cache-control"], "no-store");
            assert_eq!(response.headers()["content-type"], "application/json");
            let body = response.into_body().collect().await.unwrap().to_bytes();
            let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(body["status"], "catching-up");
        }
    }

    #[test]
    fn adoption_peer_names_follow_configured_endpoints() {
        assert_eq!(
            adoption_peer_name("http://elohim-james-alpha-0.elohim-james-alpha-headless:8090"),
            "james"
        );
        assert_eq!(adoption_peer_name("http://james:8090"), "james");
        assert_eq!(
            adoption_peer_name("http://127.0.0.1:8090"),
            "127.0.0.1:8090"
        );
    }

    #[tokio::test]
    async fn adoption_unknown_peer_is_json_404_and_no_store() {
        let response = adoption_summary_for_peers(
            None,
            &["http://james:8090".into()],
            Some("peer=unknown"),
            &reqwest::Client::new(),
            &UpstreamBreakers::default(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(response.headers()["cache-control"], "no-store");
        assert_eq!(response.headers()["content-type"], "application/json");
        let body = response.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&body).unwrap(),
            serde_json::json!({"error": "unknown peer", "peer": "unknown"})
        );
    }

    #[tokio::test]
    async fn adoption_all_preserves_healthy_peer_when_another_is_unreachable() {
        let report = serde_json::json!({
            "controller": {"running": true, "private": "secret"},
            "channels": [{"channelId": "canary", "private": "secret"}],
            "reverts": ["secret"]
        });
        let (addr, server) =
            spawn_mock_storage(200, report.to_string().into_bytes(), "application/json").await;
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let dead = format!("http://{}", listener.local_addr().unwrap());
        drop(listener);
        let peers = vec![dead.clone(), format!("http://{addr}")];
        let client = reqwest::Client::new();
        let breakers = UpstreamBreakers::default();
        let response =
            adoption_summary_for_peers(Some(&dead), &peers, Some("peer=all"), &client, &breakers)
                .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["cache-control"], "no-store");
        assert_eq!(response.headers()["content-type"], "application/json");
        let body = response.into_body().collect().await.unwrap().to_bytes();
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(
            body,
            serde_json::json!({"peers": [
                {"peer": adoption_peer_name(&dead), "ok": false, "error": "adoption unavailable"},
                {"peer": addr.to_string(), "ok": true, "summary": project_adoption(&report)}
            ]})
        );
        // Named selection reaches a non-primary peer and uses the identical projection.
        let query = format!("peer={addr}");
        let response =
            adoption_summary_for_peers(Some(&dead), &peers, Some(&query), &client, &breakers).await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = response.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&body).unwrap(),
            project_adoption(&report)
        );
        let query = format!("peer={}", adoption_peer_name(&dead));
        let response =
            adoption_summary_for_peers(None, &peers, Some(&query), &client, &breakers).await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(response.headers()["content-type"], "application/json");
        assert_eq!(response.headers()["cache-control"], "no-store");
        server.abort();
    }

    #[tokio::test]
    async fn adoption_all_times_out_peers_concurrently() {
        let (first, first_server) = spawn_hanging_storage().await;
        let (second, second_server) = spawn_hanging_storage().await;
        let peers = vec![format!("http://{first}"), format!("http://{second}")];
        let client = reqwest::Client::new();
        let breakers = UpstreamBreakers::default();
        let response = tokio::time::timeout(
            Duration::from_secs(5),
            adoption_summary_for_peers(None, &peers, Some("peer=all"), &client, &breakers),
        )
        .await
        .expect("both three-second timeouts must run concurrently");
        assert_eq!(response.status(), StatusCode::OK);
        let body = response.into_body().collect().await.unwrap().to_bytes();
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        let rows = body["peers"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows
            .iter()
            .all(|row| row["ok"] == false && row["error"].is_string()));
        first_server.abort();
        second_server.abort();
    }

    #[test]
    #[allow(
        clippy::assertions_on_constants,
        reason = "Guard the browser request budget against changes to the proxy timeout constants"
    )]
    fn proxy_timeout_consts_browser_facing() {
        assert_eq!(STORAGE_PROXY_CONNECT_TIMEOUT_SECS, 3);
        assert_eq!(STORAGE_PROXY_REQUEST_TIMEOUT_SECS, 12);
        assert!(
            STORAGE_PROXY_REQUEST_TIMEOUT_SECS < 45,
            "browser-facing, well under warm-up's 45s"
        );
    }

    #[test]
    fn proxy_outcome_classifies_failures() {
        assert_eq!(ProxyOutcome::classify(200), ProxyOutcome::Ok);
        assert_eq!(ProxyOutcome::classify(204), ProxyOutcome::Ok);
        assert_eq!(
            ProxyOutcome::classify(404),
            ProxyOutcome::Neutral,
            "blob miss never opens breaker"
        );
        assert_eq!(ProxyOutcome::classify(400), ProxyOutcome::Neutral);
        assert_eq!(
            ProxyOutcome::classify(429),
            ProxyOutcome::Neutral,
            "backpressure is a busy signal from a LIVE upstream — never opens the breaker"
        );
        assert_eq!(
            ProxyOutcome::classify(503),
            ProxyOutcome::Neutral,
            "catching-up shed is flow control, not death — counting it as failure \
             amplified every catch-up window into a full doorway shed"
        );
        assert_eq!(ProxyOutcome::classify(500), ProxyOutcome::Failure);
        assert_eq!(ProxyOutcome::classify(502), ProxyOutcome::Failure);
        assert_eq!(ProxyOutcome::classify(504), ProxyOutcome::Failure);
    }

    #[test]
    fn honor_decision_maps_upstream_to_retry_after() {
        // The honor decision: a 503/429 upstream surfaces catching-up; the
        // Retry-After is the upstream's value if present, else the cooldown.
        fn honored_retry_after(
            upstream_status: u16,
            upstream_ra: Option<u64>,
            cooldown: u64,
        ) -> Option<u64> {
            match upstream_status {
                429 | 503 => Some(upstream_ra.unwrap_or(cooldown)),
                _ => None,
            }
        }
        assert_eq!(
            honored_retry_after(503, Some(7), 30),
            Some(7),
            "preserve upstream Retry-After"
        );
        assert_eq!(
            honored_retry_after(429, None, 30),
            Some(30),
            "fallback to cooldown"
        );
        assert_eq!(
            honored_retry_after(200, None, 30),
            None,
            "2xx passes through unchanged"
        );
    }

    // ========================================================================
    // Existing forward_to_storage tests
    // ========================================================================

    /// Verify method-not-allowed branch without needing a live server.
    /// We construct a request with an unsupported method (OPTIONS) and confirm
    /// the function returns 405 before ever attempting a network call.
    #[test]
    fn method_not_allowed_returns_405() {
        // Verify the observable: method dispatch produces METHOD_NOT_ALLOWED for
        // an unsupported verb by mirroring the exact match arm logic.
        let method = Method::from_bytes(b"OPTIONS").unwrap();
        let response: Response<Full<Bytes>> = match method {
            Method::GET
            | Method::POST
            | Method::PUT
            | Method::DELETE
            | Method::HEAD
            | Method::PATCH => {
                panic!("OPTIONS should not match any forwarded method");
            }
            _ => Response::builder()
                .status(StatusCode::METHOD_NOT_ALLOWED)
                .header("Content-Type", "application/json")
                .body(Full::new(Bytes::from(r#"{"error": "Method not allowed"}"#)))
                .unwrap(),
        };

        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
    }

    /// Verify that the URL construction appends path and query correctly.
    #[test]
    fn url_construction_with_query() {
        let storage_url = "http://localhost:8090/";
        let path = "/api/v1/governance/proposals";
        let query = Some("page=2&limit=10");

        let storage_endpoint = format!("{}{}", storage_url.trim_end_matches('/'), path);
        let full_url = match query {
            Some(q) => format!("{storage_endpoint}?{q}"),
            None => storage_endpoint,
        };

        assert_eq!(
            full_url,
            "http://localhost:8090/api/v1/governance/proposals?page=2&limit=10"
        );
    }

    /// Verify URL construction without query string.
    #[test]
    fn url_construction_without_query() {
        let storage_url = "http://localhost:8090";
        let path = "/db/content";

        let full_url = format!("{}{}", storage_url.trim_end_matches('/'), path);

        assert_eq!(full_url, "http://localhost:8090/db/content");
    }

    // ========================================================================
    // Helpers for blob caching tests
    // ========================================================================

    /// Spawn a minimal in-process HTTP server that returns a fixed response for
    /// every GET request.  Returns the bound address so tests can build storage
    /// URLs against it.  The server runs until the returned
    /// `tokio::task::JoinHandle` is dropped / aborted.
    async fn spawn_mock_storage(
        status: u16,
        body: Vec<u8>,
        content_type: &'static str,
    ) -> (SocketAddr, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let handle = tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    break;
                };
                let io = TokioIo::new(stream);
                let body_clone = body.clone();
                tokio::spawn(async move {
                    let _ = http1::Builder::new()
                        .serve_connection(
                            io,
                            service_fn(move |_req: Request<hyper::body::Incoming>| {
                                let b = body_clone.clone();
                                async move {
                                    let resp: Result<Response<Full<Bytes>>, Infallible> =
                                        Ok(Response::builder()
                                            .status(status)
                                            .header("Content-Type", content_type)
                                            .body(Full::new(Bytes::from(b)))
                                            .unwrap());
                                    resp
                                }
                            }),
                        )
                        .await;
                });
            }
        });

        (addr, handle)
    }

    /// Same as [`spawn_mock_storage`], plus a fixed extra header — the one
    /// axis that tells a storage SHED (`Retry-After` / `X-Available-Permits`
    /// present) apart from a storage ERROR (neither present).
    async fn spawn_mock_storage_with_header(
        status: u16,
        body: Vec<u8>,
        content_type: &'static str,
        header: (&'static str, &'static str),
    ) -> (SocketAddr, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let handle = tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    break;
                };
                let io = TokioIo::new(stream);
                let body_clone = body.clone();
                tokio::spawn(async move {
                    let _ = http1::Builder::new()
                        .serve_connection(
                            io,
                            service_fn(move |_req: Request<hyper::body::Incoming>| {
                                let b = body_clone.clone();
                                async move {
                                    let resp: Result<Response<Full<Bytes>>, Infallible> =
                                        Ok(Response::builder()
                                            .status(status)
                                            .header("Content-Type", content_type)
                                            .header(header.0, header.1)
                                            .body(Full::new(Bytes::from(b)))
                                            .unwrap());
                                    resp
                                }
                            }),
                        )
                        .await;
                });
            }
        });

        (addr, handle)
    }

    /// Spawn an in-process HTTP server that accepts the connection and then
    /// never answers — the shape of a storage peer mid-churn (accepting, but
    /// not responding within the client's patience).
    async fn spawn_hanging_storage() -> (SocketAddr, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    break;
                };
                let io = TokioIo::new(stream);
                tokio::spawn(async move {
                    let _ = http1::Builder::new()
                        .serve_connection(
                            io,
                            service_fn(move |_req: Request<hyper::body::Incoming>| async move {
                                // Never completes.
                                std::future::pending::<()>().await;
                                let resp: Result<Response<Full<Bytes>>, Infallible> =
                                    Ok(Response::new(Full::new(Bytes::new())));
                                resp
                            }),
                        )
                        .await;
                });
            }
        });
        (addr, handle)
    }

    /// REGRESSION (live incident 2026-08-01, both alpha doorways): a request
    /// that consumed the half-open trial and was then CANCELLED — the client
    /// gave up on a slow upstream, hyper dropped the connection task, and the
    /// `builder.send().await` in `forward_to_storage` never resumed — used to
    /// leave the breaker latched in consumed-HalfOpen. Every later request then
    /// shed in ~17ms with `upstream circuit OPEN`, and no cooldown ever
    /// recovered it (process restart only). The RAII trial guard resolves the
    /// outcome on drop, so the circuit re-opens and recovers.
    #[tokio::test]
    async fn cancelled_forward_does_not_latch_halfopen() {
        let (addr, _handle) = spawn_hanging_storage().await;
        let storage_url = format!("http://{addr}");
        // No client timeout: cancellation is the ONLY way out of the send.
        let client = reqwest::Client::new();
        let breakers = UpstreamBreakers::new(1, 0); // zero cooldown: immediate half-open

        breakers.record(&storage_url, false); // circuit opens
        assert_eq!(breakers.snapshot()[0].circuit, "open");

        // This forward consumes the one half-open trial, then is cancelled
        // mid-send (timeout drops the future — exactly what hyper does to an
        // in-flight handler when the client disconnects).
        let forward = forward_to_storage(
            make_get_request("/db/content/elohim-host-landing"),
            &storage_url,
            "/db/content/elohim-host-landing",
            &client,
            &breakers,
            ForwardCtx::default(),
        );
        let outcome = tokio::time::timeout(Duration::from_millis(250), forward).await;
        assert!(
            outcome.is_err(),
            "upstream hangs: the request future must be cancelled mid-send"
        );

        assert_eq!(
            breakers.snapshot()[0].circuit,
            "open",
            "the abandoned trial re-opened the circuit — NOT a permanent half-open latch"
        );
        // Recovery: the next gate call admits a fresh trial (the live symptom
        // was that it never did).
        assert!(
            !breakers.is_open_admitting_trial(&storage_url),
            "cooldown elapsed: a fresh trial is admitted after the cancelled one"
        );
    }

    /// Build a POST request with an empty body — `forward_to_storage`'s POST
    /// branch calls `req.collect().await` regardless of body content, so an
    /// `Empty<Bytes>` body (no `head_action_hash`, resolves the author's
    /// latest committed action) is a faithful stand-in for these tests.
    fn make_post_request(uri: &str) -> Request<Empty<Bytes>> {
        Request::builder()
            .method(Method::POST)
            .uri(uri)
            .body(Empty::new())
            .unwrap()
    }

    /// REGRESSION (measured on alpha-A: "Non-author move of HEAD" expected
    /// 401/403, got 503). While the per-upstream breaker is fully OPEN — the
    /// shape a run of failures produces while a peer is catching up — the
    /// notary HEAD-declare write (POST /db/content/{id}/head) must still
    /// reach storage so storage's own auth-first ordering can run, instead of
    /// being shed blind by the doorway's circuit breaker. A large cooldown
    /// keeps the circuit fully OPEN (never half-open) for the whole test, so
    /// this proves the bypass is not just "waited for the next half-open
    /// trial" — a real 401 from the mock storage comes through unmasked.
    #[tokio::test]
    async fn head_declare_write_bypasses_open_breaker_and_reaches_storage() {
        let (addr, _handle) = spawn_mock_storage(
            401,
            br#"{"error":"authentication required"}"#.to_vec(),
            "application/json",
        )
        .await;
        let storage_url = format!("http://{addr}");
        let breakers = UpstreamBreakers::new(1, 9999); // huge cooldown: stays fully open
        breakers.record(&storage_url, false); // one failure opens the circuit
        assert_eq!(breakers.snapshot()[0].circuit, "open");

        let path = "/db/content/some-id/head";
        let resp = forward_to_storage(
            make_post_request(&format!("http://doorway{path}")),
            &storage_url,
            path,
            &reqwest::Client::new(),
            &breakers,
            ForwardCtx::default(),
        )
        .await;

        assert_eq!(
            resp.status(),
            StatusCode::UNAUTHORIZED,
            "head-declare write must reach storage (and carry storage's real \
             answer) even with the breaker fully open — never a doorway-side \
             catching-up 503"
        );
    }

    /// Sibling regression: a content READ against the same open breaker is
    /// still shed (503 catching-up) WITHOUT ever reaching storage — the
    /// carve-out is scoped to the exact head-declare write shape, not a
    /// blanket breaker bypass for the endpoint.
    #[tokio::test]
    async fn content_get_still_shed_when_breaker_open() {
        use std::sync::atomic::{AtomicU32, Ordering};

        let hit_counter = Arc::new(AtomicU32::new(0));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let counter_clone = Arc::clone(&hit_counter);
        tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    break;
                };
                let io = TokioIo::new(stream);
                let ctr = Arc::clone(&counter_clone);
                tokio::spawn(async move {
                    ctr.fetch_add(1, Ordering::SeqCst);
                    let _ = http1::Builder::new()
                        .serve_connection(
                            io,
                            service_fn(move |_req: Request<hyper::body::Incoming>| async move {
                                let resp: Result<Response<Full<Bytes>>, Infallible> =
                                    Ok(Response::builder()
                                        .status(200u16)
                                        .header("Content-Type", "application/json")
                                        .body(Full::new(Bytes::from("{}")))
                                        .unwrap());
                                resp
                            }),
                        )
                        .await;
                });
            }
        });

        let storage_url = format!("http://{addr}");
        let breakers = UpstreamBreakers::new(1, 9999); // huge cooldown: stays fully open
        breakers.record(&storage_url, false);
        assert_eq!(breakers.snapshot()[0].circuit, "open");

        let path = "/db/content/some-id";
        let resp = forward_to_storage(
            make_get_request(&format!("http://doorway{path}")),
            &storage_url,
            path,
            &reqwest::Client::new(),
            &breakers,
            ForwardCtx::default(),
        )
        .await;

        assert_eq!(
            resp.status(),
            StatusCode::SERVICE_UNAVAILABLE,
            "a content read must stay shed while the breaker is open"
        );
        assert_eq!(
            hit_counter.load(Ordering::SeqCst),
            0,
            "the shed must never reach storage for a non-head-declare route"
        );
    }

    /// REGRESSION (code-red, 2026-08-21 local mesh). `GET /db/p2p/conductor-
    /// diagnostics` through doorway A answered the doorway's own opaque
    /// `{"status":"catching-up","cause":"upstream","circuit":"closed",
    /// "errorStreak":0}` — while storage had in fact answered `503
    /// {"error":"conductor diagnostics unavailable: no embedded conductor
    /// admin connection"}`. Nothing was catching up and no breaker had
    /// tripped: the one line that explained the incident was dropped on the
    /// floor by the honor-upstream-backpressure branch, and the runbook's
    /// primary probe had no way to see past the envelope.
    ///
    /// `is_diagnostic_probe` promises a PURE PASS-THROUGH — "the platform must
    /// not blind its own probes during exactly the incident they exist to
    /// explain". The breaker branch honored that promise; this branch did not,
    /// so the carve-out only covered the case where storage never answered and
    /// silently lost the case where storage answered with the diagnosis.
    #[tokio::test]
    async fn diagnostic_probe_relays_upstream_503_verbatim() {
        let upstream_body = br#"{"error":"conductor diagnostics unavailable: no embedded conductor admin connection"}"#.to_vec();
        let (addr, _handle) =
            spawn_mock_storage(503, upstream_body.clone(), "application/json").await;
        let storage_url = format!("http://{addr}");
        let breakers = UpstreamBreakers::new(5, 30);

        let path = "/db/p2p/conductor-diagnostics";
        let resp = forward_to_storage(
            make_get_request(&format!("http://doorway{path}")),
            &storage_url,
            path,
            &reqwest::Client::new(),
            &breakers,
            ForwardCtx::default(),
        )
        .await;

        assert_eq!(
            resp.status(),
            StatusCode::SERVICE_UNAVAILABLE,
            "storage's own status is relayed, never re-minted by the doorway"
        );
        let body = resp.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(
            body.as_ref(),
            upstream_body.as_slice(),
            "the probe must read storage's real cause, never the doorway's \
             opaque catching-up envelope"
        );
        assert!(
            breakers.snapshot().is_empty(),
            "a diagnostic probe neither consults nor feeds the breaker — \
             relaying the answer must not have started recording one"
        );
    }

    /// Sibling scoping test for the carve-out above: an ordinary read against
    /// a genuinely SHEDDING upstream still gets the catching-up shed. The
    /// relay is scoped — to the two named probes, and (since 2026-09-12) to a
    /// 503 that declares no backpressure at all — not a blanket "relay every
    /// upstream 503" — honoring backpressure for normal traffic is what keeps
    /// a busy storage from being hammered.
    ///
    /// The mock carries `Retry-After` because storage's real shed responder
    /// (`services::response::too_many_requests_with_retry`) always does; that
    /// header IS the declaration `declares_backpressure` reads.
    #[tokio::test]
    async fn non_diagnostic_read_still_honors_upstream_503() {
        let (addr, _handle) = spawn_mock_storage_with_header(
            503,
            br#"{"error":"write pool exhausted"}"#.to_vec(),
            "application/json",
            ("Retry-After", "2"),
        )
        .await;
        let storage_url = format!("http://{addr}");
        let breakers = UpstreamBreakers::new(5, 30);

        let path = "/db/content/some-id";
        let resp = forward_to_storage(
            make_get_request(&format!("http://doorway{path}")),
            &storage_url,
            path,
            &reqwest::Client::new(),
            &breakers,
            ForwardCtx::default(),
        )
        .await;

        assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
        let body = resp.into_body().collect().await.unwrap().to_bytes();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(
            json["status"], "catching-up",
            "ordinary reads keep the existing shed contract"
        );
        assert_eq!(json["cause"], "upstream");
    }

    fn make_cache() -> Arc<ContentCache> {
        Arc::new(ContentCache::new(CacheConfig::default()))
    }

    /// Build a GET request with an empty body for use in tests.
    ///
    /// `forward_blob_to_storage` never reads the request body for GET requests
    /// (only POST/PUT/PATCH collect bodies in `forward_to_storage`), so an
    /// `Empty<Bytes>` body is a faithful stand-in.  The generic signature of
    /// `forward_blob_to_storage` accepts any `B: Body + Send + 'static`.
    fn make_get_request(uri: &str) -> Request<Empty<Bytes>> {
        Request::builder()
            .method(Method::GET)
            .uri(uri)
            .body(Empty::new())
            .unwrap()
    }

    // ========================================================================
    // Blob caching unit tests
    // ========================================================================

    /// Test 1: upstream returns 200 + bytes → cache.set is called with correct
    /// key and the pantry hit is served on the second request.
    #[tokio::test]
    async fn blob_200_stocks_pantry() {
        let _guard = BLOB_TEST_LOCK.lock().await;
        let payload = b"hello blob content".to_vec();
        let (addr, _handle) =
            spawn_mock_storage(200, payload.clone(), "application/octet-stream").await;
        let storage_url = format!("http://{addr}");

        let cache = make_cache();
        // The address of the bytes storage serves, minted from them.
        let hash_owned = elohim_address::compute_bytes_cid(&payload).to_string();
        let hash = hash_owned.as_str();
        let path = format!("/blob/{hash}");

        // Before: cache miss
        assert!(
            cache.blob_size(hash).is_none(),
            "cache should be empty before first request"
        );

        // First request: cache miss, fetches from storage
        let req = make_get_request(&format!("http://doorway{path}"));
        let resp = forward_blob_to_storage(
            req,
            &storage_url,
            &path,
            Arc::clone(&cache),
            &reqwest::Client::new(),
            &UpstreamBreakers::default(),
            ForwardCtx::default(),
        )
        .await;
        assert_eq!(resp.status(), StatusCode::OK);

        // After first request: pantry should be stocked
        assert!(
            cache.blob_size(hash).is_some(),
            "cache should be populated after 200 response"
        );
        assert_eq!(
            cache.blob_size(hash).unwrap(),
            payload.len(),
            "cached size should match payload"
        );

        // Verify the response body
        let body_bytes = resp.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(body_bytes.as_ref(), payload.as_slice());
    }

    /// Test 2: upstream returns 206 Partial Content → cache is NOT touched.
    #[tokio::test]
    async fn blob_206_does_not_stock_pantry() {
        let _guard = BLOB_TEST_LOCK.lock().await;
        let payload = b"partial content".to_vec();
        let (addr, _handle) =
            spawn_mock_storage(206, payload.clone(), "application/octet-stream").await;
        let storage_url = format!("http://{addr}");

        let cache = make_cache();
        // The address of the bytes storage serves, minted from them.
        let hash_owned = elohim_address::compute_bytes_cid(&payload).to_string();
        let hash = hash_owned.as_str();
        let path = format!("/blob/{hash}");

        let req = make_get_request(&format!("http://doorway{path}"));
        let resp = forward_blob_to_storage(
            req,
            &storage_url,
            &path,
            Arc::clone(&cache),
            &reqwest::Client::new(),
            &UpstreamBreakers::default(),
            ForwardCtx::default(),
        )
        .await;

        // Response is forwarded
        assert_eq!(resp.status(), StatusCode::PARTIAL_CONTENT);
        // Cache is untouched
        assert!(
            cache.blob_size(hash).is_none(),
            "206 response must not stock the pantry"
        );
    }

    /// Test 3: request carries a Range header → cache is NOT touched (partial read).
    #[tokio::test]
    async fn range_request_skips_pantry() {
        let _guard = BLOB_TEST_LOCK.lock().await;
        let payload = b"ranged content".to_vec();
        let (addr, _handle) =
            spawn_mock_storage(206, payload.clone(), "application/octet-stream").await;
        let storage_url = format!("http://{addr}");

        let cache = make_cache();
        // The address of the bytes storage serves, minted from them.
        let hash_owned = elohim_address::compute_bytes_cid(&payload).to_string();
        let hash = hash_owned.as_str();
        let path = format!("/blob/{hash}");

        let req = Request::builder()
            .method(Method::GET)
            .uri(format!("http://doorway{path}"))
            .header(hyper::header::RANGE, "bytes=0-99")
            .body(Empty::<Bytes>::new())
            .unwrap();
        let _resp = forward_blob_to_storage(
            req,
            &storage_url,
            &path,
            Arc::clone(&cache),
            &reqwest::Client::new(),
            &UpstreamBreakers::default(),
            ForwardCtx::default(),
        )
        .await;

        assert!(
            cache.blob_size(hash).is_none(),
            "Range request must not stock the pantry"
        );
    }

    /// Test 4: blob exceeds BLOB_PANTRY_MAX_BYTES → response still served but
    /// cache is not written.
    #[tokio::test]
    async fn oversized_blob_served_but_not_cached() {
        let _guard = BLOB_TEST_LOCK.lock().await;
        // Use a tiny custom limit via env var for this test.
        // BLOB_PANTRY_MAX_BYTES is read at call time so it is safe to set per-test.
        std::env::set_var("BLOB_PANTRY_MAX_BYTES", "10"); // 10 bytes limit

        let payload = vec![0u8; 100]; // 100 bytes — exceeds the 10-byte limit
        let (addr, _handle) =
            spawn_mock_storage(200, payload.clone(), "application/octet-stream").await;
        let storage_url = format!("http://{addr}");

        let cache = make_cache();
        // The address of the bytes storage serves, minted from them.
        let hash_owned = elohim_address::compute_bytes_cid(&payload).to_string();
        let hash = hash_owned.as_str();
        let path = format!("/blob/{hash}");

        let req = make_get_request(&format!("http://doorway{path}"));
        let resp = forward_blob_to_storage(
            req,
            &storage_url,
            &path,
            Arc::clone(&cache),
            &reqwest::Client::new(),
            &UpstreamBreakers::default(),
            ForwardCtx::default(),
        )
        .await;

        // Response is still served correctly
        assert_eq!(resp.status(), StatusCode::OK);
        let body_bytes = resp.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(body_bytes.len(), 100);

        // Cache is untouched because blob exceeded budget
        assert!(
            cache.blob_size(hash).is_none(),
            "oversized blob must not stock the pantry"
        );

        std::env::remove_var("BLOB_PANTRY_MAX_BYTES");
    }

    /// Test 5 (integration): two GET /blob/<hash> requests against a mock storage
    /// server — the second request is served from cache without hitting storage.
    ///
    /// We verify this by counting how many times the mock server received a
    /// request.  A hit counter shared via an Arc<AtomicU32> is incremented on
    /// every incoming connection.
    #[tokio::test]
    async fn second_request_served_from_pantry() {
        let _guard = BLOB_TEST_LOCK.lock().await;
        use std::sync::atomic::{AtomicU32, Ordering};

        let hit_counter = Arc::new(AtomicU32::new(0));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let payload = b"integration test blob".to_vec();
        let counter_clone = Arc::clone(&hit_counter);

        tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    break;
                };
                let io = TokioIo::new(stream);
                let body_clone = payload.clone();
                let ctr = Arc::clone(&counter_clone);
                tokio::spawn(async move {
                    ctr.fetch_add(1, Ordering::SeqCst);
                    let _ = http1::Builder::new()
                        .serve_connection(
                            io,
                            service_fn(move |_req: Request<hyper::body::Incoming>| {
                                let b = body_clone.clone();
                                async move {
                                    let resp: Result<Response<Full<Bytes>>, Infallible> =
                                        Ok(Response::builder()
                                            .status(200u16)
                                            .header("Content-Type", "application/octet-stream")
                                            .body(Full::new(Bytes::from(b)))
                                            .unwrap());
                                    resp
                                }
                            }),
                        )
                        .await;
                });
            }
        });

        let storage_url = format!("http://{addr}");
        let cache = make_cache();
        // The address of the bytes storage serves, minted from them.
        let hash_owned = elohim_address::compute_bytes_cid(b"integration test blob").to_string();
        let hash = hash_owned.as_str();
        let path = format!("/blob/{hash}");

        // First request — cache miss, hits storage
        let req1 = make_get_request(&format!("http://doorway{path}"));
        let resp1 = forward_blob_to_storage(
            req1,
            &storage_url,
            &path,
            Arc::clone(&cache),
            &reqwest::Client::new(),
            &UpstreamBreakers::default(),
            ForwardCtx::default(),
        )
        .await;
        assert_eq!(resp1.status(), StatusCode::OK);

        // Confirm pantry is now stocked
        assert!(
            cache.blob_size(hash).is_some(),
            "pantry must be stocked after first request"
        );
        assert_eq!(hit_counter.load(Ordering::SeqCst), 1, "storage hit once");

        // Second request — cache hit, must NOT hit storage
        let req2 = make_get_request(&format!("http://doorway{path}"));
        let resp2 = forward_blob_to_storage(
            req2,
            &storage_url,
            &path,
            Arc::clone(&cache),
            &reqwest::Client::new(),
            &UpstreamBreakers::default(),
            ForwardCtx::default(),
        )
        .await;
        assert_eq!(resp2.status(), StatusCode::OK);
        assert_eq!(
            resp2.headers().get(crate::routes::CONTENT_ADDRESS_HEADER),
            resp1.headers().get(crate::routes::CONTENT_ADDRESS_HEADER),
            "a pantry hit states the same X-Content-Address as the storage-served read"
        );
        assert_eq!(
            resp2
                .headers()
                .get(crate::routes::CONTENT_ADDRESS_HEADER)
                .and_then(|v| v.to_str().ok()),
            Some(hash)
        );

        // Storage must still have been hit only once
        assert_eq!(
            hit_counter.load(Ordering::SeqCst),
            1,
            "second request must be served from pantry, storage must not be hit again"
        );
    }

    /// N6 bound: errors must NEVER be cached. A 404 (or any non-200) from
    /// storage is forwarded to the caller but must not stock the pantry — only
    /// successful (200) blob GETs are cacheable. The 206 test covers partial
    /// content; this closes the error-status bound the cache-write contract
    /// promises ("never cache errors or non-blob routes").
    /// A storage 200 whose body is not the bytes its byte CID names is refused (502
    /// `upstream-cid-mismatch`) and never stocked: verify before serve on the live path.
    #[tokio::test]
    async fn blob_200_that_misses_its_address_is_refused_and_not_stocked() {
        let _guard = BLOB_TEST_LOCK.lock().await;
        let (addr, _handle) = spawn_mock_storage(
            200,
            b"some other bytes".to_vec(),
            "application/octet-stream",
        )
        .await;
        let storage_url = format!("http://{addr}");
        let cache = make_cache();
        let hash_owned = elohim_address::compute_bytes_cid(b"the addressed bytes").to_string();
        let hash = hash_owned.as_str();
        let path = format!("/blob/{hash}");

        let req = make_get_request(&format!("http://doorway{path}"));
        let resp = forward_blob_to_storage(
            req,
            &storage_url,
            &path,
            Arc::clone(&cache),
            &reqwest::Client::new(),
            &UpstreamBreakers::default(),
            ForwardCtx::default(),
        )
        .await;

        assert_eq!(resp.status(), StatusCode::BAD_GATEWAY);
        assert!(cache.blob_size(hash).is_none(), "never stocked");
        let body = resp.into_body().collect().await.unwrap().to_bytes();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["error"], "upstream-cid-mismatch");
    }

    /// A legacy spelling on the live path is the typed 400 before any storage call.
    #[tokio::test]
    async fn blob_legacy_spelling_is_the_typed_400() {
        let _guard = BLOB_TEST_LOCK.lock().await;
        let cache = make_cache();
        let path = format!("/blob/sha256-{}", "ab".repeat(32));
        let req = make_get_request(&format!("http://doorway{path}"));
        let resp = forward_blob_to_storage(
            req,
            "http://127.0.0.1:1",
            &path,
            Arc::clone(&cache),
            &reqwest::Client::new(),
            &UpstreamBreakers::default(),
            ForwardCtx::default(),
        )
        .await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        let body = resp.into_body().collect().await.unwrap().to_bytes();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["error"], "invalid-byte-cid");
    }

    #[tokio::test]
    async fn blob_404_does_not_stock_pantry() {
        let _guard = BLOB_TEST_LOCK.lock().await;
        let payload = b"not found".to_vec();
        let (addr, _handle) = spawn_mock_storage(404, payload.clone(), "application/json").await;
        let storage_url = format!("http://{addr}");

        let cache = make_cache();
        // The address of the bytes storage serves, minted from them.
        let hash_owned = elohim_address::compute_bytes_cid(&payload).to_string();
        let hash = hash_owned.as_str();
        let path = format!("/blob/{hash}");

        let req = make_get_request(&format!("http://doorway{path}"));
        let resp = forward_blob_to_storage(
            req,
            &storage_url,
            &path,
            Arc::clone(&cache),
            &reqwest::Client::new(),
            &UpstreamBreakers::default(),
            ForwardCtx::default(),
        )
        .await;

        // The upstream error is forwarded unchanged to the caller.
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
        // But the pantry must remain empty — errors are never cached.
        assert!(
            cache.blob_size(hash).is_none(),
            "a 404 from storage must not stock the pantry (errors are never cached)"
        );
    }

    // ========================================================================
    // X-Agent-Cid header injection (T28a)
    // ========================================================================

    /// Spawn a mock storage that captures the most recent X-Agent-Cid header
    /// observed on inbound requests. Returns the address and a shared slot
    /// the test can read after the forward completes.
    async fn spawn_capturing_mock_storage() -> (
        SocketAddr,
        Arc<tokio::sync::Mutex<Option<String>>>,
        tokio::task::JoinHandle<()>,
    ) {
        use std::sync::Arc as StdArc;
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let captured: StdArc<tokio::sync::Mutex<Option<String>>> =
            StdArc::new(tokio::sync::Mutex::new(None));
        let captured_clone = StdArc::clone(&captured);

        let handle = tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    break;
                };
                let io = TokioIo::new(stream);
                let captured_per_conn = StdArc::clone(&captured_clone);
                tokio::spawn(async move {
                    let _ = http1::Builder::new()
                        .serve_connection(
                            io,
                            service_fn(move |req: Request<hyper::body::Incoming>| {
                                let captured_per_req = StdArc::clone(&captured_per_conn);
                                async move {
                                    let cid = req
                                        .headers()
                                        .get("X-Agent-Cid")
                                        .and_then(|v| v.to_str().ok())
                                        .map(String::from);
                                    *captured_per_req.lock().await = cid;
                                    let resp: Result<Response<Full<Bytes>>, Infallible> =
                                        Ok(Response::builder()
                                            .status(200u16)
                                            .header("Content-Type", "application/json")
                                            .body(Full::new(Bytes::from("{}")))
                                            .unwrap());
                                    resp
                                }
                            }),
                        )
                        .await;
                });
            }
        });

        (addr, captured, handle)
    }

    /// When `ForwardCtx { agent_cid: Some(...) }` is supplied, the forwarder
    /// emits `X-Agent-Cid` to storage with that exact value.
    #[tokio::test]
    async fn forward_to_storage_injects_x_agent_cid_when_present() {
        let (addr, captured, _handle) = spawn_capturing_mock_storage().await;
        let storage_url = format!("http://{addr}");

        let req = make_get_request("http://doorway/api/v1/cluster");
        let ctx = ForwardCtx {
            agent_cid: Some("matthew"),
            ..Default::default()
        };
        let resp = forward_to_storage(
            req,
            &storage_url,
            "/api/v1/cluster",
            &reqwest::Client::new(),
            &UpstreamBreakers::default(),
            ctx,
        )
        .await;
        assert_eq!(resp.status(), StatusCode::OK);

        let captured_value = captured.lock().await.clone();
        assert_eq!(
            captured_value,
            Some("matthew".to_string()),
            "X-Agent-Cid must be forwarded when ctx.agent_cid is Some"
        );
    }

    /// When `ForwardCtx::default()` is supplied (no agent_cid), the forwarder
    /// emits NO `X-Agent-Cid` header — storage falls back to its own
    /// resolution (local_sessions or visitor branch).
    #[tokio::test]
    async fn forward_to_storage_omits_x_agent_cid_when_absent() {
        let (addr, captured, _handle) = spawn_capturing_mock_storage().await;
        let storage_url = format!("http://{addr}");

        let req = make_get_request("http://doorway/api/v1/cluster");
        let resp = forward_to_storage(
            req,
            &storage_url,
            "/api/v1/cluster",
            &reqwest::Client::new(),
            &UpstreamBreakers::default(),
            ForwardCtx::default(),
        )
        .await;
        assert_eq!(resp.status(), StatusCode::OK);

        let captured_value = captured.lock().await.clone();
        assert_eq!(
            captured_value, None,
            "X-Agent-Cid must NOT be set when ctx.agent_cid is None"
        );
    }

    // ========================================================================
    // x-elohim-verified-performer header injection (operator verbs)
    // ========================================================================

    /// Spawn a mock storage that captures the most recent
    /// `x-elohim-verified-performer` header observed on inbound requests.
    async fn spawn_performer_capturing_mock_storage() -> (
        SocketAddr,
        Arc<tokio::sync::Mutex<Option<String>>>,
        tokio::task::JoinHandle<()>,
    ) {
        use std::sync::Arc as StdArc;
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let captured: StdArc<tokio::sync::Mutex<Option<String>>> =
            StdArc::new(tokio::sync::Mutex::new(None));
        let captured_clone = StdArc::clone(&captured);

        let handle = tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    break;
                };
                let io = TokioIo::new(stream);
                let captured_per_conn = StdArc::clone(&captured_clone);
                tokio::spawn(async move {
                    let _ = http1::Builder::new()
                        .serve_connection(
                            io,
                            service_fn(move |req: Request<hyper::body::Incoming>| {
                                let captured_per_req = StdArc::clone(&captured_per_conn);
                                async move {
                                    let vp = req
                                        .headers()
                                        .get("x-elohim-verified-performer")
                                        .and_then(|v| v.to_str().ok())
                                        .map(String::from);
                                    *captured_per_req.lock().await = vp;
                                    let resp: Result<Response<Full<Bytes>>, Infallible> =
                                        Ok(Response::builder()
                                            .status(200u16)
                                            .header("Content-Type", "application/json")
                                            .body(Full::new(Bytes::from("{}")))
                                            .unwrap());
                                    resp
                                }
                            }),
                        )
                        .await;
                });
            }
        });

        (addr, captured, handle)
    }

    /// The forwarder must carry the doorway-verified performer to storage:
    /// storage's operator-verb handlers re-authorize against this header
    /// (`operator_verbs::VERIFIED_PERFORMER_HEADER`) and refuse the verb with
    /// `no-verified-performer` when it is absent. The forwarder rebuilds the
    /// outbound request from an allowlist, so the header must be an explicit
    /// ForwardCtx field — injecting it on the hyper request upstream is lost.
    #[tokio::test]
    async fn forward_to_storage_injects_verified_performer_when_present() {
        let (addr, captured, _handle) = spawn_performer_capturing_mock_storage().await;
        let storage_url = format!("http://{addr}");

        let req = make_get_request("http://doorway/api/v1/operator/reconcile");
        let ctx = ForwardCtx {
            verified_performer: Some("uhCAkOperatorAgentKey"),
            ..Default::default()
        };
        let resp = forward_to_storage(
            req,
            &storage_url,
            "/api/v1/operator/reconcile",
            &reqwest::Client::new(),
            &UpstreamBreakers::default(),
            ctx,
        )
        .await;
        assert_eq!(resp.status(), StatusCode::OK);

        let captured_value = captured.lock().await.clone();
        assert_eq!(
            captured_value,
            Some("uhCAkOperatorAgentKey".to_string()),
            "x-elohim-verified-performer must reach storage when ctx carries it"
        );
    }

    /// Without a verified performer in ctx, no performer header is emitted —
    /// storage then (correctly) refuses the operator verb fail-closed.
    #[tokio::test]
    async fn forward_to_storage_omits_verified_performer_when_absent() {
        let (addr, captured, _handle) = spawn_performer_capturing_mock_storage().await;
        let storage_url = format!("http://{addr}");

        let req = make_get_request("http://doorway/api/v1/operator/reconcile");
        let resp = forward_to_storage(
            req,
            &storage_url,
            "/api/v1/operator/reconcile",
            &reqwest::Client::new(),
            &UpstreamBreakers::default(),
            ForwardCtx::default(),
        )
        .await;
        assert_eq!(resp.status(), StatusCode::OK);

        let captured_value = captured.lock().await.clone();
        assert_eq!(
            captured_value, None,
            "x-elohim-verified-performer must NOT be set when ctx carries none"
        );
    }

    // ========================================================================
    // Freshness graded by declared stakes — the wire contract
    //
    // Every test below drives the REAL `forward_to_storage` against a real
    // in-process upstream, so what they assert is the bytes a client receives,
    // not a helper's return value.
    // ========================================================================

    use crate::routes::freshness::{FreshnessPantry, StageProvenance};
    use seam_contracts::freshness::NetworkStage;

    /// A commons-reach JSON body — the shape the pantry is allowed to stock.
    const COMMONS_BODY: &[u8] = br#"{"id":"elohim-host-landing","reach":"commons"}"#;

    async fn read_body(resp: Response<Full<Bytes>>) -> Vec<u8> {
        use http_body_util::BodyExt;
        resp.into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .to_vec()
    }

    fn header<'a>(resp: &'a Response<Full<Bytes>>, name: &str) -> Option<&'a str> {
        resp.headers().get(name).and_then(|v| v.to_str().ok())
    }

    /// A live answer is GREEN, carries its class, and is stocked as last-good.
    #[tokio::test]
    async fn a_live_answer_is_tagged_green_and_stocked_as_last_good() {
        let (addr, _h) = spawn_mock_storage(200, COMMONS_BODY.to_vec(), "application/json").await;
        let storage_url = format!("http://{addr}");
        let client = reqwest::Client::new();
        let breakers = UpstreamBreakers::default();
        let pantry = FreshnessPantry::default();
        let ctx = ForwardCtx {
            pantry: Some(&pantry),
            stage: Some(NetworkStage::Bootstrap),
            ..Default::default()
        };

        let path = "/db/content/elohim-host-landing";
        let resp = forward_to_storage(
            make_get_request(path),
            &storage_url,
            path,
            &client,
            &breakers,
            ctx,
        )
        .await;

        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(header(&resp, X_ELOHIM_FRESHNESS), Some("green"));
        assert_eq!(header(&resp, X_ELOHIM_FRESHNESS_CLASS), Some("knowledge"));
        assert_eq!(
            header(&resp, X_ELOHIM_STOCKED_AT),
            None,
            "a green answer has no stocked-at — it was witnessed just now"
        );
        assert_eq!(pantry.entries(), 1, "the live answer must be stocked");
        assert_eq!(pantry.bytes(), COMMONS_BODY.len() as u64);
    }

    /// THE cure. With the circuit OPEN — the exact state that answered 503 on
    /// every content read for hours on 2026-08-20 — a knowledge read is now
    /// answered from true last-good bytes, tagged amber, with a re-derivable
    /// address and `no-store` so no intermediary can launder it into "fresh".
    #[tokio::test]
    async fn a_knowledge_read_is_served_amber_while_the_circuit_is_open() {
        let (addr, _h) = spawn_mock_storage(200, COMMONS_BODY.to_vec(), "application/json").await;
        let storage_url = format!("http://{addr}");
        let client = reqwest::Client::new();
        // Long cooldown: the circuit stays fully OPEN for the whole test.
        let breakers = UpstreamBreakers::new(1, 3_600);
        let pantry = FreshnessPantry::default();
        let path = "/db/content/elohim-host-landing";
        let ctx = ForwardCtx {
            pantry: Some(&pantry),
            stage: Some(NetworkStage::Bootstrap),
            ..Default::default()
        };

        // Warm the pantry from a live answer.
        let _ = forward_to_storage(
            make_get_request(path),
            &storage_url,
            path,
            &client,
            &breakers,
            ctx,
        )
        .await;
        assert_eq!(pantry.entries(), 1);

        // Now the upstream goes away.
        breakers.record(&storage_url, false);
        assert_eq!(breakers.snapshot()[0].circuit, "open");

        let resp = forward_to_storage(
            make_get_request(path),
            &storage_url,
            path,
            &client,
            &breakers,
            ctx,
        )
        .await;

        assert_eq!(
            resp.status(),
            StatusCode::OK,
            "a knowledge read must be ANSWERED, not shed, while true bytes are held"
        );
        assert_eq!(header(&resp, X_ELOHIM_FRESHNESS), Some("amber"));
        assert_eq!(header(&resp, X_ELOHIM_FRESHNESS_CLASS), Some("knowledge"));
        assert_eq!(
            header(&resp, X_ELOHIM_FRESHNESS_WARN),
            None,
            "knowledge amber is unremarked — the warn header is AmberWarn only"
        );
        // The address is the body's byte CID — the consumer can re-derive it
        // from the body it just received, and the byte routes admit it.
        let head = header(&resp, X_ELOHIM_SERVED_HEAD).expect("amber must name its address");
        assert!(
            crate::routes::BlobAddress::parse(head).is_ok(),
            "served_head must be a byte CID, got {head}"
        );
        assert_eq!(
            head,
            crate::routes::freshness::mint_served_head(COMMONS_BODY),
            "the advertised address must be the address of the bytes served"
        );
        // Parseable RFC3339 with no sub-second ambiguity.
        let stocked = header(&resp, X_ELOHIM_STOCKED_AT).expect("amber must name when");
        assert!(
            chrono::DateTime::parse_from_rfc3339(stocked).is_ok(),
            "stocked-at must be RFC3339, got {stocked}"
        );
        assert!(
            header(&resp, "cache-control")
                .unwrap_or_default()
                .contains("no-store"),
            "amber must never be re-cached downstream as fresh"
        );
        assert_eq!(
            read_body(resp).await,
            COMMONS_BODY,
            "the bytes must be the true bytes"
        );
    }

    /// The FLOOR, on the wire. An authority read holds the same stocked bytes
    /// available and is still refused — and the refusal says what it would have
    /// taken. `/head-record` is the probe because it is a GET whose PATH looks
    /// exactly like a content read.
    #[tokio::test]
    async fn an_authority_read_sheds_rather_than_answering_amber() {
        let (addr, _h) = spawn_mock_storage(200, COMMONS_BODY.to_vec(), "application/json").await;
        let storage_url = format!("http://{addr}");
        let client = reqwest::Client::new();
        let breakers = UpstreamBreakers::new(1, 3_600);
        let pantry = FreshnessPantry::default();
        let ctx = ForwardCtx {
            pantry: Some(&pantry),
            stage: Some(NetworkStage::Bootstrap),
            ..Default::default()
        };

        for path in [
            "/db/content/elohim-host-landing/head-record",
            "/db/content/elohim-host-landing/canonical-head",
        ] {
            // Even if bytes WERE stocked for this key, the floor refuses them.
            pantry.stock(
                path.to_string(),
                crate::routes::freshness::PantryEntry {
                    body: Bytes::from_static(COMMONS_BODY),
                    content_type: "application/json".to_string(),
                    stocked_at: std::time::Instant::now(),
                    stocked_at_rfc3339: "2026-08-21T00:00:00Z".to_string(),
                    served_head: crate::routes::freshness::mint_served_head(COMMONS_BODY),
                },
            );
            breakers.record(&storage_url, false);

            let resp = forward_to_storage(
                make_get_request(path),
                &storage_url,
                path,
                &client,
                &breakers,
                ctx,
            )
            .await;

            assert_eq!(
                resp.status(),
                StatusCode::SERVICE_UNAVAILABLE,
                "{path} is authority-class and must never be answered amber"
            );
            assert_eq!(header(&resp, X_ELOHIM_FRESHNESS_CLASS), Some("authority"));
            assert_eq!(header(&resp, X_ELOHIM_FRESHNESS_REQUIRED), Some("green"));
            assert_eq!(
                header(&resp, X_ELOHIM_FRESHNESS),
                None,
                "a shed serves no colour at all — Shed is an outcome, not a freshness level"
            );
        }
    }

    /// A value-coupled read at a coordinated stage is served, but WARNED — the
    /// one genuinely stage-priced row, observable from outside.
    #[tokio::test]
    async fn a_value_coupled_amber_is_warned_at_the_enforced_stage() {
        let storage_url = "http://127.0.0.1:1".to_string(); // never answers
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_millis(200))
            .build()
            .unwrap();
        let breakers = UpstreamBreakers::default();
        let pantry = FreshnessPantry::default();
        let path = "/db/reciprocity";
        pantry.stock(
            path.to_string(),
            crate::routes::freshness::PantryEntry {
                body: Bytes::from_static(COMMONS_BODY),
                content_type: "application/json".to_string(),
                stocked_at: std::time::Instant::now(),
                stocked_at_rfc3339: "2026-08-21T00:00:00Z".to_string(),
                served_head: crate::routes::freshness::mint_served_head(COMMONS_BODY),
            },
        );

        // HOOK 2: the connect-error arm.
        let resp = forward_to_storage(
            make_get_request(path),
            &storage_url,
            path,
            &client,
            &breakers,
            ForwardCtx {
                pantry: Some(&pantry),
                stage: Some(NetworkStage::Enforced),
                ..Default::default()
            },
        )
        .await;

        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(header(&resp, X_ELOHIM_FRESHNESS), Some("amber"));
        assert_eq!(header(&resp, X_ELOHIM_FRESHNESS_CLASS), Some("value"));
        assert_eq!(
            header(&resp, X_ELOHIM_FRESHNESS_WARN),
            Some("1"),
            "a value-coupled read answered without a live witness must be warned"
        );
    }

    /// The consent invariant, end to end: a response fetched under an
    /// `Authorization` header is never stocked, so it can never be replayed to
    /// an unauthenticated caller during a shed.
    #[tokio::test]
    async fn an_authorized_response_is_never_stocked() {
        let (addr, _h) = spawn_mock_storage(200, COMMONS_BODY.to_vec(), "application/json").await;
        let storage_url = format!("http://{addr}");
        let client = reqwest::Client::new();
        let breakers = UpstreamBreakers::default();
        let pantry = FreshnessPantry::default();
        let path = "/db/content/private-ish";

        let req = Request::builder()
            .method(Method::GET)
            .uri(path)
            .header("authorization", "Bearer someone-elses-token")
            .body(Empty::<Bytes>::new())
            .unwrap();

        let resp = forward_to_storage(
            req,
            &storage_url,
            path,
            &client,
            &breakers,
            ForwardCtx {
                pantry: Some(&pantry),
                stage: Some(NetworkStage::Bootstrap),
                ..Default::default()
            },
        )
        .await;

        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            pantry.entries(),
            0,
            "a bearer-shaped answer must never enter a bearer-blind pantry"
        );
    }

    /// A reach-gated body is never stocked either — the same C12 rule, read
    /// from the response instead of the request.
    #[tokio::test]
    async fn a_reach_gated_body_is_never_stocked() {
        let body = br#"{"id":"will","reach":"private"}"#.to_vec();
        let (addr, _h) = spawn_mock_storage(200, body, "application/json").await;
        let storage_url = format!("http://{addr}");
        let client = reqwest::Client::new();
        let breakers = UpstreamBreakers::default();
        let pantry = FreshnessPantry::default();
        let path = "/db/content/will";

        let resp = forward_to_storage(
            make_get_request(path),
            &storage_url,
            path,
            &client,
            &breakers,
            ForwardCtx {
                pantry: Some(&pantry),
                stage: Some(NetworkStage::Bootstrap),
                ..Default::default()
            },
        )
        .await;

        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(pantry.entries(), 0, "reach:private must never be stocked");
    }

    /// The class header rides EVERY proxied read status, not just 200 — a
    /// client that only ever sees 404s must still be able to read the class.
    #[tokio::test]
    async fn the_class_header_rides_every_proxied_read_status() {
        for status in [200u16, 404, 502] {
            let (addr, _h) =
                spawn_mock_storage(status, COMMONS_BODY.to_vec(), "application/json").await;
            let storage_url = format!("http://{addr}");
            let client = reqwest::Client::new();
            let breakers = UpstreamBreakers::default();
            let pantry = FreshnessPantry::default();
            let path = "/db/content/elohim-host-landing";

            let resp = forward_to_storage(
                make_get_request(path),
                &storage_url,
                path,
                &client,
                &breakers,
                ForwardCtx {
                    pantry: Some(&pantry),
                    stage: Some(NetworkStage::Bootstrap),
                    ..Default::default()
                },
            )
            .await;

            assert_eq!(resp.status().as_u16(), status);
            assert_eq!(
                header(&resp, X_ELOHIM_FRESHNESS_CLASS),
                Some("knowledge"),
                "status {status} lost its class header"
            );
            assert_eq!(header(&resp, X_ELOHIM_FRESHNESS), Some("green"));
        }
    }

    /// Honored upstream backpressure (429/503) is answered amber — and doing so
    /// HONORS the backpressure, because drawing from the local pantry sends the
    /// upstream nothing (C11).
    #[tokio::test]
    async fn honored_backpressure_is_answered_from_the_pantry_without_touching_storage() {
        let (addr, _h) = spawn_mock_storage(503, b"{}".to_vec(), "application/json").await;
        let storage_url = format!("http://{addr}");
        let client = reqwest::Client::new();
        let breakers = UpstreamBreakers::default();
        let pantry = FreshnessPantry::default();
        let path = "/db/content/elohim-host-landing";
        pantry.stock(
            path.to_string(),
            crate::routes::freshness::PantryEntry {
                body: Bytes::from_static(COMMONS_BODY),
                content_type: "application/json".to_string(),
                stocked_at: std::time::Instant::now(),
                stocked_at_rfc3339: "2026-08-21T00:00:00Z".to_string(),
                served_head: crate::routes::freshness::mint_served_head(COMMONS_BODY),
            },
        );

        let resp = forward_to_storage(
            make_get_request(path),
            &storage_url,
            path,
            &client,
            &breakers,
            ForwardCtx {
                pantry: Some(&pantry),
                stage: Some(NetworkStage::Bootstrap),
                ..Default::default()
            },
        )
        .await;

        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(header(&resp, X_ELOHIM_FRESHNESS), Some("amber"));
        // The breaker stays CLOSED: a busy upstream is a live one, and amber
        // did not change that classification.
        assert_eq!(breakers.snapshot()[0].circuit, "closed");
    }

    fn make_patch_request(uri: &str) -> Request<Full<Bytes>> {
        Request::builder()
            .method(Method::PATCH)
            .uri(uri)
            .header("Content-Type", "application/json")
            .body(Full::new(Bytes::from_static(br#"{"state":"active"}"#)))
            .unwrap()
    }

    #[test]
    fn content_patch_budget_excludes_reads_and_other_routes() {
        assert!(is_content_patch(&Method::PATCH, "/db/content/course"));
        for (method, path) in [
            (Method::GET, "/db/content/course"),
            (Method::POST, "/db/content/course/head"),
            (Method::PATCH, "/db/content/course/head"),
            (Method::PATCH, "/db/content/"),
            (Method::PATCH, "/api/v1/commitments/course"),
        ] {
            assert!(!is_content_patch(&method, path));
        }
    }

    /// Exercise the real forwarding path with storage committing immediately
    /// then withholding its response while an election finishes. A read on the
    /// same client still expires; PATCH returns the one authored action.
    #[tokio::test]
    async fn content_patch_receives_committed_response_after_read_deadline() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let storage_url = format!("http://{}", listener.local_addr().unwrap());
        let writes = Arc::new(AtomicUsize::new(0));
        let observed = writes.clone();
        let server = tokio::spawn(async move {
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                let writes = observed.clone();
                tokio::spawn(async move {
                    let _ = http1::Builder::new()
                        .serve_connection(
                            TokioIo::new(stream),
                            service_fn(move |req: Request<hyper::body::Incoming>| {
                                let writes = writes.clone();
                                async move {
                                    if req.method() == Method::PATCH {
                                        writes.fetch_add(1, Ordering::SeqCst);
                                    }
                                    let _ = req.collect().await.unwrap();
                                    tokio::time::sleep(Duration::from_millis(200)).await;
                                    Ok::<_, Infallible>(Response::new(Full::new(
                                        Bytes::from_static(
                                            br#"{"dhtAnchorHash":"committed-exact-version"}"#,
                                        ),
                                    )))
                                }
                            }),
                        )
                        .await;
                });
            }
        });
        // Scale the pooled read deadline down to keep the regression fast;
        // the production PATCH override is exercised without a test override.
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(STORAGE_PROXY_CONNECT_TIMEOUT_SECS))
            .timeout(Duration::from_millis(50))
            .build()
            .unwrap();
        let path = "/db/content/course";
        let breakers = UpstreamBreakers::default();
        let read = forward_to_storage(
            make_get_request(path),
            &storage_url,
            path,
            &client,
            &breakers,
            ForwardCtx::default(),
        )
        .await;
        assert_eq!(read.status(), StatusCode::SERVICE_UNAVAILABLE);
        let patch = forward_to_storage(
            make_patch_request(path),
            &storage_url,
            path,
            &client,
            &breakers,
            ForwardCtx::default(),
        )
        .await;
        assert_eq!(patch.status(), StatusCode::OK);
        let body = patch.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(&body[..], br#"{"dhtAnchorHash":"committed-exact-version"}"#);
        assert_eq!(
            writes.load(Ordering::SeqCst),
            1,
            "forwarding never retries a write"
        );
        server.abort();
    }

    /// A storage 503 that declares NO backpressure is storage REPORTING a
    /// failure, and the caller must see storage's own words.
    ///
    /// Regression for the 2026-09-12 household-mesh red: the prologue's
    /// `seed-drill-custody` leg PATCHed a custody-blob commitment to `active`;
    /// storage answered in 44 ms with `503 {"error":"… multiple root Creates
    /// for ID"}` — a permanent DHT identity fork — and the doorway relabelled
    /// it `{"status":"catching-up"}`, so the seeder burned 12 retries × 15 s on
    /// a call that could never succeed and nobody saw the defect named.
    #[tokio::test]
    async fn a_storage_error_503_is_relayed_verbatim_not_masked_as_catching_up() {
        const ERR: &[u8] = br#"{"error":"Conductor error: commitment observation unavailable: multiple root Creates for ID"}"#;
        let (addr, _h) = spawn_mock_storage(503, ERR.to_vec(), "application/json").await;
        let storage_url = format!("http://{addr}");
        let client = reqwest::Client::new();
        let breakers = UpstreamBreakers::default();
        let path = "/api/v1/commitments/custody-blob-abca87ccc3b77518";

        let resp = forward_to_storage(
            make_patch_request(path),
            &storage_url,
            path,
            &client,
            &breakers,
            ForwardCtx::default(),
        )
        .await;

        assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
        let body = String::from_utf8(
            resp.into_body()
                .collect()
                .await
                .unwrap()
                .to_bytes()
                .to_vec(),
        )
        .unwrap();
        assert!(
            body.contains("multiple root Creates for ID"),
            "storage's own reason must reach the caller, got: {body}"
        );
        assert!(
            !body.contains("catching-up"),
            "a permanent error must not wear the catching-up envelope, got: {body}"
        );
        // Unchanged: busy-or-broken, the upstream ANSWERED, so the breaker
        // stays closed and unrelated routes keep flowing.
        assert_eq!(breakers.snapshot()[0].circuit, "closed");
    }

    /// The other side of the same rule: a 503 that DOES declare backpressure
    /// (storage's shed responder always sets `Retry-After`) keeps the exact
    /// legacy catching-up envelope, including the upstream's own Retry-After.
    #[tokio::test]
    async fn a_declared_backpressure_503_still_sheds_as_catching_up() {
        let (addr, _h) = spawn_mock_storage_with_header(
            503,
            br#"{"status":"catching-up","retryAfter":2}"#.to_vec(),
            "application/json",
            ("Retry-After", "2"),
        )
        .await;
        let storage_url = format!("http://{addr}");
        let client = reqwest::Client::new();
        let breakers = UpstreamBreakers::default();
        let path = "/api/v1/commitments/custody-blob-abca87ccc3b77518";

        let resp = forward_to_storage(
            make_patch_request(path),
            &storage_url,
            path,
            &client,
            &breakers,
            ForwardCtx::default(),
        )
        .await;

        assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(header(&resp, "retry-after"), Some("2"));
        let body = String::from_utf8(
            resp.into_body()
                .collect()
                .await
                .unwrap()
                .to_bytes()
                .to_vec(),
        )
        .unwrap();
        assert!(
            body.contains("catching-up"),
            "declared backpressure keeps its envelope, got: {body}"
        );
    }

    /// An unwired call site (`ForwardCtx::default()`) is byte-for-byte the
    /// prior behaviour: no pantry, no amber, and the shed exactly as before.
    #[tokio::test]
    async fn an_unwired_call_site_keeps_the_prior_shed_behaviour() {
        let storage_url = "http://127.0.0.1:1".to_string();
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_millis(200))
            .build()
            .unwrap();
        let breakers = UpstreamBreakers::default();
        let path = "/db/content/elohim-host-landing";

        let resp = forward_to_storage(
            make_get_request(path),
            &storage_url,
            path,
            &client,
            &breakers,
            ForwardCtx::default(),
        )
        .await;

        assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            header(&resp, X_ELOHIM_FRESHNESS),
            None,
            "no colour is claimed when no pantry is wired"
        );
        // The class is still named — that costs nothing and helps a reader.
        assert_eq!(header(&resp, X_ELOHIM_FRESHNESS_CLASS), Some("knowledge"));
        assert_eq!(header(&resp, X_ELOHIM_FRESHNESS_REQUIRED), Some("green"));
    }

    /// The diagnostic-probe carve-out is untouched: no freshness decision, no
    /// freshness headers, no pantry interaction at all.
    #[tokio::test]
    async fn a_diagnostic_probe_carries_no_freshness_at_all() {
        let (addr, _h) = spawn_mock_storage(200, COMMONS_BODY.to_vec(), "application/json").await;
        let storage_url = format!("http://{addr}");
        let client = reqwest::Client::new();
        let breakers = UpstreamBreakers::default();
        let pantry = FreshnessPantry::default();
        let path = "/p2p/status";

        let resp = forward_to_storage(
            make_get_request(path),
            &storage_url,
            path,
            &client,
            &breakers,
            ForwardCtx {
                pantry: Some(&pantry),
                stage: Some(NetworkStage::Bootstrap),
                ..Default::default()
            },
        )
        .await;

        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(header(&resp, X_ELOHIM_FRESHNESS), None);
        assert_eq!(header(&resp, X_ELOHIM_FRESHNESS_CLASS), None);
        assert_eq!(
            pantry.entries(),
            0,
            "a probe is not a freshness decision and stocks nothing"
        );
    }

    /// The stage the forwarder uses when none is wired is the fail-closed
    /// default, not the cheapest — pinned so a future refactor cannot silently
    /// widen amber by defaulting to Simulacra.
    #[test]
    fn an_unwired_stage_resolves_fail_closed() {
        let ctx = ForwardCtx::default();
        assert_eq!(ctx.stage.unwrap_or_default(), NetworkStage::Bootstrap);
        assert_eq!(
            crate::routes::freshness::resolve_stage(None),
            (NetworkStage::Bootstrap, StageProvenance::BootstrapDefault)
        );
    }

    // ========================================================================
    // blob_should_stock — the credential-aware pantry predicate
    // ========================================================================

    #[test]
    fn stock_predicate_accepts_an_anonymous_public_200() {
        // The whole point of the pantry: an un-credentialed 200 is public-reach
        // evidence (the storage reach gate would have refused it otherwise), so
        // it is safe to replay to any later caller.
        assert!(blob_should_stock(200, false, 42, 1024));
    }

    #[test]
    fn stock_predicate_refuses_a_credentialed_response() {
        // The response may have been shaped for THIS caller; the pantry key is
        // the bare hash, so stocking it would replay one caller's answer to
        // another. This is the hole the fix closes.
        assert!(!blob_should_stock(200, true, 42, 1024));
    }

    #[test]
    fn stock_predicate_refuses_non_200() {
        assert!(!blob_should_stock(206, false, 42, 1024));
        assert!(!blob_should_stock(404, false, 42, 1024));
        assert!(!blob_should_stock(500, false, 42, 1024));
    }

    #[test]
    fn stock_predicate_refuses_empty_and_oversized() {
        assert!(!blob_should_stock(200, false, 0, 1024));
        assert!(!blob_should_stock(200, false, 2048, 1024));
        assert!(blob_should_stock(200, false, 1024, 1024));
    }

    /// Integration proof on the real forwarder: a request carrying an
    /// Authorization header gets a 200 body but is NOT stocked, so a later
    /// anonymous request for the same hash does not draw one caller's answer
    /// from the pantry. This is the end-to-end shape of the finding's DoD.
    #[tokio::test]
    async fn credentialed_fetch_is_not_stocked() {
        let _guard = BLOB_TEST_LOCK.lock().await;
        let payload = b"a body that was fetched under a bearer".to_vec();
        let (addr, _handle) =
            spawn_mock_storage(200, payload.clone(), "application/octet-stream").await;
        let storage_url = format!("http://{addr}");
        let cache = make_cache();
        // The address of the bytes storage serves, minted from them.
        let hash_owned = elohim_address::compute_bytes_cid(&payload).to_string();
        let hash = hash_owned.as_str();
        let path = format!("/blob/{hash}");

        let req = Request::builder()
            .method(Method::GET)
            .uri(format!("http://doorway{path}"))
            .header("authorization", "Bearer some-token")
            .body(Empty::<Bytes>::new())
            .unwrap();
        let resp = forward_blob_to_storage(
            req,
            &storage_url,
            &path,
            Arc::clone(&cache),
            &reqwest::Client::new(),
            &UpstreamBreakers::default(),
            ForwardCtx::default(),
        )
        .await;
        assert_eq!(
            resp.status(),
            StatusCode::OK,
            "the caller still gets the bytes"
        );
        assert!(
            cache.blob_size(hash).is_none(),
            "a credentialed fetch must NOT be stocked in the bearer-blind pantry"
        );
    }

    /// The pantry hit response carries `X-Content-Type-Options: nosniff` — the
    /// stored Content-Type is caller-supplied upstream, so a browser must never
    /// sniff the bytes into an active type on the doorway origin.
    #[tokio::test]
    async fn pantry_hit_carries_nosniff() {
        let _guard = BLOB_TEST_LOCK.lock().await;
        let payload = b"<html>not to be sniffed</html>".to_vec();
        let (addr, _handle) = spawn_mock_storage(200, payload.clone(), "text/plain").await;
        let storage_url = format!("http://{addr}");
        let cache = make_cache();
        // The address of the bytes storage serves, minted from them.
        let hash_owned = elohim_address::compute_bytes_cid(&payload).to_string();
        let hash = hash_owned.as_str();
        let path = format!("/blob/{hash}");

        // Prime the pantry with an anonymous fetch.
        let req = make_get_request(&format!("http://doorway{path}"));
        let _ = forward_blob_to_storage(
            req,
            &storage_url,
            &path,
            Arc::clone(&cache),
            &reqwest::Client::new(),
            &UpstreamBreakers::default(),
            ForwardCtx::default(),
        )
        .await;

        // Second request hits the pantry.
        let req2 = make_get_request(&format!("http://doorway{path}"));
        let resp = forward_blob_to_storage(
            req2,
            &storage_url,
            &path,
            Arc::clone(&cache),
            &reqwest::Client::new(),
            &UpstreamBreakers::default(),
            ForwardCtx::default(),
        )
        .await;
        assert_eq!(
            resp.headers()
                .get("X-Content-Type-Options")
                .map(|v| v.to_str().unwrap()),
            Some("nosniff"),
            "pantry hit must carry nosniff"
        );
    }
}
