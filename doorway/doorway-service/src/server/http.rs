//! HTTP server implementation
//!
//! Pattern adapted from holo-host/rust/holo-gateway/src/lib.rs
//! Uses hyper http1 with TokioIo for async handling.

use bytes::Bytes;
use http_body_util::{BodyExt, Either, Full, Limited};
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::net::TcpListener;
use tracing::{debug, error, info, warn};

use crate::auth::{extract_token_from_header, JwtValidator};
use crate::bootstrap::{self, BootstrapStore};
use crate::cache::{
    self, spawn_tiered_cleanup_task, AppFileCacheService, CacheConfig, CacheRuleStore,
    ContentCache, DeliveryRelay, DoorwayResolver, TieredBlobCache, TieredCacheConfig,
};
use crate::conductor::{ConductorRegistry, ConductorRouter};
use crate::config::{Args, OpGateMode};
use crate::db::MongoClient;
use crate::nats::{HostRouter, NatsClient};
use crate::orchestrator::OrchestratorState;
use crate::projection::{ProjectionConfig, ProjectionStore};
use crate::render::warm_shell::ShellProvenance;
use crate::routes;
use crate::server::websocket;
use crate::services::caller_statement::{self, states_caller, Caller, Voucher};
use crate::services::{
    spawn_health_probe_task, standing_from_request, CustodianService, CustodianServiceConfig,
    RequesterStanding, RouteRegistry, VerificationService, VerifyBlobRequest,
};
use crate::signal::{self, SignalStore, DEFAULT_MAX_CLIENTS};
use crate::signing::{SigningConfig, SigningService};
use crate::types::DoorwayError;
use crate::worker::{WorkerPool, ZomeCallConfig};

type BoxBody = http_body_util::combinators::BoxBody<Bytes, hyper::Error>;

/// Outcome of dispatching an unmatched request through the route registry.
///
/// Computed by `classify_dispatch` — separates the routing decision from the
/// handler invocation so the decision logic can be unit-tested without spinning
/// up an HTTP server or a real storage proxy.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Disposition {
    /// Registry matched a `StorageProxy` route — caller forwards to `endpoint`.
    StorageProxy { endpoint: String },
    /// Registry matched a `StorageProxy` route that carries a render spec
    /// (manifest `render` field set). Caller dispatches through the in-process
    /// Renderer; falls back to `StorageProxy` if the renderer is absent.
    SsrRoute { spec: String, endpoint: String },
    /// Registry matched but the target type is not yet handled by dispatch
    /// (BlobProxy, StreamProxy, ZomeCall, AgentProxy). Caller returns 404.
    RegistryUnhandled,
    /// No registry match and no SPA fallback applies — caller returns 404.
    NotFound,
}

/// How a request's METHOD is served — decided ONCE, at the single entry
/// (`handle_request_under_names`), before any dispatch site reads a method.
///
/// The defect this exists to make unrepeatable: the EPR-router block, the
/// name-standing and relay paths, the exact-commitment relay and roughly a
/// hundred explicit match arms each guarded READ serving on
/// `method == Method::GET`, so a `HEAD /` fell past every one of them into the
/// registry, matched nothing, and answered 404 while `GET /` answered 200. Any
/// probe that used HEAD read the landing as missing. Patching `|| HEAD` into
/// each guard is how that class recurs, so instead a HEAD is turned into a GET
/// for dispatch (RFC 9110 §9.3.2: the same status and header fields as GET,
/// no content) and its body is stripped at the one exit
/// ([`MethodClass::finish`]). Every GET guard, present and future, therefore
/// serves HEAD identically without knowing HEAD exists.
///
/// The only HEADs dispatched as HEAD are the ones the doorway answers with a
/// HEAD-specific handler — see [`native_head`], which is also the guard on
/// each of those arms, so the exception list and the arms cannot drift apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MethodClass {
    /// GET, or a HEAD served exactly as a GET (`head: true`) whose body is
    /// stripped at the exit.
    Read { head: bool },
    /// A HEAD with its own doorway handler (an existence/capability probe),
    /// dispatched as HEAD. Draws from the read admission pool.
    NativeHead(NativeHead),
    /// POST / PUT / PATCH / DELETE. Never served as a read: nothing here can
    /// route a write into a read-only serving site (the OP-GATE invariant on
    /// `serve_ssr_route` depends on that).
    Write,
    /// OPTIONS, CONNECT, TRACE and extension methods — dispatched unchanged.
    Other,
}

/// HEAD routes the doorway answers with a HEAD-specific handler. These are
/// the only HEADs NOT served as a GET; each main-match `(Method::HEAD, …)` arm
/// guards on [`native_head`] returning its variant (pinned by
/// `every_head_arm_is_a_declared_native_head`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NativeHead {
    /// `HEAD /admin/seed/blob/{cid}` — does the projection cache hold it?
    SeedBlobExists,
    /// `HEAD /apps/{app_id}/_capability` — delivery capability probe.
    AppCapability,
}

/// Which native HEAD handler, if any, owns `path`. Pure.
fn native_head(path: &str) -> Option<NativeHead> {
    if path.starts_with("/admin/seed/blob/") {
        Some(NativeHead::SeedBlobExists)
    } else if path.starts_with("/apps/") && path.ends_with("/_capability") {
        Some(NativeHead::AppCapability)
    } else {
        None
    }
}

impl MethodClass {
    /// Classify an inbound method for `path`. Pure.
    fn of(method: &Method, path: &str) -> Self {
        match *method {
            Method::GET => MethodClass::Read { head: false },
            Method::HEAD => match native_head(path) {
                Some(native) => MethodClass::NativeHead(native),
                None => MethodClass::Read { head: true },
            },
            Method::POST | Method::PUT | Method::PATCH | Method::DELETE => MethodClass::Write,
            _ => MethodClass::Other,
        }
    }

    /// True for the read-serving class: GET, and every HEAD served as a GET.
    /// This — never `method == Method::GET` — is what a READ-serving guard
    /// (projection, relay, name standing) asks.
    fn is_read(self) -> bool {
        matches!(self, MethodClass::Read { .. })
    }

    /// True for every safe method that draws from the read admission pool.
    fn admits_as_read(self) -> bool {
        matches!(self, MethodClass::Read { .. } | MethodClass::NativeHead(_))
    }

    /// True when the inbound request was a HEAD (served as GET or natively).
    fn inbound_head(self) -> bool {
        matches!(
            self,
            MethodClass::Read { head: true } | MethodClass::NativeHead(_)
        )
    }

    /// Classify `req` and rewrite it for dispatch: a HEAD served as a GET
    /// becomes a GET, and — because HEAD can never switch protocols — any
    /// `Upgrade` header it carried is dropped, so it is served as the plain
    /// GET it stands for rather than as a websocket handshake. Every other
    /// request is returned untouched.
    fn admit<B>(mut req: Request<B>) -> (Request<B>, Self) {
        let class = MethodClass::of(req.method(), req.uri().path());
        if class == (MethodClass::Read { head: true }) {
            *req.method_mut() = Method::GET;
            req.headers_mut().remove(hyper::header::UPGRADE);
        }
        (req, class)
    }

    /// The ONE place a HEAD's body is removed. Status and every header —
    /// content-type, `X-Content-Address`, an explicit `content-length` the GET
    /// path set — are the GET's, untouched. An unset `content-length` stays
    /// unset (hyper adds none for an empty HEAD body). Anything not a HEAD
    /// passes through unchanged.
    fn finish(self, response: Response<BoxBody>) -> Response<BoxBody> {
        if !self.inbound_head() {
            return response;
        }
        let (parts, _discarded_get_body) = response.into_parts();
        Response::from_parts(
            parts,
            http_body_util::Empty::<Bytes>::new()
                .map_err(|never| match never {})
                .boxed(),
        )
    }
}

#[cfg(test)]
mod method_class_tests {
    //! `MethodClass` is the one place a request's method is turned into a
    //! dispatch decision. These pin its contract; the wire-level parity table
    //! lives in `root_projection_shadow_regression_tests`
    //! (`head_answers_with_the_get_status_and_headers_on_every_read_route_family`).
    use super::*;

    #[test]
    fn a_head_is_a_read_served_as_get_except_the_declared_native_heads() {
        for (method, path, expected) in [
            (Method::GET, "/", MethodClass::Read { head: false }),
            (Method::HEAD, "/", MethodClass::Read { head: true }),
            (Method::HEAD, "/lamad/", MethodClass::Read { head: true }),
            (Method::HEAD, "/db/humans", MethodClass::Read { head: true }),
            (Method::HEAD, "/health", MethodClass::Read { head: true }),
            (
                Method::HEAD,
                "/admin/seed/blob/bafkr4ic4zyhz6nttt7mnjh6wzd6ufhj44hviewaw7kmm7fijkja2e3vyei",
                MethodClass::NativeHead(NativeHead::SeedBlobExists),
            ),
            (
                Method::HEAD,
                "/apps/some-app/_capability",
                MethodClass::NativeHead(NativeHead::AppCapability),
            ),
            // The GET of a native-HEAD path is an ordinary read.
            (
                Method::GET,
                "/apps/some-app/_capability",
                MethodClass::Read { head: false },
            ),
            (Method::POST, "/db/content", MethodClass::Write),
            (Method::PUT, "/admin/seed/blob", MethodClass::Write),
            (Method::PATCH, "/db/content/x", MethodClass::Write),
            (Method::DELETE, "/admin/hosted-users/x", MethodClass::Write),
            (Method::OPTIONS, "/", MethodClass::Other),
        ] {
            assert_eq!(MethodClass::of(&method, path), expected, "{method} {path}");
        }
    }

    /// OP-GATE invariant, at the classification: no write method is ever a
    /// read, so no write can enter a read-only serving site (the EPR-router
    /// block, and through it the un-gated SSR fallback).
    #[test]
    fn no_write_method_classifies_as_a_read() {
        for method in [Method::POST, Method::PUT, Method::PATCH, Method::DELETE] {
            for path in ["/", "/db/content", "/db/content/bulk", "/lamad/x"] {
                let class = MethodClass::of(&method, path);
                assert!(
                    !class.is_read(),
                    "{method} {path} must never serve as a read"
                );
                assert!(
                    !class.admits_as_read(),
                    "{method} {path} draws the write pool"
                );
                assert!(!class.inbound_head(), "{method} {path} keeps its body");
            }
        }
    }

    #[test]
    fn admit_dispatches_a_head_as_get_and_never_as_an_upgrade() {
        let req = Request::builder()
            .method(Method::HEAD)
            .uri("/debug/stream")
            .header(hyper::header::CONNECTION, "upgrade")
            .header(hyper::header::UPGRADE, "websocket")
            .header("sec-websocket-version", "13")
            .header("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ==")
            .body(())
            .unwrap();
        assert!(hyper_tungstenite::is_upgrade_request(&req));
        let (req, class) = MethodClass::admit(req);
        assert_eq!(class, MethodClass::Read { head: true });
        assert_eq!(
            req.method(),
            Method::GET,
            "dispatched as the GET it stands for"
        );
        assert!(
            !hyper_tungstenite::is_upgrade_request(&req),
            "a HEAD can never switch protocols, so it is served as the plain GET"
        );

        let native = Request::builder()
            .method(Method::HEAD)
            .uri("/apps/some-app/_capability")
            .body(())
            .unwrap();
        let (native, class) = MethodClass::admit(native);
        assert_eq!(class, MethodClass::NativeHead(NativeHead::AppCapability));
        assert_eq!(
            native.method(),
            Method::HEAD,
            "a native HEAD keeps its own arm"
        );

        let write = Request::builder()
            .method(Method::POST)
            .uri("/db/content")
            .body(())
            .unwrap();
        let (write, class) = MethodClass::admit(write);
        assert_eq!(class, MethodClass::Write);
        assert_eq!(write.method(), Method::POST, "a write is never rewritten");
    }

    /// The explicit strip: status and headers are the GET's, the body is
    /// gone, and an explicit content-length the GET set stays as GET set it.
    #[tokio::test]
    async fn finish_strips_only_a_heads_body_and_keeps_the_gets_status_and_headers() {
        let get_response = || {
            to_boxed(
                Response::builder()
                    .status(StatusCode::OK)
                    .header("content-type", "application/octet-stream")
                    .header(crate::routes::CONTENT_ADDRESS_HEADER, "bafkr4iexample")
                    .header("content-length", "5")
                    .body(Full::new(Bytes::from_static(b"bytes")))
                    .unwrap(),
            )
        };

        let head = MethodClass::Read { head: true }.finish(get_response());
        assert_eq!(head.status(), StatusCode::OK);
        assert_eq!(head.headers()["content-type"], "application/octet-stream");
        assert_eq!(
            head.headers()[crate::routes::CONTENT_ADDRESS_HEADER],
            "bafkr4iexample"
        );
        assert_eq!(
            head.headers()["content-length"],
            "5",
            "the GET's length stands"
        );
        let body = head.into_body().collect().await.unwrap().to_bytes();
        assert!(body.is_empty(), "a HEAD carries no content: {body:?}");

        let native = MethodClass::NativeHead(NativeHead::SeedBlobExists).finish(get_response());
        assert!(native
            .into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .is_empty());

        for class in [
            MethodClass::Read { head: false },
            MethodClass::Write,
            MethodClass::Other,
        ] {
            let kept = class.finish(get_response());
            let body = kept.into_body().collect().await.unwrap().to_bytes();
            assert_eq!(&body[..], b"bytes", "{class:?} keeps its body");
        }
    }

    /// Tripwire for the drift `native_head` exists to prevent: a new
    /// `(Method::HEAD, …)` arm whose guard does not consult `native_head`
    /// would be DEAD (`MethodClass::admit` dispatches every other HEAD as a
    /// GET), and the compiler cannot see a dead guarded arm. So read the
    /// dispatch source and require every HEAD arm to name its `NativeHead`.
    #[test]
    fn every_head_arm_is_a_declared_native_head() {
        let source = include_str!("http.rs");
        let head_arms: Vec<&str> = source
            .lines()
            .map(str::trim_start)
            .filter(|line| line.starts_with("(Method::HEAD,") && line.contains("=>"))
            .collect();
        assert!(
            head_arms.len() >= 2,
            "expected the native HEAD arms in the dispatch match: {head_arms:?}"
        );
        for arm in &head_arms {
            assert!(
                arm.contains("native_head(") && arm.contains("NativeHead::"),
                "a HEAD arm must guard on `native_head(p) == Some(NativeHead::…)`, or \
                 MethodClass dispatches its HEADs as GETs and the arm never fires: {arm}"
            );
        }
        for variant in ["NativeHead::SeedBlobExists", "NativeHead::AppCapability"] {
            assert!(
                head_arms.iter().any(|arm| arm.contains(variant)),
                "{variant} is declared native but no HEAD arm answers it"
            );
        }
    }
}

/// Classify how an unmatched request should be dispatched.
///
/// Called from `handle_request` after all explicit match arms have been tried.
/// Replaces the previous hard-coded `/api/v1/ || /account/` prefix guard, which
/// failed every time elohim-storage's manifest added a new top-level path
/// family (`blob_proxy`, `stream_proxy`, …) — `/blob/<hash>` requests skipped
/// the registry entirely and fell into the SPA bootstrap, breaking thumbnails.
///
/// The contract: if the registry has any compiled route matching `(method, path)`,
/// the registry decides. Otherwise, anything unmatched returns 404. (Root-path
/// dispatch is now handled by the EPR router — `state.epr_router.dispatch(host, &path)`
/// — which fires before this function, consulting the active projections whose
/// `url_path == "/"` rather than a hardcoded slug env var.)
async fn classify_dispatch(
    registry: &crate::services::RouteRegistry,
    method: &Method,
    path: &str,
) -> Disposition {
    classify_dispatch_with_breakers(registry, method, path, None).await
}

/// Pick WHICH of the registry's matches serves this request.
///
/// The single-target gospel is unchanged: one request goes to exactly ONE
/// upstream, and doorway never iterates peers per request (no blob fan-out —
/// see `doorway/CLAUDE.md`). What this adds is a *selection-time* choice of
/// which single target that is.
///
/// `/blob/<hash>` is content-addressed: every steward peer that installed a
/// manifest with `blob_proxy` contributes its OWN `/blob/:hash` route, and the
/// same hash names the same bytes on all of them. When the declared primary's
/// upstream circuit is Open (peer paused, dead, or three timeouts deep) every
/// blob read was shed with a 503 for the whole cooldown while siblings in the
/// same registry held identical bytes. So for blob paths only, walk the matches
/// in declared priority order and take the first whose endpoint is not
/// currently shedding.
///
/// Everything else keeps `matches.first()` exactly. Projections (`/db/*`), SSR
/// routes and the rest are PER-PEER views, not content-addressed — floating
/// them between peers would serve a different peer's answer under the same URL,
/// which is the drift `declare_peer_priority` exists to prevent.
///
/// Availability is read with [`UpstreamBreakers::would_shed`], never `is_open`
/// / `begin`: this is a planner, and a planner that gates would consume the one
/// half-open trial without a guard to record its outcome — the latch bug fixed
/// in f5e22baa2 and reintroduced in f0b908660. Read the doc comment on
/// `would_shed` before touching this.
///
/// If EVERY candidate would shed, fall back to the declared primary so the
/// request lands on the existing shed path (with its guarded trial and its
/// catching-up 503) rather than inventing a new failure.
fn select_route<'a>(
    matches: &'a [crate::services::route_registry::CompiledRoute],
    path: &str,
    breakers: Option<&crate::routes::UpstreamBreakers>,
) -> Option<&'a crate::services::route_registry::CompiledRoute> {
    let primary = matches.first()?;
    if !path.starts_with("/blob/") || matches.len() < 2 {
        return Some(primary);
    }
    let Some(breakers) = breakers else {
        return Some(primary);
    };
    // A non-StorageProxy match on a blob path has no endpoint to compare —
    // keep it, exactly as `matches.first()` would have.
    let Some(primary_endpoint) = primary.storage_endpoint() else {
        return Some(primary);
    };
    if !breakers.would_shed(primary_endpoint) {
        return Some(primary);
    }
    let alternate = matches.iter().skip(1).find(|route| {
        route
            .storage_endpoint()
            .is_some_and(|endpoint| endpoint != primary_endpoint && !breakers.would_shed(endpoint))
    });
    match alternate {
        Some(route) => {
            info!(
                path = %path,
                counter = "doorway_blob_target_failover_total",
                skipped_endpoint = %primary_endpoint,
                chosen_endpoint = %route.storage_endpoint().unwrap_or_default(),
                "blob target re-selected: primary is shedding, a sibling holder serves"
            );
            crate::metrics::inc_blob_target_failover();
            Some(route)
        }
        // Whole pool shedding: keep the declared primary so the caller takes
        // today's shed path unchanged.
        None => Some(primary),
    }
}

/// `classify_dispatch` with the breaker map threaded in for selection.
/// `breakers = None` reproduces the pre-failover behaviour exactly
/// (`matches.first()`), which is what the EPR-router probe site wants.
async fn classify_dispatch_with_breakers(
    registry: &crate::services::RouteRegistry,
    method: &Method,
    path: &str,
    breakers: Option<&crate::routes::UpstreamBreakers>,
) -> Disposition {
    let http_method = match *method {
        Method::GET => doorway_client::HttpMethod::Get,
        Method::POST => doorway_client::HttpMethod::Post,
        Method::PUT => doorway_client::HttpMethod::Put,
        Method::DELETE => doorway_client::HttpMethod::Delete,
        Method::PATCH => doorway_client::HttpMethod::Patch,
        Method::HEAD => doorway_client::HttpMethod::Head,
        _ => doorway_client::HttpMethod::Get,
    };

    let matches = registry.match_request(http_method, path).await;
    if let Some(route) = select_route(&matches, path, breakers) {
        if let Some(endpoint) = route.storage_endpoint() {
            // SSR-eligible routes (manifest `render` field set) get their own
            // disposition so the caller can dispatch through the in-process
            // Renderer.  Non-SSR StorageProxy routes use the normal forwarder.
            if let Some(spec) = route.render_spec.as_deref() {
                return Disposition::SsrRoute {
                    spec: spec.to_string(),
                    endpoint: endpoint.to_string(),
                };
            }
            return Disposition::StorageProxy {
                endpoint: endpoint.to_string(),
            };
        }
        // Future: handle ZomeCall, AgentProxy, BlobProxy, StreamProxy targets.
        // For now any non-StorageProxy registry hit returns 404.
        return Disposition::RegistryUnhandled;
    }

    Disposition::NotFound
}

/// Shared application state
pub struct AppState {
    pub args: Args,
    pub mongo: Option<MongoClient>,
    pub nats: Option<NatsClient>,
    pub router: HostRouter,
    /// Worker pool for APP interface (zome calls) - connects to port 4445
    pub pool: Option<Arc<WorkerPool>>,
    /// Worker pool for ADMIN interface (generate_agent_pub_key, list_apps, etc.) - connects to admin port
    pub admin_pool: Option<Arc<WorkerPool>>,
    /// Bootstrap store for agent discovery
    pub bootstrap: Option<Arc<BootstrapStore>>,
    /// Signal store for WebRTC signaling
    pub signal: Option<Arc<SignalStore>>,
    /// Content cache for REST API
    pub cache: Arc<ContentCache>,
    /// Cache rules discovered from DNAs
    pub cache_rules: Arc<CacheRuleStore>,
    /// Projection store for one-way DHT → cache projections
    pub projection: Option<Arc<ProjectionStore>>,
    /// Signing service for gateway-assisted human signing
    pub signing: Arc<SigningService>,
    /// Tiered blob cache for media streaming (metadata/blobs/chunks)
    pub tiered_cache: Arc<TieredBlobCache>,
    /// Custodian service for P2P blob distribution
    pub custodian: Arc<CustodianService>,
    /// Verification service for blob integrity
    pub verification: Arc<VerificationService>,
    /// Orchestrator state for cluster management (node health, provisioning)
    pub orchestrator: Option<Arc<OrchestratorState>>,
    /// Content resolver with tiered fallback (Projection → Conductor)
    pub resolver: Arc<DoorwayResolver>,
    /// Delivery relay for CDN-style content delivery (request coalescing, shard caching)
    /// Note: Write batching is handled by agent-side elohim-cache-core, NOT here
    pub delivery_relay: Arc<DeliveryRelay>,
    /// Import config discovered from DNAs (zome-declared routes)
    pub import_config_store: Option<Arc<crate::services::ImportConfigStore>>,
    /// Zome call configs by DNA hash (discovered from conductor)
    pub zome_configs: Arc<dashmap::DashMap<String, ZomeCallConfig>>,
    /// Discovery completion signal. Routes that need zome_configs wait on this.
    /// `false` = discovery not yet complete, `true` = discovery succeeded and zome_configs populated.
    pub discovery_ready: tokio::sync::watch::Receiver<bool>,
    /// Single-connection import client for batch operations
    /// Uses ONE connection to conductor to avoid overwhelming during imports
    pub import_client: Option<Arc<crate::services::ImportClient>>,
    /// Debug event hub for real-time debugging via WebSocket
    pub debug_hub: Arc<routes::DebugHub>,
    /// Conductor pool registry — maps agents to conductors, available on ALL instances
    pub conductor_registry: Option<Arc<ConductorRegistry>>,
    /// Per-request conductor routing (agent → conductor pool)
    /// When set, authenticated requests route to the conductor hosting that agent.
    /// When None, all requests use the default pool (backwards compat).
    pub conductor_router: Option<Arc<ConductorRouter>>,
    /// Node Ed25519 verifying (public) key for federation signing.
    /// Resolved at startup via `node_identity::load_or_generate` when
    /// `DOORWAY_NODE_KEY_FILE` is set (persists across restarts, story 5.1);
    /// otherwise generated fresh every boot. Used in the DID document and
    /// JWKS endpoint.
    pub node_verifying_key: Option<ed25519_dalek::VerifyingKey>,
    /// Private half of the node key above. Retained (T2.2) so the JWT validator
    /// can MINT EdDSA tokens verifiable by siblings when the operator flips
    /// `DOORWAY_JWT_SIGN_ALG=eddsa`; unused on the HS256 default.
    ///
    /// CAVEAT (honest, not hidden): unless `DOORWAY_NODE_KEY_FILE` is set,
    /// this pair is generated fresh at boot, so a restart rotates it and any
    /// EdDSA token minted before the restart becomes unverifiable once
    /// siblings refresh their JWKS. That is still why `hs256` remains the
    /// default — flipping to `eddsa` on a fleet should pair with setting
    /// `DOORWAY_NODE_KEY_FILE` on a persistent volume (operator menu item 3,
    /// the dual-alg migration window).
    pub node_signing_key: Option<ed25519_dalek::SigningKey>,
    /// Which node each storage URL reaches, as the node states it: what a caller
    /// statement is addressed to (`services::caller_statement`). In memory,
    /// rebuilt by asking.
    pub peer_ids: Arc<crate::services::caller_statement::PeerIds>,
    /// Shared `kid` → Ed25519 public key cache for verifying sibling-minted
    /// JWTs (Task 2.1's `PeerJwksCache`). Refreshed by
    /// `spawn_peer_jwks_refresh_task` off the existing peer-discovery cache —
    /// never fetched on the request path.
    pub peer_jwks_cache: crate::services::federation::PeerJwksCache,
    /// ZomeCaller for federation and service registration
    /// Shared by federation service, heartbeat task, and federation routes
    pub zome_caller: Option<Arc<crate::services::ZomeCaller>>,
    /// Cache of peer doorways discovered via HTTP federation
    pub peer_cache: crate::services::federation::PeerCache,
    /// Mutable list of federation peer URLs (seeded from env, mutable via admin API)
    pub peer_url_list: crate::services::federation::PeerUrlList,
    /// Cached P2P health from elohim-storage sidecar (polled every 30s)
    pub p2p_health: Arc<tokio::sync::RwLock<Option<crate::routes::health::P2PHealthSnapshot>>>,
    /// CORS configuration (origin allowlist, dev-mode flag)
    pub cors_config: crate::cors::CorsConfig,
    /// Dynamic route registry — steward peer routes + external agent routes
    pub route_registry: Arc<RouteRegistry>,
    /// Journal inference mode — determined at boot by sidecar availability
    pub journal_inference_available: bool,
    /// Per-peer projection subscriber health (shared crate)
    pub peer_health: Arc<elohim_compute::PeerHealthRegistry>,
    /// Request throughput counters for /api/v1/cache/ (shared crate)
    pub request_counters: Arc<elohim_compute::RequestCounters>,
    /// Service boot time (for uptime in ComputeReport)
    pub started_at: chrono::DateTime<chrono::Utc>,
    /// Cached MongoDB projection stats (per-instance, not global static)
    pub projection_stats_cache: Arc<tokio::sync::Mutex<(std::time::Instant, u64, u64)>>,
    /// App file projection cache (MongoDB-backed, for HTML5 app assets)
    pub app_file_cache: Option<Arc<AppFileCacheService>>,
    /// Admin-controlled cache bypass flag.
    /// When false, all /apps/* requests skip the projection cache and proxy
    /// directly to elohim-storage. Used by delivery diagnostics tests to prove
    /// fallback behavior. Set via POST /admin/cache/disable and /admin/cache/enable.
    pub cache_enabled: Arc<std::sync::atomic::AtomicBool>,
    /// Observable warmup retry state — populated when spawn_stream_task starts.
    /// Read by /health/startup to expose attempt count and completion status.
    pub warmup_state: Option<Arc<crate::projection::warm_stream::WarmupState>>,
    /// Angular SSR renderer — present when SSR_BUNDLE_PATH env var is set at startup.
    /// Per-app SSR renderers (manifest-driven dispatch, Task 13 → multi-app).
    /// Routes declared `render = "angular-ssr"` select the renderer FOR THE
    /// ROUTE'S PROJECTED APP through `RendererRegistry::select` — one seam for
    /// both the mismatch gate and the lookup, so a renderer is never applied
    /// to another app's route (the /lamad-dark failure: the landing bundle
    /// rendered for lamad URLs, then compose refused the cross-app splice on
    /// every request — one wasted V8 render each). Empty registry = SSR off;
    /// SSR-eligible routes fall back to the normal storage proxy.
    pub renderer_registry: crate::render::registry::RendererRegistry,
    /// Warm-boot shell cache — the projected app's bundle-carrying shell served
    /// from the doorway's OWN last-reconciled projection instead of a
    /// per-request upstream fetch (Task 3.4). Boot-hydrated from the
    /// Mongo-backed `app_file_cache`, which outlives the pod; without that
    /// archive the store is inert and the shell path is exactly today's.
    /// See `crate::render::warm_shell`.
    pub warm_shell: Arc<crate::render::warm_shell::WarmShellStore>,
    /// Cached render-capability claim derived at startup.
    ///
    /// Served by `GET /admin/capability` so elohim-storage can pull the profile
    /// when polling doorway peers (Task 7: `load_render_capability_from_url`).
    ///
    /// `None` means doorway has no SSR runtime configured or the deriver
    /// returned `None` (e.g. `SSR_BUNDLES_DIR` unset, storage manifest
    /// unreachable, or the bundles directory is empty).
    pub render_capability: Option<crate::render::types::RenderCapabilityProfile>,

    /// Concurrency limiter for SSR rendering. Sized to
    /// `render_capability.max_concurrent_renders` at startup. The dispatch
    /// arm calls `try_acquire_owned()`; on failure (limit reached) the
    /// request returns a CSR-shell fallback with `x-ssr-skipped: overflow`
    /// rather than queueing — fallback is always faster than waiting.
    ///
    /// `None` means no SSR claim was published, so no limiter needed.
    pub render_semaphore: Option<Arc<tokio::sync::Semaphore>>,

    /// In-process aggregate of render-trace outcomes (terminal classification +
    /// latency). The feed-forward seam: served by `GET /admin/render-stats` for
    /// the compute-commitment scorer / capability tuner to read this peer's
    /// `degenerateRate` and `avgWallMs`. Always present (zeroed until first render).
    pub render_trace_stats: Arc<elohim_render::RenderTraceStats>,

    /// SSR render-failure circuit breaker. After `FAILURE_THRESHOLD` consecutive
    /// render errors it OPENS for a cooldown window: `serve_ssr_route` skips the
    /// V8 diversion entirely and serves the fallback tagged
    /// `x-ssr-skipped: error-backoff`, so a systemic render failure (e.g. a
    /// server bundle the runtime cannot load) degrades to today's projected-bundle
    /// serving at full speed instead of taxing every request with a doomed render
    /// first. A single successful render closes it. One global breaker matches the
    /// one-renderer reality — see `crate::render::breaker`.
    pub ssr_render_breaker: crate::render::breaker::SsrRenderBreaker,

    /// Self-hostable pkarr relay service (cutover gate #10).
    /// When `Some`, serves `GET /pkarr/{key}` and `PUT /pkarr/{key}`.
    /// Enabled via `DOORWAY_PKARR_RESOLVER_ENABLED=true`.
    /// `None` means all `/pkarr/*` requests return 404.
    pub pkarr_resolver: Option<Arc<crate::services::pkarr_resolver::PkarrResolverService>>,

    /// EPR projection router — routes incoming URLs to projected EPRs.
    ///
    /// Populated at boot from storage's `/db/rea_commitments?action=project-epr`
    /// endpoint and refreshed by SSE events (`projection.registered` /
    /// `projection.revoked`). Consulted before the main route match block so
    /// pillar URLs (e.g. `/lamad`) serve their cached build without requiring
    /// an explicit match arm per EPR.
    ///
    /// Starts empty. Never fails boot if storage is unreachable — the router
    /// remains empty and SSE events repopulate it when storage comes up.
    ///
    /// See `src/projection/epr_router.rs` (B11) and `src/main.rs` (B12).
    pub epr_router: Arc<crate::projection::EprRouter>,

    /// Name-route table — which SIBLING doorway holds a live projection
    /// contract for which root, plus how live it looked at the last federation
    /// discovery tick.
    ///
    /// Read on the request path only when this doorway's own answer is a 404
    /// (no contract for that root here) or a 503 (its own primary + pool are
    /// shedding); the fold then names the candidate holders and ONE hop is
    /// forwarded. Category C, Operational: rebuilt from the next discovery
    /// tick, never persisted, never notarized.
    ///
    /// See `crate::services::name_routing`.
    pub name_routes: Arc<crate::services::name_routing::NameRouteTable>,

    /// This doorway's current reading of the public-name membership documents
    /// (`DOORWAY_MEMBERSHIP_DIR`). Empty = no public-name rule. Category C,
    /// re-read every second, never persisted. See
    /// `crate::services::name_routing::standing`.
    pub public_names: Arc<crate::services::name_routing::standing::PublicNameRegistry>,

    /// Materialized `/sitemap.xml` cache (spec §7.5): `(generation, xml)`.
    /// Served when the cached generation still matches `epr_router.generation()`;
    /// otherwise re-materialized from the routing table + commons ids and
    /// recached. Event-invalidated — never time-expired — so it cannot drift
    /// from dispatch.
    pub sitemap_cache: Arc<tokio::sync::RwLock<Option<(u64, String)>>>,

    /// **DEV/FIXTURE ONLY** portal-host health override (host_url → healthy).
    ///
    /// Doorway-local OPERATIONAL state — NOT a projection of any notarized DHT
    /// entry. `portal_hosts` is Category A (the DHT entry is the source of truth);
    /// this map never touches it. It exists purely so a2o fixtures can assert a
    /// portal host as reachable/unreachable WITHOUT standing up a real server at a
    /// non-resolving `.example` origin, which the live HEAD probe could never reach.
    ///
    /// Consulted by `probe_first_portal_host` ONLY when the DECLARED network
    /// stage is `Simulacra` (`AppState::network_stage`; UPDATED 2026-09-20 —
    /// was `args.dev_mode`, which is `true` on every deployed manifest
    /// including public alpha, so the override could be read back on the
    /// fleet even after the write-side gate closed):
    ///   - host present, healthy=true  → return the host (no live HEAD)
    ///   - host present, healthy=false → skip the host (no live HEAD)
    ///   - host absent                 → fall back to the real HEAD probe
    ///
    /// Off the household mesh the map is ignored entirely, so non-household
    /// behaviour is byte-for-byte unchanged. Written via the household-fixture
    /// `PUT /admin/dev/portal-health` route
    /// (`routes::admin_dev::fixture_surface_gate` — never `dev_mode`).
    pub portal_health_override: Arc<tokio::sync::RwLock<std::collections::HashMap<String, bool>>>,

    /// **DEV/FIXTURE ONLY** declared-shed override (story 3.1, serving-edge
    /// campaign): `Some(until_secs)` while this doorway declares itself a
    /// busy holder, an absolute wall-clock second, `None` otherwise.
    ///
    /// Doorway-local OPERATIONAL state — Category C, no DHT entry, no
    /// persistence, self-clearing (`routes::admin_dev::check_and_clear`).
    /// Written by the household-fixture-only `PUT /admin/dev/shed`
    /// (`routes::admin_dev::handle_set_shed`, gated on the DECLARED network
    /// stage being `Simulacra` AND a loopback caller — never `dev_mode`,
    /// which is `true` on every deployed manifest including public alpha).
    /// Consulted on every inbound request outside `dev_shed_exempt`'s
    /// allow-list, and the shed it produces is the SAME
    /// `catching_up::shed_response` builder every real predicate uses.
    pub dev_shed: Arc<tokio::sync::RwLock<Option<u64>>>,

    /// Global inbound admission limiter (Pillar 2 layer 2). Bounds total
    /// in-flight requests; `try_acquire_owned()` sheds 503+Retry-After when
    /// full. NON-Option (always present, unlike render_semaphore). Sized from
    /// DOORWAY_MAX_INFLIGHT at boot (main.rs). Liveness/version/WS are exempt
    /// (admission_exempt) so /health stays answerable while shedding.
    pub inbound_semaphore: Arc<tokio::sync::Semaphore>,

    /// Read-admission pool (GET/HEAD) — separate from `inbound_semaphore`
    /// (writes) so a write burst can't starve projection reads (genesis #1272
    /// `/epr/*` shed). Sized from DOORWAY_MAX_INFLIGHT_READ at boot (main.rs).
    pub read_semaphore: Arc<tokio::sync::Semaphore>,

    /// ONE pooled HTTP client for the storage proxy (connect 3s / request 12s).
    /// Replaces per-request `reqwest::Client::new()` in forward_to_storage.
    pub storage_proxy_client: Arc<reqwest::Client>,
    /// Pool-free client for the SSR render's V8 `fetch` shim. Separate from
    /// `storage_proxy_client` so a parked render thread cannot strand a
    /// connection the proxy path will later check out and hang on. See
    /// [`init_ssr_render_client`].
    pub ssr_render_client: Arc<reqwest::Client>,

    /// Per-upstream circuit breakers for the storage proxy (Pillar 2 layer 4).
    pub upstream_breakers: Arc<crate::routes::UpstreamBreakers>,

    // ── Membrane policy (Pillar 2 layer 3) ────────────────────────────────────
    /// Per-source rate-limit store — evicting in-memory implementation.
    /// Guarded by a std Mutex so the non-async `assess` call can hold it;
    /// the lock is ALWAYS dropped before any `.await` (Shape sleep).
    pub membrane_guard: std::sync::Mutex<crate::server::membrane::EdgeGuardStore>,

    /// Threshold config for the membrane stage (shape / challenge / ban).
    pub membrane_cfg: elohim_peer_fabric::guard::GuardConfig,

    /// Number of trusted proxy hops from `DOORWAY_TRUSTED_PROXY_HOPS`
    /// (default 1 for single-ingress topology). Used to pick the rightmost-
    /// untrusted IP from X-Forwarded-For.
    pub trusted_proxy_hops: usize,

    // ── Freshness graded by declared stakes ──────────────────────────────────
    /// The network's DECLARED operating stage (`ELOHIM_NETWORK_STAKES`), read
    /// ONCE at boot — never on a request path, and never inferred from a
    /// request. Absent or unparseable resolves fail-closed to
    /// `NetworkStage::Bootstrap`; the cheapest stage (`Simulacra`) is reachable
    /// only by an exact, positive declaration.
    ///
    /// This is the OPERATOR-CONFIG leg only. elohim-storage additionally
    /// resolves a stage from a standing-policy manifest; the doorway has no
    /// manifest registry and therefore cannot, which is declared as a C10
    /// `partial` on the `catching_up::read_class` registry row rather than
    /// papered over.
    pub network_stage: seam_contracts::freshness::NetworkStage,

    /// Where `network_stage` came from — advertised verbatim on `/status.json`
    /// and `/health/serving` so a reader can tell a declared stage from an
    /// applied default.
    pub stage_provenance: crate::routes::freshness::StageProvenance,

    /// EPHEMERAL bootstrap projection of signed storage transport manifests
    /// (`POST/GET /p2p/manifests`). Cat C: no DHT entry, no table — every entry
    /// is reconstructable from the next announce round, so a restart costs one
    /// announce interval. Bounded at `MAX_MANIFEST_ENTRIES`, monotone per iroh
    /// NodeId, entries pruned past `MANIFEST_TTL_MS`. Entries come ONLY from
    /// announcements whose ed25519 signature verified (verify-locally-then-serve).
    /// Exists so a PURE-IROH storage node — which never hears the libp2p
    /// transport-manifest gossip — can still learn peers to dial.
    /// See `crate::routes::p2p_manifests`.
    pub transport_manifests: Arc<crate::routes::TransportManifestStore>,

    /// The bounded last-good DATA pantry the storage proxy answers AMBER from
    /// when the upstream cannot be reached. Cat C / Ephemeral: every entry is
    /// reconstructable by re-fetching the same path, so a restart that empties
    /// it costs one round trip per path and nothing else.
    pub freshness_pantry: Arc<crate::routes::freshness::FreshnessPantry>,

    /// Story 4.2 slice 1 (doorbell): receiver-side pull coordination — at
    /// most one fetch-then-install in flight per holder, plus one dirty bit.
    /// See `crate::services::federation_doorbell::DoorbellReceiver`.
    pub doorbell_receiver: Arc<crate::services::federation_doorbell::DoorbellReceiver>,

    /// Pooled HTTP client for the doorbell receiver's pull-a-holder's-own-
    /// manifest fetches (`POST /api/v1/federation/doorbell` and
    /// `POST /admin/federation/peers/refresh`). Deliberately separate from
    /// `storage_proxy_client` (a different target class entirely — sibling
    /// doorways, not this doorway's own storage).
    pub doorbell_client: Arc<reqwest::Client>,

    /// **DEV/FIXTURE ONLY** — `Some(until_secs)` while this doorway declares
    /// itself DEAF to incoming doorbells (story 4.2 slice 1 scenario 3's
    /// counterfactual control: it proves scenario 1's speed came from the
    /// doorbell, not a lucky poll tick). Doorway-local OPERATIONAL state —
    /// Category C, no DHT entry, no persistence, self-clearing. Written by
    /// the household-fixture-only `PUT /admin/dev/federation-deaf`
    /// (`routes::admin_dev::handle_set_federation_deaf`, gated by the SAME
    /// `fixture_surface_gate` as `PUT /admin/dev/shed` — never `dev_mode`).
    /// While standing, `routes::coherence::handle_doorbell` answers
    /// `202 {"pulled":false,"reason":"deaf"}` without touching `name_routes`.
    pub federation_deaf_until: Arc<tokio::sync::RwLock<Option<u64>>>,
}

/// Retry-After (seconds) advertised when doorway sheds an inbound request at
/// the admission ceiling. Short — admission saturation is a transient burst.
const DOORWAY_ADMISSION_RETRY_AFTER_SECS: u64 = 2;

/// Inbound admission ceiling default (≈4× storage's 64 permits for a 4-worker
/// projection edge) and floor (anti-deadlock: a ceiling can never be 0). HOME
/// is here (not main.rs): the AppState ctors below reference DEFAULT_MAX_INFLIGHT,
/// and a lib cannot import a const from the bin. main.rs `use`s these.
pub const DEFAULT_MAX_INFLIGHT: usize = 256;
pub const MIN_MAX_INFLIGHT: usize = 8;
/// Read-admission ceiling default — larger than the write pool: reads are cheap
/// projection serves and must not shed while a write burst fills the write pool.
pub const DEFAULT_MAX_INFLIGHT_READ: usize = 512;

/// Build the ONE pooled client the storage proxy uses for forward_to_storage /
/// forward_blob_to_storage. Replaces the per-request `reqwest::Client::new()`
/// (untimed) so a hung upstream cannot block a worker indefinitely.
/// Resolve the declared network stage ONCE per process.
///
/// `AppState` is constructed once in production but many times across the test
/// binary, and an env read per construction is the flake class this crate has
/// already paid for (`BLOB_PANTRY_MAX_BYTES`, parallel tests, `set_var` leaking
/// between them). A `OnceLock` makes the read happen exactly once no matter how
/// many states are built, which is also the honest semantics: a node's declared
/// stakes are a boot-time property, not a per-object one.
fn network_stage_at_boot() -> (
    seam_contracts::freshness::NetworkStage,
    crate::routes::freshness::StageProvenance,
) {
    static RESOLVED: std::sync::OnceLock<(
        seam_contracts::freshness::NetworkStage,
        crate::routes::freshness::StageProvenance,
    )> = std::sync::OnceLock::new();
    *RESOLVED.get_or_init(crate::routes::freshness::resolve_stage_from_env)
}

fn init_storage_proxy_client() -> Arc<reqwest::Client> {
    Arc::new(
        reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(
                crate::routes::storage_proxy::STORAGE_PROXY_CONNECT_TIMEOUT_SECS,
            ))
            .timeout(std::time::Duration::from_secs(
                crate::routes::storage_proxy::STORAGE_PROXY_REQUEST_TIMEOUT_SECS,
            ))
            .build()
            .unwrap_or_default(),
    )
}

/// The ONE pooled HTTP client the doorbell receiver uses to pull a holder's
/// own coherence manifest (story 4.2 slice 1) — a different target class from
/// `storage_proxy_client` (sibling doorways, not this doorway's own storage),
/// so it gets its own client rather than borrowing one sized for a different
/// purpose. Matches the F-COHERENCE probe's own client timeout (5s).
fn init_doorbell_client() -> Arc<reqwest::Client> {
    Arc::new(
        reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(5))
            .build()
            .unwrap_or_default(),
    )
}

/// The HTTP client the SSR render's V8 `fetch` shim uses — deliberately its OWN
/// client, and deliberately POOL-FREE.
///
/// WHY THIS IS NOT `storage_proxy_client`. The SSR render runs on a dedicated
/// `angular-renderer` OS thread that owns the V8 isolate, driven by its own
/// `current_thread` tokio runtime (elohim-render/src/angular.rs:316-366). That
/// much is sound — the handoff is a non-blocking `try_send` and the caller awaits
/// with `tokio::time::timeout`, so a render never occupies a tokio worker.
///
/// What is NOT sound is sharing a POOLED client across that boundary.
/// hyper-util spawns each new connection's driver task onto whatever runtime is
/// current when the connection is established — during a render, the render
/// thread's runtime. When the render finishes, that thread returns to
/// `for work in rx`, a **`std::sync::mpsc` blocking recv executed inside
/// `block_on`** (angular.rs:25, 315, 329, 344), and the runtime stops polling
/// forever. Every connection driver parked on it freezes — while the connections
/// sit in the SHARED pool looking perfectly healthy. The main runtime then checks
/// them out for proxy reads, `/health`, `/admin/self-healing`, everything, and
/// each request hangs until the 12s client timeout.
///
/// MEASURED (local mesh 2026-08-21 20:22): doorway A served 169 requests in the
/// 10s before its first lamad SSR render, then 23 → 15 → 3 → 2 → 1. Every request
/// through the doorway took **exactly 12.00s** — `STORAGE_PROXY_REQUEST_TIMEOUT_
/// SECS` to the millisecond — while the same storage answered a DIRECT probe in
/// 1.6ms and `/admin/self-healing` was unreachable. Then the breaker opened on
/// the doorway's OWN poisoned pool, `/health` degraded, saga ch01 went red.
/// Exactly-the-timeout is the tell: a slow upstream gives a spread of latencies,
/// a client-side timeout on a connection that never yields a byte gives one
/// number, repeatedly. Storage was never slow.
///
/// `pool_max_idle_per_host(0)` is the containment: a render fetch's connection
/// dies with the render that opened it, so a parked render thread leaves nothing
/// behind for anyone to check out. The cost is a fresh connect per render fetch —
/// paid on the render's own thread, against a local upstream, and bounded by
/// `connect_timeout`. That is the correct trade against parking the whole gateway.
///
/// Reproduced and pinned in `tests/ssr_render_client_isolation.rs`.
pub fn init_ssr_render_client() -> Arc<reqwest::Client> {
    Arc::new(
        reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(
                crate::routes::storage_proxy::STORAGE_PROXY_CONNECT_TIMEOUT_SECS,
            ))
            .timeout(std::time::Duration::from_secs(
                crate::routes::storage_proxy::STORAGE_PROXY_REQUEST_TIMEOUT_SECS,
            ))
            // The whole point: never hand a connection back to a pool that
            // another runtime could later check out. See above.
            .pool_max_idle_per_host(0)
            // Pool-free connections, shared lookups: concurrent render fetches
            // share one timed lookup per host and reuse its answer briefly
            // (target `doorway::ssr::dns`).
            .dns_resolver(Arc::new(crate::ssr::TimedDnsResolver::default()))
            .build()
            .unwrap_or_default(),
    )
}

/// Return the instance-scoped identity used to suppress signal-bus echo.
///
/// `doorway_id` identifies the interchangeable logical doorway and is shared by
/// its replicas. Using it here would make sibling replicas mistake each
/// other's frames for their own. `node_id` is minted per gateway instance, so
/// it is the correct origin identity for the operational signal bus.
fn signal_relay_id(args: &Args) -> String {
    args.node_id.to_string()
}

#[cfg(test)]
mod signal_relay_identity_tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn sibling_replicas_of_one_doorway_have_distinct_signal_origins() {
        let first = Args::try_parse_from([
            "doorway",
            "--node-id",
            "00000000-0000-0000-0000-000000000001",
            "--doorway-id",
            "doorway:shared",
        ])
        .expect("first replica args must parse");
        let second = Args::try_parse_from([
            "doorway",
            "--node-id",
            "00000000-0000-0000-0000-000000000002",
            "--doorway-id",
            "doorway:shared",
        ])
        .expect("second replica args must parse");

        assert_eq!(first.doorway_id, second.doorway_id);
        assert_ne!(signal_relay_id(&first), signal_relay_id(&second));
        assert_eq!(
            signal_relay_id(&first),
            "00000000-0000-0000-0000-000000000001"
        );
    }
}

impl AppState {
    /// Build a **federation-aware** `JwtValidator` — the live wiring seam for
    /// Task 2.1's cross-doorway trust core.
    ///
    /// Every builder method is opt-in, so this returns exactly today's
    /// behaviour when nothing federation-related is configured:
    /// - `with_doorway_id` — enables self-vs-foreign `kid` comparison. Without
    ///   it every `kid`-bearing token reads as foreign.
    /// - `with_eddsa_signing_key` / `with_eddsa_verifying_key` — the node key
    ///   already published at `/.well-known/doorway-keys`; never a fresh key.
    /// - `with_sign_alg` — `DOORWAY_JWT_SIGN_ALG`, default `hs256`. Verification
    ///   is dual-algorithm regardless; this only controls MINTING.
    /// - `with_peer_key_lookup` — the `PeerJwksCache`. Without it, a foreign
    ///   `kid` fails closed to `UnknownIssuer` rather than falling through to
    ///   the HS256 secret.
    ///
    /// Returns `None` only when a configured `JWT_SECRET` is invalid (too
    /// short). With no secret configured it falls back to the dev validator
    /// (bare local dev / keyless mesh); with a valid secret it uses that — the
    /// selection is keyed on secret presence, never `dev_mode`
    /// (`JwtValidator::from_config`).
    pub fn federation_jwt_validator(&self) -> Option<crate::auth::JwtValidator> {
        let base = crate::auth::JwtValidator::from_config(
            self.args.configured_jwt_secret(),
            self.args.jwt_expiry_seconds,
        )
        .ok()?;

        let mut validator = base
            .with_sign_alg(crate::auth::jwt::JwtSignAlg::from_process_env())
            .with_peer_key_lookup(std::sync::Arc::new(self.peer_jwks_cache.clone()));

        if let Some(ref id) = self.args.doorway_id {
            validator = validator.with_doorway_id(id.clone());
        }
        match (
            self.node_signing_key.as_ref(),
            self.node_verifying_key.as_ref(),
        ) {
            (Some(sk), Some(vk)) => {
                validator = validator.with_eddsa_signing_key(sk.clone(), *vk);
            }
            (None, Some(vk)) => {
                validator = validator.with_eddsa_verifying_key(*vk);
            }
            _ => {}
        }

        Some(validator)
    }

    /// A voucher for `caller`, or `None` when this doorway has no node key.
    pub(crate) fn vouch(&self, caller: Caller) -> Option<Voucher<'_>> {
        Some(Voucher {
            key: self.node_signing_key.as_ref()?,
            peers: &self.peer_ids,
            caller,
        })
    }

    /// A voucher for whoever sent `req`. `None` for a read, which carries no
    /// statement.
    pub(crate) fn vouch_for<B>(&self, req: &Request<B>) -> Option<Voucher<'_>> {
        if !states_caller(req.method()) {
            return None;
        }
        self.vouch(crate::auth::proven_caller(self, req))
    }

    /// Create AppState without external services (dev mode, direct proxy)
    pub fn new(args: Args) -> Self {
        let bootstrap = if args.bootstrap_enabled {
            // Dev/direct-proxy mode: no mongo client → always the mem k2 store.
            Some(Arc::new(BootstrapStore::new(None)))
        } else {
            None
        };
        let signal = if args.signal_enabled {
            let max_clients = args.signal_max_clients.unwrap_or(DEFAULT_MAX_CLIENTS);
            let relay_id = signal_relay_id(&args);
            Some(Arc::new(SignalStore::new(max_clients, None, relay_id)))
        } else {
            None
        };
        let cache = Arc::new(ContentCache::new(CacheConfig::from_env()));
        let cache_rules = Arc::new(CacheRuleStore::new());
        // Projection store in memory-only mode (no MongoDB)
        let projection = Some(Arc::new(ProjectionStore::memory_only(
            ProjectionConfig::default(),
        )));
        let signing = Arc::new(SigningService::new(SigningConfig::default()));
        let tiered_cache = Arc::new(TieredBlobCache::new(TieredCacheConfig::from_env()));
        let custodian = Arc::new(CustodianService::new(CustodianServiceConfig::default()));
        let verification = Arc::new(VerificationService::default());

        // Create resolver with projection only (no pool in this mode)
        let resolver = Arc::new(DoorwayResolver::new(projection.clone(), None, None));

        // Delivery relay for CDN-style caching (complements agent-side cache-core)
        let delivery_relay = Arc::new(DeliveryRelay::with_defaults());

        let peer_url_list =
            crate::services::federation::new_peer_url_list(args.federation_peers.clone());
        let cors_config = crate::cors::CorsConfig::from_args(&args);

        Self {
            args,
            mongo: None,
            nats: None,
            router: HostRouter::new(None),
            pool: None,
            admin_pool: None,
            bootstrap,
            signal,
            cache,
            cache_rules,
            projection,
            signing,
            tiered_cache,
            custodian,
            verification,
            orchestrator: None,
            resolver,
            delivery_relay,
            import_config_store: Some(Arc::new(crate::services::ImportConfigStore::new())),
            zome_configs: Arc::new(dashmap::DashMap::new()),
            discovery_ready: tokio::sync::watch::channel(false).1,
            import_client: None, // Set later via set_import_client()
            debug_hub: Arc::new(routes::DebugHub::new(true)),
            conductor_registry: None,
            conductor_router: None,
            node_verifying_key: None,
            node_signing_key: None,
            peer_ids: Arc::default(),
            peer_jwks_cache: crate::services::federation::new_peer_jwks_cache(),
            zome_caller: None,
            peer_cache: crate::services::federation::new_peer_cache(),
            peer_url_list,
            p2p_health: Arc::new(tokio::sync::RwLock::new(None)),
            cors_config,
            route_registry: Arc::new(RouteRegistry::with_defaults()),
            journal_inference_available: false,
            peer_health: Arc::new(elohim_compute::PeerHealthRegistry::new()),
            request_counters: Arc::new(elohim_compute::RequestCounters::new()),
            started_at: chrono::Utc::now(),
            projection_stats_cache: Arc::new(tokio::sync::Mutex::new((
                std::time::Instant::now() - std::time::Duration::from_secs(60),
                0,
                0,
            ))),
            app_file_cache: None,
            cache_enabled: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            warmup_state: None,
            renderer_registry: crate::render::registry::RendererRegistry::from_env(),
            warm_shell: Arc::new(crate::render::warm_shell::WarmShellStore::inert()),
            render_trace_stats: Arc::new(elohim_render::RenderTraceStats::new()),
            ssr_render_breaker: crate::render::breaker::SsrRenderBreaker::new(),
            render_capability: None,
            render_semaphore: None,
            pkarr_resolver: None,
            epr_router: Arc::new(crate::projection::EprRouter::new()),
            name_routes: Arc::new(crate::services::name_routing::NameRouteTable::new()),
            public_names: Arc::new(
                crate::services::name_routing::standing::PublicNameRegistry::new(),
            ),
            sitemap_cache: Arc::new(tokio::sync::RwLock::new(None)),
            transport_manifests: Arc::new(crate::routes::TransportManifestStore::new()),
            portal_health_override: Arc::new(tokio::sync::RwLock::new(
                std::collections::HashMap::new(),
            )),
            dev_shed: Arc::new(tokio::sync::RwLock::new(None)),
            doorbell_receiver: Arc::new(
                crate::services::federation_doorbell::DoorbellReceiver::new(),
            ),
            doorbell_client: init_doorbell_client(),
            federation_deaf_until: Arc::new(tokio::sync::RwLock::new(None)),
            inbound_semaphore: Arc::new(tokio::sync::Semaphore::new(DEFAULT_MAX_INFLIGHT)),
            read_semaphore: Arc::new(tokio::sync::Semaphore::new(DEFAULT_MAX_INFLIGHT_READ)),
            storage_proxy_client: init_storage_proxy_client(),
            ssr_render_client: init_ssr_render_client(),
            upstream_breakers: Arc::new(crate::routes::UpstreamBreakers::default()),
            membrane_cfg: crate::server::membrane::edge_guard_config(),
            membrane_guard: std::sync::Mutex::new(crate::server::membrane::EdgeGuardStore::new(
                crate::server::membrane::edge_guard_config().window_secs,
            )),
            trusted_proxy_hops: crate::server::membrane::trusted_proxy_hops_from_env(),
            network_stage: network_stage_at_boot().0,
            stage_provenance: network_stage_at_boot().1,
            freshness_pantry: Arc::new(crate::routes::freshness::FreshnessPantry::from_env()),
        }
    }

    /// Create AppState with services but no worker pool (direct proxy mode)
    ///
    /// Projection store is initialized in memory-only mode. Use `init_projection()`
    /// to upgrade to MongoDB-backed projection after async initialization.
    pub fn with_services(args: Args, mongo: Option<MongoClient>, nats: Option<NatsClient>) -> Self {
        let router = HostRouter::new(nats.clone());
        let bootstrap = if args.bootstrap_enabled {
            Some(Arc::new(BootstrapStore::new(mongo.as_ref())))
        } else {
            None
        };
        let signal = if args.signal_enabled {
            let max_clients = args.signal_max_clients.unwrap_or(DEFAULT_MAX_CLIENTS);
            let relay_id = signal_relay_id(&args);
            Some(Arc::new(SignalStore::new(
                max_clients,
                mongo.as_ref(),
                relay_id,
            )))
        } else {
            None
        };
        let cache = Arc::new(ContentCache::new(CacheConfig::from_env()));
        let cache_rules = Arc::new(CacheRuleStore::new());
        // Start with memory-only projection; upgrade to MongoDB via init_projection()
        let projection = Some(Arc::new(ProjectionStore::memory_only(
            ProjectionConfig::default(),
        )));
        let signing = Arc::new(SigningService::new(SigningConfig::default()));
        let tiered_cache = Arc::new(TieredBlobCache::new(TieredCacheConfig::from_env()));
        let custodian = Arc::new(CustodianService::new(CustodianServiceConfig::default()));
        let verification = Arc::new(VerificationService::default());

        // Create resolver with projection only (no pool in this mode)
        let resolver = Arc::new(DoorwayResolver::new(projection.clone(), None, None));

        // Delivery relay for CDN-style caching (complements agent-side cache-core)
        let delivery_relay = Arc::new(DeliveryRelay::with_defaults());

        let peer_url_list =
            crate::services::federation::new_peer_url_list(args.federation_peers.clone());
        let cors_config = crate::cors::CorsConfig::from_args(&args);

        Self {
            args,
            mongo,
            nats,
            router,
            pool: None,
            admin_pool: None,
            bootstrap,
            signal,
            cache,
            cache_rules,
            projection,
            signing,
            tiered_cache,
            custodian,
            verification,
            orchestrator: None,
            resolver,
            delivery_relay,
            import_config_store: Some(Arc::new(crate::services::ImportConfigStore::new())),
            zome_configs: Arc::new(dashmap::DashMap::new()),
            discovery_ready: tokio::sync::watch::channel(false).1,
            import_client: None, // Set later via set_import_client()
            debug_hub: Arc::new(routes::DebugHub::new(true)),
            conductor_registry: None,
            conductor_router: None,
            node_verifying_key: None,
            node_signing_key: None,
            peer_ids: Arc::default(),
            peer_jwks_cache: crate::services::federation::new_peer_jwks_cache(),
            zome_caller: None,
            peer_cache: crate::services::federation::new_peer_cache(),
            peer_url_list,
            p2p_health: Arc::new(tokio::sync::RwLock::new(None)),
            cors_config,
            route_registry: Arc::new(RouteRegistry::with_defaults()),
            journal_inference_available: false,
            peer_health: Arc::new(elohim_compute::PeerHealthRegistry::new()),
            request_counters: Arc::new(elohim_compute::RequestCounters::new()),
            started_at: chrono::Utc::now(),
            projection_stats_cache: Arc::new(tokio::sync::Mutex::new((
                std::time::Instant::now() - std::time::Duration::from_secs(60),
                0,
                0,
            ))),
            app_file_cache: None,
            cache_enabled: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            warmup_state: None,
            renderer_registry: crate::render::registry::RendererRegistry::from_env(),
            warm_shell: Arc::new(crate::render::warm_shell::WarmShellStore::inert()),
            render_trace_stats: Arc::new(elohim_render::RenderTraceStats::new()),
            ssr_render_breaker: crate::render::breaker::SsrRenderBreaker::new(),
            render_capability: None,
            render_semaphore: None,
            pkarr_resolver: None,
            epr_router: Arc::new(crate::projection::EprRouter::new()),
            name_routes: Arc::new(crate::services::name_routing::NameRouteTable::new()),
            public_names: Arc::new(
                crate::services::name_routing::standing::PublicNameRegistry::new(),
            ),
            sitemap_cache: Arc::new(tokio::sync::RwLock::new(None)),
            transport_manifests: Arc::new(crate::routes::TransportManifestStore::new()),
            portal_health_override: Arc::new(tokio::sync::RwLock::new(
                std::collections::HashMap::new(),
            )),
            dev_shed: Arc::new(tokio::sync::RwLock::new(None)),
            doorbell_receiver: Arc::new(
                crate::services::federation_doorbell::DoorbellReceiver::new(),
            ),
            doorbell_client: init_doorbell_client(),
            federation_deaf_until: Arc::new(tokio::sync::RwLock::new(None)),
            inbound_semaphore: Arc::new(tokio::sync::Semaphore::new(DEFAULT_MAX_INFLIGHT)),
            read_semaphore: Arc::new(tokio::sync::Semaphore::new(DEFAULT_MAX_INFLIGHT_READ)),
            storage_proxy_client: init_storage_proxy_client(),
            ssr_render_client: init_ssr_render_client(),
            upstream_breakers: Arc::new(crate::routes::UpstreamBreakers::default()),
            membrane_cfg: crate::server::membrane::edge_guard_config(),
            membrane_guard: std::sync::Mutex::new(crate::server::membrane::EdgeGuardStore::new(
                crate::server::membrane::edge_guard_config().window_secs,
            )),
            trusted_proxy_hops: crate::server::membrane::trusted_proxy_hops_from_env(),
            network_stage: network_stage_at_boot().0,
            stage_provenance: network_stage_at_boot().1,
            freshness_pantry: Arc::new(crate::routes::freshness::FreshnessPantry::from_env()),
        }
    }

    /// Create AppState with worker pools (pooled connection mode)
    ///
    /// - `app_pool`: Connects to APP interface (port 4445) for zome calls
    /// - `admin_pool`: Connects to ADMIN interface for admin commands (generate_agent_pub_key, list_apps, etc.)
    ///
    /// Projection store is initialized in memory-only mode. Use `init_projection()`
    /// to upgrade to MongoDB-backed projection after async initialization.
    pub fn with_pool(
        args: Args,
        mongo: Option<MongoClient>,
        nats: Option<NatsClient>,
        app_pool: Arc<WorkerPool>,
        admin_pool: Option<Arc<WorkerPool>>,
    ) -> Self {
        let router = HostRouter::new(nats.clone());
        let bootstrap = if args.bootstrap_enabled {
            Some(Arc::new(BootstrapStore::new(mongo.as_ref())))
        } else {
            None
        };
        let signal = if args.signal_enabled {
            let max_clients = args.signal_max_clients.unwrap_or(DEFAULT_MAX_CLIENTS);
            let relay_id = signal_relay_id(&args);
            Some(Arc::new(SignalStore::new(
                max_clients,
                mongo.as_ref(),
                relay_id,
            )))
        } else {
            None
        };
        let cache = Arc::new(ContentCache::new(CacheConfig::from_env()));
        let cache_rules = Arc::new(CacheRuleStore::new());
        // Start with memory-only projection; upgrade to MongoDB via init_projection()
        let projection = Some(Arc::new(ProjectionStore::memory_only(
            ProjectionConfig::default(),
        )));
        let signing = Arc::new(SigningService::new(SigningConfig::default()));
        let tiered_cache = Arc::new(TieredBlobCache::new(TieredCacheConfig::from_env()));
        let custodian = Arc::new(CustodianService::new(CustodianServiceConfig::default()));
        let verification = Arc::new(VerificationService::default());

        // Create resolver with both projection and conductor fallback
        // Note: zome_config is discovered at runtime when conductor connection is established
        let resolver = Arc::new(DoorwayResolver::new(
            projection.clone(),
            Some(Arc::clone(&app_pool)),
            None,
        ));

        // Delivery relay for CDN-style caching (complements agent-side cache-core)
        // Note: Write batching is handled by agent's elohim-cache-core WriteBuffer, NOT here
        let delivery_relay = Arc::new(DeliveryRelay::with_defaults());

        let peer_url_list =
            crate::services::federation::new_peer_url_list(args.federation_peers.clone());
        let cors_config = crate::cors::CorsConfig::from_args(&args);

        Self {
            args,
            mongo,
            nats,
            router,
            pool: Some(app_pool),
            admin_pool,
            bootstrap,
            signal,
            cache,
            cache_rules,
            projection,
            signing,
            tiered_cache,
            custodian,
            verification,
            orchestrator: None,
            resolver,
            delivery_relay,
            import_config_store: Some(Arc::new(crate::services::ImportConfigStore::new())),
            zome_configs: Arc::new(dashmap::DashMap::new()),
            discovery_ready: tokio::sync::watch::channel(false).1,
            import_client: None, // Set later via set_import_client()
            debug_hub: Arc::new(routes::DebugHub::new(true)),
            conductor_registry: None,
            conductor_router: None,
            node_verifying_key: None,
            node_signing_key: None,
            peer_ids: Arc::default(),
            peer_jwks_cache: crate::services::federation::new_peer_jwks_cache(),
            zome_caller: None,
            peer_cache: crate::services::federation::new_peer_cache(),
            peer_url_list,
            p2p_health: Arc::new(tokio::sync::RwLock::new(None)),
            cors_config,
            route_registry: Arc::new(RouteRegistry::with_defaults()),
            journal_inference_available: false,
            peer_health: Arc::new(elohim_compute::PeerHealthRegistry::new()),
            request_counters: Arc::new(elohim_compute::RequestCounters::new()),
            started_at: chrono::Utc::now(),
            projection_stats_cache: Arc::new(tokio::sync::Mutex::new((
                std::time::Instant::now() - std::time::Duration::from_secs(60),
                0,
                0,
            ))),
            app_file_cache: None,
            cache_enabled: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            warmup_state: None,
            renderer_registry: crate::render::registry::RendererRegistry::from_env(),
            warm_shell: Arc::new(crate::render::warm_shell::WarmShellStore::inert()),
            render_trace_stats: Arc::new(elohim_render::RenderTraceStats::new()),
            ssr_render_breaker: crate::render::breaker::SsrRenderBreaker::new(),
            render_capability: None,
            render_semaphore: None,
            pkarr_resolver: None,
            epr_router: Arc::new(crate::projection::EprRouter::new()),
            name_routes: Arc::new(crate::services::name_routing::NameRouteTable::new()),
            public_names: Arc::new(
                crate::services::name_routing::standing::PublicNameRegistry::new(),
            ),
            sitemap_cache: Arc::new(tokio::sync::RwLock::new(None)),
            transport_manifests: Arc::new(crate::routes::TransportManifestStore::new()),
            portal_health_override: Arc::new(tokio::sync::RwLock::new(
                std::collections::HashMap::new(),
            )),
            dev_shed: Arc::new(tokio::sync::RwLock::new(None)),
            doorbell_receiver: Arc::new(
                crate::services::federation_doorbell::DoorbellReceiver::new(),
            ),
            doorbell_client: init_doorbell_client(),
            federation_deaf_until: Arc::new(tokio::sync::RwLock::new(None)),
            inbound_semaphore: Arc::new(tokio::sync::Semaphore::new(DEFAULT_MAX_INFLIGHT)),
            read_semaphore: Arc::new(tokio::sync::Semaphore::new(DEFAULT_MAX_INFLIGHT_READ)),
            storage_proxy_client: init_storage_proxy_client(),
            ssr_render_client: init_ssr_render_client(),
            upstream_breakers: Arc::new(crate::routes::UpstreamBreakers::default()),
            membrane_cfg: crate::server::membrane::edge_guard_config(),
            membrane_guard: std::sync::Mutex::new(crate::server::membrane::EdgeGuardStore::new(
                crate::server::membrane::edge_guard_config().window_secs,
            )),
            trusted_proxy_hops: crate::server::membrane::trusted_proxy_hops_from_env(),
            network_stage: network_stage_at_boot().0,
            stage_provenance: network_stage_at_boot().1,
            freshness_pantry: Arc::new(crate::routes::freshness::FreshnessPantry::from_env()),
        }
    }

    /// Create a new AppState with MongoDB-backed projection store
    ///
    /// This is the preferred constructor when MongoDB is available,
    /// as it properly initializes the projection store with persistence.
    pub async fn with_projection(
        args: Args,
        mongo: MongoClient,
        nats: Option<NatsClient>,
        pool: Option<Arc<WorkerPool>>,
    ) -> Result<Self, DoorwayError> {
        let router = HostRouter::new(nats.clone());
        let bootstrap = if args.bootstrap_enabled {
            Some(Arc::new(BootstrapStore::new(Some(&mongo))))
        } else {
            None
        };
        let signal = if args.signal_enabled {
            let max_clients = args.signal_max_clients.unwrap_or(DEFAULT_MAX_CLIENTS);
            let relay_id = signal_relay_id(&args);
            Some(Arc::new(SignalStore::new(
                max_clients,
                Some(&mongo),
                relay_id,
            )))
        } else {
            None
        };
        let cache = Arc::new(ContentCache::new(CacheConfig::from_env()));
        let cache_rules = Arc::new(CacheRuleStore::new());

        // Initialize projection store with MongoDB
        let projection_store =
            ProjectionStore::new(mongo.clone(), ProjectionConfig::default()).await?;
        let projection = Some(Arc::new(projection_store));

        let signing = Arc::new(SigningService::new(SigningConfig::default()));
        let tiered_cache = Arc::new(TieredBlobCache::new(TieredCacheConfig::from_env()));
        let custodian = Arc::new(CustodianService::new(CustodianServiceConfig::default()));
        let verification = Arc::new(VerificationService::default());

        // Create resolver with projection and optional conductor fallback
        // Note: zome_config is discovered at runtime when conductor connection is established
        let resolver = Arc::new(DoorwayResolver::new(projection.clone(), pool.clone(), None));

        // Delivery relay for CDN-style caching (complements agent-side cache-core)
        // Note: Write batching is handled by agent's elohim-cache-core WriteBuffer, NOT here
        let delivery_relay = Arc::new(DeliveryRelay::with_defaults());

        let peer_url_list =
            crate::services::federation::new_peer_url_list(args.federation_peers.clone());
        let cors_config = crate::cors::CorsConfig::from_args(&args);

        // Initialize app file projection cache (MongoDB-backed)
        let app_file_cache = {
            let svc = AppFileCacheService::new(&mongo, "self-negotiated".to_string());
            // Pre-populate the slug index (slug -> blob_cid) from projection store
            svc.load_slug_index().await;
            info!("App file projection cache initialized");
            Some(Arc::new(svc))
        };

        // Warm-boot shell cache (Task 3.4): the projected app's bundle-carrying
        // shell served from THIS archive — which outlives the pod — instead of a
        // per-request upstream fetch that a catching-up peer cannot answer.
        // Boot-hydrated in main.rs once the EPR router knows its mounts.
        let renderer_registry = crate::render::registry::RendererRegistry::from_env();
        let warm_shell = Arc::new(
            crate::render::warm_shell::WarmShellStore::with_oracle_and_heads(
                app_file_cache
                    .clone()
                    .map(|c| c as Arc<dyn crate::render::warm_shell::ShellArchive>),
                None,
                renderer_registry.bundle_heads(),
            ),
        );

        Ok(Self {
            args,
            mongo: Some(mongo),
            nats,
            router,
            pool,
            admin_pool: None,
            bootstrap,
            signal,
            cache,
            cache_rules,
            projection,
            signing,
            tiered_cache,
            custodian,
            verification,
            orchestrator: None,
            resolver,
            delivery_relay,
            import_config_store: Some(Arc::new(crate::services::ImportConfigStore::new())),
            zome_configs: Arc::new(dashmap::DashMap::new()),
            discovery_ready: tokio::sync::watch::channel(false).1,
            import_client: None, // Set later via set_import_client()
            debug_hub: Arc::new(routes::DebugHub::new(true)),
            conductor_registry: None,
            conductor_router: None,
            node_verifying_key: None,
            node_signing_key: None,
            peer_ids: Arc::default(),
            peer_jwks_cache: crate::services::federation::new_peer_jwks_cache(),
            zome_caller: None,
            peer_cache: crate::services::federation::new_peer_cache(),
            peer_url_list,
            p2p_health: Arc::new(tokio::sync::RwLock::new(None)),
            cors_config,
            route_registry: Arc::new(RouteRegistry::with_defaults()),
            journal_inference_available: false,
            peer_health: Arc::new(elohim_compute::PeerHealthRegistry::new()),
            request_counters: Arc::new(elohim_compute::RequestCounters::new()),
            started_at: chrono::Utc::now(),
            projection_stats_cache: Arc::new(tokio::sync::Mutex::new((
                std::time::Instant::now() - std::time::Duration::from_secs(60),
                0,
                0,
            ))),
            app_file_cache,
            cache_enabled: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            warmup_state: None,
            renderer_registry,
            // Warm-boot shell cache over the Mongo archive that already holds
            // the last reconciled bundle. Hydrated at boot in main.rs.
            warm_shell,
            render_trace_stats: Arc::new(elohim_render::RenderTraceStats::new()),
            ssr_render_breaker: crate::render::breaker::SsrRenderBreaker::new(),
            render_capability: None,
            render_semaphore: None,
            pkarr_resolver: None,
            epr_router: Arc::new(crate::projection::EprRouter::new()),
            name_routes: Arc::new(crate::services::name_routing::NameRouteTable::new()),
            public_names: Arc::new(
                crate::services::name_routing::standing::PublicNameRegistry::new(),
            ),
            sitemap_cache: Arc::new(tokio::sync::RwLock::new(None)),
            transport_manifests: Arc::new(crate::routes::TransportManifestStore::new()),
            portal_health_override: Arc::new(tokio::sync::RwLock::new(
                std::collections::HashMap::new(),
            )),
            dev_shed: Arc::new(tokio::sync::RwLock::new(None)),
            doorbell_receiver: Arc::new(
                crate::services::federation_doorbell::DoorbellReceiver::new(),
            ),
            doorbell_client: init_doorbell_client(),
            federation_deaf_until: Arc::new(tokio::sync::RwLock::new(None)),
            inbound_semaphore: Arc::new(tokio::sync::Semaphore::new(DEFAULT_MAX_INFLIGHT)),
            read_semaphore: Arc::new(tokio::sync::Semaphore::new(DEFAULT_MAX_INFLIGHT_READ)),
            storage_proxy_client: init_storage_proxy_client(),
            ssr_render_client: init_ssr_render_client(),
            upstream_breakers: Arc::new(crate::routes::UpstreamBreakers::default()),
            membrane_cfg: crate::server::membrane::edge_guard_config(),
            membrane_guard: std::sync::Mutex::new(crate::server::membrane::EdgeGuardStore::new(
                crate::server::membrane::edge_guard_config().window_secs,
            )),
            trusted_proxy_hops: crate::server::membrane::trusted_proxy_hops_from_env(),
            network_stage: network_stage_at_boot().0,
            stage_provenance: network_stage_at_boot().1,
            freshness_pantry: Arc::new(crate::routes::freshness::FreshnessPantry::from_env()),
        })
    }

    /// Set orchestrator state (called from main after orchestrator is started)
    pub fn set_orchestrator(&mut self, state: Arc<OrchestratorState>) {
        self.orchestrator = Some(state);
    }

    /// Upgrade projection store from memory-only to MongoDB-backed.
    ///
    /// Called after AppState construction when MongoDB is available.
    /// Creates indexes, then replaces the memory-only projection and rebuilds
    /// the DoorwayResolver to use the new persistent store.
    pub async fn init_projection(&mut self, mongo: &MongoClient) -> Result<(), DoorwayError> {
        let projection_store =
            ProjectionStore::new(mongo.clone(), ProjectionConfig::default()).await?;
        let projection = Some(Arc::new(projection_store));

        // Rebuild resolver with the new MongoDB-backed projection
        self.resolver = Arc::new(DoorwayResolver::new(
            projection.clone(),
            self.pool.clone(),
            None,
        ));

        self.projection = projection;
        info!("Projection store upgraded to MongoDB-backed");

        // Initialize app file projection cache now that MongoDB is available
        let svc = AppFileCacheService::new(mongo, "self-negotiated".to_string());
        svc.load_slug_index().await;
        info!("App file projection cache initialized");
        self.app_file_cache = Some(Arc::new(svc));

        // Rebuild the warm-boot shell store on the archive we just installed.
        //
        // WHY THIS LINE EXISTS. Every production AppState comes from
        // `with_pool` or `with_services` (main.rs:343/345), and BOTH construct
        // `warm_shell` as `WarmShellStore::inert()` because no archive exists
        // at construction time. Only `with_projection` ever built a live one —
        // and it has no production callers. So on every deployed doorway the
        // Task 3.4 warm-boot shell cache was dead code: an inert store's
        // `lookup_with_declared` returns `Cold` BEFORE it ever consults the hot
        // map, so `decide_shell_serve(Cold, available) = Fetch` and `/` paid a
        // full `EPR_DISPATCH_TIMEOUT_SECS` upstream fetch on EVERY request —
        // then a second one through the `SsrFallback::ProjectedEpr` arm. That
        // is the 20.751s `/` measured on elohim.host on 2026-08-21 while its
        // own `/db/content` answered in 0.114s, and those paired 10s failures
        // are what opened the endpoint-keyed breaker that then shed every route
        // on the peer.
        //
        // The archive arrives HERE, after construction, which is exactly why
        // the store must be rebuilt here. `main.rs` hydrates it further down
        // (after the EPR router knows its mounts); until now that hydrate call
        // returned 0 unconditionally, because `hydrate` short-circuits on a
        // `None` archive.
        self.bind_warm_shell_to_archive();

        Ok(())
    }

    /// Rebuild `warm_shell` on whatever archive `app_file_cache` currently
    /// holds. **Every path that installs an archive must call this**, which is
    /// why it is a named method and not an inline assignment.
    ///
    /// The invariant: `app_file_cache.is_some()` implies
    /// `warm_shell.is_archive_backed()`. Violating it does not fail loudly — it
    /// silently disables the warm-boot shell cache, which is exactly what
    /// happened for the whole of Task 3.4's deployed life.
    pub fn bind_warm_shell_to_archive(&mut self) {
        // The coherence oracle is bound HERE for the same reason the archive is:
        // it needs the configured storage upstream, which exists on `args` from
        // construction, and every path that installs an archive must produce a
        // store that can judge BOTH provenance and deliverability. A doorway
        // with no storage URL keeps the 2026-09-04 provenance-only behaviour.
        let oracle = self
            .args
            .storage_url
            .as_ref()
            .map(|url| crate::render::coherence::StorageCoherenceProbe::shared(url.clone()));
        self.warm_shell = Arc::new(
            crate::render::warm_shell::WarmShellStore::with_oracle_and_heads(
                self.app_file_cache
                    .clone()
                    .map(|c| c as Arc<dyn crate::render::warm_shell::ShellArchive>),
                oracle,
                self.renderer_registry.bundle_heads(),
            ),
        );
        info!(
            archive_backed = self.warm_shell.is_archive_backed(),
            coherence_judging = self.warm_shell.is_coherence_judging(),
            "warm-boot shell cache bound to the app-file archive"
        );
    }
}

/// Resolve the calling agent's `agent_cid` from the request's bearer token.
///
/// Returns `Some(human_id)` when:
/// - the request carries a `Bearer <token>` Authorization header AND
/// - the token validates against the JWT validator selected by `JwtValidator::from_config`
///   (the configured `JWT_SECRET` when present, else the dev placeholder — keyed
///   on secret presence, never `dev_mode`)
///
/// Returns `None` for Session Visitors (no bearer) or invalid/expired tokens.
/// Storage handlers fall
/// back to their `local_sessions`-based resolution when this header is absent.
///
/// **Alpha-substrate equivalence:** `agent_cid` is sourced from `claims.human_id`
/// today. The seeder authors AgentPeerBinding entries with
/// `agent_cid: human.id`; tests use slug-style strings. CIDv1 dag-cbor sha256
/// derivation of the Agent EPR is not enforced anywhere yet. When CIDv1
/// enforcement lands, doorway will resolve `human_id → agent_cid` once at user
/// creation, persist on UserDoc, and source from there. The wire shape
/// (`X-Agent-Cid` header) does not change.
/// Auth posture of an incoming request — what kind of session backs it
/// (or `Anonymous` if unauthenticated). Mirrors the protocol's `authModes`
/// enum exactly so the auth-mode check is a direct membership test against
/// `RenderCapabilityProfile.auth_modes`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthPosture {
    Anonymous,
    DoorwayHosted,
    StewardPresence,
}

impl AuthPosture {
    /// Wire-shape string matching the protocol enum.
    pub fn as_claim_str(&self) -> &'static str {
        match self {
            AuthPosture::Anonymous => "anonymous",
            AuthPosture::DoorwayHosted => "doorway-hosted",
            AuthPosture::StewardPresence => "steward-presence",
        }
    }
}

/// Determine an incoming request's auth posture from its headers.
/// Authorization (Bearer / API key) → `DoorwayHosted` (the protocol JWT
/// flow today). Cookie containing `steward_attestation=` → `StewardPresence`
/// (forward-compat for M5 auth-portal-convergence). Cookie containing
/// `doorway_session=` → `DoorwayHosted`. Anything else → `Anonymous`.
pub fn determine_auth_posture<B>(req: &Request<B>) -> AuthPosture {
    if req.headers().get(hyper::header::AUTHORIZATION).is_some() {
        return AuthPosture::DoorwayHosted;
    }
    if let Some(cookie) = req.headers().get(hyper::header::COOKIE) {
        if let Ok(s) = cookie.to_str() {
            if s.contains("steward_attestation=") {
                return AuthPosture::StewardPresence;
            }
            if s.contains("doorway_session=") {
                return AuthPosture::DoorwayHosted;
            }
        }
    }
    AuthPosture::Anonymous
}

/// Build a `UserCredential` for the V8 SSR fetch shim from the originating
/// HTTP request's headers. Returns None for anonymous requests.
///
/// Order: Authorization header (Bearer / API key) wins; falls back to a
/// Cookie header containing a known doorway-session marker.
/// `steward_attestation=` is also recognised as a forward-compat hook for
/// the M5 auth-portal-convergence sprint; today the session layer doesn't
/// produce that cookie shape but the shim is wire-ready.
fn build_ssr_user_credential<B>(req: &Request<B>) -> Option<crate::ssr::UserCredential> {
    if let Some(auth) = req.headers().get(hyper::header::AUTHORIZATION) {
        if let Ok(value) = auth.to_str() {
            return Some(crate::ssr::UserCredential {
                header_name: "Authorization".into(),
                header_value: value.into(),
            });
        }
    }
    if let Some(cookie) = req.headers().get(hyper::header::COOKIE) {
        if let Ok(value) = cookie.to_str() {
            if value.contains("doorway_session=") || value.contains("steward_attestation=") {
                return Some(crate::ssr::UserCredential {
                    header_name: "Cookie".into(),
                    header_value: value.into(),
                });
            }
        }
    }
    None
}

/// Build the inline JSON context the native omnibar element reads (the doorway
/// inject path). Constructs and serializes a [`elohim_render::ChromeContext`]
/// — the single typed producer struct shared with the element's `ctx.<field>`
/// consumer contract (`elohim/elohim-chrome-asset/src/omni-element.js`),
/// guarded by that crate's structural contract test. The doorway supplies what
/// the element cannot infer or wants authoritatively client-side:
/// - `slug` — the EPR address, derived from the request path (root → the landing
///   slug `elohim-host-landing`, else the last non-empty path segment), so the
///   element doesn't have to re-derive it from `window.location`.
/// - `authenticated` — whether this request carried a session/credential; the
///   element cannot determine this client-side, and it gates the account link.
///
/// `theme`/`envTier`/`buildMarker`/`nav` are intentionally LEFT to the element's
/// own client-side resolution — the doorway SSR path does not yet plumb
/// env-tier/build-marker, and inventing it here would be speculative. The
/// element fetches `/db/content/{slug}` for the theme and — on first expand —
/// resolves its NAV and the EPR's backing claims from the Category-C EPR
/// projections `GET /api/v1/epr/{slug}/{nav-context,raw}` (proxied by this same
/// doorway). Nav is SETTLED there, not a gap: the doorway once deferred nav to
/// the element while the element deferred it back to the doorway, so the links
/// never rendered; client-side resolution wins. The
/// element's defaults are sensible for the unspecified fields, so a minimal,
/// honest island is correct — `ChromeContext`'s `Option` fields stay `None` and
/// are omitted from the wire JSON (`skip_serializing_if`), keeping the shape
/// identical to the hand-built `serde_json::json!` this replaces.
fn build_chrome_context_json<B>(path: &str, req: &Request<B>) -> String {
    build_chrome_context_json_for(path, req, None)
}

/// [`build_chrome_context_json`] plus the fair-trade receipt affordance, for a
/// serve that IS a projected EPR and therefore has an exchange to account for.
///
/// The island carries only the SENTENCE and the route — never the credits
/// themselves. Two reasons, and they are the same reason: the precise form must
/// be one request away rather than the first thing said, and a shell serve must
/// not pay for a ledger read on the hot path to render one chrome line.
fn build_chrome_context_json_for<B>(
    path: &str,
    req: &Request<B>,
    receipt_for_epr: Option<&str>,
) -> String {
    const LANDING_SLUG: &str = "elohim-host-landing";
    let trimmed = path.trim_end_matches('/');
    let slug = if trimmed.is_empty() {
        LANDING_SLUG.to_string()
    } else {
        trimmed
            .rsplit('/')
            .find(|s| !s.is_empty())
            .unwrap_or(LANDING_SLUG)
            .to_string()
    };
    let authenticated = build_ssr_user_credential(req).is_some();
    let receipt = receipt_for_epr
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(|epr_id| elohim_render::ReceiptLink {
            href: crate::services::serve_receipt::receipt_header_value(epr_id),
            sentence: Some(
                "Someone kept this ready and someone put it in front of you — \
                 see who was credited for that."
                    .to_string(),
            ),
            label: None,
        });
    elohim_render::ChromeContext {
        slug,
        authenticated,
        receipt,
        ..Default::default()
    }
    .to_json()
}

/// The verified claims of THIS request, or `None` when no credential verified.
///
/// `pub(crate)` so the serving-eligibility fold
/// (`crate::services::serve_eligibility`) reads standing through the SAME
/// verification path the op-gate and the storage proxy use — one place decides
/// what a credential proves, so a serve gate cannot drift from an auth gate.
pub(crate) fn resolve_verified_claims_from_request<B>(
    state: &AppState,
    req: &Request<B>,
) -> Option<crate::auth::Claims> {
    let auth_header = req
        .headers()
        .get(hyper::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());
    let token = extract_token_from_header(auth_header)?;

    let validator = JwtValidator::from_config(
        state.args.configured_jwt_secret(),
        state.args.jwt_expiry_seconds,
    )
    .ok()?;

    let result = validator.verify_token(token);
    if !result.valid {
        return None;
    }
    result.claims
}

/// Resolve the caller's agent cid from the bearer's verified claims
/// (alpha-substrate: `claims.human_id` IS agent_cid). `pub(crate)` so the
/// identity-API forwarder (`routes::identity::handle_identity_api_request`)
/// resolves the caller the same way the registry-routed storage-proxy
/// disposition does — one resolution rule, not two — before injecting
/// `X-Agent-Cid` on the outbound hop via `ForwardCtx`.
pub(crate) fn resolve_agent_cid_from_request<B>(
    state: &AppState,
    req: &Request<B>,
) -> Option<String> {
    resolve_verified_claims_from_request(state, req).map(|c| c.human_id)
}

/// Resolve the caller's Holochain agent key from the bearer's verified claims.
///
/// The sibling of [`resolve_agent_cid_from_request`], and deliberately a
/// SEPARATE function rather than a widening of it: the two answer in different
/// identity namespaces and storage consumes them under different headers.
/// `human_id` is the doorway account id (`uhCHk…` for a hosted registrant, or a
/// canonical `human-<name>` slug when the registrant named one);
/// `agent_pub_key` is the Holochain agent key (`uhCAk…`) that
/// `humans.agent_pub_key` is expressed in.
///
/// Returns `None` for an absent/invalid bearer AND for a verified token whose
/// `agent_pub_key` is empty (legacy/visitor shapes). Empty is `None`, never
/// `Some("")` and never a `human_id` fallback: emitting an account id under
/// `X-Agent-Id` would hand storage a cross-namespace value in the one header it
/// takes VERBATIM as an agent key, which is the failure this pair exists to
/// end. `resolve_op_gate_performer_from_request` does fall back to `human_id`
/// on purpose — a gate needs a stable performer to find no grant for — and that
/// asymmetry is why these are three functions and not one.
///
/// Same C8 trust class as its sibling: sourced from the verified JWT only,
/// never from a client header.
pub(crate) fn resolve_agent_key_from_request<B>(
    state: &AppState,
    req: &Request<B>,
) -> Option<String> {
    resolve_verified_claims_from_request(state, req)
        .map(|c| c.agent_pub_key)
        .filter(|k| !k.is_empty())
}

/// Performer identity for the delegates-compute op-gate.
///
/// A `delegates-compute` grant names its `recipient` in the Holochain agent-key
/// namespace (`uhCAk…` — what `/auth/login` returns as `agentPubKey`, and what
/// the grant levers seed as `recipient`). The gate must therefore authorize the
/// verified JWT's `agent_pub_key`, NOT `claims.human_id` (the doorway-local
/// user UUID) — authorizing the UUID made every granted holder 403 with
/// "no active delegates-compute grant for (performer, capability)".
/// Tokens with an empty `agent_pub_key` (legacy/visitor shapes) fall back to
/// `human_id` so the gate still has a stable performer to correctly find no
/// grant for. Same trust class as `resolve_agent_cid_from_request` (C8: from
/// the verified JWT, never a client header).
fn resolve_op_gate_performer_from_request<B>(state: &AppState, req: &Request<B>) -> Option<String> {
    resolve_verified_claims_from_request(state, req).map(|c| {
        if c.agent_pub_key.is_empty() {
            c.human_id
        } else {
            c.agent_pub_key
        }
    })
}

/// Extract the raw Bearer token string from an `Authorization: Bearer <token>` header.
///
/// Returns `None` when the header is absent or not a Bearer scheme.
/// Used by the op-gate to forward the user's own credential to storage.
fn extract_bearer_from_req<B>(req: &Request<B>) -> Option<String> {
    let header = req
        .headers()
        .get(hyper::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())?;
    header
        .strip_prefix("Bearer ")
        .or_else(|| header.strip_prefix("bearer "))
        .map(|t| t.trim().to_string())
}

// ── delegates-compute op-gate ─────────────────────────────────────────────────
//
// Pre-dispatch gate for `POST /db/content` and `POST /db/content/bulk`
// (both routes invoke `distribute_shards` — the compute-commitment surface).
//
// Gate performs a direct call to storage's internal `POST /api/v1/authorize-operation`
// (NOT proxied through doorway's public surface — that would create a verdict-oracle
// DoS vector per Review C6). The endpoint is reached on the same `endpoint` URL the
// StorageProxy disposition carries (the internal sidecar address).
//
// Decision matrix:
//   Off     → forward without calling storage (no latency, no I/O)
//   Observe → call storage, log result, always forward
//   Enforce → call storage; allowed → forward; denied|error → 403 (fail-closed)

/// Response body from storage's `POST /api/v1/authorize-operation`.
///
/// camelCase per the Rust-to-TS boundary (storage uses `#[serde(rename_all = "camelCase")]`).
/// We only need `allowed` and `reason`; `commitmentCid` is intentionally ignored here.
#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct AuthorizeVerdict {
    allowed: bool,
    reason: String,
}

/// Outcome of the pre-dispatch op-gate decision for one request.
///
/// Pure over `(mode, method, path, verdict)` — extracted so the full matrix is
/// unit-testable without any I/O or running services.
#[derive(Debug, PartialEq, Eq)]
enum OpGateDecision {
    /// Allow the request to proceed to storage.
    Allow,
    /// Allow, but emit a tracing warning (Observe mode: would-have-denied).
    AllowWithWarn,
    /// Deny with generic 403 (Enforce mode: denied verdict or infra failure).
    Deny403,
}

/// Header carrying the doorway-verified performer to storage on the internal
/// hop (operator-runtime-surface slice 1). Stripped from every inbound request
/// and re-injected from the verified JWT — the storage-side operator verbs
/// re-authorize for themselves using this performer.
const X_ELOHIM_VERIFIED_PERFORMER: &str = "x-elohim-verified-performer";

/// Which `delegates-compute` capability (commitment `scope`) gates this
/// request, if any. Pure over `(method, path)`.
///
/// - `POST /db/content{,/bulk}` → `orchestrate-node` (Che op-gate Slice 1).
/// - `POST /api/v1/operator/reconcile` → `operator-reconcile`
///   (operator-runtime-surface slice 1; per-verb capability strings).
/// - Anything else → not gated by capability. NOTE: an *unknown*
///   `/api/v1/operator/*` path still fails closed — see
///   [`is_operator_verb_path`] at the call site.
fn op_gate_capability(method: &Method, path: &str) -> Option<&'static str> {
    if method != Method::POST {
        return None;
    }
    match path {
        "/db/content" | "/db/content/bulk" => Some("orchestrate-node"),
        "/api/v1/operator/reconcile" => Some("operator-reconcile"),
        _ => None,
    }
}

/// Operator runtime verbs live under this prefix and are ALWAYS enforced —
/// a born-gated route class with no ungated traffic to preserve, so neither
/// `DELEGATES_COMPUTE_OP_GATE=off|observe` nor `dev_mode` softens them.
fn is_operator_verb_path(path: &str) -> bool {
    path.starts_with("/api/v1/operator/")
}

/// Compute-payload custody under the hosting promise (storage
/// `api/hosted_custody.rs`). The ONE prefix besides allowed operator verbs on
/// which the doorway carries a verified performer: storage authorizes for
/// itself against the hosted-cell grant it issued; the doorway carries only
/// WHO, from the verified JWT. Pure.
pub(crate) fn is_compute_payload_path(path: &str) -> bool {
    path.starts_with("/api/v1/compute/payloads/")
}

/// The performer a compute-payload request carries: the verified session's
/// AGENT KEY only (a hosted-cell grant names an agent key as recipient), never
/// the `human_id` fallback the op-gate tolerates. `None` = no verified session
/// = no performer, and storage then refuses (the node-local token is never
/// forwarded). Pure.
pub(crate) fn compute_payload_performer(verified_agent_key: Option<&str>) -> Option<String> {
    verified_agent_key
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .map(str::to_string)
}

/// The gate mode that actually governs `path`: operator verbs force `Enforce`;
/// everything else uses the configured mode.
fn effective_op_gate_mode(configured: &OpGateMode, path: &str) -> OpGateMode {
    if is_operator_verb_path(path) {
        OpGateMode::Enforce
    } else {
        configured.clone()
    }
}

/// Compute the op-gate decision from `(mode, method, path, verdict)`.
///
/// This is the pure decision kernel — no I/O, no state.
///
/// `verdict`: `Ok(true)` = allowed, `Ok(false)` = denied, `Err(_)` = infra failure.
/// In `Enforce` mode, both `Ok(false)` and `Err(_)` produce `Deny403` (fail-closed).
/// The gate fires for the capability-gated writes named by
/// [`op_gate_capability`].
fn compute_op_gate_decision(
    mode: &OpGateMode,
    method: &Method,
    path: &str,
    verdict: &Result<bool, String>,
) -> OpGateDecision {
    // Only capability-gated writes trigger the gate.
    let is_gated_write = op_gate_capability(method, path).is_some();
    if !is_gated_write || matches!(mode, OpGateMode::Off) {
        return OpGateDecision::Allow;
    }
    match mode {
        OpGateMode::Off => OpGateDecision::Allow, // unreachable — filtered above
        OpGateMode::Observe => OpGateDecision::AllowWithWarn,
        OpGateMode::Enforce => {
            if matches!(verdict, Ok(true)) {
                OpGateDecision::Allow
            } else {
                OpGateDecision::Deny403
            }
        }
    }
}

/// Outcome of the no-verified-credential branch of the op-gate.
///
/// `compute_op_gate_decision` never sees the credential — the credential check
/// is a control-flow decision in the dispatch path. This tiny enum makes that
/// branch unit-testable in isolation.
#[derive(Debug, PartialEq, Eq)]
enum NoCredentialDecision {
    /// Forward to storage without authorizing (no performer to authorize).
    Forward,
    /// Deny with a generic 403 (fail-closed).
    Deny,
}

/// Decide the no-credential case from the mode alone.
///
/// A `POST /db/content*` with no doorway-verified performer has nothing to
/// authorize. The mode still governs the outcome: `Observe` is a non-blocking
/// shadow stage (plan D2 — log the would-deny, never block) so it forwards;
/// `Enforce` fails closed with a 403. `Off` never reaches the gate (filtered by
/// the outer guard) but maps to `Forward` for totality.
fn no_credential_decision(mode: &OpGateMode) -> NoCredentialDecision {
    match mode {
        OpGateMode::Enforce => NoCredentialDecision::Deny,
        OpGateMode::Observe | OpGateMode::Off => NoCredentialDecision::Forward,
    }
}

/// Call storage's `POST /api/v1/authorize-operation` and return the verdict.
///
/// Uses the doorway's pooled `storage_proxy_client`. The `storage_endpoint` is the
/// internal base URL (e.g. `http://elohim-storage:8090`) — NOT the public doorway
/// proxy path (that would expose a verdict-oracle, Review C6).
///
/// The user's own Bearer token is forwarded (Review D6: storage can log the requester
/// identity on its side without the doorway re-issuing a service credential).
///
/// Any transport or parse failure is returned as `Err(String)`. The caller treats
/// this as a denial in Enforce mode (fail-closed) and a logged warning in Observe.
async fn call_authorize_operation(
    client: &reqwest::Client,
    bearer: Option<&str>,
    performer: &str,
    capability: &str,
    storage_endpoint: &str,
) -> Result<AuthorizeVerdict, String> {
    let url = format!(
        "{}/api/v1/authorize-operation",
        storage_endpoint.trim_end_matches('/')
    );
    let body = serde_json::json!({
        "performer": performer,
        "capability": capability,
        // Synthetic/conservative reach for Slice 1: the content's actual reach
        // isn't plumbed through the gate yet, so we claim `commons` — the highest
        // rank, hence the strictest ceiling check (deny-safe until real reach lands).
        "reach": "commons",
        "targetEprId": null,
    });
    let mut req_builder = client.post(&url).json(&body);
    if let Some(token) = bearer {
        req_builder = req_builder.header("Authorization", format!("Bearer {token}"));
    }
    let resp = req_builder
        .send()
        .await
        .map_err(|e| format!("transport error: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "authorize-operation returned HTTP {}",
            resp.status()
        ));
    }
    resp.json::<AuthorizeVerdict>()
        .await
        .map_err(|e| format!("parse error: {e}"))
}

/// Generic 403 response for op-gate denials.
///
/// The body is intentionally vague — the denial reason is logged server-side only
/// (Review C5/security: commitment internals must not be echoed to the client).
fn make_op_gate_forbidden() -> Response<Full<Bytes>> {
    Response::builder()
        .status(StatusCode::FORBIDDEN)
        .header("Content-Type", "application/json")
        .body(Full::new(Bytes::from(
            r#"{"error":"operation not authorized"}"#,
        )))
        .unwrap()
}

// ── end op-gate helpers ───────────────────────────────────────────────────────

/// Heartbeat interval (ms): how often the MAIN runtime stamps the liveness
/// heartbeat. Must be well below `HEALTH_STALE_MS_DEFAULT` so a healthy runtime
/// keeps the heartbeat fresh between watchdog reads.
const HEARTBEAT_INTERVAL_MS: u64 = 2_000;

/// Default staleness threshold (ms): how long the MAIN runtime may go without
/// stamping the heartbeat before the watchdog declares it WEDGED and fails the
/// liveness probe (so kubelet restarts the pod). Generous enough to ride out a
/// transient full-pool park, far below the kubelet liveness budget. Override via
/// `DOORWAY_HEALTH_STALE_MS`.
const HEALTH_STALE_MS_DEFAULT: u64 = 15_000;

fn health_stale_threshold_ms() -> u64 {
    std::env::var("DOORWAY_HEALTH_STALE_MS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|&v| v > 0)
        .unwrap_or(HEALTH_STALE_MS_DEFAULT)
}

/// Pure liveness verdict: the MAIN runtime is WEDGED when it has not stamped the
/// heartbeat within `threshold_ms`. Unit-testable without a runtime.
fn main_runtime_wedged(heartbeat_age_ms: u64, threshold_ms: u64) -> bool {
    heartbeat_age_ms > threshold_ms
}

/// Spawn the liveness heartbeat task on the MAIN runtime. It stamps `heartbeat`
/// with elapsed-millis-since-`start` every `HEARTBEAT_INTERVAL_MS`. If the main
/// worker pool is fully wedged (e.g. every worker parked in a blocking syscall)
/// this task cannot run, the stamp goes stale, and the watchdog — running on its
/// own OS thread — fails the liveness probe so kubelet restarts the pod.
fn spawn_liveness_heartbeat(
    start: std::time::Instant,
    heartbeat: Arc<std::sync::atomic::AtomicU64>,
) {
    tokio::spawn(async move {
        let mut tick =
            tokio::time::interval(std::time::Duration::from_millis(HEARTBEAT_INTERVAL_MS));
        loop {
            tick.tick().await;
            heartbeat.store(
                start.elapsed().as_millis() as u64,
                std::sync::atomic::Ordering::Relaxed,
            );
        }
    });
}

/// Build the watchdog liveness response from the heartbeat age: 200 while the
/// MAIN runtime is making progress, 503 once it is wedged past `threshold_ms`.
fn watchdog_liveness_response(
    start: std::time::Instant,
    heartbeat: &std::sync::atomic::AtomicU64,
    threshold_ms: u64,
) -> Response<Full<Bytes>> {
    let last = heartbeat.load(std::sync::atomic::Ordering::Relaxed);
    let age = (start.elapsed().as_millis() as u64).saturating_sub(last);
    let wedged = main_runtime_wedged(age, threshold_ms);
    let status = if wedged {
        // The proximate trigger of the doorway self-kill restart (RCA Theory 3:
        // WEDGED precedes each restart). Record it for the durable /metrics
        // surface AND leave a Loki trace — because during a FATAL wedge the main
        // listener can't answer /metrics, so this warn! is the only signal home
        // besides the scrape target's `up == 0`.
        crate::metrics::inc_watchdog_wedged();
        warn!(
            heartbeat_age_ms = age,
            threshold_ms, "watchdog WEDGED — MAIN runtime heartbeat stale (liveness 503)"
        );
        StatusCode::SERVICE_UNAVAILABLE
    } else {
        StatusCode::OK
    };
    let body = serde_json::json!({
        "healthy": !wedged,
        "check": "main-runtime-heartbeat",
        "heartbeatAgeMs": age,
        "thresholdMs": threshold_ms,
    })
    .to_string();
    Response::builder()
        .status(status)
        .header("Content-Type", "application/json")
        .body(Full::new(Bytes::from(body)))
        .expect("infallible watchdog liveness response")
}

/// Public fallback served at `/` when no root projection handled the request.
/// Projection and federation counts do not establish why the site is unavailable:
/// other routes and a healthy substrate may still be present. Report only these
/// observed counts and link to the existing status surface for diagnosis.
/// Retain 503 + `Retry-After` rather than redirecting visitors to the operator dashboard.
fn root_unavailable_html(routes_loaded: usize, generation: u64, federation_peers: usize) -> String {
    let projection_line = if routes_loaded == 0 {
        "Projection cache: <strong>empty</strong> — no routes loaded from the storage backend yet."
            .to_string()
    } else {
        format!("Projection cache: {routes_loaded} route(s) loaded (generation {generation}).")
    };
    format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>elohim.host — site unavailable</title>
<style>
  :root {{ color-scheme: dark; }}
  html,body {{ height:100%; margin:0; }}
  body {{ display:flex; align-items:center; justify-content:center;
    background:#0e1726; color:#e8eef7;
    font:16px/1.6 system-ui,-apple-system,"Segoe UI",Roboto,sans-serif; padding:2rem; }}
  main {{ max-width:40rem; }}
  .glyph {{ font-size:2.5rem; text-align:center; }}
  h1 {{ font-size:1.4rem; font-weight:600; margin:1rem 0 .25rem; color:#f3c98b; text-align:center; }}
  .sub {{ color:#aebacb; text-align:center; margin:0 0 1.75rem; }}
  .layer {{ border:1px solid #243349; border-radius:.6rem; padding:.85rem 1.1rem; margin:.6rem 0; }}
  .layer h2 {{ font-size:.78rem; text-transform:uppercase; letter-spacing:.05em; margin:0 0 .4rem; color:#7f8fa6; font-weight:600; }}
  .up {{ color:#8fd19e; }} .unknown {{ color:#f0a868; }}
  .layer p {{ margin:.18rem 0; color:#cdd6e4; font-size:.95rem; }}
  .op {{ margin-top:1.75rem; font-size:.85rem; color:#5d6b80; text-align:center; }}
  .op a {{ color:#7f8fa6; }}
</style>
</head>
<body>
<main>
  <div class="glyph">✺</div>
  <h1>This site is not available at this address yet</h1>
  <p class="sub">This doorway has no site projection for this address.
     You can check its status below or try again later.</p>

  <div class="layer">
    <h2>This doorway &middot; web2 projection <span class="up">&#9679; up</span></h2>
    <p>Federated doorway peers: {federation_peers}</p>
    <p>{projection_line}</p>
  </div>

  <div class="layer">
    <h2>Requested site <span class="unknown">&#9679; unavailable</span></h2>
    <p>No root projection is available for <strong>/</strong>.</p>
    <p>These projection counts do not tell us why the site is unavailable.
       Other content and services may still be reachable.</p>
  </div>

  <p class="op"><a href="/status">Check doorway status</a> &nbsp;&middot;&nbsp;
     Checking this page again in 30 seconds. &nbsp;&middot;&nbsp;
     <a href="/threshold">operators &rarr; doorway dashboard</a></p>
</main>
<script>setTimeout(function(){{location.reload();}}, 30000);</script>
</body>
</html>"#
    )
}

fn root_unavailable_response(
    routes_loaded: usize,
    generation: u64,
    federation_peers: usize,
) -> Response<Full<Bytes>> {
    Response::builder()
        .status(StatusCode::SERVICE_UNAVAILABLE)
        .header("Content-Type", "text/html; charset=utf-8")
        .header("Retry-After", "30")
        .header("Cache-Control", "no-store")
        .body(Full::new(Bytes::from(root_unavailable_html(
            routes_loaded,
            generation,
            federation_peers,
        ))))
        .expect("infallible root-unavailable response")
}

#[cfg(test)]
mod compute_payload_performer_tests {
    use super::*;

    /// The verified performer rides the compute-payload prefix only, and only
    /// as the session's agent key — no session, no performer.
    #[test]
    fn compute_payload_performer_is_scoped_to_its_prefix_and_the_agent_key() {
        assert!(is_compute_payload_path(
            "/api/v1/compute/payloads/bafkr4ib6js33ihzoiymenu2ogip7x5r2cjwlcfm2rvhhidowgzg3r7wvrm"
        ));
        assert!(!is_compute_payload_path("/api/v1/compute/tasks"));
        assert!(!is_compute_payload_path("/api/v1/compute/grants"));
        assert!(!is_compute_payload_path("/api/v1/compute/payloads"));
        assert_eq!(
            compute_payload_performer(Some("uhCAkRunner")),
            Some("uhCAkRunner".to_string())
        );
        assert_eq!(compute_payload_performer(Some("  ")), None);
        assert_eq!(compute_payload_performer(None), None);
    }
}

#[cfg(test)]
mod root_unavailable_tests {
    use super::*;

    #[test]
    fn root_unavailable_is_503_designed_page_not_a_dashboard_redirect() {
        let resp = root_unavailable_response(0, 0, 0);
        assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            resp.headers()
                .get("Content-Type")
                .map(|v| v.to_str().unwrap()),
            Some("text/html; charset=utf-8")
        );
        assert_eq!(resp.headers().get("Retry-After").unwrap(), "30");
        assert_eq!(resp.headers().get("Cache-Control").unwrap(), "no-store");
        // Crucially NOT a redirect to the operator dashboard (the bug this replaces).
        assert!(resp.headers().get("Location").is_none());
    }

    #[test]
    fn missing_root_does_not_diagnose_an_outage_from_projection_counts() {
        for (routes_loaded, generation, federation_peers) in [(0, 0, 0), (7, 12, 3)] {
            let html = root_unavailable_html(routes_loaded, generation, federation_peers);
            assert!(html.contains("No root projection is available"));
            assert!(html.contains("Other content and services may still be reachable"));
            assert!(html.contains("href=\"/status\""));
            assert!(html.contains("href=\"/threshold\""));
            assert!(html.contains(&format!("Federated doorway peers: {federation_peers}")));
            // Neither an empty cache nor a missing root among other routes measures
            // conductor connectivity, absent content, or a reconnection attempt.
            assert!(!html.contains("conductor connection could not be established"));
            assert!(!html.contains("can't see the substrate"));
            assert!(!html.contains("not visible"));
            assert!(!html.contains("Humans served, content available, peer count: unknown"));
            assert!(!html.contains("Reconnecting automatically"));
            assert!(!html.contains("reconnecting to the substrate"));
            if routes_loaded == 0 {
                assert!(html.contains("Projection cache: <strong>empty</strong>"));
            } else {
                assert!(html.contains("7 route(s) loaded (generation 12)"));
            }
        }
    }
}

/// Minimal health-probe dispatch for the dedicated health WATCHDOG listener.
///
/// Serves ONLY the liveness/readiness/startup probes, with no CORS, no gate, no
/// route-registry lookup, and no synchronous blocking work. `/health` (liveness) reflects
/// whether the MAIN runtime is scheduling (heartbeat-gated), NOT this listener's
/// own liveness — so it tells the truth even though it answers from a separate
/// OS-thread runtime. `/ready` and `/startup` delegate to cached-state handlers;
/// `/health/serving` makes one bounded async observation of primary storage's
/// serving verdict. Anything else 404s.
///
/// A second listener is a second entry, so it admits the method the same way
/// the main one does ([`MethodClass`]): a HEAD probe answers with the GET's
/// status and headers and no body.
async fn handle_watchdog_probe(
    state: Arc<AppState>,
    start: std::time::Instant,
    heartbeat: Arc<std::sync::atomic::AtomicU64>,
    threshold_ms: u64,
    req: Request<Incoming>,
) -> Response<BoxBody> {
    let (req, method_class) = MethodClass::admit(req);
    let response = watchdog_probe_response(state, start, heartbeat, threshold_ms, &req).await;
    method_class.finish(to_boxed(response))
}

async fn watchdog_probe_response<B>(
    state: Arc<AppState>,
    start: std::time::Instant,
    heartbeat: Arc<std::sync::atomic::AtomicU64>,
    threshold_ms: u64,
    req: &Request<B>,
) -> Response<Full<Bytes>> {
    match (req.method(), req.uri().path()) {
        (&Method::GET, "/health") | (&Method::GET, "/healthz") => {
            watchdog_liveness_response(start, &heartbeat, threshold_ms)
        }
        (&Method::GET, "/health/startup") => routes::startup_check(Arc::clone(&state)).await,
        (&Method::GET, "/health/serving") => routes::serving_check(Arc::clone(&state)).await,
        (&Method::GET, "/ready") | (&Method::GET, "/readyz") => {
            routes::readiness_check(Arc::clone(&state))
        }
        _ => Response::builder()
            .status(StatusCode::NOT_FOUND)
            .header("Content-Type", "application/json")
            .body(Full::new(Bytes::from_static(
                br#"{"error":"health watchdog serves only /health, /ready, /health/startup"}"#,
            )))
            .expect("infallible 404"),
    }
}

#[cfg(test)]
mod watchdog_tests {
    use super::*;

    #[test]
    fn wedged_only_past_threshold() {
        assert!(!main_runtime_wedged(0, 15_000));
        assert!(!main_runtime_wedged(15_000, 15_000)); // boundary ⇒ alive
        assert!(main_runtime_wedged(15_001, 15_000));
    }

    #[test]
    fn liveness_200_when_heartbeat_fresh() {
        let start = std::time::Instant::now();
        let hb = std::sync::atomic::AtomicU64::new(start.elapsed().as_millis() as u64);
        assert_eq!(
            watchdog_liveness_response(start, &hb, 60_000).status(),
            StatusCode::OK
        );
    }

    #[test]
    fn liveness_503_when_heartbeat_stale() {
        let start = std::time::Instant::now();
        let hb = std::sync::atomic::AtomicU64::new(0); // never stamped
        std::thread::sleep(std::time::Duration::from_millis(5));
        // 5ms elapsed, heartbeat still 0, threshold 1ms ⇒ wedged.
        assert_eq!(
            watchdog_liveness_response(start, &hb, 1).status(),
            StatusCode::SERVICE_UNAVAILABLE
        );
    }
}

/// Spawn the dedicated health WATCHDOG: a probe listener on its OWN OS thread
/// with its OWN pinned tokio runtime, isolated from the main worker pool. Opt-in
/// via `DOORWAY_HEALTH_PORT` (unset ⇒ probes stay on the main listener).
///
/// This is the durable form the older shared-runtime listener's FOOTGUN comment
/// prescribed. Two properties make it a TRUE watchdog rather than a probe that
/// lies:
///   1. Its own OS-thread runtime means a FULL main-runtime worker stall (every
///      worker parked — e.g. blocking `getaddrinfo` during a conductor DNS flap,
///      the 2026-06-15 crashloop root) can never silence the probe listener.
///   2. The `/health` verdict is gated on a heartbeat the MAIN runtime stamps
///      (`spawn_liveness_heartbeat`). A genuinely wedged main runtime still FAILS
///      liveness → kubelet restarts it (restart-on-hang preserved); a transient
///      park the runtime recovers from does NOT trip a kill.
///
/// Point the manifest's livenessProbe at this port; keep readiness/startup on
/// the main `:8080` listener so they reflect real request-path serving.
fn spawn_health_listener(
    state: Arc<AppState>,
    start: std::time::Instant,
    heartbeat: Arc<std::sync::atomic::AtomicU64>,
) {
    let Some(port) = std::env::var("DOORWAY_HEALTH_PORT")
        .ok()
        .and_then(|v| v.parse::<u16>().ok())
        .filter(|&p| p > 0)
    else {
        return;
    };

    let threshold_ms = health_stale_threshold_ms();
    let mut health_addr = state.args.listen;
    health_addr.set_port(port);

    let spawned = std::thread::Builder::new()
        .name("doorway-health-wd".to_string())
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    error!(
                        "Health watchdog runtime build failed: {e} — probes stay on main listener"
                    );
                    return;
                }
            };
            rt.block_on(async move {
                let listener = match TcpListener::bind(health_addr).await {
                    Ok(l) => l,
                    Err(e) => {
                        error!(
                            "Health watchdog failed to bind {}: {} — probes stay on main listener",
                            health_addr, e
                        );
                        return;
                    }
                };
                info!(
                    "Health watchdog bound on {} (own OS-thread runtime; heartbeat-gated, stale>{}ms ⇒ wedged)",
                    health_addr, threshold_ms
                );
                loop {
                    match listener.accept().await {
                        Ok((stream, addr)) => {
                            let state = Arc::clone(&state);
                            let heartbeat = Arc::clone(&heartbeat);
                            tokio::spawn(async move {
                                let io = TokioIo::new(stream);
                                let service = service_fn(move |req: Request<Incoming>| {
                                    let state = Arc::clone(&state);
                                    let heartbeat = Arc::clone(&heartbeat);
                                    async move {
                                        Ok::<_, hyper::Error>(
                                            handle_watchdog_probe(
                                                state, start, heartbeat, threshold_ms, req,
                                            )
                                            .await,
                                        )
                                    }
                                });
                                if let Err(err) =
                                    http1::Builder::new().serve_connection(io, service).await
                                {
                                    debug!(
                                        "Health watchdog connection error from {}: {:?}",
                                        addr, err
                                    );
                                }
                            });
                        }
                        Err(e) => {
                            error!("Health watchdog accept error: {:?}", e);
                        }
                    }
                }
            });
        });

    if let Err(e) = spawned {
        error!("Failed to spawn health watchdog thread: {e} — probes stay on main listener");
    }
}

pub async fn run(state: Arc<AppState>) -> Result<(), DoorwayError> {
    // Public-name membership (campaign story 2.2): read ONCE before the first
    // request can arrive, so a doorway never answers a public name from an
    // empty reading, then refreshed in the background.
    // An empty value (hc-mesh.sh under MESH_MEMBERSHIP=0) is the same as unset.
    if let Some(dir) = state
        .args
        .membership_dir
        .clone()
        .filter(|dir| !dir.as_os_str().is_empty())
    {
        crate::services::name_routing::standing::warn_if_blind(
            &self_origins(&state.args),
            &self_doorway_id(&state.args),
        );
        crate::services::name_routing::standing::warn_if_standing_for_nothing(
            &state.args.public_names,
            &self_doorway_id(&state.args),
        );
        crate::services::name_routing::standing::start_membership_refresh(
            Arc::clone(&state.public_names),
            dir,
        )
        .await;
    }

    let listener = TcpListener::bind(state.args.listen).await?;

    info!(
        "Doorway listening on {} as node {}",
        state.args.listen, state.args.node_id
    );

    // Optional TLS listener (story 5.2 — the doorway terminates its own TLS
    // beside the plain listener above, serving the exact same router via
    // `serve_connection`). `Args::validate()` already rejected a partial
    // declaration at boot, so `tls_port` set here means cert_file/key_file
    // are both `Some` too. A present-but-invalid cert/key pair aborts boot
    // loudly — the same contract `node_identity::load_or_generate` uses for
    // DOORWAY_NODE_KEY_FILE (story 5.1) — rather than silently degrading to
    // plaintext-only. No cert issuance or rotation here (that's 5.3).
    if let Some(port) = state.args.tls_port {
        let cert_file = state
            .args
            .tls_cert_file
            .as_ref()
            .expect("Args::validate() guarantees all-or-none TLS declaration");
        let key_file = state
            .args
            .tls_key_file
            .as_ref()
            .expect("Args::validate() guarantees all-or-none TLS declaration");
        match crate::tls::load_server_config(cert_file, key_file) {
            Ok(tls_config) => {
                let mut tls_addr = state.args.listen;
                tls_addr.set_port(port);
                spawn_tls_listener(Arc::clone(&state), tls_addr, tls_config);
            }
            Err(e) => {
                error!(
                    cert = %cert_file.display(),
                    key = %key_file.display(),
                    error = %e,
                    "Failed to load TLS certificate/key pair from DOORWAY_TLS_CERT_FILE / \
                     DOORWAY_TLS_KEY_FILE; aborting boot rather than silently serving \
                     plaintext-only"
                );
                return Err(DoorwayError::Config(format!(
                    "TLS listener config invalid: {e}"
                )));
            }
        }
    }

    // Liveness watchdog (opt-in via DOORWAY_HEALTH_PORT): stamp a heartbeat from
    // the MAIN runtime and serve the liveness probe from a dedicated OS-thread
    // runtime, so a full worker-pool stall (e.g. blocking getaddrinfo during a
    // conductor DNS flap — 2026-06-15 crashloop) can't silence the probe, yet a
    // genuine wedge still restarts the pod. Point livenessProbe at the watchdog
    // port; keep readiness/startup on this main listener. See the freeze RCA.
    let liveness_start = std::time::Instant::now();
    let liveness_heartbeat = Arc::new(std::sync::atomic::AtomicU64::new(0));
    // Register the /metrics collectors and hand the metrics module the SAME
    // heartbeat atomic the watchdog stamps, so `gather_text()` can derive
    // `doorway_heartbeat_age_ms` at scrape time without a sampler task.
    crate::metrics::register_all();
    crate::metrics::set_heartbeat_handle(liveness_start, Arc::clone(&liveness_heartbeat));
    spawn_liveness_heartbeat(liveness_start, Arc::clone(&liveness_heartbeat));
    spawn_health_listener(Arc::clone(&state), liveness_start, liveness_heartbeat);

    if state.args.dev_mode {
        warn!("Development mode enabled - authentication disabled");
    }

    // Start bootstrap cleanup task if enabled
    if let Some(ref bootstrap) = state.bootstrap {
        bootstrap::store::spawn_cleanup_task(Arc::clone(bootstrap));
        info!("Bootstrap service enabled at /bootstrap/*");
    }

    // Log signal service status
    if let Some(ref signal_store) = state.signal {
        let max = state.args.signal_max_clients.unwrap_or(DEFAULT_MAX_CLIENTS);
        info!(
            "Signal service enabled at /signal/{{pubkey}} (max {} clients)",
            max
        );
        // Cross-relay signal-bus consumer (D2): deliver frames sibling relays
        // published for dests connected here. No-op on a mem bus (lone pod).
        signal::spawn_bus_consumer(Arc::clone(signal_store));
        info!(
            "Signal bus consumer started (backend: {})",
            signal_store.bus().backend_name()
        );
    }

    // Start cache cleanup task
    cache::store::spawn_cleanup_task(Arc::clone(&state.cache));
    info!(
        "Cache service enabled (max {} entries)",
        state.cache.config().max_entries
    );

    // Start tiered blob cache cleanup task (every 60 seconds)
    spawn_tiered_cleanup_task(
        Arc::clone(&state.tiered_cache),
        std::time::Duration::from_secs(60),
    );
    info!(
        "Tiered blob cache enabled (blob max: {} MB, chunk max: {} GB)",
        state.tiered_cache.config().blob_max_bytes / (1024 * 1024),
        state.tiered_cache.config().chunk_max_bytes / (1024 * 1024 * 1024)
    );

    // Start custodian health probe task (every 60 seconds)
    spawn_health_probe_task(
        Arc::clone(&state.custodian),
        std::time::Duration::from_secs(60),
    );
    info!("Custodian service enabled for P2P blob distribution");

    // Start the doorway's own hourly availability heartbeat (Class C telemetry
    // backing the /status page's 7-day strip). One write per hour; no-op
    // without Mongo, where the strip degrades to process-derived buckets.
    crate::services::self_uptime::spawn_self_heartbeat_task(Arc::clone(&state));

    // Start P2P health polling task (every 30 seconds)
    {
        let p2p_health = Arc::clone(&state.p2p_health);
        let storage_url = state
            .args
            .storage_url
            .clone()
            .unwrap_or_else(|| "http://localhost:8090".to_string());
        tokio::spawn(async move {
            let client = reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(5))
                .build()
                .unwrap_or_else(|_| reqwest::Client::new());
            let mut interval = tokio::time::interval(std::time::Duration::from_secs(30));
            loop {
                interval.tick().await;
                let url = format!("{}/p2p/status", storage_url.trim_end_matches('/'));
                match client.get(&url).send().await {
                    Ok(resp) if resp.status().is_success() => {
                        if let Ok(body) = resp.json::<serde_json::Value>().await {
                            let recon = &body["projectionReconcile"];
                            let health = crate::routes::health::P2PHealth {
                                enabled: true,
                                peer_count: body["connectedPeers"].as_u64().unwrap_or(0) as usize,
                                peer_id: body["peerId"].as_str().map(String::from),
                                caught_up: recon["caughtUp"].as_bool(),
                                converged: recon["converged"].as_bool(),
                                divergent_anchor: recon["divergentAnchor"]
                                    .as_u64()
                                    .map(|n| n as usize),
                                // Unified SyncGate verdict (additive; None on
                                // an older storage binary that lacks them).
                                sync_paused: body["syncPaused"].as_bool(),
                                sync_reasons: body["syncReasons"].as_array().map(|a| {
                                    a.iter()
                                        .filter_map(|v| v.as_str().map(String::from))
                                        .collect()
                                }),
                                ..Default::default()
                            };
                            *p2p_health.write().await =
                                Some(crate::routes::health::P2PHealthSnapshot::new(health));
                        }
                    }
                    _ => {
                        // P2P not available — clear cached health
                        *p2p_health.write().await = None;
                    }
                }
            }
        });
    }

    loop {
        match listener.accept().await {
            Ok((stream, addr)) => {
                let state = Arc::clone(&state);
                tokio::spawn(serve_connection(stream, addr, state));
            }
            Err(e) => {
                error!("Error accepting connection: {:?}", e);
            }
        }
    }
}

/// Serve one accepted connection through the shared request pipeline — CORS,
/// the R1 hop-timing instrument, and `handle_request` dispatch. Generic over
/// the transport so both the plain listener above (`TcpStream`) and the TLS
/// listener below (`tokio_rustls::server::TlsStream<TcpStream>`, story 5.2)
/// call the exact same code: the TLS listener terminates rustls and then
/// rejoins this one pipeline, so the two fronts can never diverge in routing
/// behavior — it is one router with two doors, not two routers.
async fn serve_connection<IO>(stream: IO, addr: SocketAddr, state: Arc<AppState>)
where
    IO: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let io = TokioIo::new(stream);

    let service = service_fn(move |req: Request<Incoming>| {
        let state = Arc::clone(&state);
        async move {
            // Extract CORS context at the outermost level so every
            // response — including early returns — gets CORS headers.
            let request_origin: Option<String> = req
                .headers()
                .get(hyper::header::ORIGIN)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_string());
            let cors_config = state.cors_config.clone();

            if req.method() == hyper::Method::OPTIONS {
                let resp: Result<Response<BoxBody>, hyper::Error> = Ok(to_boxed(
                    crate::cors::preflight_response(&cors_config, request_origin.as_deref()),
                ));
                return resp;
            }

            // R1 — the Chain-R PARENT hop: whole inbound request,
            // entry to response. Timed HERE, at the single call
            // site, rather than inside `handle_request`, because
            // that function has many early returns and each one
            // would need its own timer — a shape that goes stale
            // the first time someone adds a return.
            //
            // `route_class` is a CLOSED set (service | epr | ws |
            // asset), never the raw path: a path label would make
            // this series unbounded in cardinality and turn the
            // instrument into the outage it exists to prevent.
            let hop_started = std::time::Instant::now();
            let hop_route_class = crate::metrics::classify_route(req.method(), req.uri().path());
            let response = handle_request_under_names(state, addr, req).await?;
            let hop_elapsed = hop_started.elapsed();
            let hop_outcome = if response.status().is_success() {
                "ok"
            } else if response.status().as_u16() == 503 {
                // Distinguished because a shed is the dominant
                // slow path on this fleet and must not be averaged
                // into healthy serves.
                "shed"
            } else {
                "err"
            };
            crate::metrics::observe_hop(
                crate::metrics::DoorwayHop::Serve,
                hop_route_class,
                hop_outcome,
                hop_elapsed,
            );
            // Self-reported elapsed, so a downstream prober can
            // compute (client RTT - serve) without differencing
            // two clocks. Container clocks here skew by hours;
            // a timestamp-differenced residual is poison by
            // construction. Joins the existing `x-ssr-*` header
            // convention.
            let mut response = response;
            if let Ok(v) = hyper::header::HeaderValue::from_str(&format!(
                "{:.3}",
                hop_elapsed.as_secs_f64() * 1_000.0
            )) {
                response.headers_mut().insert("x-elohim-hop-serve-ms", v);
            }
            Ok(crate::cors::apply_cors_headers(
                &cors_config,
                request_origin.as_deref(),
                response,
            ))
        }
    });

    if let Err(err) = http1::Builder::new()
        .preserve_header_case(true)
        .title_case_headers(true)
        .serve_connection(io, service)
        .with_upgrades()
        .await
    {
        error!("Error serving connection from {}: {:?}", addr, err);
    }
}

/// Spawn the optional TLS listener (story 5.2 — `DOORWAY_TLS_PORT` /
/// `DOORWAY_TLS_CERT_FILE` / `DOORWAY_TLS_KEY_FILE`). Binds its own port and,
/// per accepted connection, completes the rustls handshake before handing the
/// resulting `TlsStream` to the SAME `serve_connection` pipeline the plain
/// listener uses — a second front door onto one router, not a second
/// gateway. A bind failure disables https for this boot without taking down
/// the plain listener (the cert/key pair itself was already validated by the
/// caller before this is invoked).
fn spawn_tls_listener(
    state: Arc<AppState>,
    addr: SocketAddr,
    tls_config: Arc<rustls::ServerConfig>,
) {
    let acceptor = tokio_rustls::TlsAcceptor::from(tls_config);
    tokio::spawn(async move {
        let listener = match TcpListener::bind(addr).await {
            Ok(l) => l,
            Err(e) => {
                error!(
                    "TLS listener failed to bind {}: {} — https disabled for this boot",
                    addr, e
                );
                return;
            }
        };
        info!("Doorway TLS listening on {}", addr);
        loop {
            match listener.accept().await {
                Ok((stream, peer_addr)) => {
                    let acceptor = acceptor.clone();
                    let state = Arc::clone(&state);
                    tokio::spawn(async move {
                        match acceptor.accept(stream).await {
                            Ok(tls_stream) => {
                                serve_connection(tls_stream, peer_addr, state).await;
                            }
                            Err(e) => {
                                debug!("TLS handshake failed from {}: {:?}", peer_addr, e);
                            }
                        }
                    });
                }
                Err(e) => {
                    error!("TLS listener accept error: {:?}", e);
                }
            }
        }
    });
}

/// Wisdom-as-system-auth gate check for every state-changing HTTP request.
///
/// Mirrors the logic in `gate_client::tower_layer()` (which is axum-native) for
/// doorway's hyper `service_fn` architecture. Returns:
/// - `None`                  → gate allows or path is unmapped; caller continues routing.
/// - `Some(Response<BoxBody>)` → gate declined or escalated; caller must short-circuit.
///
/// GET/HEAD/OPTIONS always return `None` (read-only, exempt from gate).
/// POST/PUT/PATCH/DELETE are checked; unmapped paths fall through (Phase 1 contract).
///
/// In DevContext the gate always returns Allow, so this function always returns `None`
/// for real traffic until ElohimActive phase is enabled.
async fn apply_gate_check(method: &Method, path: &str) -> Option<Response<BoxBody>> {
    use gate_client::{check, GateStatus};

    // Only gate state-changing verbs.
    let is_state_changing = matches!(
        method,
        &Method::POST | &Method::PUT | &Method::PATCH | &Method::DELETE
    );
    if !is_state_changing {
        return None;
    }

    // Path-based event inference (Phase 1 — see gate_client::tower module).
    // Unmapped paths fall through without a gate check.
    let event = infer_gate_event(path)?;

    let decision = match check(event).await {
        Ok(d) => d,
        Err(e) => {
            // Gate transport error — fail open with a log (Phase 2 will make this
            // configurable as fail-open vs fail-closed).
            tracing::warn!(error = %e, "gate-client transport error; failing open");
            return None;
        }
    };

    match &decision.status {
        GateStatus::Allow { .. } | GateStatus::Verdict(_) => {
            // Pass-through — caller adds x-gate-verdict header after routing.
            None
        }

        GateStatus::Decline { grounds } => {
            let body_json = serde_json::json!({
                "gate": "declined",
                "grounds": {
                    "category": grounds.category,
                    "summary": grounds.summary,
                    "principleRefs": grounds.principle_refs,
                }
            });
            let body_bytes = serde_json::to_vec(&body_json).unwrap_or_else(|_| b"{}".to_vec());
            Some(to_boxed(
                Response::builder()
                    .status(StatusCode::FORBIDDEN)
                    .header("content-type", "application/json")
                    .header("x-gate-verdict", "decline")
                    .body(Full::new(Bytes::from(body_bytes)))
                    .expect("infallible 403 gate response"),
            ))
        }

        GateStatus::Escalate { target, severity } => {
            let body_json = serde_json::json!({
                "gate": "escalated",
                "target": target,
                "severity": severity,
            });
            let body_bytes = serde_json::to_vec(&body_json).unwrap_or_else(|_| b"{}".to_vec());
            Some(to_boxed(
                Response::builder()
                    .status(StatusCode::ACCEPTED)
                    .header("content-type", "application/json")
                    .header("x-gate-verdict", "escalate")
                    .body(Full::new(Bytes::from(body_bytes)))
                    .expect("infallible 202 gate response"),
            ))
        }
    }
}

/// Infer a [`gate_client::RelationalImpactEvent`] from an HTTP path for the gate check.
///
/// Delegates to [`gate_client::infer_event_from_path`], which is the authoritative
/// source for path-to-event mapping shared by both the tower layer and this hyper
/// `service_fn` proxy. The mapping table lives in exactly one place.
///
/// Returns `None` for unmapped paths. Unknown paths fall through to the inner
/// handler without a gate check (Phase 1 contract).
fn infer_gate_event(path: &str) -> Option<gate_client::RelationalImpactEvent> {
    gate_client::infer_event_from_path(path)
}

/// True for paths that belong to doorway's own service surface and must never
/// be intercepted by the EPR router — even when a projection is registered at `/`.
///
/// These prefixes are handled by explicit match arms above the EPR check, so they
/// are guaranteed to reach their own handlers. Keeping this list exhaustive avoids
/// the scenario where `/api/v1/content` silently serves an SPA because a root
/// projection (`url_path = "/"`) matches everything.
/// Coarse path-family label for the request throughput counters (the REQUESTS
/// tile and `compute.resources.requests.byCategory` on `/status.json`).
///
/// Families mirror the dispatcher's own prefix vocabulary (`is_service_path`)
/// so a category names a surface an operator can actually reason about. Order
/// matters: the most specific prefix wins. Unknown paths land in `spa` — the
/// EPR-router / SPA-bundle fallthrough, which is genuinely what they hit.
fn request_category(path: &str) -> &'static str {
    // Probes and self-reporting surfaces — high-frequency, operationally noise.
    if path.starts_with("/health")
        || path.starts_with("/ready")
        || path == "/version"
        || path == "/metrics"
        || path.starts_with("/status")
    {
        return "probe";
    }
    if path.starts_with("/blob/") {
        return "blob";
    }
    if path.starts_with("/apps/") || path.starts_with("/chrome/") || path.starts_with("/app/") {
        return "assets";
    }
    if path.starts_with("/epr/") || path.starts_with("/epr-head/") {
        return "epr";
    }
    if path.starts_with("/api/v1/cache") {
        return "cache-api";
    }
    if path.starts_with("/api/v1/federation") || path.starts_with("/doorway/") {
        return "federation";
    }
    if path.starts_with("/auth") || path.starts_with("/threshold") {
        return "auth";
    }
    if path.starts_with("/.well-known/")
        || path.starts_with("/1.0/")
        || path.starts_with("/identity")
        || path.starts_with("/pkarr/")
    {
        return "identity";
    }
    if path.starts_with("/admin") || path.starts_with("/hc/") {
        return "admin";
    }
    if path.starts_with("/bootstrap") {
        return "bootstrap";
    }
    if path.starts_with("/signal") {
        return "signal";
    }
    if path.starts_with("/import/") {
        return "import";
    }
    if path.starts_with("/db/") || path.starts_with("/sync/") || path.starts_with("/p2p/") {
        return "storage-proxy";
    }
    if path.starts_with("/api/") {
        return "api";
    }
    if path.starts_with("/debug") {
        return "debug";
    }
    "spa"
}

fn is_service_path(path: &str) -> bool {
    // Auth paths: only auth-layer-owned paths are service paths.
    // Unowned /auth/* paths (e.g. /auth/portal) fall through to the EPR router.
    if is_auth_owned_path(path) {
        return true;
    }
    // One-shot exhaustive check: each prefix belongs to a guaranteed explicit arm in
    // handle_request. Add new service prefixes here when new explicit arms land.
    // Note: "/auth" is intentionally absent — gated above via is_auth_owned_path.
    for prefix in &[
        "/health",
        "/ready",
        "/readyz",
        // /metrics has an explicit arm; without this the EPR router (GET +
        // !is_service_path) would shadow it whenever a root projection is
        // registered — the /auth/portal incident shape.
        "/metrics",
        // /chrome/* has an explicit arm (runtime chrome static assets); same
        // shadow-guard as /metrics — keep it out of the EPR router's reach.
        "/chrome/",
        "/status",
        "/debug",
        "/admin",
        "/hc/",
        "/app/",
        "/threshold",
        "/bootstrap",
        "/signal",
        "/api/",
        "/import/",
        "/db/", // Includes the peer-selectable GET /db/p2p/adoption projection.
        // /sync/* — Automerge doc-sync proxied to storage via the route
        // registry (storage build_manifest declares /sync/v1/*). Without this
        // the EPR router (GET + !is_service_path) would shadow GET /sync to the
        // SPA bundle — the /auth/portal incident shape. FLIPPED 2026-06-27.
        "/sync/",
        "/apps/",
        "/epr-head/",
        "/epr/",
        "/blob/",
        "/pkarr/",
        "/.well-known/",
        // /p2p/* — node-local P2P sync status (storage build_manifest declares
        // GET /p2p/status, proxied via the route registry). Without this the
        // EPR router (GET + !is_service_path) shadows it to the SPA bundle —
        // the /auth/portal incident shape (the lamad SyncStatusService's JSON
        // parse then fails on the HTML body).
        "/p2p/",
        // /1.0/identifiers/* — universal-resolver DID resolution has an explicit
        // arm (did:key local, did:elohim forwarded). Without this the EPR router
        // (GET + !is_service_path) would shadow it to the SPA bundle — the
        // /auth/portal incident shape. Reserves the whole /1.0/ resolver namespace.
        "/1.0/",
    ] {
        if path == *prefix || path.starts_with(prefix) {
            return true;
        }
    }
    // Exact-match service roots that don't carry a trailing slash in requests.
    // Note: "/" is intentionally NOT listed here so the EPR router (B13) can
    // match a root projection (url_path="/") before the explicit match arm below.
    // The explicit arm still handles WebSocket upgrades on "/" (dev-mode legacy path).
    //
    // The bare-root forms below are pinned by the shared route-claims fixture
    // (`elohim/sdk/fixtures/route-claims.vectors.json` reservedPrefixes) — the
    // two-layer guard with storage's alias validator (spec §4). They mirror the
    // trailing-slash prefixes above so a bare reserved root is never a legal
    // projection mount or alias target.
    matches!(
        path,
        "/admin"
            // The runtime owns /version exactly. /version.json is an app
            // artifact and must reach the root EPR projection.
            | "/version"
            | "/status.json"
            | "/epr"
            | "/epr-head"
            | "/db"
            | "/api"
            | "/blob"
            | "/apps"
            // Bare /sync root — pinned reserved (mirrors the "/sync/" prefix
            // above and the route-claims fixture). Keeps a bare reserved root
            // from being a legal projection mount or alias target. FLIPPED 2026-06-27.
            | "/sync"
            // Bare /p2p root — pinned reserved (mirrors the "/p2p/" prefix
            // above). Keeps a bare reserved root from being a legal projection
            // mount or alias target.
            | "/p2p"
            // Only the DID service endpoints are doorway-owned under /identity.
            // The bare "/identity" and "/identity/*" SPA routes (imagodei pillar:
            // /identity/login, /identity/profile, …) must fall through to the EPR
            // router / SPA shell like /community and /account do. Claiming the
            // whole /identity subtree shadowed the entire pillar to the conductor
            // on cold load (the /auth/portal incident shape).
            | "/identity/did"
            | "/identity/did.json"
            | "/sitemap.xml"
    )
}

/// §12.1 reserved-prefix guard: a projection's `url_path` may never collide
/// with a doorway service surface (including the universal `/epr` address).
/// `"/"` is the sanctioned root mount. Note `/auth/portal` stays legal:
/// `is_service_path` only owns the exact AUTH_OWNED_PATHS under /auth.
pub(crate) fn is_reserved_url_path(url_path: &str) -> bool {
    url_path != "/" && is_service_path(url_path)
}

// ─────────────────────────────────────────────────────────────────────────────
// Routing-shakeout seams (2026-05-31 shift: doorway-routing-projection-shakeout)
//
// `is_auth_owned_path` and `derive_app_subpath` are the testable seams the
// shakeout shift hardens. They are the single source of truth for:
//   - which `/auth/*` paths the auth dispatch block (~line 1347) consumes vs.
//     which fall through to the EPR router (the `/auth/portal` un-shadow fix);
//     this predicate ALSO gates `is_service_path` so an unowned `/auth/*` is not
//     classified as a service path and the EPR router (~line 1365) gets to run.
//   - how an EPR projection `url_path` + the request path derive the storage
//     sub-path (extracted from `dispatch_to_projected_epr` so a cache-first
//     serve path can reuse identical derivation).
//
// The STUBS below are intentionally wrong (TDD red) at kickoff; the shift
// implements them. The `shakeout_tests` module is the FROZEN judge — it must not
// be edited mid-shift (agentic-developer principle 6: never edit the oracle).
// ─────────────────────────────────────────────────────────────────────────────

/// The exact set of `/auth/*` request paths the doorway auth layer owns.
/// Any `/auth/*` path NOT in this set must fall through to the EPR router so a
/// seeded projection (e.g. `imagodei-portal` at `/auth/portal`) can serve it.
///
/// MUST stay in sync with the match arms in
/// `routes::auth_routes::handle_auth_request`. (Follow-up: lift both off a shared
/// routing table so this can't drift — tracked in the shift's sprint result.)
pub(crate) const AUTH_OWNED_PATHS: &[&str] = &[
    "/auth/register",
    "/auth/login",
    "/auth/logout",
    "/auth/refresh",
    "/auth/me",
    "/auth/account",
    "/auth/close-account",
    "/auth/authorize",
    "/auth/token",
    "/auth/native-handoff",
    "/auth/session-token",
    "/auth/exchange-session",
    "/auth/portal-host",
    "/auth/export-key",
    "/auth/confirm-stewardship",
    "/auth/confirm-sovereignty",
    "/auth/recover-custody",
    "/auth/check-recovery-status",
    "/auth/activate-recovery",
    "/auth/elohim-verify/start",
    "/auth/elohim-verify/answer",
    "/auth/node-key/challenge",
    "/auth/node-key/bind",
];

#[cfg(test)]
mod auth_owned_paths_cover_the_handler {
    use super::AUTH_OWNED_PATHS;

    /// Every `/auth/*` literal a match arm in `handle_auth_request` answers is
    /// owned here; a path missing from this list falls through to the EPR
    /// router and returns 404 even though its handler exists (how the node-key
    /// routes first shipped).
    #[test]
    fn every_auth_route_arm_is_an_owned_path() {
        let src = include_str!("../routes/auth_routes.rs");
        let mut missing = Vec::new();
        for line in src.lines() {
            let t = line.trim_start();
            if !(t.starts_with("(&Method::") || t.starts_with("| (")) {
                continue;
            }
            let Some(start) = t.find("\"/auth/") else {
                continue;
            };
            let rest = &t[start + 1..];
            let Some(end) = rest.find('"') else { continue };
            let path = &rest[..end];
            if !AUTH_OWNED_PATHS.contains(&path) && !missing.contains(&path) {
                missing.push(path);
            }
        }
        assert!(
            missing.is_empty(),
            "auth_routes.rs answers these paths but AUTH_OWNED_PATHS does not own them: {missing:?}"
        );
    }
}

#[cfg(test)]
mod auth_discovery_symmetry {
    use super::AUTH_OWNED_PATHS;
    use crate::routes::auth_discovery::AuthEndpoints;

    /// Advertise/serve symmetry, enforced instead of hand-synced.
    ///
    /// `/.well-known/elohim-auth` publishes a list of endpoints an app is told
    /// it can call. AUTH_OWNED_PATHS decides which `/auth/*` paths this doorway
    /// actually answers — everything else falls through to the EPR router and is
    /// served the SPA shell. Two hand-maintained lists that must agree, and the
    /// failure is silent: the document keeps advertising a path that now returns
    /// a web page, and a client following it gets HTML where it expected JSON.
    ///
    /// The a2o scenario catches this against a running doorway; this catches it
    /// at `cargo test`, before anything is deployed to catch it on.
    #[test]
    fn every_advertised_endpoint_is_an_owned_auth_path() {
        let advertised = AuthEndpoints::current().paths();
        let orphans: Vec<&str> = advertised
            .iter()
            .copied()
            .filter(|p| !AUTH_OWNED_PATHS.contains(p))
            .collect();
        assert!(
            orphans.is_empty(),
            "the discovery document advertises {orphans:?}, which this doorway does NOT own — \
             a client following the document would be served the SPA shell instead of the auth \
             layer. Add them to AUTH_OWNED_PATHS or stop advertising them."
        );
    }
}

/// True iff the doorway auth layer owns `path` (exact match, query stripped).
pub(crate) fn is_auth_owned_path(path: &str) -> bool {
    let bare = path.split('?').next().unwrap_or(path);
    AUTH_OWNED_PATHS.contains(&bare)
}

/// True iff `sub` is a ROUTE (SPA deep-link, fallback-eligible) rather than an
/// ASSET. The shared discrimination rule (§12.2 of the pillar-EPR decomposition
/// spec): a sub-path is a ROUTE iff its FINAL segment contains no `.`; otherwise
/// it is an ASSET and a miss must stay an honest 404 (a missing hashed bundle
/// file is a real deploy bug, never masked by index.html).
///
/// Shared test vectors live at
/// `elohim/sdk/fixtures/spa-route-discrimination.vectors.json` and are consumed
/// by both this crate and elohim-storage's fallback — the two-layer drift guard.
pub(crate) fn is_spa_route_subpath(sub: &str) -> bool {
    !sub.rsplit('/').next().unwrap_or(sub).contains('.')
}

/// Derive the storage sub-path for an EPR projection from the request path, the
/// projection's `url_path` prefix, and its `entry_file` (used on bare hits).
///
/// With `spa_fallback` true, extension-less deep ROUTES (per
/// [`is_spa_route_subpath`]) resolve to `entry_file` so the SPA bootstraps and
/// its client-side router handles the deep link. ASSET sub-paths always pass
/// through verbatim so honest 404s surface. See spec §12.2.
pub(crate) fn derive_app_subpath(
    request_path: &str,
    url_path: &str,
    entry_file: &str,
    spa_fallback: bool,
) -> String {
    let sub = if url_path == "/" {
        request_path.trim_start_matches('/')
    } else {
        request_path
            .strip_prefix(url_path)
            .unwrap_or(request_path)
            .trim_start_matches('/')
    };
    // Serve entry_file for the bare mount hit and for fallback-eligible deep
    // ROUTES; ASSET sub-paths (and routes with fallback off) pass through.
    if sub.is_empty() || (spa_fallback && is_spa_route_subpath(sub)) {
        entry_file.to_string()
    } else {
        sub.to_string()
    }
}

#[cfg(test)]
mod shakeout_tests {
    use super::*;

    // ── is_auth_owned_path — the /auth/portal un-shadow contract ──────────────
    #[test]
    fn shakeout_auth_owned_login_true() {
        assert!(is_auth_owned_path("/auth/login"));
    }
    #[test]
    fn shakeout_auth_owned_me_true() {
        assert!(is_auth_owned_path("/auth/me"));
    }
    #[test]
    fn shakeout_auth_owned_portal_host_true() {
        // The real endpoint is `/auth/portal-host` — distinct from `/auth/portal`.
        assert!(is_auth_owned_path("/auth/portal-host"));
    }
    #[test]
    fn shakeout_auth_owned_verify_start_true() {
        assert!(is_auth_owned_path("/auth/elohim-verify/start"));
    }
    #[test]
    fn shakeout_auth_portal_not_owned_false() {
        // THE bug: /auth/portal must fall through to the EPR router, not 404.
        assert!(!is_auth_owned_path("/auth/portal"));
    }
    #[test]
    fn shakeout_auth_unknown_not_owned_false() {
        assert!(!is_auth_owned_path("/auth/something-unseeded"));
    }
    #[test]
    fn shakeout_auth_owned_strips_query() {
        assert!(is_auth_owned_path("/auth/login?redirect=/lamad"));
    }

    #[test]
    fn app_version_stamp_is_not_the_runtime_version_endpoint() {
        assert!(is_service_path("/version"));
        assert!(is_reserved_url_path("/version"));
        assert!(!is_service_path("/version.json"));
        assert!(!is_reserved_url_path("/version.json"));
    }

    // ── is_service_path — unowned /auth must not block the EPR router ─────────
    #[test]
    fn shakeout_service_path_owned_auth_true() {
        assert!(is_service_path("/auth/login"));
    }
    #[test]
    fn shakeout_service_path_unowned_auth_false() {
        // /auth/portal is NOT a service path → EPR router (~line 1365) fires.
        assert!(!is_service_path("/auth/portal"));
    }
    #[test]
    fn shakeout_service_path_still_guards_db() {
        // Regression guard: real service prefixes stay service paths.
        assert!(is_service_path("/db/rea_commitments"));
        assert!(is_service_path("/apps/lamad/index.html"));
    }
    #[test]
    fn shakeout_service_path_guards_metrics() {
        // /metrics MUST be a service path or the EPR router shadows it whenever a
        // root projection (url_path="/") is registered — the scrape would render
        // the SPA bundle instead of the exposition body.
        assert!(is_service_path("/metrics"));
    }
    /// T2.2 shadow-guard: the hosted-binding route MUST be a service path, or
    /// the EPR router (GET + !is_service_path) shadows it to the SPA bundle
    /// whenever a root projection is registered — the /auth/portal incident
    /// shape. A sibling doorway's JSON parse would then fail on an HTML body
    /// and every cross-doorway resolution would silently degrade to the 409.
    #[test]
    fn is_service_path_covers_hosted_binding() {
        assert!(is_service_path(
            "/api/v1/federation/hosted-binding/uhCAkAlice0001"
        ));
        // The sibling federation routes stay covered too.
        assert!(is_service_path("/api/v1/federation/doorways"));
        assert!(is_service_path("/api/v1/federation/coherence"));
    }

    #[test]
    fn shakeout_service_path_guards_chrome() {
        // /chrome/* (runtime chrome static assets — omni-element.js) MUST be a
        // service path so the EPR router doesn't shadow it with the SPA bundle
        // when a root projection is registered — same guard as /metrics.
        assert!(is_service_path("/chrome/omni-element.abc123.js"));
    }
    #[test]
    fn shakeout_service_path_guards_ssr_bundle_refresh() {
        // POST /admin/ssr-bundle/refresh (Track-4 T4-1) is covered as a service
        // path via the "/admin" prefix, so a registered root projection can
        // never shadow the admin surface. (It is POST-only, so the GET-only EPR
        // router would not shadow it regardless — this locks the coverage.)
        assert!(is_service_path("/admin/ssr-bundle/refresh"));
        // The GET half of the provisioning recovery route must not be shadowed
        // by the EPR router into the SPA bundle.
        assert!(is_service_path("/admin/provisioning/recover"));
    }
    #[test]
    fn shakeout_service_path_identity_narrowed_to_did() {
        // The imagodei SPA pillar must fall through to the EPR router / SPA shell,
        // exactly like /community and /account. Only the DID service endpoints are
        // doorway-owned. Regression guard for the cold-load /identity → conductor
        // 404 shadow (the whole pillar was unreachable by direct URL).
        assert!(!is_service_path("/identity"));
        assert!(!is_service_path("/identity/login"));
        assert!(!is_service_path("/identity/profile"));
        assert!(is_service_path("/identity/did"));
        assert!(is_service_path("/identity/did.json"));
    }
    #[test]
    fn shakeout_service_path_guards_sync() {
        // /sync/* (Automerge doc-sync, proxied to storage via the route registry)
        // MUST be a service path or the EPR router (GET + !is_service_path)
        // shadows GET /sync to the SPA bundle when a root projection is
        // registered — the /auth/portal incident shape. FLIPPED 2026-06-27.
        assert!(is_service_path("/sync/v1/elohim/docs"));
        assert!(is_service_path(
            "/sync/v1/elohim/docs/node%3Aedit-prop-1/changes"
        ));
        // Bare root is reserved too (pins it against projection-mount collision).
        assert!(is_service_path("/sync"));
        assert!(is_reserved_url_path("/sync"));
    }
    #[test]
    fn is_service_path_covers_adoption_summary() {
        assert!(is_service_path("/db/p2p/adoption"));
        assert!(is_reserved_url_path("/db/p2p/adoption"));
    }

    #[test]
    fn shakeout_service_path_guards_p2p() {
        // /p2p/* (node-local P2P sync status, proxied to storage via the route
        // registry — storage build_manifest declares GET /p2p/status) MUST be a
        // service path or the EPR router (GET + !is_service_path) shadows it to
        // the SPA bundle — the /auth/portal incident shape (the lamad
        // SyncStatusService's JSON parse then fails on the HTML body).
        assert!(is_service_path("/p2p/status"));
        // /p2p/manifests is DOORWAY-owned (explicit arms in handle_request, not
        // a storage proxy): the two-gate partner of those arms. Without this the
        // GET arm would be shadowed by the EPR router whenever a root projection
        // is registered, and a pure-iroh peer would parse an SPA bundle as its
        // peer list.
        assert!(is_service_path("/p2p/manifests"));
        // Bare root is reserved too (pins it against projection-mount collision).
        assert!(is_service_path("/p2p"));
        assert!(is_reserved_url_path("/p2p"));
    }

    #[test]
    fn service_path_guards_universal_resolver() {
        // GET /1.0/identifiers/{did} (universal-resolver DID resolution) MUST be a
        // service path or the EPR router (GET + !is_service_path) shadows it to the
        // SPA bundle when a root projection is registered — the /auth/portal
        // incident shape. Two-gate partner of the explicit arm in handle_request.
        assert!(is_service_path(
            "/1.0/identifiers/did:key:z6MkuWzukKSaEVxe76gbFYrnW7jUUftksarjkrjUwKdEp8Lr"
        ));
        assert!(is_service_path("/1.0/identifiers/did:elohim:uhCAkabcdef"));
        // The whole /1.0/ resolver namespace is reserved.
        assert!(is_service_path("/1.0/identifiers"));
        assert!(is_reserved_url_path("/1.0/identifiers"));
    }

    // ── derive_app_subpath — projection url_path → storage sub-path ───────────
    // All cases pass spa_fallback explicitly; the ROUTE/ASSET behavior is the
    // §12.2 contract (extension-less deep routes → entry_file when fallback on).
    #[test]
    fn shakeout_subpath_root_bare_uses_entry_file() {
        assert_eq!(
            derive_app_subpath("/", "/", "index.html", true),
            "index.html"
        );
    }
    #[test]
    fn shakeout_subpath_root_asset() {
        // main.js is an ASSET (dotted final segment) → passes through verbatim.
        assert_eq!(
            derive_app_subpath("/main.js", "/", "index.html", true),
            "main.js"
        );
    }
    #[test]
    fn shakeout_subpath_prefix_bare_uses_entry_file() {
        assert_eq!(
            derive_app_subpath("/lamad", "/lamad", "index.html", true),
            "index.html"
        );
    }
    #[test]
    fn shakeout_subpath_prefix_route_falls_back_to_entry_file() {
        // concept/x is a ROUTE (no dot in final segment); with spa_fallback on
        // it resolves to entry_file so the SPA bootstraps and routes client-side.
        assert_eq!(
            derive_app_subpath("/lamad/concept/x", "/lamad", "index.html", true),
            "index.html"
        );
    }
    #[test]
    fn shakeout_subpath_prefix_route_verbatim_when_fallback_off() {
        // Same ROUTE, but spa_fallback off → verbatim pass-through (no SPA serve).
        assert_eq!(
            derive_app_subpath("/lamad/concept/x", "/lamad", "index.html", false),
            "concept/x"
        );
    }
    #[test]
    fn shakeout_subpath_prefix_single_asset() {
        // main.js is an ASSET → verbatim even with spa_fallback on.
        assert_eq!(
            derive_app_subpath("/lamad/main.js", "/lamad", "index.html", true),
            "main.js"
        );
    }

    // ── is_spa_route_subpath — the shared ROUTE/ASSET rule, vector-driven ──────
    #[derive(serde::Deserialize)]
    struct RouteVector {
        #[serde(rename = "subPath")]
        sub_path: String,
        kind: String,
        note: String,
    }
    #[derive(serde::Deserialize)]
    struct RouteVectorFile {
        vectors: Vec<RouteVector>,
    }

    #[test]
    fn shakeout_is_spa_route_agrees_with_shared_vectors() {
        // The ONE shared test-vector table (two-layer drift guard, §12.2). Both
        // this crate and elohim-storage's fallback consume it via include_str!.
        let raw = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../elohim/sdk/fixtures/spa-route-discrimination.vectors.json"
        ));
        let file: RouteVectorFile =
            serde_json::from_str(raw).expect("shared spa-route vector fixture must parse");
        assert!(!file.vectors.is_empty(), "vector fixture must not be empty");
        for v in &file.vectors {
            let expected_route = match v.kind.as_str() {
                "route" => true,
                "asset" => false,
                other => panic!("unknown vector kind {:?} for {:?}", other, v.sub_path),
            };
            assert_eq!(
                is_spa_route_subpath(&v.sub_path),
                expected_route,
                "ROUTE/ASSET disagreement for {:?} (expected kind={}): {}",
                v.sub_path,
                v.kind,
                v.note
            );
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Portal-handoff routing contract (GAP-2)
//
// The steward portal-handoff reuses the EXISTING session-transfer pair —
// GET /auth/session-token (Bearer-authenticated single-use mint) and
// GET /auth/exchange-session (atomic consume → identity + portalHostUrl) —
// rather than minting a parallel mechanism. These paths MUST stay auth-owned,
// or they fall through to the EPR router and 404 (the exact bug commit
// 37c822d1c fixed for /auth/portal). The steward's storage redeems the code
// server-to-server via GET {doorway}/auth/exchange-session?session_token=…
//
// This module is intentionally SEPARATE from `shakeout_tests` above (the frozen
// oracle of the 2026-05-31 routing shakeout shift, which must not be edited).
// ─────────────────────────────────────────────────────────────────────────────
#[cfg(test)]
mod handoff_routing_tests {
    use super::*;

    #[test]
    fn session_token_mint_is_auth_owned() {
        // GET /auth/session-token must reach the auth dispatch, not the EPR router.
        assert!(is_auth_owned_path("/auth/session-token"));
    }

    #[test]
    fn exchange_session_redeem_is_auth_owned() {
        // GET /auth/exchange-session must reach the auth dispatch, not the EPR
        // router — the steward portal-handoff's server-to-server redeem depends
        // on this route resolving from any caller.
        assert!(is_auth_owned_path("/auth/exchange-session"));
    }

    #[test]
    fn handoff_paths_strip_query() {
        // exchange-session is always called with the code in the query string.
        assert!(is_auth_owned_path("/auth/session-token?from=login"));
        assert!(is_auth_owned_path(
            "/auth/exchange-session?session_token=abc"
        ));
    }

    #[test]
    fn handoff_paths_are_service_paths() {
        // is_service_path delegates to is_auth_owned_path for /auth/*; both
        // paths must classify as service paths so the EPR router does not shadow
        // them when a root projection (url_path="/") is registered.
        assert!(is_service_path("/auth/session-token"));
        assert!(is_service_path("/auth/exchange-session"));
    }

    #[test]
    fn unrelated_handoff_lookalike_not_owned() {
        // Guard the un-shadow boundary: a non-registered /auth/* lookalike must
        // still fall through to the EPR router (stays false), exactly as
        // /auth/portal does.
        assert!(!is_auth_owned_path("/auth/session-token-extra"));
        assert!(!is_auth_owned_path("/auth/exchange-session/extra"));
    }
}

/// Decide whether a proxied storage body is an HTML *page* that must carry the
/// native runtime chrome, and if so splice the omnibar context island + loader
/// into it (before `</body>`, via the same `inject_element` mechanism the SSR
/// arm uses). Returns the (possibly transformed) bytes and whether injection
/// happened (the caller uses that to mirror the SSR arm's `no-store`).
///
/// Injects ONLY for a servable page: a 2xx status AND a `text/html`
/// content-type AND a valid-UTF-8 body. Assets (`.js`/`.css`/images) and
/// non-2xx bodies flow through this same proxy and pass through byte-identical.
/// Invalid-UTF-8 `text/html` is served unmodified (an un-injectable page must
/// never fail the response). Pure (no IO) so it is unit-testable without HTTP.
fn maybe_inject_chrome(
    status: u16,
    content_type: &str,
    body: Bytes,
    chrome_context_json: &str,
) -> (Bytes, bool) {
    let is_html_page = (200..300).contains(&status)
        && content_type
            .trim()
            .to_ascii_lowercase()
            .starts_with("text/html");
    if !is_html_page {
        return (body, false);
    }
    match std::str::from_utf8(&body) {
        Ok(html) => (
            Bytes::from(elohim_render::inject_element(html, chrome_context_json)),
            true,
        ),
        Err(e) => {
            tracing::debug!(
                error = %e,
                "EPR router: text/html body is not valid UTF-8 — serving unmodified (no chrome inject)"
            );
            (body, false)
        }
    }
}

/// Whole-request timeout for an EPR-router dispatch to the cached bundle
/// (`GET /apps/{epr_id}/{sub_path}`). A healthy dispatch completes in well
/// under 100ms — this is a browser-facing serve, not a background fetch, so
/// 30s was a blocking wall for a visitor whenever the configured storage peer
/// was unreachable (e.g. alpha-b's `storage_url` pointed at a
/// transport-blocked `adam`). Applied per-request over the shared
/// `storage_proxy_client` (client default 12s), keeping the browser-facing
/// budget tighter than the general proxy budget.
const EPR_DISPATCH_TIMEOUT_SECS: u64 = 10;

/// Fast-fail response for `dispatch_to_projected_epr` when either (a) the
/// per-upstream circuit breaker is already open for `storage_url`, or (b) a
/// dispatch's connect/timeout fails outright. Delegates to the shared
/// content-negotiated shed responder (`routes::catching_up::shed_response`):
/// browser navigations get the staged recovery page, everything else keeps
/// the legacy `{"status":"catching-up","retryAfter":N}` JSON. Pure (no IO):
/// the seam the unit tests exercise.
fn epr_dispatch_shed_response(
    wants_html: bool,
    retry_after_secs: u64,
    cause: routes::catching_up::ShedCause,
) -> Response<Full<Bytes>> {
    routes::catching_up::shed_response(wants_html, retry_after_secs, cause)
}

/// The answer when this doorway holds NO servable shell for an app it is
/// mounted to serve: no warm bytes, no archive copy, and an upstream that
/// cannot be read. **A 503 with a page, never a blank 200** — the 2026-09-08
/// failure was indistinguishable from success to every automated reader,
/// because a shell that references a 404'd script is still a 200.
///
/// One line of HTML on purpose: the doorway holds no bundle to style it with,
/// and the visitor's next move is to wait, which `Retry-After` already says.
/// Pure, so the contract is unit-testable without a runtime.
fn converging_shell_response(
    retry_after_secs: u64,
    reason: &crate::render::coherence::BehindReason,
) -> Response<Full<Bytes>> {
    let body = format!(
        "<!doctype html><meta charset=\"utf-8\"><meta http-equiv=\"refresh\" \
         content=\"{retry_after_secs}\"><title>Converging</title>\
         <p>This page is converging on its current release. Retrying in {retry_after_secs}s.</p>"
    );
    let mut builder = Response::builder()
        .status(StatusCode::SERVICE_UNAVAILABLE)
        .header("content-type", "text/html; charset=utf-8")
        .header("Retry-After", retry_after_secs.to_string())
        .header("Cache-Control", "no-store")
        .header("x-epr-router", "dispatched");
    if let Ok(header) =
        hyper::header::HeaderValue::from_str(&format!("behind;{}", reason.as_wire()))
    {
        builder = builder.header("x-elohim-bundle", header);
    }
    builder
        .header(crate::routes::storage_proxy::X_ELOHIM_FRESHNESS, "amber")
        .body(Full::new(Bytes::from(body)))
        .expect("infallible converging response")
}

/// `Retry-After` for [`converging_shell_response`] — one bundle-heads tick plus
/// slack, so a client that honours it comes back after the doorway has had a
/// chance to converge rather than during the same window.
const CONVERGING_SHELL_RETRY_AFTER_SECS: u64 = 20;

/// Stock a freshly-proxied shell document into the warm-boot cache under the
/// head the fetch was ADDRESSED by. Best-effort and non-fatal: with no declared
/// head the read was necessarily slug-addressed, so there is no content address
/// to key it under and the archive write is skipped rather than inventing one.
///
/// `declared` is captured at LOOKUP time by the caller and passed in — this
/// function used to re-resolve it after the fetch, which is precisely how a
/// projection advance mid-fetch relabelled old-era bytes as the new head.
async fn stock_warm_shell(
    state: &AppState,
    projection: &elohim_views::projection::EprProjectionView,
    declared: Option<String>,
    bytes: Vec<u8>,
    content_type: &str,
) -> crate::render::warm_shell::ShellOutcome {
    crate::render::warm_shell::stock_and_return(
        &state.warm_shell,
        &projection.epr_id,
        &projection.entry_file,
        declared,
        crate::render::warm_shell::FetchedShell {
            bytes,
            content_type: content_type.to_string(),
        },
        true,
    )
    .await
}

fn judged_shell_response(
    outcome: crate::render::warm_shell::ShellOutcome,
    chrome_context_json: &str,
    if_none_match: Option<&hyper::header::HeaderValue>,
) -> Response<Full<Bytes>> {
    if let crate::render::warm_shell::ShellOutcome::Converging(reason) = &outcome {
        return converging_shell_response(CONVERGING_SHELL_RETRY_AFTER_SECS, reason);
    }
    let provenance = outcome.provenance();
    match (outcome.shell(), provenance) {
        (Some(shell), Some(provenance)) => projected_shell_response(
            shell.bytes.clone(),
            &shell.content_type,
            chrome_context_json,
            provenance,
            if_none_match,
        ),
        _ => converging_shell_response(
            CONVERGING_SHELL_RETRY_AFTER_SECS,
            &crate::render::coherence::BehindReason::StorageUnreachable,
        ),
    }
}

#[cfg(test)]
mod judged_shell_tests {
    #[test]
    fn missing_asset_reason_survives_the_converging_http_response() {
        let response = super::judged_shell_response(
            crate::render::warm_shell::ShellOutcome::Converging(
                crate::render::coherence::BehindReason::MissingAsset("main-MISSING.js".into()),
            ),
            "{}",
            None,
        );
        assert_eq!(response.status(), hyper::StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            response.headers()["x-elohim-bundle"],
            "behind;missing-asset:main-MISSING.js"
        );
        assert!(response.headers().contains_key("retry-after"));
    }
}

/// One shape for every shell the EPR dispatch serves — warm, upgraded, or
/// slug-resolved — so the chrome island, the cache-control parity and the
/// provenance marker cannot drift between arms.
///
/// **Validators, not caching (serving-edge story 6.1).** A chrome-injected page
/// carries THIS request's omnibar context — it stays `no-store`, exactly as
/// before, and gets no `ETag` at all (two requests never share one answer, so
/// there is nothing to revalidate). When chrome was NOT injected the shell is
/// the same bytes for every requester, so it gets a strong `ETag` over the
/// exact bytes served (`routes::freshness::mint_served_head`, the same
/// convention `routes::epr`'s validated GET uses — same body ⇒ same ETag on
/// every doorway, which is the point: siblings are swappable) and
/// `Cache-Control: no-cache` — revalidate every time, never served fresh by a
/// shared cache. `if_none_match` is honoured with a `304` (empty body, same
/// `ETag`, the same provenance headers as the 200 it replaces) so a client
/// that already holds this exact release pays no body cost to confirm it.
fn projected_shell_response(
    bytes: Vec<u8>,
    content_type: &str,
    chrome_context_json: &str,
    provenance: ShellProvenance,
    if_none_match: Option<&hyper::header::HeaderValue>,
) -> Response<Full<Bytes>> {
    let (body_bytes, chrome_injected) =
        maybe_inject_chrome(200, content_type, Bytes::from(bytes), chrome_context_json);
    if chrome_injected {
        // An injected page carries this request's omnibar context, so it must
        // not be shared-cached — and NOT revalidated as if two requests could
        // ever share one answer.
        let builder = Response::builder()
            .status(StatusCode::OK)
            .header("content-type", content_type)
            .header("x-epr-router", "dispatched")
            .header("cache-control", "no-store");
        return with_bundle_provenance_header(
            builder
                .body(Full::new(body_bytes))
                .expect("infallible shell response"),
            provenance,
        );
    }

    let etag = format!(
        "\"{}\"",
        crate::routes::freshness::mint_served_head(&body_bytes)
    );
    let matched = if_none_match
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| crate::routes::validators::etag_matches(v, &etag));

    if matched {
        let builder = Response::builder()
            .status(StatusCode::NOT_MODIFIED)
            .header("x-epr-router", "dispatched")
            .header("cache-control", "no-cache")
            .header("etag", etag);
        return with_bundle_provenance_header(
            builder
                .body(Full::new(Bytes::new()))
                .expect("infallible 304 shell response"),
            provenance,
        );
    }

    let builder = Response::builder()
        .status(StatusCode::OK)
        .header("content-type", content_type)
        .header("x-epr-router", "dispatched")
        .header("cache-control", "no-cache")
        .header("etag", etag);
    with_bundle_provenance_header(
        builder
            .body(Full::new(body_bytes))
            .expect("infallible shell response"),
        provenance,
    )
}

#[cfg(test)]
mod projected_shell_response_tests {
    use super::*;

    #[test]
    fn chrome_injected_html_keeps_no_store_and_carries_no_etag() {
        let resp = projected_shell_response(
            b"<html><body></body></html>".to_vec(),
            "text/html",
            "{}",
            ShellProvenance::DeclaredHead,
            None,
        );
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            resp.headers()
                .get("cache-control")
                .and_then(|v| v.to_str().ok()),
            Some("no-store")
        );
        assert!(
            resp.headers().get("etag").is_none(),
            "an injected page carries request-specific context and must never be revalidated"
        );
    }

    /// `maybe_inject_chrome` never injects into an invalid-UTF-8 `text/html`
    /// body — the realistic shape of a shell that is served but not spliced.
    #[test]
    fn non_injected_shell_gets_a_validator_and_no_cache() {
        let resp = projected_shell_response(
            vec![0xff, 0xfe, 0xfd],
            "text/html",
            "{}",
            ShellProvenance::DeclaredHead,
            None,
        );
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            resp.headers()
                .get("cache-control")
                .and_then(|v| v.to_str().ok()),
            Some("no-cache")
        );
        assert!(resp.headers().get("etag").is_some());
    }

    #[tokio::test]
    async fn matching_if_none_match_returns_304_preserving_provenance_headers() {
        let bytes = vec![0xff, 0xfe, 0xfd];
        let first = projected_shell_response(
            bytes.clone(),
            "text/html",
            "{}",
            ShellProvenance::SlugResolved,
            None,
        );
        let etag = first.headers().get("etag").cloned().expect("etag on 200");
        let bundle = first
            .headers()
            .get("x-elohim-bundle")
            .cloned()
            .expect("provenance header on 200");

        let second = projected_shell_response(
            bytes,
            "text/html",
            "{}",
            ShellProvenance::SlugResolved,
            Some(&etag),
        );
        assert_eq!(second.status(), StatusCode::NOT_MODIFIED);
        assert_eq!(second.headers().get("etag").cloned(), Some(etag));
        assert_eq!(
            second.headers().get("x-elohim-bundle").cloned(),
            Some(bundle),
            "provenance must survive onto the 304, not just the 200"
        );
        let body = second.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(body, Bytes::new(), "a 304 carries no body");
    }

    #[test]
    fn non_matching_if_none_match_returns_200_with_etag() {
        let stale = hyper::header::HeaderValue::from_static("\"stale\"");
        let resp = projected_shell_response(
            vec![0xff, 0xfe, 0xfd],
            "text/html",
            "{}",
            ShellProvenance::DeclaredHead,
            Some(&stale),
        );
        assert_eq!(resp.status(), StatusCode::OK);
        assert!(resp.headers().get("etag").is_some());
    }
}

/// The first path segment after `prefix`, or `None` when there is none.
///
/// Used to pull the ADDRESS out of a content-addressed serve path
/// (`/apps/{address}/…`, `/blob/{address}`) so the fold can ask which EPR's
/// reach governs those bytes.
fn addressed_segment<'a>(path: &'a str, prefix: &str) -> Option<&'a str> {
    let rest = path.strip_prefix(prefix)?;
    let seg = rest.split('/').next()?;
    let seg = seg.split(['?', '#']).next().unwrap_or(seg);
    (!seg.is_empty()).then_some(seg)
}

/// The byte CID a `/blob/{address}` path names, admitted by full decode
/// ([`routes::BlobAddress::parse`] = `ByteCid::parse`), or `None` when the path
/// carries no address segment. `/apps/{identifier}` keeps [`addressed_segment`]:
/// its identifier is a slug or a byte CID, and the fold resolves either.
fn addressed_blob_cid(
    path: &str,
) -> Option<Result<elohim_address::ByteCid, elohim_address::AddressError>> {
    addressed_segment(path, "/blob/").map(routes::BlobAddress::parse)
}

/// Re-ask the serving fold for a byte path addressed by an EPR ATOM (or by one
/// of its heads) rather than by a mount path.
///
/// `/apps/{slug}/…` and `/blob/{hash}` are the two paths that reach warm bytes
/// without ever consulting the EPR router: the app-file cache answers by
/// `{slug}:{file}:{hash}` out of Mongo (which outlives the pod), and a blob read
/// is pure content addressing. That is exactly the state the
/// `served-under-standing` habit names — "a cached projection keeps answering
/// anonymously after a narrowing until eviction". This closes it by resolving
/// the address back to the CURRENT projection row and folding reach + standing
/// before the bytes move.
///
/// Returns `Ok(Some(reach))` when the fold admits, `Ok(None)` when the address
/// maps to no projection this doorway holds a contract for, and `Err(response)`
/// when the fold refuses or cannot read the standing it needs.
/// That second case is deliberate and is NOT a hole in the fold: an address
/// with no contract row is not an EPR serve under a contract at all (a loose
/// blob, an asset of something this doorway never mounted), so there is no
/// reach declaration to enforce and no ledger record a refusal could point at.
/// Refusing it would be the doorway inventing a policy of its own — the very
/// thing this module exists to refuse — and would 403 every content-addressed
/// read on the box. The honest gap is named in the habit's evidence ledger:
/// a hash whose EPR this doorway does not mount is governed where it IS
/// mounted, not here.
async fn fold_for_addressed_serve<B>(
    state: &AppState,
    req: &Request<B>,
    path: &str,
    address: &str,
) -> Result<Option<String>, Box<Response<Full<Bytes>>>> {
    // 1. The address IS the atom id (the ordinary bundle case — the shell URL
    //    `projected_shell_url` mints uses `projection.epr_id` verbatim).
    let Some(projection) = (match state.epr_router.projection_for_epr_id(address) {
        Some(p) => Some(p),
        // 2. The address is a declared HEAD of a mounted atom. The slug index
        //    is in-memory, so an unknown hash costs a map walk, never a read.
        None => match state.app_file_cache.as_ref() {
            Some(cache) => match cache.slug_for_head(address).await {
                Some(slug) => state.epr_router.projection_for_epr_id(&slug),
                None => None,
            },
            None => None,
        },
    }) else {
        return Ok(None);
    };

    let standing = standing_from_request(state, req);
    match crate::services::serve_eligibility::fold_for_projection(
        state,
        path,
        &projection,
        standing,
    )
    .await
    {
        crate::services::ServeEligibility::Serve => Ok(Some(projection.reach.clone())),
        crate::services::ServeEligibility::Refuse(refusal) => Err(Box::new(
            crate::services::serve_eligibility::refusal_response(&refusal),
        )),
        crate::services::ServeEligibility::Unavailable(unavailable) => Err(Box::new(
            crate::services::serve_eligibility::standing_unavailable_response(&unavailable),
        )),
    }
}

/// Carry the already-resolved admission onto an addressed byte response.
///
/// Keeping this tiny adapter shared by `/apps/{address}` and `/blob/{address}`
/// pins the symmetry: either path states the reach that admitted it, while a
/// loose address with no mounted contract remains unstamped.
fn stamp_addressed_admission<B>(response: &mut Response<B>, admitted_reach: Option<&str>) {
    if let Some(reach) = admitted_reach {
        crate::services::stamp_admitted_standing(response, reach);
    }
}

/// Dispatch a request to a projected EPR (B13).
///
/// MVP scope (§8.1 + §8.2):
/// - `reach != "commons"` → 401 (gated reach, deferred to later shift)
/// - `mode == StewardDirect` → 501 (deferred to later shift)
/// - `mode == Cached, reach == "commons"` → proxy to storage `/apps/{epr_id}/{sub_path}`
///
/// Sub-path computation:
/// - Strip the projection's `url_path` prefix from the request path.
/// - Fall back to `entry_file` when the remainder is empty (bare prefix hit).
///
/// Upstream circuit breaker (mirrors `storage_proxy::forward_to_storage`):
/// keyed by the same base `storage_url` (trimmed, no path suffix) that
/// `forward_to_storage` uses — so a peer already tripped via the
/// storage-proxy path shares breaker state with this EPR-bundle dispatch
/// path, and vice versa. An open breaker sheds immediately, before the
/// storage GET; a completed dispatch records its outcome (D6: only
/// connect/timeout/5xx counts as failure — an expected 404 must never open
/// the breaker).
async fn dispatch_to_projected_epr(
    state: &AppState,
    request_path: &str,
    projection: elohim_views::projection::EprProjectionView,
    chrome_context_json: &str,
    wants_html: bool,
    standing: RequesterStanding,
    if_none_match: Option<hyper::header::HeaderValue>,
) -> Response<Full<Bytes>> {
    // ── THE FOLD, re-asked NOW ───────────────────────────────────────────────
    // Reach + standing, resolved against the projection row the router holds at
    // THIS moment — never a value cached beside the bytes. Everything below
    // this point is a byte path (the warm shell, the bundle proxy), and every
    // one of them used to answer from bytes alone: a collective's ruling that
    // narrowed an EPR's reach could not reach a visitor standing in front of a
    // doorway with a warm copy. It reaches them here, on the next reconcile,
    // with no restart and no eviction — cache is bytes, never permission.
    //
    // This supersedes the old anon-only gate, which 401'd every non-commons
    // reach regardless of who was asking (so a member the narrowed reach still
    // named was refused alongside the stranger) and named no term, no record
    // and no redress.
    //
    // The fold is resolved HERE, once, and the byte path below it is a separate
    // function precisely so it cannot reach the request's standing at all: the
    // only two things that leave this function are a refusal that names its
    // term, or bytes that say which reach admitted them.
    match crate::services::serve_eligibility::fold_for_projection(
        state,
        request_path,
        &projection,
        standing,
    )
    .await
    {
        crate::services::ServeEligibility::Serve => {}
        crate::services::ServeEligibility::Refuse(refusal) => {
            return crate::services::serve_eligibility::refusal_response(&refusal);
        }
        crate::services::ServeEligibility::Unavailable(unavailable) => {
            return crate::services::serve_eligibility::standing_unavailable_response(&unavailable);
        }
    }

    serve_admitted_projection_response(
        state,
        request_path,
        projection,
        chrome_context_json,
        wants_html,
        if_none_match,
    )
    .await
}

/// Serve a projection after the fold has already admitted this request.
///
/// Shared with the SSR fallback so a failed render does not ask for the same
/// membership a second time. This function takes no requester standing and
/// therefore cannot accidentally re-evaluate or widen the prior decision.
async fn serve_admitted_projection_response(
    state: &AppState,
    request_path: &str,
    projection: elohim_views::projection::EprProjectionView,
    chrome_context_json: &str,
    wants_html: bool,
    if_none_match: Option<hyper::header::HeaderValue>,
) -> Response<Full<Bytes>> {
    let reach = projection.reach.clone();
    let epr_id = projection.epr_id.clone();
    let mut response = serve_admitted_projection(
        state,
        request_path,
        projection,
        chrome_context_json,
        wants_html,
        if_none_match,
    )
    .await;
    crate::services::stamp_admitted_standing(&mut response, &reach);
    // …and WHERE the account of this serve can be read. A visit is not free and
    // it is not a favour; saying so on the way out is what keeps the exchange
    // from being something only the operator can see.
    crate::services::stamp_receipt(&mut response, &epr_id);
    response
}

/// The byte path for a projection the fold has ALREADY admitted.
///
/// Split out of [`dispatch_to_projected_epr`] so the eligibility decision and
/// the byte path are different functions: this one takes no
/// [`RequesterStanding`] and therefore cannot re-decide, widen, or skip the
/// fold, whatever it does with the bytes.
async fn serve_admitted_projection(
    state: &AppState,
    request_path: &str,
    projection: elohim_views::projection::EprProjectionView,
    chrome_context_json: &str,
    wants_html: bool,
    if_none_match: Option<hyper::header::HeaderValue>,
) -> Response<Full<Bytes>> {
    use elohim_views::projection::ProjectionMode;

    // Mode gate — MVP: only Cached is implemented. StewardDirect deferred (§8.2).
    if projection.mode != ProjectionMode::Cached {
        let body = serde_json::json!({
            "error": "steward-direct-not-implemented",
            "message": "Steward-direct projection mode is not yet implemented in this doorway."
            // TODO(B-later): open relay connection to steward_direct_endpoint and proxy bytes
        });
        return Response::builder()
            .status(StatusCode::NOT_IMPLEMENTED)
            .header("content-type", "application/json")
            .body(Full::new(Bytes::from(
                serde_json::to_vec(&body).unwrap_or_else(|_| b"{}".to_vec()),
            )))
            .expect("infallible 501 response");
    }

    // Storage URL is required to proxy to the bundle.
    let storage_url = match &state.args.storage_url {
        Some(url) => url.trim_end_matches('/').to_string(),
        None => {
            return Response::builder()
                .status(StatusCode::SERVICE_UNAVAILABLE)
                .header("content-type", "application/json")
                .body(Full::new(Bytes::from(
                    r#"{"error":"Storage URL not configured"}"#,
                )))
                .expect("infallible 503 response");
        }
    };

    // Derive the storage sub-path from the projection prefix and request path.
    let sub_path = derive_app_subpath(
        request_path,
        &projection.url_path,
        &projection.entry_file,
        projection.spa_fallback,
    );

    // A candidate-bound hostname serves only the staging declaration selected
    // by the notary election. Its content address enters the existing
    // `/apps/{address}` path; it never consults the moving slug or the converged
    // warm-shell cache. Thus absence or locally unavailable bytes cannot leak
    // the public version into the candidate name.
    let candidate_channel = projection.channel == elohim_views::projection::Channel::Candidate;
    let candidate_address = if candidate_channel {
        match state.renderer_registry.bundle_heads().get_channel(
            &projection.epr_id,
            elohim_views::projection::Channel::Candidate,
        ) {
            Some(observed) if observed.no_candidate_staged => {
                // The candidate channel's NAMED absence — one definition, shared
                // with the relay that recognises a holder's answer of the same
                // shape (`name_routing::NO_CANDIDATE_STAGED_BODY`).
                return Response::builder()
                    .status(StatusCode::NOT_FOUND)
                    .header("content-type", "application/json")
                    .body(Full::new(Bytes::from_static(
                        crate::services::name_routing::NO_CANDIDATE_STAGED_BODY.as_bytes(),
                    )))
                    .expect("infallible candidate 404");
            }
            Some(observed) => match observed.browser {
                Some(address) => Some(address),
                None => {
                    return Response::builder()
                        .status(StatusCode::SERVICE_UNAVAILABLE)
                        .header("content-type", "application/json")
                        .body(Full::new(Bytes::from(
                            r#"{"error":"candidate-bytes-unavailable"}"#,
                        )))
                        .expect("infallible candidate 503");
                }
            },
            None => {
                return Response::builder()
                    .status(StatusCode::SERVICE_UNAVAILABLE)
                    .header("content-type", "application/json")
                    .body(Full::new(Bytes::from(
                        r#"{"error":"candidate-head-unobserved"}"#,
                    )))
                    .expect("infallible candidate 503");
            }
        }
    } else {
        None
    };

    // Warm-boot shell cache (Task 3.4), SHELL DOCUMENT ONLY. A browser
    // navigation resolves to the projection's entry file; that document is the
    // one thing a person cannot be served without, and it is exactly what the
    // Mongo-backed archive already holds from the last reconciliation. Serving
    // it from there is what keeps `/` answering 200 through the upstream's
    // catch-up window instead of riding a doomed EPR_DISPATCH_TIMEOUT_SECS
    // fetch and then shedding. Assets (.js/.css/images) and every other
    // sub-path fall through to the unchanged proxy below, so the honest-shed
    // contract for data reads is untouched.
    // The head this dispatch classified against, captured ONCE. It addresses
    // the upstream read below and keys the stock — a slug is a moving pointer,
    // so the two must never be resolved separately.
    let mut shell_head: Option<String> = None;
    if sub_path == projection.entry_file && candidate_address.is_none() {
        use crate::render::warm_shell::{FetchBudget, ShellPlan};
        // `would_shed` is a READ. The obvious `is_open` is a gate: it consumes
        // the one half-open trial, and this planner has no guard to record an
        // outcome with — so it would steal the trial from the `begin()` caller
        // a few lines below and leave the breaker shedding every route on the
        // peer. (2026-08-20: that is exactly what latched elohim.host.)
        let upstream_available = !state.upstream_breakers.would_shed(&storage_url);
        // ONE decision site, shared with the SSR path's `resolve_shell` — and
        // one ATOMIC upgrade claim, so concurrent `/` requests cannot all
        // launch the same upgrade.
        let decision = crate::render::warm_shell::plan_shell_serve(
            &state.warm_shell,
            &projection.epr_id,
            &projection.entry_file,
            upstream_available,
        )
        .await;
        shell_head = decision.declared.clone();
        match decision.plan {
            ShellPlan::ServeWarm => {
                let outcome = crate::render::warm_shell::serve_held(
                    &state.warm_shell,
                    decision.warm,
                    decision.incoherence,
                    upstream_available,
                )
                .await;
                return judged_shell_response(outcome, chrome_context_json, if_none_match.as_ref());
            }
            ShellPlan::UpgradeThenWarm => {
                // We already hold a serviceable answer, so this read gets the
                // TIGHT upgrade budget, and its failure is OUR problem, never
                // the visitor's: a hash-addressed 404 (storage has not
                // extracted that head yet), a 503, or a timeout must fall back
                // to the bytes in hand. Falling through to the ordinary 10s
                // proxy handed those statuses straight to the browser.
                let shell_url =
                    projected_shell_url(&storage_url, &projection, shell_head.as_deref());
                let upgraded = fetch_shell_from_upstream(
                    state,
                    &storage_url,
                    &shell_url,
                    FetchBudget::Upgrade,
                )
                .await;
                let outcome = match upgraded {
                    Some(fresh) => {
                        stock_warm_shell(
                            state,
                            &projection,
                            shell_head.clone(),
                            fresh.bytes,
                            &fresh.content_type,
                        )
                        .await
                    }
                    None => {
                        crate::render::warm_shell::serve_held(
                            &state.warm_shell,
                            decision.warm,
                            decision.incoherence,
                            upstream_available,
                        )
                        .await
                    }
                };
                return judged_shell_response(outcome, chrome_context_json, if_none_match.as_ref());
            }
            // COLD + upstream unavailable: this doorway holds NOTHING for an
            // app it is mounted to serve, and cannot read one. Say so now with
            // a converging page — falling through to the proxy below spends a
            // breaker trial to arrive at the same 503, and on the arm where the
            // breaker is closed but the archive empty it could hand a visitor a
            // 200 whose shell nothing has judged.
            ShellPlan::Shed => {
                let reason = decision
                    .incoherence
                    .clone()
                    .unwrap_or(crate::render::coherence::BehindReason::StorageUnreachable);
                tracing::warn!(
                    request_path = %request_path,
                    epr_id = %projection.epr_id,
                    reason = %reason.class(),
                    "EPR router: no coherent shell to serve — converging 503"
                );
                return converging_shell_response(CONVERGING_SHELL_RETRY_AFTER_SECS, &reason);
            }
            // COLD with a readable upstream. Keeps the existing full-budget
            // proxy below, whose status pass-through is what lets a genuine 404
            // reach the browser as a 404 instead of a shed.
            ShellPlan::Fetch => {}
        }
    }

    // Proxy to storage's /apps/{address}/{sub_path} — the existing bundle-serving surface.
    // Storage's slug_index and AppFileCacheService handle caching; doorway proxies, not owns.
    //
    // Doorway is contract-authoritative for `spa_fallback` (§12.2). Storage's
    // safety-net fallback defaults ON (so tauri-direct deep links work with no
    // doorway in the loop). When this projection opts out, propagate the
    // decision via `?spaFallback=0` so storage's convention layer honours it and
    // the two layers stay consistent.
    // Address the SHELL read by the head captured above (the same binding
    // `routes/apps.rs::resolved_app_path` makes), so the bytes that come back
    // are provably the bytes of the head they will be stocked under. Browser
    // ASSETS must use the same release as the shell this doorway can
    // actually serve. Prefer a proven, non-empty warm-shell head: while a new
    // declaration is unavailable or incoherent, `/` deliberately serves that
    // held shell, and sending its hashed asset names to the newer declaration
    // recreates the blank-page failure this binding closes. With no warm shell,
    // use the declared head; with neither, preserve the legacy slug fallback. An
    // unbound warm shell also uses the slug because it proves no address.
    //
    // This is a stable-head decision for THIS asset request. It does not claim
    // atomicity across a hot-head swap between an earlier HTML response and this
    // later request; the shell cache's held-head behavior is the local continuity
    // guarantee available at this unversioned root URL.
    // Extension-less non-asset paths keep their existing semantics.
    let asset_head = if candidate_address.is_none()
        && sub_path != projection.entry_file
        && !is_spa_route_subpath(&sub_path)
    {
        let (_, warm, declared) = state
            .warm_shell
            .lookup_with_declared(&projection.epr_id, &projection.entry_file)
            .await;
        match warm {
            Some(shell) if shell.head_bound && !shell.blob_cid.is_empty() => Some(shell.blob_cid),
            // These are the bytes the shell path may hold and serve, but they
            // prove no content address. A declaration beside them cannot safely
            // label them, so retain the moving-slug fallback for this legacy
            // state instead of inventing a binding.
            Some(_) => None,
            None => declared,
        }
    } else {
        None
    };
    let dispatch_address = candidate_address
        .or(shell_head.clone().or(asset_head))
        .unwrap_or_else(|| projection.epr_id.clone());
    let storage_apps_path = if projection.spa_fallback {
        format!("{}/apps/{}/{}", storage_url, dispatch_address, sub_path)
    } else {
        format!(
            "{}/apps/{}/{}?spaFallback=0",
            storage_url, dispatch_address, sub_path
        )
    };

    tracing::debug!(
        request_path = %request_path,
        epr_id = %projection.epr_id,
        storage_url = %storage_apps_path,
        "EPR router dispatching to cached bundle"
    );

    // Per-upstream breaker (Pillar 2 layer 4): consulted IMMEDIATELY before
    // send, exactly like `forward_to_storage`, and keyed by the same base
    // `storage_url` (not the full `/apps/{epr_id}/{sub_path}` bundle path) so
    // the two dispatch paths share one breaker per storage peer. Circuit-open
    // sheds WITHOUT calling storage — this is what makes a blocked peer (e.g.
    // adam on alpha-b) fast-fail here too, instead of riding the full
    // dispatch timeout on every visitor request.
    // The RAII guard resolves an outcome on every terminal path — including the
    // one that never runs, when this request future is dropped mid-send.
    let trial = match state.upstream_breakers.begin(&storage_url) {
        Some(t) => t,
        None => {
            tracing::warn!(
                target: "upstream_shed",
                counter = "doorway_upstream_breaker_open_total",
                storage_url = %storage_url,
                epr_id = %projection.epr_id,
                "EPR router: upstream circuit OPEN — shedding without calling storage (503 + Retry-After)"
            );
            crate::metrics::inc_breaker_open();
            return epr_dispatch_shed_response(
                wants_html,
                crate::routes::upstream_health::UPSTREAM_CIRCUIT_COOLDOWN_SECS,
                routes::catching_up::upstream_cause(&state.upstream_breakers, &storage_url),
            );
        }
    };

    match state
        .storage_proxy_client
        .get(&storage_apps_path)
        .timeout(std::time::Duration::from_secs(EPR_DISPATCH_TIMEOUT_SECS))
        .send()
        .await
    {
        Ok(resp) => {
            let status = resp.status();
            let content_type = resp
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("application/octet-stream")
                .to_string();
            let cache_control = resp
                .headers()
                .get(reqwest::header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_string());
            match resp.bytes().await {
                Ok(body_bytes) => {
                    // Record-once terminal outcome (D6, mirrors forward_to_storage):
                    // classify by status — 2xx/4xx (incl. an expected 404 blob/route
                    // miss) never opens the breaker; only 429/5xx counts as failure.
                    trial.record(
                        crate::routes::storage_proxy::ProxyOutcome::classify(status.as_u16())
                            != crate::routes::storage_proxy::ProxyOutcome::Failure,
                    );
                    // Warm-boot shell cache write-on-fetch: a clean read of the
                    // shell document is what makes the NEXT catch-up window
                    // survivable. Stocked PRE-injection — the chrome island is
                    // request-specific and must never be baked into the archive.
                    // A non-2xx (a 404 for a hash storage has not extracted
                    // yet, say) stocks NOTHING — never invent a shell for a
                    // head we could not read.
                    if status.is_success()
                        && sub_path == projection.entry_file
                        && !candidate_channel
                    {
                        let outcome = stock_warm_shell(
                            state,
                            &projection,
                            shell_head.clone(),
                            body_bytes.to_vec(),
                            &content_type,
                        )
                        .await;
                        return judged_shell_response(
                            outcome,
                            chrome_context_json,
                            if_none_match.as_ref(),
                        );
                    }
                    // Native runtime chrome: an HTML page served via this proxy is
                    // an EPR-router HTML serve (the landing `/`, a pillar mount),
                    // and must carry the omnibar trust surface — the same island
                    // the SSR arm splices. Assets (.js/.css/images) flow through
                    // this same function and pass through byte-identical.
                    let (body_bytes, chrome_injected) = maybe_inject_chrome(
                        status.as_u16(),
                        &content_type,
                        body_bytes,
                        chrome_context_json,
                    );
                    let mut builder = Response::builder()
                        .status(status.as_u16())
                        .header("content-type", &content_type)
                        .header("x-epr-router", "dispatched");
                    // Cache-control parity with the SSR arm: an injected page
                    // carries the request-specific omnibar context (the
                    // `authenticated` flag), so it must not be shared-cached —
                    // mirror `ssr_html_response_with_observability`'s `no-store`.
                    // Untouched bytes (assets, non-HTML, non-2xx) keep storage's
                    // cache-control unchanged.
                    if chrome_injected {
                        builder = builder.header("cache-control", "no-store");
                    } else if let Some(cc) = cache_control {
                        builder = builder.header("cache-control", cc);
                    }
                    builder
                        .body(Full::new(body_bytes))
                        .expect("infallible EPR proxy response")
                }
                Err(e) => {
                    tracing::warn!(
                        epr_id = %projection.epr_id,
                        error = %e,
                        "EPR router: failed to read storage response body"
                    );
                    // A response arrived (connect succeeded) but the body stream
                    // failed mid-read — still a real upstream failure, so it must
                    // count toward the breaker even though this isn't the
                    // connect/timeout hang this fix targets.
                    trial.record(false);
                    Response::builder()
                        .status(StatusCode::BAD_GATEWAY)
                        .header("content-type", "application/json")
                        .body(Full::new(Bytes::from(r#"{"error":"storage read failed"}"#)))
                        .expect("infallible 502 response")
                }
            }
        }
        Err(e) => {
            // Connect/timeout failure — the class this fix targets (a blocked
            // peer like alpha-b's adam). Record the breaker failure (D6: this
            // always counts) and shed fast with the same 503 + Retry-After
            // shape as the breaker-open branch above, instead of the previous
            // bare 502 (which cost nothing extra to return quickly, but gave
            // the caller no retry signal after riding the full dispatch
            // timeout).
            tracing::warn!(
                epr_id = %projection.epr_id,
                storage_url = %storage_apps_path,
                error = %error_with_source_chain(&e),
                "EPR router: storage request failed (connect/timeout) — recording breaker failure and shedding"
            );
            trial.record(false);
            epr_dispatch_shed_response(
                wants_html,
                crate::routes::upstream_health::UPSTREAM_CIRCUIT_COOLDOWN_SECS,
                routes::catching_up::upstream_cause(&state.upstream_breakers, &storage_url),
            )
        }
    }
}

#[cfg(test)]
mod epr_dispatch_breaker_tests {
    use super::*;

    // `dispatch_to_projected_epr` itself is async, requires a live `AppState`
    // (storage_url, storage_proxy_client) and an actual upstream to exercise the
    // send()/bytes() branches — heavy scaffolding for little marginal
    // coverage over the already-tested `UpstreamBreakers::is_open`/`record`
    // (see `routes::upstream_health` unit tests: `opens_after_threshold_then_sheds`,
    // `success_keeps_closed`, `distinct_endpoints_isolated`) and
    // `ProxyOutcome::classify`'s D6 rule (`routes::storage_proxy` unit test
    // `proxy_outcome_classifies_failures`). What IS new and pure in this change —
    // and therefore what these tests cover — is the fast-fail response this
    // fix returns on both the breaker-open shed and the connect/timeout-error
    // paths, plus the tightened timeout constant.

    fn test_cause() -> routes::catching_up::ShedCause {
        routes::catching_up::ShedCause::Upstream {
            endpoint: "http://storage:8090".to_string(),
            circuit: "open".to_string(),
            error_streak: 3,
        }
    }

    #[tokio::test]
    async fn shed_response_is_503_with_retry_after_and_catching_up_body() {
        let resp = epr_dispatch_shed_response(false, 30, test_cause());
        assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            resp.headers()
                .get("Retry-After")
                .and_then(|v| v.to_str().ok()),
            Some("30")
        );
        assert_eq!(
            resp.headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok()),
            Some("application/json")
        );
        let body = resp.into_body().collect().await.unwrap().to_bytes();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["status"], "catching-up");
        assert_eq!(json["retryAfter"], 30);
    }

    #[tokio::test]
    async fn shed_response_propagates_the_given_retry_after() {
        // Distinct from the default test above: proves the value isn't
        // hardcoded — a caller-supplied cooldown (e.g. an upstream Retry-After
        // in a future extension) round-trips into both the header and body.
        let resp = epr_dispatch_shed_response(false, 7, test_cause());
        assert_eq!(
            resp.headers()
                .get("Retry-After")
                .and_then(|v| v.to_str().ok()),
            Some("7")
        );
        let body = resp.into_body().collect().await.unwrap().to_bytes();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["retryAfter"], 7);
    }

    #[test]
    #[allow(
        clippy::assertions_on_constants,
        reason = "the const relation IS the pinned invariant"
    )]
    fn dispatch_timeout_is_tightened_well_under_the_old_30s_wall() {
        // The regression this fix closes: a per-request .timeout() override
        // silently widened past the 10s browser-facing budget, back up to a
        // full 30s wall on every dispatch to an unreachable storage peer.
        assert_eq!(EPR_DISPATCH_TIMEOUT_SECS, 10);
        assert!(EPR_DISPATCH_TIMEOUT_SECS < 30);
    }

    fn shell_projection(spa_fallback: bool) -> elohim_views::projection::EprProjectionView {
        use elohim_views::projection::{EprProjectionView, ProjectionMode};
        EprProjectionView {
            commitment_id: "test".into(),
            epr_id: "elohim-host-landing".into(),
            doorway_id: "doorway:test".into(),
            url_path: "/".into(),
            hostnames: vec![],
            channel: elohim_views::projection::Channel::Converged,
            mode: ProjectionMode::Cached,
            reach: "commons".into(),
            base_href: "/".into(),
            entry_file: "index.html".into(),
            spa_fallback,
            redirects_from: vec![],
            redirect_templates: vec![],
            route_claims: None,
            preview_epr_ref: None,
            gate_hints: vec![],
            dead_end: false,
            steward_direct_endpoint: None,
            responsive_reach: None,
            hosting_agreement_id: None,
            seeded_at: "2026-06-06T00:00:00Z".into(),
            seeded_by: "test".into(),
        }
    }

    #[derive(Default)]
    struct AssetBindingArchive {
        declared: Option<String>,
        latest: Option<crate::render::warm_shell::ArchivedShell>,
        stored: std::sync::Mutex<Option<crate::render::warm_shell::ArchivedShell>>,
    }

    #[async_trait::async_trait]
    impl crate::render::warm_shell::ShellArchive for AssetBindingArchive {
        async fn declared_blob_cid(&self, _slug: &str) -> Option<String> {
            self.declared.clone()
        }

        async fn load(
            &self,
            _slug: &str,
            _file_path: &str,
            blob_cid: &str,
        ) -> Option<crate::render::warm_shell::ArchivedShell> {
            self.stored
                .lock()
                .unwrap()
                .as_ref()
                .filter(|shell| shell.blob_cid == blob_cid)
                .cloned()
                .or_else(|| {
                    self.latest
                        .as_ref()
                        .filter(|shell| shell.blob_cid == blob_cid)
                        .cloned()
                })
        }

        async fn load_latest(
            &self,
            _slug: &str,
            _file_path: &str,
        ) -> Option<crate::render::warm_shell::ArchivedShell> {
            self.stored.lock().unwrap().clone().or(self.latest.clone())
        }

        async fn store(
            &self,
            _slug: &str,
            _file_path: &str,
            _blob_cid: &str,
            _content_type: &str,
            _bytes: Vec<u8>,
        ) {
            *self.stored.lock().unwrap() = Some(crate::render::warm_shell::ArchivedShell {
                blob_cid: _blob_cid.to_string(),
                content_type: _content_type.to_string(),
                bytes: _bytes,
                head_bound: true,
            });
        }
    }

    fn asset_binding_state(storage_url: &str, archive: Arc<AssetBindingArchive>) -> AppState {
        use crate::config::Args;
        use clap::Parser;

        let mut args = Args::parse_from(["doorway", "--listen", "127.0.0.1:0"]);
        args.storage_url = Some(storage_url.to_string());
        let mut state = AppState::new(args);
        state.warm_shell = Arc::new(
            crate::render::warm_shell::WarmShellStore::with_oracle_and_heads(
                Some(archive),
                None,
                state.renderer_registry.bundle_heads(),
            ),
        );
        state
    }

    fn accept_browser_head(state: &AppState, browser: &str) {
        use crate::render::bundle_heads::{ChannelHead, HeadDoc};
        state.renderer_registry.bundle_heads().record(
            "elohim-host-landing",
            elohim_views::projection::Channel::Converged,
            &ChannelHead::Resolved(HeadDoc {
                browser: Some(browser.into()),
                server: Some("server-new".into()),
                staging_declaration: None,
            }),
        );
    }

    async fn hydrate_asset_binding_shell(state: &AppState) {
        state
            .warm_shell
            .hydrate(&[("elohim-host-landing".into(), "index.html".into())])
            .await;
    }

    // ── the serving fold, on the byte paths ─────────────────────────────────

    /// THE NAMED GAP, closed and pinned. The holder has the shell warm and can
    /// answer without asking anyone anything — the exact state in which a
    /// narrowing used to go unnoticed, because nothing in the byte path ever
    /// asked again.
    ///
    /// Two serves, ONE process, ONE warm archive. Between them nothing happens
    /// except the router's reconcile replacing the projection row with a
    /// narrowed reach — no restart, no eviction, no cache invalidation. The
    /// second serve must refuse the same anonymous visitor the first one
    /// served, and the bytes must STILL be held afterwards: curing this by
    /// forgetting would refuse identically and would prove the opposite of what
    /// this asserts. Cache is bytes, never permission.
    #[tokio::test]
    async fn a_narrowed_reach_stops_the_warm_copy_answering_with_no_restart_and_no_eviction() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let storage = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/apps/head-warm/index.html"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("content-type", "text/html")
                    .set_body_string("<app-root></app-root>"),
            )
            .mount(&storage)
            .await;

        let archive = Arc::new(AssetBindingArchive {
            declared: Some("head-warm".into()),
            latest: Some(crate::render::warm_shell::ArchivedShell {
                blob_cid: "head-warm".into(),
                content_type: "text/html".into(),
                bytes: b"<app-root></app-root>".to_vec(),
                head_bound: true,
            }),
            stored: Default::default(),
        });
        let state = asset_binding_state(&storage.uri(), archive);
        hydrate_asset_binding_shell(&state).await;

        // The collective's EPR is at commons reach, and this doorway holds the
        // contract. The visitor has shown nothing.
        state.epr_router.replace_all(vec![shell_projection(true)]);
        let before = dispatch_to_projected_epr(
            &state,
            "/",
            state
                .epr_router
                .dispatch_any_host("/")
                .expect("mounted at /"),
            "{}",
            true,
            RequesterStanding::anonymous(),
            None,
        )
        .await;
        assert_eq!(
            before.status(),
            StatusCode::OK,
            "an anonymous visitor can read it today"
        );

        // The collective rules. The ONLY thing that changes is the row the next
        // reconcile installs — the warm archive is untouched, the process is
        // the same process.
        let mut narrowed = shell_projection(true);
        narrowed.reach = "local".into();
        state.epr_router.replace_all(vec![narrowed]);

        let after = dispatch_to_projected_epr(
            &state,
            "/",
            state
                .epr_router
                .dispatch_any_host("/")
                .expect("still mounted at /"),
            "{}",
            true,
            RequesterStanding::anonymous(),
            None,
        )
        .await;

        assert_eq!(
            after.status(),
            StatusCode::FORBIDDEN,
            "the warm copy must stop answering anonymously"
        );
        assert_eq!(
            after
                .headers()
                .get(crate::services::STANDING_HEADER)
                .and_then(|v| v.to_str().ok()),
            Some("refused;reach=local"),
            "the chrome reads the standing off the response"
        );
        let body = after.into_body().collect().await.unwrap().to_bytes();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["refused"], "reach", "the term that failed is named");
        assert_eq!(json["reach"], "local");
        assert_eq!(json["hear"], crate::services::WHERE_TO_BE_HEARD);
        assert_eq!(
            json["epr"], "elohim-host-landing",
            "the reason reads back to a record"
        );

        // NO EVICTION. Observed from the doorway's own account of what it holds,
        // not inferred from the refusal.
        let held = crate::render::warm_shell::plan_shell_serve(
            &state.warm_shell,
            "elohim-host-landing",
            "index.html",
            true,
        )
        .await;
        assert!(
            held.warm.is_some(),
            "the bytes must still be held warm — the refusal came from the fold, \
             not from forgetting"
        );
    }

    /// The other side of the same ruling: narrowing is not hiding. A requester
    /// who can show standing is served through the SAME narrowed row, in the
    /// same process, with no second reconcile.
    #[tokio::test]
    async fn a_requester_with_standing_is_served_under_the_same_narrowed_reach() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let storage = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/apps/head-warm/index.html"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("content-type", "text/html")
                    .set_body_string("<app-root></app-root>"),
            )
            .mount(&storage)
            .await;
        let archive = Arc::new(AssetBindingArchive {
            declared: Some("head-warm".into()),
            latest: Some(crate::render::warm_shell::ArchivedShell {
                blob_cid: "head-warm".into(),
                content_type: "text/html".into(),
                bytes: b"<app-root></app-root>".to_vec(),
                head_bound: true,
            }),
            stored: Default::default(),
        });
        let state = asset_binding_state(&storage.uri(), archive);
        hydrate_asset_binding_shell(&state).await;

        let mut narrowed = shell_projection(true);
        narrowed.reach = "local".into();

        let member = RequesterStanding {
            authenticated: true,
            human_id: Some("human-matthew".into()),
            agent_pub_key: Some("uhCAkMatthew".into()),
            memberships: vec![],
        };
        let served =
            dispatch_to_projected_epr(&state, "/", narrowed.clone(), "{}", true, member, None)
                .await;
        assert_eq!(
            served.status(),
            StatusCode::OK,
            "the people the narrowed reach still names must still be served"
        );

        let stranger = dispatch_to_projected_epr(
            &state,
            "/",
            narrowed,
            "{}",
            true,
            RequesterStanding::anonymous(),
            None,
        )
        .await;
        assert_eq!(
            stranger.status(),
            StatusCode::FORBIDDEN,
            "in the same minute, under the same row — the fold discriminates \
             rather than having reopened"
        );
    }

    /// The address a content-addressed serve path carries, so `/apps/{a}/…` and
    /// `/blob/{a}` can both be resolved back to the EPR whose reach governs
    /// them.
    #[test]
    fn addressed_segment_pulls_the_address_out_of_a_content_addressed_path() {
        assert_eq!(
            addressed_segment("/apps/elohim-host-landing/index.html", "/apps/"),
            Some("elohim-host-landing")
        );
        let cid = elohim_address::compute_bytes_cid(b"hello world").to_string();
        assert_eq!(
            addressed_segment(&format!("/apps/{cid}/nested/deep.js"), "/apps/"),
            Some(cid.as_str())
        );
        assert_eq!(
            addressed_segment(&format!("/blob/{cid}"), "/blob/"),
            Some(cid.as_str())
        );
        assert_eq!(
            addressed_segment(&format!("/blob/{cid}?x=1"), "/blob/"),
            Some(cid.as_str())
        );
        assert_eq!(addressed_segment("/apps/", "/apps/"), None);
        assert_eq!(addressed_segment("/other/x", "/apps/"), None);
    }

    /// A `/blob/` segment is admitted by full decode: the byte CID passes, every other
    /// spelling is refused with the check that failed, and an empty segment is no
    /// address at all.
    #[test]
    fn addressed_blob_cid_admits_only_byte_cids() {
        let cid = elohim_address::compute_bytes_cid(b"hello world");
        assert_eq!(
            addressed_blob_cid(&format!("/blob/{cid}?x=1")),
            Some(Ok(cid))
        );
        let sha256 = format!("/blob/sha256-{}", "ab".repeat(32));
        let bafkrei = format!(
            "/blob/{}",
            elohim_address::compute_raw_sha2_cid(b"hello world")
        );
        for refused in [
            sha256,
            bafkrei,
            format!("/blob/{}", cid.to_string().to_uppercase()),
        ] {
            assert!(
                matches!(addressed_blob_cid(&refused), Some(Err(_))),
                "{refused} must be refused"
            );
        }
        assert_eq!(addressed_blob_cid("/blob/"), None);
    }

    /// An address with no contract row is passed through untouched — refusing
    /// it would be the doorway inventing a policy of its own, and would 403
    /// every loose content-addressed read on the box.
    #[tokio::test]
    async fn an_unmounted_address_is_not_refused_by_the_fold() {
        use crate::config::Args;
        use clap::Parser;

        let args = Args::parse_from(["doorway", "--listen", "127.0.0.1:0"]);
        let state = AppState::new(args);
        state.epr_router.replace_all(vec![shell_projection(true)]);

        let req = Request::builder()
            .uri("/blob/bafkr4ideg6z2yocgkez77nr3outtvdnvjdcvqrs5phnqh7jvtrwnlpm5qu")
            .body(http_body_util::Empty::<Bytes>::new())
            .unwrap();
        assert!(
            fold_for_addressed_serve(
                &state,
                &req,
                "/blob/bafkr4ideg6z2yocgkez77nr3outtvdnvjdcvqrs5phnqh7jvtrwnlpm5qu",
                "bafkr4ideg6z2yocgkez77nr3outtvdnvjdcvqrs5phnqh7jvtrwnlpm5qu"
            )
            .await
            .expect("an unmounted address is not blocked")
            .is_none(),
            "no contract row ⇒ no reach declaration to enforce ⇒ pass through"
        );
    }

    /// …but an address that IS a mounted EPR gets folded like any other serve of
    /// it. This is the `/apps/{slug}` and `/blob/{head}` half of the named gap.
    #[tokio::test]
    async fn a_mounted_address_is_folded_against_the_current_row() {
        use crate::config::Args;
        use clap::Parser;

        let args = Args::parse_from(["doorway", "--listen", "127.0.0.1:0"]);
        let state = AppState::new(args);

        let mut narrowed = shell_projection(true);
        narrowed.reach = "local".into();
        state.epr_router.replace_all(vec![narrowed]);

        let req = Request::builder()
            .uri("/apps/elohim-host-landing/main.js")
            .body(http_body_util::Empty::<Bytes>::new())
            .unwrap();
        let refusal = fold_for_addressed_serve(
            &state,
            &req,
            "/apps/elohim-host-landing/main.js",
            "elohim-host-landing",
        )
        .await
        .expect_err("a narrowed EPR's cached assets stop answering anonymously too");
        assert_eq!(refusal.status(), StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn addressed_apps_and_blobs_carry_the_reach_that_admitted_them() {
        use crate::config::Args;
        use clap::Parser;

        let args = Args::parse_from(["doorway", "--listen", "127.0.0.1:0"]);
        let state = AppState::new(args);
        state.epr_router.replace_all(vec![shell_projection(true)]);

        for path in [
            "/apps/elohim-host-landing/main.js",
            "/blob/elohim-host-landing",
        ] {
            let req = Request::builder()
                .uri(path)
                .body(http_body_util::Empty::<Bytes>::new())
                .unwrap();
            let reach = fold_for_addressed_serve(&state, &req, path, "elohim-host-landing")
                .await
                .expect("commons reach is evaluable")
                .expect("the address resolves to the mounted EPR");
            let mut response = Response::builder()
                .status(StatusCode::OK)
                .body(Full::new(Bytes::new()))
                .unwrap();
            stamp_addressed_admission(&mut response, Some(&reach));
            assert_eq!(
                response
                    .headers()
                    .get(crate::services::STANDING_HEADER)
                    .and_then(|value| value.to_str().ok()),
                Some("admitted;reach=commons"),
                "{path} must carry the same admission as the root EPR serve"
            );
        }
    }

    /// Regression for the live alpha split: `/` came from the new declared head,
    /// but its relative `main-*.js` and `version.json` requests were sent through
    /// the stale moving slug. Exercise the actual proxy against a mock storage
    /// server so the asserted bytes prove the requested upstream paths.
    #[tokio::test]
    async fn projected_root_assets_share_one_bundle_head_address() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let storage = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/apps/head-new/index.html"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("content-type", "text/html")
                    .set_body_string(r#"<app-root></app-root><script src="main-NEW.js"></script>"#),
            )
            .expect(1)
            .mount(&storage)
            .await;
        Mock::given(method("GET"))
            .and(path("/apps/head-new/main-NEW.js"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("content-type", "application/javascript")
                    .set_body_bytes(b"new-main"),
            )
            .expect(1)
            .mount(&storage)
            .await;
        Mock::given(method("GET"))
            .and(path("/apps/head-new/version.json"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("content-type", "application/json")
                    .set_body_bytes(br#"{"commit":"new"}"#),
            )
            .expect(1)
            .mount(&storage)
            .await;

        let archive = Arc::new(AssetBindingArchive {
            declared: Some("head-new".into()),
            latest: None,
            stored: Default::default(),
        });
        let state = asset_binding_state(&storage.uri(), archive);
        let projection = shell_projection(true);

        let root = dispatch_to_projected_epr(
            &state,
            "/",
            projection.clone(),
            "{}",
            true,
            RequesterStanding::anonymous(),
            None,
        )
        .await;
        assert_eq!(root.status(), StatusCode::OK);
        let root_body = root.into_body().collect().await.unwrap().to_bytes();
        assert!(String::from_utf8_lossy(&root_body).contains("main-NEW.js"));

        let main = dispatch_to_projected_epr(
            &state,
            "/main-NEW.js",
            projection.clone(),
            "{}",
            false,
            RequesterStanding::anonymous(),
            None,
        )
        .await;
        assert_eq!(main.status(), StatusCode::OK);
        assert_eq!(
            main.into_body().collect().await.unwrap().to_bytes(),
            Bytes::from_static(b"new-main")
        );

        let version = dispatch_to_projected_epr(
            &state,
            "/version.json",
            projection.clone(),
            "{}",
            false,
            RequesterStanding::anonymous(),
            None,
        )
        .await;
        assert_eq!(version.status(), StatusCode::OK);
        assert_eq!(
            version.into_body().collect().await.unwrap().to_bytes(),
            Bytes::from_static(br#"{"commit":"new"}"#)
        );
    }

    /// A server renderer can adopt before the browser shell archive catches up.
    /// Never splice that new render into the held old shell: its relative assets
    /// are deliberately pinned to the held shell's address. Fall back coherently
    /// until the declared browser head is readable, then compose and serve every
    /// browser file from that same release.
    #[tokio::test]
    async fn ssr_waits_for_the_declared_browser_shell_before_exposing_a_new_render() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let old_shell = crate::render::warm_shell::ArchivedShell {
            blob_cid: "head-old".into(),
            content_type: "text/html".into(),
            bytes: br#"<app-root></app-root><script src="main-OLD.js"></script>"#.to_vec(),
            head_bound: true,
        };
        let rendered = "<app-root><p>server-new</p></app-root>";
        let projection = shell_projection(true);

        let unavailable = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/apps/head-old/version.json"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(br#"{"commit":"old"}"#))
            .expect(1)
            .mount(&unavailable)
            .await;
        let stale_state = asset_binding_state(
            &unavailable.uri(),
            Arc::new(AssetBindingArchive {
                declared: Some("head-old".into()),
                latest: Some(old_shell.clone()),
                stored: Default::default(),
            }),
        );
        accept_browser_head(&stale_state, "head-new");
        hydrate_asset_binding_shell(&stale_state).await;
        let stale = compose_render_with_shell(
            &stale_state,
            &SsrFallback::ProjectedEpr(Box::new(projection.clone())),
            rendered,
        )
        .await;
        assert!(matches!(stale, Err(SsrFallbackReason::BrowserShellBehind)));
        let fallback_root =
            serve_admitted_projection(&stale_state, "/", projection.clone(), "{}", true, None)
                .await;
        let fallback_html = fallback_root
            .into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes();
        assert!(String::from_utf8_lossy(&fallback_html).contains("main-OLD.js"));
        let fallback_version = serve_admitted_projection(
            &stale_state,
            "/version.json",
            projection.clone(),
            "{}",
            false,
            None,
        )
        .await;
        assert_eq!(fallback_version.status(), StatusCode::OK);
        assert_eq!(
            fallback_version
                .into_body()
                .collect()
                .await
                .unwrap()
                .to_bytes(),
            Bytes::from_static(br#"{"commit":"old"}"#)
        );

        let available = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/apps/head-new/index.html"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("content-type", "text/html")
                    .set_body_string(r#"<app-root></app-root><script src="main-NEW.js"></script>"#),
            )
            .expect(1)
            .mount(&available)
            .await;
        Mock::given(method("GET"))
            .and(path("/apps/head-new/version.json"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(br#"{"commit":"new"}"#))
            .expect(1)
            .mount(&available)
            .await;
        let current_state = asset_binding_state(
            &available.uri(),
            Arc::new(AssetBindingArchive {
                declared: Some("head-old".into()),
                latest: Some(old_shell),
                stored: Default::default(),
            }),
        );
        accept_browser_head(&current_state, "head-new");
        hydrate_asset_binding_shell(&current_state).await;
        let (composed, provenance) = compose_render_with_shell(
            &current_state,
            &SsrFallback::ProjectedEpr(Box::new(projection.clone())),
            rendered,
        )
        .await
        .expect("the declared browser head is now composable");
        assert_eq!(provenance, ShellProvenance::DeclaredHead);
        assert!(composed.contains("server-new"));
        assert!(composed.contains("main-NEW.js"));
        assert!(!composed.contains("main-OLD.js"));

        // A later projection invalidation may evict the hot shell while the
        // asynchronously refreshed archive row still names A. Reload must use
        // accepted head B and the B bytes just stocked by the successful fetch.
        current_state.warm_shell.evict("elohim-host-landing");
        let version = dispatch_to_projected_epr(
            &current_state,
            "/version.json",
            projection,
            "{}",
            false,
            RequesterStanding::anonymous(),
            None,
        )
        .await;
        assert_eq!(version.status(), StatusCode::OK);
        assert_eq!(
            version.into_body().collect().await.unwrap().to_bytes(),
            Bytes::from_static(br#"{"commit":"new"}"#)
        );
    }

    #[tokio::test]
    async fn accepted_absent_browser_head_never_resurrects_the_archive_declaration() {
        use crate::render::bundle_heads::{ChannelHead, HeadDoc};

        let archive = Arc::new(AssetBindingArchive {
            declared: Some("head-old".into()),
            latest: Some(crate::render::warm_shell::ArchivedShell {
                blob_cid: "head-old".into(),
                content_type: "text/html".into(),
                bytes: b"<app-root></app-root>".to_vec(),
                head_bound: true,
            }),
            stored: Default::default(),
        });
        let state = asset_binding_state("http://127.0.0.1:9", archive);
        state.renderer_registry.bundle_heads().record(
            "elohim-host-landing",
            elohim_views::projection::Channel::Converged,
            &ChannelHead::Resolved(HeadDoc {
                browser: None,
                server: Some("server-new".into()),
                staging_declaration: None,
            }),
        );
        hydrate_asset_binding_shell(&state).await;

        let decision = crate::render::warm_shell::plan_shell_serve(
            &state.warm_shell,
            "elohim-host-landing",
            "index.html",
            false,
        )
        .await;
        assert!(decision.declared.is_none());
        assert_eq!(
            decision.plan,
            crate::render::warm_shell::ShellPlan::ServeWarm
        );
        assert!(matches!(
            decision.incoherence,
            Some(crate::render::coherence::BehindReason::HeadUnknown)
        ));

        // A candidate observation is a separate channel and must not replace
        // the converged declaration used by the public shell.
        let candidate_archive = Arc::new(AssetBindingArchive {
            declared: Some("head-public".into()),
            latest: Some(crate::render::warm_shell::ArchivedShell {
                blob_cid: "head-public".into(),
                content_type: "text/html".into(),
                bytes: b"<app-root></app-root>".to_vec(),
                head_bound: true,
            }),
            stored: Default::default(),
        });
        let candidate_state = asset_binding_state("http://127.0.0.1:9", candidate_archive);
        candidate_state.renderer_registry.bundle_heads().record(
            "elohim-host-landing",
            elohim_views::projection::Channel::Candidate,
            &ChannelHead::Resolved(HeadDoc {
                browser: Some("head-candidate".into()),
                server: None,
                staging_declaration: Some("declaration-candidate".into()),
            }),
        );
        hydrate_asset_binding_shell(&candidate_state).await;
        let public = crate::render::warm_shell::plan_shell_serve(
            &candidate_state.warm_shell,
            "elohim-host-landing",
            "index.html",
            false,
        )
        .await;
        assert_eq!(public.declared.as_deref(), Some("head-public"));
        assert_eq!(public.plan, crate::render::warm_shell::ShellPlan::ServeWarm);
        assert!(public.incoherence.is_none());
    }

    #[tokio::test]
    async fn asset_binding_prefers_bound_held_shell_and_never_labels_unbound_shell() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        async fn exercise(latest_bound: bool, expected_address: &str) {
            let storage = MockServer::start().await;
            Mock::given(method("GET"))
                .and(path(format!("/apps/{expected_address}/main-OLD.js")))
                .respond_with(ResponseTemplate::new(200).set_body_bytes(b"old-main"))
                .expect(1)
                .mount(&storage)
                .await;
            let archive = Arc::new(AssetBindingArchive {
                declared: Some("head-new".into()),
                latest: Some(crate::render::warm_shell::ArchivedShell {
                    blob_cid: "head-old".into(),
                    content_type: "text/html".into(),
                    bytes: br#"<script src="main-OLD.js"></script>"#.to_vec(),
                    head_bound: latest_bound,
                }),
                stored: Default::default(),
            });
            let state = asset_binding_state(&storage.uri(), archive);
            hydrate_asset_binding_shell(&state).await;
            let response = dispatch_to_projected_epr(
                &state,
                "/main-OLD.js",
                shell_projection(true),
                "{}",
                false,
                RequesterStanding::anonymous(),
                None,
            )
            .await;
            assert_eq!(response.status(), StatusCode::OK);
            assert_eq!(
                response.into_body().collect().await.unwrap().to_bytes(),
                Bytes::from_static(b"old-main")
            );
        }

        // A coherent held shell remains one release: its assets follow its own
        // proven head even while a newer declaration exists.
        exercise(true, "head-old").await;
        // Legacy/unbound warm bytes carry no address. The newer declaration must
        // not be attached to them; preserve the honest moving-slug fallback.
        exercise(false, "elohim-host-landing").await;
    }

    #[tokio::test]
    async fn candidate_channel_uses_only_its_exact_cid_and_withdrawal_never_falls_back() {
        use crate::render::bundle_heads::{ChannelHead, HeadDoc};
        use elohim_views::projection::Channel;
        use http_body_util::BodyExt;
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let storage = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path(
                "/apps/bafkr4ifupjvjsg5ns6nudl5s5txad2apznf5hmzdinz5om2itzjirzbpcm/version.json",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(br#"{"commit":"candidate"}"#))
            .expect(1)
            .mount(&storage)
            .await;
        Mock::given(method("GET"))
            .and(path(
                "/apps/bafkr4ifupjvjsg5ns6nudl5s5txad2apznf5hmzdinz5om2itzjirzbpcm/index.html",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(b"candidate-B"))
            .expect(1)
            .mount(&storage)
            .await;
        let archive = Arc::new(AssetBindingArchive {
            declared: Some("public-A".into()),
            latest: Some(crate::render::warm_shell::ArchivedShell {
                blob_cid: "public-A".into(),
                content_type: "text/html".into(),
                bytes: b"public-A".to_vec(),
                head_bound: true,
            }),
            stored: Default::default(),
        });
        let state = asset_binding_state(&storage.uri(), archive);
        hydrate_asset_binding_shell(&state).await;
        state.renderer_registry.bundle_heads().record(
            "elohim-host-landing",
            Channel::Candidate,
            &ChannelHead::Resolved(HeadDoc {
                browser: Some("bafkr4ifupjvjsg5ns6nudl5s5txad2apznf5hmzdinz5om2itzjirzbpcm".into()),
                server: None,
                staging_declaration: Some("uhCkkCAND".into()),
            }),
        );
        let mut projection = shell_projection(true);
        projection.channel = Channel::Candidate;
        let response = dispatch_to_projected_epr(
            &state,
            "/version.json",
            projection.clone(),
            "{}",
            false,
            RequesterStanding::anonymous(),
            None,
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.into_body().collect().await.unwrap().to_bytes(),
            Bytes::from_static(br#"{"commit":"candidate"}"#)
        );

        let candidate_root = dispatch_to_projected_epr(
            &state,
            "/",
            projection.clone(),
            "{}",
            true,
            RequesterStanding::anonymous(),
            None,
        )
        .await;
        assert_eq!(candidate_root.status(), StatusCode::OK);
        assert_eq!(
            candidate_root
                .into_body()
                .collect()
                .await
                .unwrap()
                .to_bytes(),
            Bytes::from_static(b"candidate-B")
        );
        let public = crate::render::warm_shell::plan_shell_serve(
            &state.warm_shell,
            "elohim-host-landing",
            "index.html",
            false,
        )
        .await;
        assert_eq!(public.declared.as_deref(), Some("public-A"));
        assert_eq!(
            public.warm.as_ref().map(|warm| warm.blob_cid.as_str()),
            Some("public-A")
        );

        state.renderer_registry.bundle_heads().record(
            "elohim-host-landing",
            Channel::Candidate,
            &ChannelHead::NoCandidateStaged,
        );
        let withdrawn = dispatch_to_projected_epr(
            &state,
            "/version.json",
            projection,
            "{}",
            false,
            RequesterStanding::anonymous(),
            None,
        )
        .await;
        assert_eq!(withdrawn.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            withdrawn.into_body().collect().await.unwrap().to_bytes(),
            Bytes::from_static(br#"{"error":"no-candidate-staged"}"#)
        );
    }

    #[test]
    fn projected_shell_url_targets_the_apps_entry_file() {
        // The shell composed into is the app's index.html entry — the same
        // /apps/{epr}/{entry} surface the CSR fallback serves — NOT the request
        // sub-path. Base storage_url is trimmed of any trailing slash. With no
        // declared head there is nothing to bind to, so the slug still names it.
        let p = shell_projection(true);
        assert_eq!(
            projected_shell_url("http://storage:8090/", &p, None),
            "http://storage:8090/apps/elohim-host-landing/index.html"
        );
    }

    #[test]
    fn projected_shell_url_propagates_spa_fallback_opt_out() {
        // Mirrors dispatch_to_projected_epr: an opted-out projection carries
        // ?spaFallback=0 so storage's convention layer stays consistent.
        let p = shell_projection(false);
        assert_eq!(
            projected_shell_url("http://storage:8090", &p, None),
            "http://storage:8090/apps/elohim-host-landing/index.html?spaFallback=0"
        );
    }

    /// THE MOVING-POINTER FIX. When the projection declares a head, the shell
    /// fetch is addressed by that HASH — the same binding `routes/apps.rs`
    /// already makes via `resolved_app_path` — so the bytes that come back are
    /// provably the bytes of the head they will be stocked under. Addressing
    /// the slug while stocking under the declared head is what served
    /// 2026-09-04's old-era `main-EAKNZDUP.js` shell labelled `sha256-7725d4…`.
    #[test]
    fn projected_shell_url_binds_to_the_declared_head_not_the_moving_slug() {
        let p = shell_projection(true);
        assert_eq!(
            projected_shell_url("http://storage:8090/", &p, Some("bafkr4ifd2pplrqr7krrcajzfcybvzaf553kwcju6cavdk3ryt5bov2frau")),
            "http://storage:8090/apps/bafkr4ifd2pplrqr7krrcajzfcybvzaf553kwcju6cavdk3ryt5bov2frau/index.html"
        );
        let opted_out = shell_projection(false);
        assert_eq!(
            projected_shell_url("http://storage:8090", &opted_out, Some("bafkr4ifd2pplrqr7krrcajzfcybvzaf553kwcju6cavdk3ryt5bov2frau")),
            "http://storage:8090/apps/bafkr4ifd2pplrqr7krrcajzfcybvzaf553kwcju6cavdk3ryt5bov2frau/index.html?spaFallback=0"
        );
    }

    /// Mirrors this module's own rationale for staying network-free: the
    /// WarmupEmpty short-circuit runs BEFORE `state.upstream_breakers` or
    /// `state.storage_proxy_client` are touched at all, so it is exactly the
    /// kind of pure, fast-fail path this module tests without a live
    /// AppState/upstream — no network access required, no live storage
    /// needed. Closes the measured 10.0s `GET /` stall (see the variant's doc
    /// comment): a doorway with no served head must never gamble the full
    /// `EPR_DISPATCH_TIMEOUT_SECS` wall on a shell fetch.
    #[tokio::test]
    async fn resolve_projected_shell_short_circuits_when_warmup_is_empty() {
        use crate::config::Args;
        use crate::projection::warm_stream::WarmupState;
        use clap::Parser;
        use std::sync::atomic::Ordering::Relaxed;

        let mut args = Args::parse_from(["doorway", "--listen", "127.0.0.1:0"]);
        args.storage_url = Some("http://storage:8090".to_string());
        let mut state = AppState::new(args);
        let ws = Arc::new(WarmupState::new());
        ws.in_progress.store(false, Relaxed);
        ws.completed_empty.store(true, Relaxed);
        ws.completed.store(false, Relaxed);
        state.warmup_state = Some(ws);

        let projection = shell_projection(false);
        let result = resolve_projected_shell(&state, &projection, "http://storage:8090").await;

        assert!(matches!(result, Err(SsrFallbackReason::WarmupEmpty)));
    }

    /// The complement: a doorway with no warmup task at all — `None` is a
    /// real third answer, see `WarmupState::is_empty_warm` — must NOT be
    /// short-circuited; the normal cache-first shell resolution still runs.
    /// Points at a loopback port nothing listens on (`127.0.0.1:1`, no DNS
    /// involved) so the eventual `Cold + unreachable ⇒ Shed` connect failure
    /// resolves near-instantly instead of needing a live upstream — this test
    /// proves the request fails on the ABSENCE of an answer, never on the
    /// WarmupEmpty gate.
    #[tokio::test]
    async fn resolve_projected_shell_does_not_short_circuit_with_no_warmup_task() {
        use crate::config::Args;
        use clap::Parser;

        let mut args = Args::parse_from(["doorway", "--listen", "127.0.0.1:0"]);
        args.storage_url = Some("http://127.0.0.1:1".to_string());
        let state = AppState::new(args);
        assert!(state.warmup_state.is_none());

        let projection = shell_projection(false);
        let result = resolve_projected_shell(&state, &projection, "http://127.0.0.1:1").await;

        assert!(
            !matches!(result, Err(SsrFallbackReason::WarmupEmpty)),
            "no warmup task must never read as an empty one: {result:?}"
        );
    }

    /// `prewarm_projected_shells` is a boot/refresh-tick background helper —
    /// it must never touch the network (or panic) on a doorway with no
    /// `STORAGE_URL` configured at all, exactly the guard
    /// `compose_render_with_shell` already relies on
    /// (`SsrFallbackReason::ShellNoProjection`'s sibling condition).
    #[tokio::test]
    async fn prewarm_projected_shells_is_a_no_op_without_a_storage_url() {
        use crate::config::Args;
        use clap::Parser;

        let args = Args::parse_from(["doorway", "--listen", "127.0.0.1:0"]);
        assert!(args.storage_url.is_none());
        let state = AppState::new(args);

        // Must return promptly with no panic and no network access attempted.
        prewarm_projected_shells(&state).await;
    }
}

/// The universal `/epr/{id}` address ALWAYS serves the shell (EPR Slice 1,
/// operator decision 2026-06-08: the universal-address claims-302 is DEMOTED).
/// Before this, a claimed, commons-reach target (e.g. a path) 302'd to its
/// pretty pillar mount (`/lamad/path/{id}`) — which meant a claimed type never
/// reached the lens-complete shell viewer; it bounced to the knowledge-only
/// pillar (the four-leg coupling violation). Now the universal address serves
/// the shell for BOTH the bare `/epr/{id}` and the `/epr/{id}/raw` inspector;
/// the shell renders the lens-complete viewer and offers its own "Open in
/// {pillar}" affordance, and its Angular routing distinguishes the two subviews.
/// The doorway therefore no longer consults head facts, content type, or the
/// claims table here — the only branch left is purely whether a ROOT projection
/// exists to serve: `Some(root)` serves the root projection's bundle (the
/// shell); `None` means no root mount is registered, so the caller falls back to
/// `/threshold`. Pure, table-data-only (no IO) so the contract is unit-testable
/// without an `AppState`. (The legacy `/lamad/resource/{id}` → `/epr/{id}`
/// alias-302 and the sitemap's per-claimed-id entries are a DIFFERENT dispatch
/// path and keep the claims table — only the universal-address 302 is removed.)
fn epr_universal_root(
    router: &crate::projection::EprRouter,
    host: Option<&str>,
) -> Option<elohim_views::projection::EprProjectionView> {
    // Host-aware for the same reason every other serve is: a root contract
    // BOUND to this name outranks the any-host root, and a root bound to some
    // other name must not answer here. `None` (no Host header) resolves the
    // any-host root, which is today's every contract.
    router.dispatch(host, "/")
}

/// §12.1 universal EPR address: `/epr/{id}` (and `/epr/{id}/raw`) serve the ROOT
/// projection's bundle — the shell renders the lens-complete viewer. The
/// claims-302 to a pretty pillar mount is demoted (EPR Slice 1); the universal
/// address no longer redirects. No root projection registered → `/threshold`.
async fn dispatch_epr_universal(
    state: &AppState,
    original_path: &str,
    host: Option<&str>,
    chrome_context_json: &str,
    wants_html: bool,
    standing: RequesterStanding,
    if_none_match: Option<hyper::header::HeaderValue>,
) -> Response<Full<Bytes>> {
    match epr_universal_root(&state.epr_router, host) {
        Some(root) => {
            tracing::debug!(path = %original_path,
                "universal /epr address — serving shell (root projection bundle)");
            dispatch_to_projected_epr(
                state,
                "/",
                root,
                chrome_context_json,
                wants_html,
                standing,
                if_none_match,
            )
            .await
        }
        None => {
            tracing::debug!(path = %original_path,
                "universal /epr address — no root projection, falling back to /threshold");
            Response::builder()
                .status(StatusCode::FOUND)
                .header("Location", "/threshold")
                .body(Full::new(Bytes::new()))
                .unwrap()
        }
    }
}

/// Render the doorway sitemap (spec §7.5) — a DERIVED projection of the routing
/// table that cannot drift from dispatch. One `<url>` per live mount plus one
/// per claimed commons id (minted via the SAME `mint_mount_location` dispatch
/// uses). Pure: no IO, table data only — the caller fetches commons ids.
fn render_sitemap(
    router: &crate::projection::EprRouter,
    base_url: &str,
    commons_ids_by_type: &[(String, Vec<String>)],
) -> String {
    let base = base_url.trim_end_matches('/');
    let mut out = String::from(r#"<?xml version="1.0" encoding="UTF-8"?>"#);
    out.push('\n');
    out.push_str(r#"<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">"#);
    out.push('\n');

    // One entry per live mount (the pretty roots).
    let mut mounts = router.mount_url_paths();
    mounts.sort();
    for mount in &mounts {
        let path = if mount == "/" { "" } else { mount.as_str() };
        out.push_str(&format!("  <url><loc>{base}{path}</loc></url>\n"));
    }

    // One entry per claimed commons id — minted through the same dispatch fn.
    for (content_type, ids) in commons_ids_by_type {
        for id in ids {
            if let Some(loc) = router.claimed_mount_location(content_type, id) {
                out.push_str(&format!("  <url><loc>{base}{loc}</loc></url>\n"));
            }
        }
    }

    out.push_str("</urlset>\n");
    out
}

/// Serve `/sitemap.xml` (spec §7.5). Generation-invalidated materialized
/// projection: serve the cache while it matches the router generation; on a
/// miss, fetch commons ids per claimed type, render, recache, serve. Storage
/// unavailable → render a mounts-only sitemap (fail open, log a warning).
async fn serve_sitemap(state: &AppState, base_url: &str) -> Response<Full<Bytes>> {
    let generation = state.epr_router.generation();

    // Fast path: cached XML still matches the current routing-table generation.
    {
        let cache = state.sitemap_cache.read().await;
        if let Some((cached_gen, xml)) = cache.as_ref() {
            if *cached_gen == generation {
                return sitemap_response(xml.clone(), generation);
            }
        }
    }

    // Materialize: fetch commons ids per claimed contentType (tolerant). A
    // failure for any type yields an empty list for that type (fail open).
    let mut commons_ids_by_type: Vec<(String, Vec<String>)> = Vec::new();
    let storage_url = state
        .args
        .storage_url
        .as_deref()
        .map(|u| u.trim_end_matches('/').to_string());
    for content_type in state.epr_router.claimed_content_types() {
        let ids = match &storage_url {
            Some(base) => fetch_commons_ids(state, base, &content_type).await,
            None => {
                tracing::warn!("sitemap: storage URL not configured — serving mounts-only sitemap");
                Vec::new()
            }
        };
        commons_ids_by_type.push((content_type, ids));
    }

    let xml = render_sitemap(&state.epr_router, base_url, &commons_ids_by_type);
    {
        let mut cache = state.sitemap_cache.write().await;
        *cache = Some((generation, xml.clone()));
    }
    sitemap_response(xml, generation)
}

/// Build the standard sitemap HTTP response (shared by hit + miss paths).
fn sitemap_response(xml: String, generation: u64) -> Response<Full<Bytes>> {
    Response::builder()
        .status(StatusCode::OK)
        .header("content-type", "application/xml")
        .header("cache-control", "public, max-age=300")
        .header("ETag", format!("\"g{generation}\""))
        .body(Full::new(Bytes::from(xml)))
        .expect("infallible sitemap response")
}

/// Tolerant anon-readable-id fetch for one claimed contentType — one query per
/// reach in the anon-readable set ({commons, public}, see
/// [`crate::services::serve_eligibility::classify_reach`]), merged. Any failure → empty for that reach (the
/// sitemap omits those entries rather than 500ing — fail open).
async fn fetch_commons_ids(
    state: &AppState,
    storage_base: &str,
    content_type: &str,
) -> Vec<String> {
    let mut merged = Vec::new();
    for reach in ["commons", "public"] {
        merged.extend(fetch_ids_for_reach(state, storage_base, content_type, reach).await);
    }
    merged
}

/// Single-reach tolerant id fetch (see [`fetch_commons_ids`]).
async fn fetch_ids_for_reach(
    state: &AppState,
    storage_base: &str,
    content_type: &str,
    reach: &str,
) -> Vec<String> {
    let url =
        format!("{storage_base}/db/content?contentType={content_type}&reach={reach}&limit=500");
    let resp = match state
        .storage_proxy_client
        .get(&url)
        .timeout(std::time::Duration::from_secs(5))
        .send()
        .await
    {
        Ok(r) if r.status().is_success() => r,
        Ok(r) => {
            tracing::warn!(content_type = %content_type, status = %r.status(),
                "sitemap: commons-id fetch non-success — omitting type");
            return Vec::new();
        }
        Err(e) => {
            tracing::warn!(content_type = %content_type, error = %e,
                "sitemap: commons-id fetch failed — omitting type");
            return Vec::new();
        }
    };
    let v: serde_json::Value = match resp.json().await {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    // Tolerant parse: accept a bare array or an `{items:[...]}` envelope.
    let items = v
        .get("items")
        .and_then(|i| i.as_array())
        .or_else(|| v.as_array());
    match items {
        Some(arr) => arr
            .iter()
            .filter_map(|item| item.get("id").and_then(|id| id.as_str()).map(String::from))
            .collect(),
        None => Vec::new(),
    }
}

/// Which fallback strategy `serve_ssr_route` uses when SSR can't or shouldn't
/// render this request. The SSR body is identical across both dispatch sites;
/// only what a shed/failure degrades TO differs.
enum SsrFallback {
    /// Legacy registry dispatch (`classify_dispatch` → `SsrRoute` in the main
    /// match block): the pre-existing behavior — CSR shell for the gate/render
    /// sheds, `forward_to_storage` for spec-parse / renderer-absent — unchanged.
    Registry,
    /// EPR-router dispatch: EVERY shed/failure serves the projected bundle (which
    /// carries the same chrome island via `dispatch_to_projected_epr`), tagged
    /// `x-ssr-skipped:<reason>`. Degrades to exactly today's EPR serving behavior.
    /// Boxed — the view is ~472B and the other variant is empty (clippy
    /// large_enum_variant); the fallback is off the hot path so the indirection
    /// is free.
    ProjectedEpr(Box<elohim_views::projection::EprProjectionView>),
}

/// The point at which SSR fell back — drives `x-ssr-skipped` observability and
/// selects the legacy fallback shape.
#[derive(Debug)]
enum SsrFallbackReason {
    AuthModeUnsupported,
    Overflow,
    SpecParseError,
    RendererAbsent,
    RenderError(String),
    /// The render-failure circuit breaker is OPEN — SSR was skipped BEFORE any
    /// render was attempted (no doomed-render tax during a systemic outage).
    ErrorBackoff,
    /// The render SUCCEEDED but activated NO route component — an empty
    /// `<router-outlet>` shell that can never hydrate (see
    /// `render_output_is_empty`). Shed to the fallback bundle exactly like a
    /// render error, so the client bundles the fallback carries can boot the app.
    EmptyRender,
    /// The loaded renderer serves a DIFFERENT app than this route's projection
    /// (`renderer_app` ≠ `projection.epr_id`). Rendering would produce the
    /// wrong app's markup, so SSR is skipped BEFORE any V8 work — the
    /// /lamad-dark failure mode, now named and render-free.
    RendererAppMismatch,
    // The Shell* + Compose variants below: a non-empty render succeeded, but
    // the bundle-carrying shell could not be composed (see
    // `compose_render_with_shell`) — a render doc carries NO client bundles on
    // its own, so serving it raw is a dead-end static page. Shed to the
    // fallback bundle (which DOES carry the client bundles) so the page is
    // always hydratable. Each variant names the seam that failed — the
    // predecessor single `shell-unavailable` tag hid a cross-app selector bug
    // and an upstream fetch stall behind one string for two weeks.
    /// No projection to resolve a shell URL from (legacy Registry dispatch).
    ShellNoProjection,
    /// The storage upstream's circuit breaker is open — shell fetch skipped.
    ShellBreakerOpen,
    /// The shell HTTP fetch failed (non-2xx, timeout, connect error).
    ShellFetchFailed,
    /// The renderer is current, but the hydrating browser shell is still from
    /// an older declared head. Composing the two would expose a mixed release:
    /// new server markup with old scripts and version metadata. Keep serving
    /// the coherent projected fallback until the browser head upgrades.
    BrowserShellBehind,
    /// This doorway's own warmup pass has produced NOTHING (see
    /// `WarmupState::is_empty_warm`) — a cold shell cache with a closed
    /// breaker used to fall into `ShellPlan::Fetch` here regardless, paying
    /// the full `EPR_DISPATCH_TIMEOUT_SECS` (10s) wall for a shell no upstream
    /// has ever confirmed serving. MEASURED (local mesh 2026-08-21): `GET /`
    /// 503'd at exactly 10.0s, recurring, while `/db/content/*` through the
    /// SAME doorway answered in 3-57ms with the breaker closed the whole
    /// time — the stall was not upstream unavailability, it was this doorway
    /// gambling the full budget on a shell it had no local evidence for. No
    /// served head ⇒ skip the fetch, fall back to the CSR shell NOW.
    WarmupEmpty,
    /// The splice itself refused — typed by `elohim_render::ComposeError`
    /// (render-root-missing / render-root-unclosed / shell-root-missing).
    Compose(elohim_render::ComposeError),
}

impl SsrFallbackReason {
    fn as_skip_str(&self) -> &'static str {
        match self {
            SsrFallbackReason::AuthModeUnsupported => "auth-mode-not-supported",
            SsrFallbackReason::Overflow => "overflow",
            SsrFallbackReason::SpecParseError => "spec-parse-error",
            SsrFallbackReason::RendererAbsent => "renderer-absent",
            SsrFallbackReason::RenderError(_) => "render-error",
            SsrFallbackReason::ErrorBackoff => "error-backoff",
            SsrFallbackReason::EmptyRender => "empty-render",
            SsrFallbackReason::RendererAppMismatch => "renderer-app-mismatch",
            SsrFallbackReason::ShellNoProjection => "shell-no-projection",
            SsrFallbackReason::ShellBreakerOpen => "shell-breaker-open",
            SsrFallbackReason::ShellFetchFailed => "shell-fetch-failed",
            SsrFallbackReason::BrowserShellBehind => "browser-shell-behind",
            SsrFallbackReason::WarmupEmpty => "warmup-empty",
            SsrFallbackReason::Compose(e) => e.reason_str(),
        }
    }
}

/// Tag a projected-bundle fallback response with `x-ssr-skipped:<reason>` so an
/// EPR route that classified SSR-eligible but shed to the bundle is observable
/// (the SSR arm never ran; the bundle already carries the chrome island). Pure.
fn with_ssr_skipped_header(
    mut resp: Response<Full<Bytes>>,
    reason: &SsrFallbackReason,
) -> Response<Full<Bytes>> {
    resp.headers_mut().insert(
        "x-ssr-skipped",
        hyper::header::HeaderValue::from_static(reason.as_skip_str()),
    );
    resp
}

/// Tag a composed SSR response (or a warm bundle serve) with the shell's
/// provenance. A shell served from the doorway's OWN last-reconciled projection
/// — no upstream read in this request — carries
/// `x-elohim-bundle: last-reconciled`: honest, machine-readable, possibly
/// one-behind. A shell confirmed against the upstream this request carries no
/// marker, so the header DROPS the moment the upstream answers again. Pure.
fn with_bundle_provenance_header(
    mut resp: Response<Full<Bytes>>,
    provenance: ShellProvenance,
) -> Response<Full<Bytes>> {
    if let Some(value) = provenance.header_value() {
        // `from_str` rather than `from_static`: `behind;<reason>` carries a
        // build-time asset name, so the value is no longer a fixed set. An
        // unencodable value drops the marker rather than failing the serve — a
        // diagnostic must never be the reason a visitor gets no page.
        if let Ok(header) = hyper::header::HeaderValue::from_str(value.as_ref()) {
            resp.headers_mut().insert("x-elohim-bundle", header);
        }
        // The same fact in the freshness vocabulary, ALONGSIDE the existing
        // marker (never replacing it — `x-elohim-bundle` is its own contract
        // and a2o reads it). A warm shell IS amber by the definition the
        // storage proxy uses: true, locally-held bytes that no upstream
        // witnessed on this request. Saying so in one vocabulary across both
        // paths is what lets a client reason about staleness without knowing
        // which internal path answered it.
        resp.headers_mut().insert(
            crate::routes::storage_proxy::X_ELOHIM_FRESHNESS,
            hyper::header::HeaderValue::from_static("amber"),
        );
    }
    resp
}

/// At the EPR-router dispatch: divert to the V8 SSR engine only when the route
/// classified SSR-eligible AND a renderer is loaded. A non-SSR disposition, or a
/// renderer-absent doorway, serves the projected bundle directly — the cheapest
/// path and today's exact behavior. Pure, so the decision is unit-testable
/// without a live storage or renderer.
fn epr_should_serve_ssr(
    channel: elohim_views::projection::Channel,
    dispo: &Disposition,
    renderer_present: bool,
) -> bool {
    channel == elohim_views::projection::Channel::Converged
        && matches!(dispo, Disposition::SsrRoute { .. })
        && renderer_present
}

/// Detect a "successful but empty" Angular SSR render: the render returned HTML,
/// but no route component was activated, so the `<router-outlet>` has no element
/// sibling after it — only comment/whitespace nodes before `</app-root>`.
///
/// WHY an empty render MUST shed to the fallback bundle: the SSR document
/// template (`SSR_DOCUMENT`) carries NO client bundles by construction. An SSR
/// render is meant to be progressively enhanced by the client bundles that the
/// *fallback* SPA index ships. An empty shell (outlet with no activated
/// component) can therefore never hydrate — there is no server-rendered content
/// to enhance AND no client script to bootstrap the app — so serving or caching
/// it is a permanent blank page. Treating it exactly like a render error routes
/// the request to `SsrFallback::ProjectedEpr` (or the Registry CSR shell), which
/// DOES carry the client bundles and boots the app normally: the safe serve. A
/// HEALTHY render places the activated route component as an element sibling
/// immediately after the outlet (`</router-outlet><app-home …>…</app-home>`); an
/// empty one has only comment nodes.
///
/// Semantics: returns `true` iff the document contains at least one
/// `<router-outlet` AND no router-outlet in it is followed by an element sibling.
/// A document with NO `<router-outlet` returns `false` — we cannot judge a
/// non-router document (e.g. a raw error page) and must not gate it. Dependency-
/// free string scanning; Angular emits lowercase tag names.
fn render_output_is_empty(html: &str) -> bool {
    let mut found_outlet = false;
    let mut search_from = 0usize;
    while let Some(rel) = html[search_from..].find("<router-outlet") {
        found_outlet = true;
        let outlet_start = search_from + rel;
        // Advance past this outlet's close tag. Angular emits
        // `<router-outlet …></router-outlet>` (an empty element — the activated
        // component is a SIBLING, never a child). If a close tag is somehow
        // absent, treat the remainder of the document as "after the outlet".
        let after_close = match html[outlet_start..].find("</router-outlet>") {
            Some(close_rel) => outlet_start + close_rel + "</router-outlet>".len(),
            None => html.len(),
        };
        // Strip comment nodes (`<!-- … -->`, including the empty `<!---->`) and
        // whitespace repeatedly, to reach the next real sibling node.
        let mut rest = html[after_close..].trim_start();
        while let Some(stripped) = rest.strip_prefix("<!--") {
            match stripped.find("-->") {
                Some(end) => rest = stripped[end + "-->".len()..].trim_start(),
                // An unterminated comment eats the rest of the document — no
                // element sibling can follow.
                None => {
                    rest = "";
                    break;
                }
            }
        }
        // An element sibling opens with `<` immediately followed by an ASCII
        // letter (an opening tag). A closing tag (`</…`), a comment, or text does
        // not — those mean no activated component followed this outlet.
        let bytes = rest.as_bytes();
        let activated = bytes.first() == Some(&b'<')
            && matches!(bytes.get(1), Some(b) if b.is_ascii_alphabetic());
        if activated {
            // At least one outlet has an activated component → not an empty shell.
            return false;
        }
        search_from = after_close;
    }
    found_outlet
}

/// Join an error's `source()` chain into one line (`a: b: c`) so transport
/// failures name their terminal cause (connect refused vs timed out vs DNS)
/// instead of stopping at reqwest's opaque "error sending request" Display —
/// the truncation that kept the 2026-08-13 shell-fetch timeout class opaque.
fn error_with_source_chain(e: &dyn std::error::Error) -> String {
    let mut out = e.to_string();
    let mut cur = e.source();
    while let Some(s) = cur {
        out.push_str(": ");
        out.push_str(&s.to_string());
        cur = s.source();
    }
    out
}

/// Produce the fallback response for `serve_ssr_route`. Consumes `req` (the
/// legacy `forward_to_storage` fallbacks need it) and `fallback` (owned so the
/// `ProjectedEpr` variant can move its `EprProjectionView` into the proxy).
async fn ssr_fallback_response(
    state: &AppState,
    req: Request<Incoming>,
    path: &str,
    endpoint: &str,
    chrome_context_json: &str,
    fallback: SsrFallback,
    reason: SsrFallbackReason,
) -> Response<Full<Bytes>> {
    // Negotiated before `req` is consumed by the proxy/dispatch arms below.
    let wants_html = routes::catching_up::accepts_html(req.headers());
    let if_none_match = req.headers().get(hyper::header::IF_NONE_MATCH).cloned();
    match fallback {
        SsrFallback::Registry => match reason {
            SsrFallbackReason::AuthModeUnsupported
            | SsrFallbackReason::Overflow
            | SsrFallbackReason::ErrorBackoff
            | SsrFallbackReason::EmptyRender
            | SsrFallbackReason::RendererAppMismatch
            | SsrFallbackReason::ShellNoProjection
            | SsrFallbackReason::ShellBreakerOpen
            | SsrFallbackReason::ShellFetchFailed
            | SsrFallbackReason::BrowserShellBehind
            | SsrFallbackReason::WarmupEmpty
            | SsrFallbackReason::Compose(_) => ssr_spa_shell_fallback_with_skip_reason(
                Some(reason.as_skip_str()),
                Some(chrome_context_json),
            ),
            SsrFallbackReason::RenderError(err) => {
                ssr_spa_shell_fallback_with_error(&err, Some(chrome_context_json))
            }
            SsrFallbackReason::SpecParseError | SsrFallbackReason::RendererAbsent => {
                let agent_cid_owned = resolve_agent_cid_from_request(state, &req);
                let voucher = state.vouch_for(&req);
                let ctx = routes::ForwardCtx {
                    agent_cid: agent_cid_owned.as_deref(),
                    voucher: voucher.as_ref(),
                    pantry: Some(state.freshness_pantry.as_ref()),
                    stage: Some(state.network_stage),
                    ..Default::default()
                };
                routes::forward_to_storage(
                    req,
                    endpoint,
                    path,
                    &state.storage_proxy_client,
                    &state.upstream_breakers,
                    ctx,
                )
                .await
            }
        },
        SsrFallback::ProjectedEpr(projection) => {
            // EVERY fallback serves the projected bundle; the chrome island is
            // spliced inside the admitted byte path (never double-spliced — the
            // SSR-serve inject path is a disjoint branch that never runs on any
            // request that reaches here). The EPR-router caller already folded
            // before attempting SSR, so this fallback must not re-read standing.
            let resp = serve_admitted_projection_response(
                state,
                path,
                *projection,
                chrome_context_json,
                wants_html,
                if_none_match,
            )
            .await;
            with_ssr_skipped_header(resp, &reason)
        }
    }
}

/// The projected app's shell document URL — the browser build's entry file
/// (index.html), which carries the client bundle `<script>`s, `<title>`,
/// `<base>`, and styles. This is the SAME storage `/apps/{epr}/{entry}` surface
/// `dispatch_to_projected_epr` serves on a CSR fallback; a successful SSR render
/// is composed INTO it (see `compose_render_with_shell`) so it can hydrate.
/// Mirrors `dispatch_to_projected_epr`'s `spaFallback=0` propagation.
///
/// `declared_head` BINDS the read to the release the bytes will be archived
/// under. A slug is a moving pointer: fetching `/apps/{slug}/index.html` and
/// stocking the answer under the head the doorway's own projection declares are
/// two reads of a pointer that moves between them, and on 2026-09-04 that
/// stocked an old-era shell (referencing a `main-*.js` no longer in the bundle)
/// under `sha256-7725d4…`, where it classified `AtHead` and served forever.
/// `routes/apps.rs::resolved_app_path` has always been immune for exactly this
/// reason. With no declared head only the slug can name the app — the answer is
/// then served but never archived (see `warm_shell::stock_and_return`).
fn projected_shell_url(
    storage_url: &str,
    projection: &elohim_views::projection::EprProjectionView,
    declared_head: Option<&str>,
) -> String {
    let base = storage_url.trim_end_matches('/');
    let address = declared_head.unwrap_or(projection.epr_id.as_str());
    if projection.spa_fallback {
        format!("{}/apps/{}/{}", base, address, projection.entry_file)
    } else {
        format!(
            "{}/apps/{}/{}?spaFallback=0",
            base, address, projection.entry_file
        )
    }
}

/// Compose a successful (non-empty) SSR render into the projected app's
/// bundle-carrying shell so the served document can hydrate. The V8 render is
/// produced against a minimal document template that carries NO client bundles;
/// the shell (the browser build's index.html — already the CSR-fallback source)
/// carries the `main-<hash>.js` scripts + `<title>` + `<base>` but an empty
/// `<app-root>` placeholder. On success returns the composed HTML. Returns `None`
/// when the shell can't be fetched or composed — the caller then sheds to the
/// bundle fallback (guaranteed hydratable), never serving a bundle-less render.
///
/// Only the `SsrFallback::ProjectedEpr` dispatch (the EPR router — what serves
/// `/`) can resolve a shell URL; the legacy `Registry` path has no projection and
/// returns `None` (its CSR-shell fallback already carries bundles). Honors the
/// same per-upstream breaker + tight timeout the dispatch path uses, so a blocked
/// peer fast-fails here instead of riding the fetch wall on the render hot path.
async fn compose_render_with_shell(
    state: &AppState,
    fallback: &SsrFallback,
    rendered_html: &str,
) -> Result<(String, ShellProvenance), SsrFallbackReason> {
    let SsrFallback::ProjectedEpr(projection) = fallback else {
        return Err(SsrFallbackReason::ShellNoProjection);
    };
    let storage_url = state
        .args
        .storage_url
        .as_deref()
        .ok_or(SsrFallbackReason::ShellNoProjection)?;
    let (shell_html, provenance) = resolve_projected_shell(state, projection, storage_url).await?;
    if matches!(provenance, ShellProvenance::Behind(_)) {
        return Err(SsrFallbackReason::BrowserShellBehind);
    }
    elohim_render::compose_ssr_with_shell(rendered_html, &shell_html)
        .map_err(SsrFallbackReason::Compose)
        .map(|composed| (composed, provenance))
}

/// Resolve the projected app's bundle-carrying shell — **cache-first**.
///
/// Task 3.4's cure for the born-red apex scenario. The shell used to be fetched
/// from the storage upstream on EVERY `/` request under the full
/// `EPR_DISPATCH_TIMEOUT_SECS` wall; during post-deploy catch-up that is a
/// doomed 10s stall on the browser hot path (10.07s/200 on doorway-alpha,
/// 20.08s/503 on the apex, verified 2026-08-18) while the same doorway's
/// `/db/content` path shed honestly in 63ms.
///
/// Now: a shell held in the doorway's own last-reconciled projection is served
/// with NO upstream read at all; a cold cache with an unreachable upstream sheds
/// IMMEDIATELY through the existing catching-up contract (the caller's fallback
/// path), never a stall. Only the shell document moves — data routes keep their
/// shed contract untouched.
async fn resolve_projected_shell(
    state: &AppState,
    projection: &elohim_views::projection::EprProjectionView,
    storage_url: &str,
) -> Result<(String, ShellProvenance), SsrFallbackReason> {
    // Endpoint key shared with `forward_to_storage`/the EPR dispatch, so one
    // breaker per storage peer governs every path. A warm serve must never
    // consume a half-open trial it isn't going to resolve (the 2026-07-20
    // half-open LATCH shape) — so this asks `would_shed`, which is a true
    // read. The comment here used to claim `is_open` "only READS the circuit";
    // it does not, it admits a trial, and that claim sat directly on top of the
    // bug it described until 2026-08-21.

    // No served head, anywhere: this doorway's own warmup pass produced NOTHING
    // (see `WarmupState::is_empty_warm`), so there is no local evidence the
    // shell this request would fetch exists at all. MEASURED (local mesh
    // 2026-08-21): with the breaker CLOSED and `/db/content/*` answering in
    // 3-57ms on the same peer, `GET /` still 503'd at exactly 10.0s — cache
    // Cold + breaker closed used to fall straight into `ShellPlan::Fetch`
    // below regardless, paying the FULL EPR_DISPATCH_TIMEOUT_SECS wall on a
    // shell request with no local corroboration it would ever answer fast.
    // Skip the fetch outright and let the caller fall back to the CSR shell
    // NOW — never a doomed 10s stall on the browser hot path.
    if state
        .warmup_state
        .as_ref()
        .is_some_and(|ws| ws.is_empty_warm())
    {
        return Err(SsrFallbackReason::WarmupEmpty);
    }

    let endpoint = storage_url.trim_end_matches('/');
    let upstream_available = !state.upstream_breakers.would_shed(endpoint);

    let outcome = crate::render::warm_shell::resolve_shell(
        &state.warm_shell,
        &projection.epr_id,
        &projection.entry_file,
        upstream_available,
        // The URL is built INSIDE the closure from the head `resolve_shell`
        // classified against, so the read is addressed by the very hash its
        // answer will be stocked under — never by the moving slug.
        |budget, declared_head| {
            let shell_url = projected_shell_url(storage_url, projection, declared_head.as_deref());
            async move { fetch_shell_from_upstream(state, endpoint, &shell_url, budget).await }
        },
    )
    .await;

    match outcome {
        crate::render::warm_shell::ShellOutcome::Warm(shell) => {
            tracing::debug!(
                target: "doorway::ssr",
                app = %projection.epr_id,
                head = %shell.blob_cid,
                "SSR shell served from the warm-boot cache — no upstream fetch"
            );
            Ok((shell.html(), ShellProvenance::LastReconciled))
        }
        crate::render::warm_shell::ShellOutcome::Behind { shell, reason } => {
            // Bytes in hand, but the head they name is not confirmed current
            // AND deliverable. Serve them — a possibly-stale page that boots
            // beats the blank one 2026-09-08 produced — and say exactly why.
            tracing::info!(
                target: "doorway::ssr",
                app = %projection.epr_id,
                head = %shell.blob_cid,
                reason = %reason.class(),
                "SSR shell served BEHIND — head not confirmed deliverable"
            );
            Ok((shell.html(), ShellProvenance::Behind(reason)))
        }
        crate::render::warm_shell::ShellOutcome::Fresh(shell) => {
            // A slug-addressed read confirmed no head — say so on the wire.
            let provenance = ShellProvenance::for_fresh(shell.head_bound);
            Ok((shell.html(), provenance))
        }
        crate::render::warm_shell::ShellOutcome::Unavailable
        | crate::render::warm_shell::ShellOutcome::Converging(_) => {
            // Cold cache AND no upstream answer. Name which one so the shed
            // accounting keeps distinguishing "circuit already open" (no attempt
            // made) from "the attempt failed".
            if upstream_available {
                Err(SsrFallbackReason::ShellFetchFailed)
            } else {
                Err(SsrFallbackReason::ShellBreakerOpen)
            }
        }
    }
}

/// Best-effort background pre-warm: resolve every EPR-mounted app's shell NOW,
/// off the request hot path, so a real browser's first `/` never pays the Cold
/// `ShellPlan::Fetch` tax `resolve_projected_shell` above budgets
/// `EPR_DISPATCH_TIMEOUT_SECS` for.
///
/// MEASURED (local mesh regen, 2026-08-22 — the fresh evidence that refined
/// this from "shell fetch hangs" to "cold-cache first-fetch legitimately takes
/// several seconds and nobody pays it before a real user does"): doorway B
/// `GET /` 503'd at 11.1s with `servedBundleHeads` already populated and the
/// breaker CLOSED; the immediate re-probe was 200 in 13.4s then 200 in 2.5ms.
/// The renderer (registry-materialized at boot) was warm; the WARM SHELL
/// store (the separate Mongo-backed `app_file_cache` `resolve_projected_shell`
/// reads) was cold — nothing had ever fetched-and-cached this app's index.html
/// document, so the first real request paid that cost and rode past the shed
/// wall. Boot already hydrates `warm_shell` from the Mongo archive
/// (`main.rs`), but ONLY for mounts the EPR router already knew about at that
/// instant — a mount that appears via the periodic self-heal refresh (storage
/// was still catching up at boot) never gets hydrated OR pre-fetched again.
///
/// Call after boot's warm-boot hydrate and after every periodic EPR-router
/// refresh tick (`main.rs`) — never on the request path. Each mount pays this
/// cost AT MOST once per (slug, entry_file, storage head): once `warm_shell`
/// holds a shell at the declared head, `resolve_projected_shell`'s `AtHead`
/// class always `ServeWarm`s, so repeated calls here are cheap no-ops. If this
/// doorway's own warmup is still empty (`WarmupState::is_empty_warm`),
/// `resolve_projected_shell` short-circuits to `WarmupEmpty` immediately —
/// there is nothing yet worth pre-warming.
pub async fn prewarm_projected_shells(state: &AppState) {
    let Some(storage_url) = state.args.storage_url.as_deref() else {
        return;
    };
    // Dedup by (epr_id, entry_file): several mount paths commonly resolve to
    // the SAME app (e.g. `/` and `/threshold` both landing) and must not pay
    // the fetch twice.
    let mut seen = std::collections::HashSet::new();
    let targets: Vec<elohim_views::projection::EprProjectionView> = state
        .epr_router
        .projections()
        .into_iter()
        .filter(|projection| {
            seen.insert((projection.epr_id.clone(), projection.entry_file.clone()))
        })
        .collect();

    for projection in &targets {
        match resolve_projected_shell(state, projection, storage_url).await {
            // Already warm at the declared head, or freshly converged this
            // call — either way, no browser will pay this fetch now.
            Ok(_) => {}
            Err(reason) => {
                tracing::debug!(
                    target: "doorway::ssr",
                    app = %projection.epr_id,
                    reason = reason.as_skip_str(),
                    "shell pre-warm did not resolve (best-effort; the lazy \
                     per-request path still converges when it can)"
                );
            }
        }
    }
}

/// The upstream half of the shell read, run ONLY when the warm cache cannot
/// answer (cold) or is provably one behind (upgrade). Owns the breaker trial:
/// whoever consumes a trial MUST resolve its outcome on every terminal path or
/// the breaker parks in HalfOpen forever.
async fn fetch_shell_from_upstream(
    state: &AppState,
    endpoint: &str,
    shell_url: &str,
    budget: crate::render::warm_shell::FetchBudget,
) -> Option<crate::render::warm_shell::FetchedShell> {
    use crate::render::warm_shell::{FetchBudget, FetchedShell};

    // An upgrade already holds a serviceable answer — it must never gamble the
    // full dispatch wall on a marginally fresher one.
    let timeout_secs = match budget {
        FetchBudget::Full => EPR_DISPATCH_TIMEOUT_SECS,
        FetchBudget::Upgrade => crate::render::warm_shell::SHELL_UPGRADE_TIMEOUT_SECS,
    };
    let trial = state.upstream_breakers.begin(endpoint)?;
    let fetch_started = std::time::Instant::now();
    match state
        .storage_proxy_client
        .get(shell_url)
        .timeout(std::time::Duration::from_secs(timeout_secs))
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => {
            let content_type = resp
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("text/html")
                .to_string();
            match resp.bytes().await {
                Ok(bytes) => {
                    trial.record(true);
                    Some(FetchedShell {
                        bytes: bytes.to_vec(),
                        content_type,
                    })
                }
                Err(e) => {
                    tracing::warn!(
                        target: "doorway::ssr",
                        shell_url = %shell_url,
                        elapsed_ms = fetch_started.elapsed().as_millis() as u64,
                        error = %e,
                        "SSR shell fetch: body read failed"
                    );
                    trial.record(false);
                    None
                }
            }
        }
        Ok(resp) => {
            let status_u16 = resp.status().as_u16();
            tracing::warn!(
                target: "doorway::ssr",
                shell_url = %shell_url,
                status = status_u16,
                elapsed_ms = fetch_started.elapsed().as_millis() as u64,
                "SSR shell fetch: non-success status"
            );
            // Defer to the ONE classifier. This arm recorded an unconditional
            // failure, so a 404 shell (normal for an unseeded slug) or a 503
            // (upstream backpressure — liveness PROVEN) counted toward opening
            // a breaker that is keyed by ENDPOINT, taking every `/db` route on
            // the peer down with it. Only a never-answered upstream — the
            // `Err` arm below — is a breaker failure.
            trial.record(
                crate::routes::storage_proxy::ProxyOutcome::classify(status_u16)
                    != crate::routes::storage_proxy::ProxyOutcome::Failure,
            );
            None
        }
        Err(e) => {
            // A stalled upstream rides the budget above — the elapsed_ms field
            // distinguishes a timeout (peer stall) from an instant connect
            // refusal in the shed accounting.
            tracing::warn!(
                target: "doorway::ssr",
                shell_url = %shell_url,
                budget_secs = timeout_secs,
                elapsed_ms = fetch_started.elapsed().as_millis() as u64,
                error = %error_with_source_chain(&e),
                "SSR shell fetch failed"
            );
            trial.record(false);
            None
        }
    }
}

/// Serve a `render:"angular-ssr"` route through the V8 SSR engine, gated by the
/// peer `RenderCapabilityProfile` (auth-mode claim → render semaphore → render
/// cache → per-request fetcher+credential → render trace/stats → chrome splice).
/// Every shed/failure degrades via `fallback`. Shared by BOTH dispatch sites so
/// the SSR body is never duplicated: the legacy registry arm passes
/// `SsrFallback::Registry` (CSR shell / storage proxy), the EPR-router block
/// passes `SsrFallback::ProjectedEpr` (the projected bundle, chrome-carrying).
///
/// OP-GATE INVARIANT: this helper's `forward_to_storage` fallback (Registry
/// variant, spec-parse / renderer-absent) carries NO delegates-compute op-gate
/// and NO write-method guard — the gate lives only in the StorageProxy arm. Both
/// call sites are GET-only: the main-match `SsrRoute` arm classifies a gated
/// write (`POST /db/content*`) as StorageProxy, never SsrRoute (no
/// server-controlled render_spec — pinned by
/// `gated_writes_classify_as_storage_proxy_not_ssr`), and the EPR-router block
/// is guarded by `MethodClass::is_read()` (GET, or a HEAD served as a GET; a
/// write is `MethodClass::Write`). A gated write can never reach here. If
/// a manifest ever attaches a render_spec to `/db/content*`, hoist the gate into
/// `forward_to_storage` rather than relying on this invariant.
async fn serve_ssr_route(
    state: &AppState,
    req: Request<Incoming>,
    path: &str,
    spec: String,
    endpoint: String,
    observation_id: Option<&str>,
    fallback: SsrFallback,
) -> Response<Full<Bytes>> {
    // Native runtime chrome: build the omnibar element's inline context island
    // ONCE (authoritative slug + authenticated flag from this request). Both the
    // SSR serve and every fallback splice this identical island.
    let chrome_context_json = build_chrome_context_json(path, &req);

    // App-match gate (BEFORE any render/breaker/semaphore work): a renderer
    // can only produce ITS OWN app's markup. A projected route belonging to an
    // app no loaded renderer serves must not be rendered at all — rendering
    // the wrong app burns a V8 pass whose output compose then rightly refuses
    // (the /lamad-dark shape: every lamad request paid a landing-app render
    // just to shed to CSR). Skip render-free, named. Gate and renderer lookup
    // share RendererRegistry::select, so they cannot drift apart.
    if let SsrFallback::ProjectedEpr(projection) = &fallback {
        if state.renderer_registry.mismatch(&projection.epr_id) {
            tracing::info!(
                target: "doorway::ssr",
                path = %path,
                loaded_apps = %state.renderer_registry.app_names(),
                projected_app = %projection.epr_id,
                "no loaded renderer serves this app — SSR skipped without rendering"
            );
            return ssr_fallback_response(
                state,
                req,
                path,
                &endpoint,
                &chrome_context_json,
                fallback,
                SsrFallbackReason::RendererAppMismatch,
            )
            .await;
        }
    }

    // Render-failure circuit breaker (FIRST gate, cheapest + most protective):
    // after FAILURE_THRESHOLD consecutive render errors the breaker is OPEN, so
    // we skip the V8 diversion entirely and serve the fallback tagged
    // x-ssr-skipped: error-backoff — instead of each request burning a doomed
    // render first (the un-cached-failure TTFB balloon during a systemic outage,
    // e.g. a server bundle the runtime cannot load). A single successful render
    // closes it. See `crate::render::breaker`.
    if state.ssr_render_breaker.is_open() {
        return ssr_fallback_response(
            state,
            req,
            path,
            &endpoint,
            &chrome_context_json,
            fallback,
            SsrFallbackReason::ErrorBackoff,
        )
        .await;
    }

    // Auth-mode enforcement: if the doorway publishes a render_capability claim
    // and the request's posture isn't in the claim's auth_modes, fall back with
    // x-ssr-skipped: auth-mode-not-supported. Closes the audit's anonymous-
    // render-of-authenticated-content failure mode at the dispatch boundary.
    if let Some(claim) = state.render_capability.as_ref() {
        let posture = determine_auth_posture(&req);
        if !claim.auth_modes.iter().any(|m| m == posture.as_claim_str()) {
            tracing::info!(
                target: "doorway::ssr",
                path = %path,
                posture = %posture.as_claim_str(),
                claim_modes = ?claim.auth_modes,
                "auth mode not in claim — SSR fallback"
            );
            return ssr_fallback_response(
                state,
                req,
                path,
                &endpoint,
                &chrome_context_json,
                fallback,
                SsrFallbackReason::AuthModeUnsupported,
            )
            .await;
        }
    }

    // Concurrency limiter: bound simultaneous V8 renders by
    // render_capability.max_concurrent_renders (or the conservative default the
    // semaphore was sized to when no capability was derived — see
    // doorway::render::ssr_semaphore_permits). Overflow sheds to the fallback
    // with x-ssr-skipped: overflow — no queueing (a fallback beats waiting).
    let _render_permit = match state.render_semaphore.as_ref() {
        Some(sem) => match Arc::clone(sem).try_acquire_owned() {
            Ok(p) => Some(p),
            Err(_) => {
                tracing::info!(
                    target: "doorway::ssr",
                    path = %path,
                    available = sem.available_permits(),
                    "render semaphore at limit — SSR fallback"
                );
                // SSR saturation is otherwise INVISIBLE to status-code metrics
                // (the shed still serves HTTP 200). Emit a distinct, greppable,
                // aggregation-countable signal on its own `ssr_busy` target.
                tracing::warn!(
                    target: "ssr_busy",
                    counter = "ssr_render_busy_total",
                    path = %path,
                    available = sem.available_permits(),
                    "SSR render queue saturated — shedding to fallback (HTTP 200)"
                );
                return ssr_fallback_response(
                    state,
                    req,
                    path,
                    &endpoint,
                    &chrome_context_json,
                    fallback,
                    SsrFallbackReason::Overflow,
                )
                .await;
            }
        },
        // No semaphore → no limiter; renderer absence is handled below.
        None => None,
    };

    // Select the renderer FOR THIS ROUTE'S APP (the mismatch gate above
    // guarantees a projected app reaching here has one; a legacy Registry
    // route with no projection gets the default renderer).
    let selected_renderer = state.renderer_registry.select(match &fallback {
        SsrFallback::ProjectedEpr(p) => Some(p.epr_id.as_str()),
        SsrFallback::Registry => None,
    });
    if let Some(renderer) = selected_renderer.as_ref() {
        let render_spec = match elohim_render::RenderSpec::parse(&spec) {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!(
                    target: "doorway::ssr",
                    path = %path,
                    spec = %spec,
                    error = %e,
                    "Unknown render spec — SSR fallback"
                );
                return ssr_fallback_response(
                    state,
                    req,
                    path,
                    &endpoint,
                    &chrome_context_json,
                    fallback,
                    SsrFallbackReason::SpecParseError,
                )
                .await;
            }
        };

        let url = format!(
            "{}{}",
            path,
            req.uri()
                .query()
                .map(|q| format!("?{q}"))
                .unwrap_or_default()
        );

        // Build the originating user's credential for the V8 fetch shim
        // (anonymous → None). Forwards the session header to outbound storage
        // fetches so reach-aware content renders for logged-in users instead of
        // falling back to public — the SSR-audit anonymous-render failure mode.
        //
        // Constructed BEFORE the cache lookup because the fetcher's declared
        // trust scope decides whether this request may touch the shared render
        // cache at all (see below).
        let user_credential = build_ssr_user_credential(&req);
        let fetcher: Arc<dyn elohim_render::DataFetcher> = Arc::new(
            crate::ssr::ResolverFetcher::new(
                // NOT storage_proxy_client: a render fetch's connection is
                // established on the render thread's runtime, which stops being
                // polled the moment the render ends. See init_ssr_render_client.
                Arc::clone(&state.ssr_render_client),
                endpoint.clone(),
            )
            .maybe_with_user_credential(user_credential),
        );
        // The trust scope of THIS request's fetcher. `Principal` (a credentialed
        // render) is excluded from the render cache in BOTH directions: the
        // cache key carries no principal, so a credentialed render stored under
        // it would be served to every other requester for the TTL, and a
        // credentialed requester served from it would get someone else's
        // reach-gated view. See `crate::ssr::render_is_cache_shareable`.
        let render_trust = fetcher.trust_scope();

        // MVP cache key: (url, spec_version) — deliberately principal-free; the
        // trust gate above, not the key, is what scopes this cache.
        // `fetched_inputs` is captured in the audit trail (RenderOutput) but not
        // in the lookup key. Hash-aware invalidation lands with a DHT signal
        // subscriber driving evictions (Task 14+).
        let cache_key = crate::ssr::render_cache_key(&url, &[], "v1");
        if let Some(cached_html) =
            crate::ssr::cached_render_for_trust(&state.cache, &cache_key, render_trust)
        {
            tracing::debug!(target: "doorway::ssr", path = %path, "SSR cache HIT");
            // The cache holds the UN-composed render (the shell's bundle hashes
            // vary per deploy and must never be baked into the render-TTL entry).
            // Compose it into the bundle-carrying shell at serve time; on failure
            // shed to the hydratable bundle fallback rather than serve a
            // bundle-less document.
            return match compose_render_with_shell(state, &fallback, &cached_html).await {
                Ok((composed, provenance)) => with_bundle_provenance_header(
                    ssr_html_response_with_observability(
                        composed,
                        "HIT",
                        state.render_capability.as_ref(),
                        None,
                        Some(&chrome_context_json),
                    ),
                    provenance,
                ),
                Err(reason) => {
                    tracing::warn!(
                        target: "doorway::ssr",
                        path = %path,
                        reason = reason.as_skip_str(),
                        "SSR shell composition unavailable (cache HIT) — serving hydratable bundle fallback"
                    );
                    ssr_fallback_response(
                        state,
                        req,
                        path,
                        &endpoint,
                        &chrome_context_json,
                        fallback,
                        reason,
                    )
                    .await
                }
            };
        }

        // Test-only stall fault injection (env-gated, off by default), applied to
        // the per-request fetcher (renders run against ctx.data_fetcher). Applied
        // after the cache lookup so the fault-injection warning marks an actual
        // render, not a cache hit. The decorator delegates `trust_scope`, so
        // `render_trust` computed above still describes this fetcher.
        let fetcher = crate::ssr::maybe_inject_stall_fault(fetcher);
        // 60s wall: cold-start parses a ~51MB bundle (171 .mjs files) + walks
        // Angular bootstrap (which fetches); warm renders settle to tens of ms
        // once deno_core's module loader caches imports + V8 JIT settles.
        let ctx = elohim_render::RenderContext {
            spec: render_spec,
            url: url.clone(),
            data_fetcher: fetcher,
            limits: elohim_render::RenderLimits {
                wall_time_ms: 60_000,
                ..Default::default()
            },
        };
        // Measure the render. The doorway's ONE piece of CPU-bound work was
        // entirely uncounted: on 2026-08-21 the stall that began at the first
        // lamad render had to be diagnosed from log-line arrival rates, because
        // no metric said a render was happening, how long it took, or how many
        // were in flight. The in-flight tracker is RAII so a cancelled request
        // cannot leave the gauge stuck high.
        let _render_inflight = crate::metrics::SsrRenderInFlight::enter();
        let render_started = std::time::Instant::now();
        let render_result = renderer.render(ctx).await;
        crate::metrics::observe_ssr_render(
            if render_result.is_ok() {
                crate::metrics::SSR_OUTCOME_OK
            } else {
                crate::metrics::SSR_OUTCOME_FAILED
            },
            render_started.elapsed().as_secs_f64() * 1000.0,
        );
        return match render_result {
            Ok(mut out) => {
                // Stamp the correlation token onto the trace so the header + Loki
                // line join browser ↔ doorway ↔ peer.
                if let Some(obs) = observation_id {
                    out.trace.trace_id = obs.to_string();
                }
                // The render-trace signal: terminal classification + per-peer
                // latency. Shipped to Loki (info) and the feed-forward seam for
                // compute-commitment tuning. Emitted BEFORE the empty-shell check
                // so observability sees every render, empty or not.
                tracing::info!(
                    target: "doorway::ssr::trace",
                    path = %path,
                    terminal = out.trace.terminal.as_str(),
                    fetches = out.trace.fetches.len(),
                    wall_ms = out.trace.wall_ms,
                    observation_id = observation_id.unwrap_or(""),
                    "SSR render trace"
                );
                // A degenerate render names the fetches that made it so. The
                // info line above carries only the count.
                if let Some(degenerate) = crate::render::degenerate_fetch_summary(&out.trace) {
                    tracing::warn!(
                        target: "doorway::ssr::trace",
                        path = %path,
                        terminal = out.trace.terminal.as_str(),
                        wall_ms = out.trace.wall_ms,
                        observation_id = observation_id.unwrap_or(""),
                        degenerate_fetches = %degenerate,
                        "SSR render degenerate — fetches that did not arrive"
                    );
                }
                state.render_trace_stats.record(&out.trace);

                // A render can "succeed" yet activate NO route component (a caught
                // bootstrap error inside the app) — an empty <router-outlet> shell.
                // The SSR document template carries no client bundles, so that
                // shell can never hydrate: serving or caching it is a permanent
                // blank page. Treat it exactly like a render error — record a
                // breaker failure, do NOT record success, do NOT cache, and shed to
                // the fallback bundle (which DOES carry the client bundles). See
                // `render_output_is_empty`.
                if render_output_is_empty(&out.html) {
                    // Record the failure; a `true` return is the trip transition —
                    // emit ONE warn when the breaker OPENS (mirrors the Err arm).
                    if state.ssr_render_breaker.record_failure() {
                        tracing::warn!(
                            target: "doorway::ssr",
                            path = %path,
                            threshold = crate::render::breaker::FAILURE_THRESHOLD,
                            cooldown_ms = crate::render::breaker::COOLDOWN_MS,
                            "SSR render breaker OPEN — skipping SSR for the cooldown window \
                             (subsequent skips are silent)"
                        );
                    }
                    tracing::warn!(
                        target: "doorway::ssr",
                        path = %path,
                        "SSR render produced an empty app shell (no activated route component) — SSR fallback"
                    );
                    return ssr_fallback_response(
                        state,
                        req,
                        path,
                        &endpoint,
                        &chrome_context_json,
                        fallback,
                        SsrFallbackReason::EmptyRender,
                    )
                    .await;
                }

                // A successful, non-empty render closes the failure breaker
                // (resets the consecutive-error count).
                state.ssr_render_breaker.record_success();
                let trace = out.trace;
                let html = out.html;
                // Cache the UN-injected, UN-composed render; the chrome island
                // (slug/auth) AND the bundle-carrying shell (per-deploy bundle
                // hashes) are both request/deploy-specific and spliced at serve
                // time on both MISS and a later HIT — never baked into the entry.
                // Trust-scoped: a credentialed (`Principal`) render is NOT
                // written — the key carries no principal, so caching it would
                // serve one user's reach-gated view to everyone for the TTL.
                crate::ssr::cache_render_for_trust(
                    &state.cache,
                    &cache_key,
                    html.clone(),
                    std::time::Duration::from_secs(5 * 60),
                    render_trust,
                );
                // Compose the render into the bundle-carrying shell so it can
                // hydrate; on failure shed to the hydratable bundle fallback.
                match compose_render_with_shell(state, &fallback, &html).await {
                    Ok((composed, provenance)) => with_bundle_provenance_header(
                        ssr_html_response_with_observability(
                            composed,
                            "MISS",
                            state.render_capability.as_ref(),
                            Some(&trace),
                            Some(&chrome_context_json),
                        ),
                        provenance,
                    ),
                    Err(reason) => {
                        tracing::warn!(
                            target: "doorway::ssr",
                            path = %path,
                            reason = reason.as_skip_str(),
                            "SSR shell composition unavailable — serving hydratable bundle fallback"
                        );
                        ssr_fallback_response(
                            state,
                            req,
                            path,
                            &endpoint,
                            &chrome_context_json,
                            fallback,
                            reason,
                        )
                        .await
                    }
                }
            }
            Err(e) => {
                let err_str = format!("{e}");
                // Record the failure; a `true` return is the trip transition —
                // emit ONE warn when the breaker OPENS, not one per subsequent
                // skipped request (those are silent; ongoing failures still show
                // via the per-render warn below on each half-open trial).
                if state.ssr_render_breaker.record_failure() {
                    tracing::warn!(
                        target: "doorway::ssr",
                        path = %path,
                        threshold = crate::render::breaker::FAILURE_THRESHOLD,
                        cooldown_ms = crate::render::breaker::COOLDOWN_MS,
                        error = %err_str,
                        "SSR render breaker OPEN — skipping SSR for the cooldown window \
                         (subsequent skips are silent)"
                    );
                }
                tracing::warn!(
                    target: "doorway::ssr",
                    path = %path,
                    error = %err_str,
                    "SSR render error — SSR fallback"
                );
                ssr_fallback_response(
                    state,
                    req,
                    path,
                    &endpoint,
                    &chrome_context_json,
                    fallback,
                    SsrFallbackReason::RenderError(err_str),
                )
                .await
            }
        };
    }

    // Renderer absent (SSR_BUNDLE_PATH not set) — fall back so the Angular CSR
    // bundle can hydrate client-side (Registry: storage proxy; the EPR site
    // never reaches here — it short-circuits renderer-absent to the bundle).
    tracing::debug!(
        target: "doorway::ssr",
        path = %path,
        "SSR-eligible route but no renderer — SSR fallback"
    );
    ssr_fallback_response(
        state,
        req,
        path,
        &endpoint,
        &chrome_context_json,
        fallback,
        SsrFallbackReason::RendererAbsent,
    )
    .await
}

/// Percent-decode one path segment captured by a prefix/suffix route arm.
///
/// `Uri::path()` hands back the RAW (still percent-encoded) path, so a segment
/// carrying reserved characters arrives escaped. A Holochain agent pub key is
/// standard base64 — it contains `/` and `=`, which any correct client escapes
/// to `%2F` / `%3D` before putting it in a path segment. Handing that escaped
/// text to a registry keyed by the real base64 string never matches, so the
/// lookup 404s on a key the node is actually hosting
/// (conductor-visibility.feature:28).
///
/// Undecodable input (a stray `%` that is not a valid escape) is passed through
/// verbatim rather than dropped: the handler then reports "not found" for the
/// literal thing that was asked for, which is the honest answer.
fn decode_path_segment(raw: &str) -> String {
    urlencoding::decode(raw)
        .map(|decoded| decoded.into_owned())
        .unwrap_or_else(|_| raw.to_string())
}

#[cfg(test)]
mod path_segment_decoding_tests {
    use super::decode_path_segment;

    #[test]
    fn standard_base64_agent_key_survives_percent_encoding() {
        // The exact key that 404'd in elohim-genesis/dev #1489: standard
        // base64 (two `/`, trailing `=`), escaped by encodeURIComponent.
        let encoded = "W%2FeFHpTC1DwhYW3flMJ%2F6pdlxGqPd7D5mhqwu89OCjs%3D";
        assert_eq!(
            decode_path_segment(encoded),
            "W/eFHpTC1DwhYW3flMJ/6pdlxGqPd7D5mhqwu89OCjs=",
            "the registry is keyed by the real base64 string, not its escaped form"
        );
    }

    #[test]
    fn url_safe_key_is_unchanged() {
        // base64url-no-pad (the Holochain display form) has nothing to escape —
        // decoding must be a no-op, not a corruption.
        let key = "uhCAkW-eFHpTC1DwhYW3flMJ_6pdlxGqPd7D5mhqwu89OCjs";
        assert_eq!(decode_path_segment(key), key);
    }

    #[test]
    fn undecodable_segment_passes_through_verbatim() {
        // A lone `%` is not a valid escape; report on what was asked for.
        assert_eq!(decode_path_segment("100%broken"), "100%broken");
    }

    /// The defect end-to-end at its real seam: the escaped segment misses a key
    /// the registry is genuinely holding, and the decoded one finds it.
    /// `main.rs` startup discovery registers every hosted agent under the
    /// STANDARD base64 encoding, which is exactly the form that has to be
    /// escaped to survive a URL path segment.
    #[tokio::test]
    async fn escaped_key_misses_the_registry_and_the_decoded_key_hits() {
        use crate::conductor::{ConductorInfo, ConductorRegistry};

        let registry = ConductorRegistry::new(None).await;
        registry.register_conductor(ConductorInfo {
            conductor_id: "conductor-0".to_string(),
            conductor_url: "ws://cond-0:4445".to_string(),
            admin_url: "ws://cond-0:4444".to_string(),
            capacity_used: 0,
            capacity_max: 50,
        });

        let standard_b64 = "W/eFHpTC1DwhYW3flMJ/6pdlxGqPd7D5mhqwu89OCjs=";
        registry
            .register_agent(standard_b64, "conductor-0", "elohim")
            .await
            .unwrap();

        let escaped = "W%2FeFHpTC1DwhYW3flMJ%2F6pdlxGqPd7D5mhqwu89OCjs%3D";
        assert!(
            registry.get_conductor_for_agent(escaped).is_none(),
            "the escaped form is not a registry key — this is the 404 the route used to return"
        );
        let entry = registry
            .get_conductor_for_agent(&decode_path_segment(escaped))
            .expect("decoding the path segment must find the hosted agent");
        assert_eq!(entry.conductor_id, "conductor-0");
    }
}

// =============================================================================
// Name-routed one-hop relay (WS3 Task 3.3)
// =============================================================================

/// Upper bound on a relayed body. A relay answers a NAME (a projected shell or
/// a deep-linked SPA route), never a media stream — anything larger than this
/// is refused rather than buffered, and the client keeps our honest local
/// verdict. Blob bytes are NOT this path's business (`doorway/CLAUDE.md`
/// §"No Blob Fan-Out").
const RELAY_MAX_BYTES: u64 = 8 * 1024 * 1024;
// The shared transport can carry an app shell up to RELAY_MAX_BYTES. An exact
// commitment record is accepted only under this narrower structural limit.
const COMMITMENT_REFERENCE_MAX_BYTES: usize = 256 * 1024;
const COMMITMENT_REFERENCE_RETRY_AFTER_SECS: u64 = 5;

fn exact_commitment_reference(path: &str) -> Option<&str> {
    let id = path.strip_prefix("/api/v1/commitments/")?;
    (!id.is_empty()
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')))
    .then_some(id)
}

fn commitment_reference_body_matches(
    body: &[u8],
    requested_id: &str,
    holder: &crate::services::name_routing::NameHolder,
) -> bool {
    if body.len() > COMMITMENT_REFERENCE_MAX_BYTES {
        return false;
    }
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(body) else {
        return false;
    };
    if value.get("id").and_then(|v| v.as_str()) != Some(requested_id)
        || value.get("action").and_then(|v| v.as_str()) != Some("project-epr")
        || !matches!(value.get("inScopeOf"), Some(serde_json::Value::Array(_)))
    {
        return false;
    }
    let doorway_scope = format!("doorway:{}", holder.doorway_id);
    let Some(epr_id) = holder.epr_id.as_deref() else {
        return false;
    };
    let epr_scope = format!("epr:{epr_id}");
    crate::routes::receipt::scope_binding_names(
        &value,
        &[doorway_scope.as_str(), epr_scope.as_str()],
    )
}

fn commitment_reference_unavailable(reason: &'static str) -> Response<Full<Bytes>> {
    Response::builder()
        .status(StatusCode::SERVICE_UNAVAILABLE)
        .header("content-type", "application/json")
        .header(
            "retry-after",
            COMMITMENT_REFERENCE_RETRY_AFTER_SECS.to_string(),
        )
        .header("cache-control", "no-store")
        .body(Full::new(Bytes::from(
            serde_json::json!({ "error": "commitment reference unavailable", "reason": reason })
                .to_string(),
        )))
        .expect("static commitment-reference response is infallible")
}

/// Dedicated client for cross-doorway relays. Deliberately NOT
/// `storage_proxy_client`: a slow sibling must never consume a connection the
/// storage proxy will later check out. Short budget — a relay that has not
/// answered in 8s is worse than our own honest 404.
static RELAY_CLIENT: std::sync::LazyLock<reqwest::Client> = std::sync::LazyLock::new(|| {
    reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(8))
        .connect_timeout(std::time::Duration::from_secs(3))
        .build()
        .unwrap_or_default()
});

/// The inbound request facts a relay needs, snapshotted BEFORE the dispatch
/// match consumes `req`.
///
/// Auth is forwarded AS-IS — the holder verifies a sibling-minted session
/// against the issuer's JWKS (`PeerJwksCache`, already wired), so the relay
/// mints nothing and weakens nothing. It carries no identity of its own.
#[derive(Debug, Clone, Default)]
struct RelayContext {
    /// The inbound request already crossed a doorway — the one-hop budget is
    /// spent and this doorway answers locally.
    hop_seen: bool,
    /// The host the client asked for. Carried into the fold's `RouteKey` and
    /// forwarded unchanged so hostname-bound head channels stay end to end.
    host: Option<String>,
    authorization: Option<String>,
    cookie: Option<String>,
    accept: Option<String>,
}

impl RelayContext {
    fn from_request<B>(req: &Request<B>) -> Result<Self, &'static str> {
        let header = |name: &str| {
            req.headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(|v| v.to_string())
        };
        let host = match req.headers().get("host") {
            Some(value) => Some(
                value
                    .to_str()
                    .map_err(|_| "Host header is not visible text")?
                    .to_string(),
            ),
            None => None,
        };
        Ok(Self {
            hop_seen: crate::services::name_routing::inbound_hop_seen(
                req.headers()
                    .get(crate::services::name_routing::FEDERATION_HOP_HEADER)
                    .and_then(|v| v.to_str().ok()),
            ),
            host,
            authorization: header("authorization"),
            cookie: header("cookie"),
            accept: header("accept"),
        })
    }

    fn public_commitment_reference(&self) -> Self {
        Self {
            hop_seen: self.hop_seen,
            host: self.host.clone(),
            accept: self.accept.clone(),
            authorization: None,
            cookie: None,
        }
    }
}

/// Whether this doorway's current routing table makes `path` part of an
/// explicit hostname namespace. Used when local dispatch found no matching
/// host: a wholly hostname-scoped path must remain a 404 instead of widening
/// through a sibling's legacy wildcard contract.
fn local_path_requires_exact_host(router: &crate::projection::EprRouter, path: &str) -> bool {
    let covering: Vec<_> = router
        .projections()
        .into_iter()
        .filter(|projection| {
            crate::services::name_routing::mount_covers(&projection.url_path, path)
        })
        .collect();
    !covering.is_empty()
        && covering
            .iter()
            .all(|projection| !projection.hostnames.is_empty())
}

/// Forward one request to one holder. Stamps the loop-prevention header so the
/// holder never forwards it again.
async fn fetch_from_holder(
    client: &reqwest::Client,
    holder: &crate::services::name_routing::NameHolder,
    path: &str,
    query: Option<&str>,
    ctx: &RelayContext,
) -> Result<crate::services::name_routing::HolderReply, String> {
    let mut url = format!("{}{}", holder.origin.trim_end_matches('/'), path);
    if let Some(q) = query.filter(|q| !q.is_empty()) {
        url.push('?');
        url.push_str(q);
    }

    let mut request = client
        .get(&url)
        .header(crate::services::name_routing::FEDERATION_HOP_HEADER, "1");
    if let Some(v) = &ctx.host {
        // The selected holder must answer the same public name/channel the
        // client asked for. The URL still selects the holder's transport and
        // TLS identity; Host selects that holder's own serving contract.
        request = request.header("host", v);
    }
    if let Some(v) = &ctx.authorization {
        request = request.header("authorization", v);
    }
    if let Some(v) = &ctx.cookie {
        request = request.header("cookie", v);
    }
    if let Some(v) = &ctx.accept {
        request = request.header("accept", v);
    }

    let response = request.send().await.map_err(|e| e.to_string())?;
    let status = response.status().as_u16();
    if let Some(len) = response.content_length() {
        if len > RELAY_MAX_BYTES {
            return Err(format!(
                "relayed body {len} exceeds {RELAY_MAX_BYTES} bytes"
            ));
        }
    }
    // The terms the holder stated on its own face. Read BEFORE the body is
    // consumed, and carried verbatim — this doorway is the courier for that
    // answer, not a second decider about it. `to_str()` is the sanitiser: a
    // header value that is not visible ASCII never reaches the client at all
    // (it becomes `None`), so a peer cannot smuggle bytes through the relay.
    let header = |name: &str| {
        response
            .headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(|v| v.to_string())
    };
    let content_type = header(reqwest::header::CONTENT_TYPE.as_str());
    let standing = header(crate::services::name_routing::STANDING_HEADER);
    let bundle = header(crate::services::name_routing::BUNDLE_HEADER);
    let receipt = header(crate::services::name_routing::RECEIPT_HEADER);
    let cache_control = header(reqwest::header::CACHE_CONTROL.as_str());
    // The holder's own declared shed window (story 3.1, design brief §2/§4.4).
    // Delta-seconds only — an HTTP-date `Retry-After` is deliberately NOT
    // parsed (no peer in this tree emits one, and a wrong date parse would be
    // a silent mis-window; see `parse_retry_after_secs`). `retry_after_present`
    // is carried SEPARATELY from the parsed value so "header present but
    // unparseable" (still a genuine declaration) stays distinct from "no
    // header at all" (no declaration). `X-Available-Permits` is deliberately
    // NOT captured here (BLOCKER follow-up to story 3.1): a raw permit count
    // has no denominator on the wire and cannot be graded, so it must never
    // influence Weight — see `ShedReason`'s doc comment.
    let retry_after_header = header(reqwest::header::RETRY_AFTER.as_str());
    let retry_after_present = retry_after_header.is_some();
    let retry_after_secs = retry_after_header
        .as_deref()
        .and_then(crate::services::name_routing::parse_retry_after_secs);
    // This doorway's OWN membrane-challenge marker (`Verdict::Challenge`
    // above stamps it on every 429). A holder's answer carrying it is
    // scoring the CALLER (whose authorization/cookie this relay forwarded),
    // never its own capacity — see the BLOCKER ruling on `relay_one_hop`'s
    // 503 arm.
    let has_membrane_verdict = response.headers().contains_key("x-membrane");
    let body = response.bytes().await.map_err(|e| e.to_string())?;
    if body.len() as u64 > RELAY_MAX_BYTES {
        return Err(format!("relayed body exceeds {RELAY_MAX_BYTES} bytes"));
    }
    Ok(crate::services::name_routing::HolderReply {
        status,
        content_type,
        standing,
        bundle,
        receipt,
        cache_control,
        retry_after_secs,
        retry_after_present,
        has_membrane_verdict,
        body: body.to_vec(),
    })
}

async fn relay_exact_commitment_reference(
    state: &Arc<AppState>,
    path: &str,
    requested_id: &str,
    ctx: &RelayContext,
) -> Option<Response<Full<Bytes>>> {
    use crate::services::name_routing::ExactCommitmentHolder;

    if ctx.hop_seen {
        return None;
    }
    let holder = match state
        .name_routes
        .exact_commitment_holder(ctx.host.as_deref(), requested_id)
    {
        ExactCommitmentHolder::Absent => return None,
        ExactCommitmentHolder::Conflict => {
            warn!(host = ?ctx.host, commitment_id = %requested_id,
                "exact commitment reference has conflicting advertised holders");
            return Some(commitment_reference_unavailable("holder-conflict"));
        }
        ExactCommitmentHolder::Unique(holder) => holder,
    };
    let self_doorway_id = state
        .args
        .doorway_id
        .clone()
        .unwrap_or_else(|| state.args.node_id.to_string());
    if self_doorway_id == holder.doorway_id {
        return None;
    }

    let public_ctx = ctx.public_commitment_reference();
    let reply = match fetch_from_holder(&RELAY_CLIENT, &holder, path, None, &public_ctx).await {
        Ok(reply)
            if reply.status == StatusCode::OK.as_u16()
                && commitment_reference_body_matches(&reply.body, requested_id, &holder) =>
        {
            reply
        }
        Ok(reply) => {
            warn!(host = ?ctx.host, commitment_id = %requested_id,
                holder = %holder.doorway_id, status = reply.status,
                "exact commitment holder returned an unavailable or inconsistent record");
            return Some(commitment_reference_unavailable("holder-answer-invalid"));
        }
        Err(error) => {
            warn!(host = ?ctx.host, commitment_id = %requested_id,
                holder = %holder.doorway_id, %error,
                "exact commitment holder could not be reached");
            return Some(commitment_reference_unavailable("holder-unreachable"));
        }
    };
    Some(crate::services::name_routing::build_relayed_response(
        &holder.origin,
        &holder.doorway_id,
        reply,
    ))
}

#[cfg(test)]
mod name_relay_request_tests {
    use super::{
        commitment_reference_body_matches, exact_commitment_reference, fetch_from_holder,
        local_path_requires_exact_host, RelayContext,
    };
    use crate::services::name_routing::{
        HolderLiveness, NameHolder, RelayMode, FEDERATION_HOP_HEADER, WEIGHT_UNCONSTRAINED,
    };
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn holder(origin: String) -> NameHolder {
        NameHolder {
            doorway_id: "holder".into(),
            origin,
            url_path: "/".into(),
            host: None,
            commitment_id: None,
            epr_id: None,
            served_bundle: None,
            liveness: HolderLiveness::Serving,
            relay_mode: RelayMode::Proxy,
            shed_weight: WEIGHT_UNCONSTRAINED,
        }
    }

    #[tokio::test]
    async fn relay_preserves_the_requested_host_channel_at_the_selected_holder() {
        let selected = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/"))
            .respond_with(|request: &wiremock::Request| {
                let header = |name: &str| {
                    request
                        .headers
                        .get(name)
                        .and_then(|value| value.to_str().ok())
                };
                assert_eq!(header(FEDERATION_HOP_HEADER), Some("1"));
                assert_eq!(header("authorization"), Some("Bearer named-human"));
                assert_eq!(header("cookie"), Some("doorway_session=sibling"));
                if header("host") == Some("candidate.example") {
                    ResponseTemplate::new(200).set_body_string("candidate-B")
                } else {
                    ResponseTemplate::new(200).set_body_string("public-A")
                }
            })
            .mount(&selected)
            .await;

        let ctx = RelayContext {
            host: Some("candidate.example".into()),
            authorization: Some("Bearer named-human".into()),
            cookie: Some("doorway_session=sibling".into()),
            ..Default::default()
        };
        let reply = fetch_from_holder(
            &reqwest::Client::new(),
            &holder(selected.uri()),
            "/",
            None,
            &ctx,
        )
        .await
        .expect("the selected holder answers");

        assert_eq!(reply.status, 200);
        assert_eq!(reply.body, b"candidate-B");
    }

    #[tokio::test]
    async fn an_invalid_requested_host_never_downgrades_to_the_holders_default_channel() {
        let selected = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/"))
            .respond_with(ResponseTemplate::new(200).set_body_string("public-A"))
            .mount(&selected)
            .await;

        let ctx = RelayContext {
            host: Some("candidate.example\npublic.example".into()),
            ..Default::default()
        };
        let result = fetch_from_holder(
            &reqwest::Client::new(),
            &holder(selected.uri()),
            "/",
            None,
            &ctx,
        )
        .await;

        assert!(result.is_err(), "an invalid Host must refuse the relay");
        assert!(
            selected.received_requests().await.unwrap().is_empty(),
            "the holder's default public channel must not receive the request"
        );
    }

    /// S1 — `X-Available-Permits` must leave NO trace that could open a
    /// Weight window: `fetch_from_holder` doesn't capture it into
    /// `HolderReply` at all (a raw permit count has no denominator on the
    /// wire and cannot be graded). A response carrying it ALONE (no
    /// `Retry-After`) must read exactly like one with no backpressure headers
    /// at all.
    #[tokio::test]
    async fn a_permits_header_alone_opens_no_window() {
        let selected = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/"))
            .respond_with(
                ResponseTemplate::new(503)
                    .insert_header("x-available-permits", "3")
                    .set_body_string(r#"{"status":"catching-up"}"#),
            )
            .mount(&selected)
            .await;

        let reply = fetch_from_holder(
            &reqwest::Client::new(),
            &holder(selected.uri()),
            "/",
            None,
            &RelayContext::default(),
        )
        .await
        .expect("the holder still answers, just with no Retry-After");

        assert_eq!(reply.status, 503);
        assert_eq!(
            reply.retry_after_secs, None,
            "a permits-only response must carry no window magnitude"
        );
        assert!(
            !reply.retry_after_present,
            "a permits-only response must not read as a Retry-After declaration"
        );
    }

    #[tokio::test]
    async fn public_commitment_reference_strips_credentials_and_binds_the_declared_scope() {
        let selected = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/v1/commitments/project-epr-garden"))
            .respond_with(|request: &wiremock::Request| {
                assert!(request.headers.get("authorization").is_none());
                assert!(request.headers.get("cookie").is_none());
                assert_eq!(
                    request
                        .headers
                        .get(FEDERATION_HOP_HEADER)
                        .and_then(|v| v.to_str().ok()),
                    Some("1")
                );
                ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "id": "project-epr-garden",
                    "action": "project-epr",
                    "inScopeOf": ["doorway:alpha|epr:garden-epr"]
                }))
            })
            .mount(&selected)
            .await;

        let mut selected_holder = holder(selected.uri());
        selected_holder.doorway_id = "alpha".into();
        selected_holder.epr_id = Some("garden-epr".into());
        selected_holder.commitment_id = Some("project-epr-garden".into());
        let private_ctx = RelayContext {
            host: Some("garden.example".into()),
            authorization: Some("Bearer named-human".into()),
            cookie: Some("doorway_session=sibling".into()),
            ..Default::default()
        };
        let reply = fetch_from_holder(
            &reqwest::Client::new(),
            &selected_holder,
            "/api/v1/commitments/project-epr-garden",
            None,
            &private_ctx.public_commitment_reference(),
        )
        .await
        .expect("holder answers the public record read");
        assert!(commitment_reference_body_matches(
            &reply.body,
            "project-epr-garden",
            &selected_holder
        ));

        for body in [
            serde_json::json!({"id":"wrong","action":"project-epr","inScopeOf":["doorway:alpha","epr:garden-epr"]}),
            serde_json::json!({"id":"project-epr-garden","action":"hosting-agreement","inScopeOf":["doorway:alpha","epr:garden-epr"]}),
            serde_json::json!({"id":"project-epr-garden","action":"project-epr","inScopeOf":"doorway:alpha|epr:garden-epr"}),
            serde_json::json!({"id":"project-epr-garden","action":"project-epr","inScopeOf":["doorway:alpha","epr:garden-epr"]}),
            serde_json::json!({"id":"project-epr-garden","action":"project-epr","inScopeOf":["doorway:alpha"]}),
            serde_json::json!({"id":"project-epr-garden","action":"project-epr","inScopeOf":["doorway:alpha|epr:other","doorway:other|epr:garden-epr"]}),
        ] {
            assert!(!commitment_reference_body_matches(
                &serde_json::to_vec(&body).unwrap(),
                "project-epr-garden",
                &selected_holder
            ));
        }
        assert_eq!(
            exact_commitment_reference("/api/v1/commitments/project-epr-garden"),
            Some("project-epr-garden")
        );
        assert_eq!(
            exact_commitment_reference("/api/v1/commitments/contract_123"),
            Some("contract_123"),
            "the URL grammar must not impose a fixture-specific action prefix"
        );
        assert_eq!(exact_commitment_reference("/api/v1/commitments/x/y"), None);
        for ambiguous in [
            "/api/v1/commitments/project-epr-a%2Fb",
            "/api/v1/commitments/project-epr-%2e%2e",
            "/api/v1/commitments/.",
            "/api/v1/commitments/..",
        ] {
            assert_eq!(exact_commitment_reference(ambiguous), None);
        }
    }

    #[test]
    fn a_present_non_text_host_is_not_collapsed_to_absence() {
        let mut request = hyper::Request::builder().uri("/").body(()).unwrap();
        request.headers_mut().insert(
            hyper::header::HOST,
            hyper::header::HeaderValue::from_bytes(&[0xff]).unwrap(),
        );

        assert!(RelayContext::from_request(&request).is_err());
    }

    #[test]
    fn an_unknown_host_stays_outside_a_wholly_hostname_scoped_local_router() {
        let router = crate::projection::EprRouter::new();
        let mut scoped = crate::routes::coherence::sample_projection("/", "candidate-epr");
        scoped.hostnames = vec!["candidate.example".into()];
        router.replace_all(vec![scoped]);

        assert!(local_path_requires_exact_host(&router, "/"));

        let mut legacy = crate::routes::coherence::sample_projection("/", "public-epr");
        legacy.hostnames.clear();
        router.replace_all(vec![legacy.clone()]);
        assert!(!local_path_requires_exact_host(&router, "/"));

        let mut scoped = crate::routes::coherence::sample_projection("/candidate", "candidate-epr");
        scoped.hostnames = vec!["candidate.example".into()];
        router.replace_all(vec![legacy, scoped]);
        assert!(
            !local_path_requires_exact_host(&router, "/candidate"),
            "a mixed router retains the explicit legacy wildcard contract"
        );
    }
}

/// This doorway's federation id — the one `x-elohim-served-by` names under a
/// public name. Same fallback the relay tier uses.
fn self_doorway_id(args: &Args) -> String {
    args.doorway_id
        .clone()
        .unwrap_or_else(|| args.node_id.to_string())
}

/// The origins this doorway declares for itself — how it recognises its own
/// entry in an origin-keyed membership document.
fn self_origins(args: &Args) -> Vec<String> {
    args.doorway_url
        .iter()
        .chain(args.doorway_urls.iter())
        .filter(|origin| !origin.trim().is_empty())
        .cloned()
        .collect()
}

/// Apply `standing::served_under_standing` to one request.
///
/// Returns `Some(response)` for a refusal (421) and for a relay the holder
/// actually answered; `None` means "dispatch below as usual" — not a public
/// name, a member serving under its own contract, or a relay whose holder did
/// not answer (this doorway then serves its own bytes rather than nothing: the
/// name staying up outranks its freshness).
async fn answer_under_name_standing(
    state: &Arc<AppState>,
    is_read: bool,
    is_upgrade: bool,
    path: &str,
    query: Option<&str>,
    ctx: &RelayContext,
) -> Option<Response<Full<Bytes>>> {
    use crate::services::name_routing::standing::{
        head_agreement, misdirected_response, normalize_names, same_origin, served_under_standing,
        NameDecision, RequestShape, SelfIdentity,
    };
    use crate::services::name_routing::{
        build_relayed_response, relay_one_hop, relay_precondition, HolderLiveness, NameHolder,
        RelayChannel, RelayMode, RelayTrigger, RelayVerdict, RouteKey, WEIGHT_UNCONSTRAINED,
    };

    let membership = state.public_names.snapshot();
    if membership.is_empty() {
        return None;
    }
    let self_id = self_doorway_id(&state.args);
    let origins = self_origins(&state.args);
    let candidate_names = normalize_names(&state.args.public_names);
    let me = SelfIdentity {
        doorway_id: &self_id,
        origins: &origins,
        candidate_names: &candidate_names,
    };
    let shape = RequestShape {
        // A socket is not a page: it ends at this doorway's own handler.
        relayable: !is_upgrade
            && relay_precondition(
                is_read,
                is_service_path(path),
                ctx.hop_seen,
                RelayTrigger::LessSpecificThanHolder,
            ),
        // The admission / declared-shed allow-list: health, `.well-known`,
        // federation, admin, websocket upgrades. These always answer.
        refusable: !routes::admin_dev::dev_shed_exempt(path, admission_exempt(path, is_upgrade)),
    };
    let key = RouteKey::new(ctx.host.as_deref(), path);
    // The holder's contract for this (host, path), if it has reached this
    // doorway's name-route table: the bundle it advertises serving, and its id.
    let holder_contract = |holder: &crate::services::name_routing::standing::PublicNameMember| {
        state
            .name_routes
            .holders_for(&key, &self_id)
            .into_iter()
            .find(|contract| same_origin(&contract.origin, &holder.origin))
    };
    let decision = served_under_standing(ctx.host.as_deref(), &membership, &me, shape, |holder| {
        let own = state
            .epr_router
            .dispatch(ctx.host.as_deref(), path)
            .and_then(|projection| {
                crate::routes::coherence::served_bundle_for(
                    &state.renderer_registry.bundle_heads(),
                    &projection,
                )
            });
        let theirs = holder_contract(holder).and_then(|contract| contract.served_bundle);
        head_agreement(own.as_deref(), theirs.as_deref())
    })?;

    match decision {
        NameDecision::Serve => None,
        NameDecision::Refuse {
            name,
            member_of,
            members,
        } => {
            info!(
                name = %name,
                counter = "doorway_public_name_misdirected_total",
                "public name: this doorway does not stand for it — 421"
            );
            Some(misdirected_response(&name, &self_id, &member_of, &members))
        }
        NameDecision::Relay(holder) => {
            // Reach the holder at the origin its membership entry names. Its
            // federation id comes from its advertised contract when that has
            // reached this doorway; otherwise the entry's owner slug stands in.
            let target = holder_contract(&holder).unwrap_or_else(|| NameHolder {
                doorway_id: holder.owner.clone(),
                origin: holder.origin.trim_end_matches('/').to_string(),
                url_path: "/".to_string(),
                host: ctx.host.clone(),
                commitment_id: None,
                epr_id: None,
                served_bundle: None,
                liveness: HolderLiveness::default(),
                relay_mode: RelayMode::Proxy,
                shed_weight: WEIGHT_UNCONSTRAINED,
            });
            let outcome = relay_one_hop(
                std::slice::from_ref(&target),
                RelayChannel::Public,
                |target| {
                    let client = RELAY_CLIENT.clone();
                    let path = path.to_string();
                    let query = query.map(|q| q.to_string());
                    let ctx = ctx.clone();
                    async move {
                        fetch_from_holder(&client, &target, &path, query.as_deref(), &ctx).await
                    }
                },
            )
            .await;
            match outcome.verdict {
                RelayVerdict::Served {
                    doorway_id,
                    origin,
                    reply,
                } => {
                    info!(
                        path = %path,
                        holder = %doorway_id,
                        owner = %holder.owner,
                        counter = "doorway_public_name_relay_total",
                        "public name: handed to the holder (head differs, or this doorway is withdrawn)"
                    );
                    Some(build_relayed_response(&origin, &doorway_id, reply))
                }
                RelayVerdict::AllFailed { .. } | RelayVerdict::NoCandidates => {
                    warn!(
                        path = %path,
                        owner = %holder.owner,
                        "public name: holder did not answer — serving this doorway's own bytes"
                    );
                    None
                }
            }
        }
    }
}

/// **The wired forward.** Returns `Some(response)` only when a sibling doorway
/// holding a live contract for this name actually served it; `None` means the
/// caller keeps its OWN response byte-for-byte — a failed relay never masks a
/// local 404 or a local shed.
///
/// Gates (all in `name_routing::relay_precondition`, one testable predicate):
/// GET only, non-service path only, no inbound hop header, and a local verdict
/// of 404 (no contract for this root here) or 503 (our own primary + pool are
/// shedding).
#[allow(
    clippy::too_many_arguments,
    reason = "each argument is one independent input of the single relay decision (method class, path, query, hop context, trigger, channel, host boundary, local mount) captured before the dispatch match moves `req`; bundling them would only rename the same nine facts"
)]
async fn relay_by_name(
    state: &Arc<AppState>,
    is_read: bool,
    path: &str,
    query: Option<&str>,
    ctx: &RelayContext,
    trigger: crate::services::name_routing::RelayTrigger,
    // The head channel THIS doorway resolved for the requested name. Only a
    // locally-resolved candidate channel widens the relay's answer class to
    // include the holder's named absence; every other name stays `Public`,
    // which is the unchanged behaviour.
    channel: crate::services::name_routing::RelayChannel,
    require_exact_host: bool,
    // The mount this doorway WOULD serve the request from, when it holds one
    // AND can serve it. `None` for a local 404 or shed — then every holder
    // qualifies, which is the original behaviour. `Some(mount)` filters the
    // candidates down to those STRICTLY more specific than ours, so a `/`
    // catch-all never answers for a name a sibling holds the contract for.
    local_mount: Option<&crate::services::name_routing::LocalMount>,
) -> Option<Response<Full<Bytes>>> {
    use crate::services::name_routing::{
        build_relayed_response, holders_more_specific_than, relay_one_hop, relay_precondition,
        RelayVerdict,
    };

    if !relay_precondition(is_read, is_service_path(path), ctx.hop_seen, trigger) {
        return None;
    }

    let self_doorway_id = state
        .args
        .doorway_id
        .clone()
        .unwrap_or_else(|| state.args.node_id.to_string());
    // Host-first, then path — the fold's key. An exact advertised or locally
    // known hostname is a namespace boundary; legacy path-only apps remain
    // any-host when no such binding exists.
    let key = crate::services::name_routing::RouteKey::new(ctx.host.as_deref(), path);
    let holders = if require_exact_host {
        state
            .name_routes
            .holders_for_exact_host(&key, &self_doorway_id)
    } else {
        state.name_routes.holders_for(&key, &self_doorway_id)
    };
    let holders = holders_more_specific_than(local_mount, holders);
    if holders.is_empty() {
        // Either nobody in the federation holds a contract covering this name
        // (our 404 is the whole truth) or nobody holds a MORE SPECIFIC one
        // than we do (we serve it ourselves). Both cost no network at all.
        return None;
    }

    let outcome = relay_one_hop(&holders, channel, |holder| {
        let client = RELAY_CLIENT.clone();
        let path = path.to_string();
        let query = query.map(|q| q.to_string());
        let ctx = ctx.clone();
        async move { fetch_from_holder(&client, &holder, &path, query.as_deref(), &ctx).await }
    })
    .await;

    // A shed observed by a relay is the only place a shed can be observed —
    // the discovery probe cannot tell a shed from a death. Record it so the
    // next fold orders that holder after the serving ones.
    for observed in &outcome.shed_doorways {
        state.name_routes.note_shed(&observed.doorway_id); // unchanged — Liveness arm
        state.name_routes.note_backpressure(observed); // NEW — Weight arm
    }

    match outcome.verdict {
        RelayVerdict::Served {
            doorway_id,
            origin,
            reply,
        } => {
            info!(
                path = %path,
                counter = "doorway_name_route_relay_total",
                served_by = %origin,
                holder = %doorway_id,
                status = reply.status,
                trigger = ?trigger,
                candidates = holders.len(),
                "name-route: relayed one hop to the holder of this name"
            );
            Some(build_relayed_response(&origin, &doorway_id, reply))
        }
        RelayVerdict::AllFailed { attempted } => {
            warn!(
                path = %path,
                counter = "doorway_name_route_relay_failed_total",
                attempted,
                trigger = ?trigger,
                "name-route: every holder failed — preserving the local verdict"
            );
            None
        }
        RelayVerdict::NoCandidates => None,
    }
}

/// [`handle_request`], with story 2.2's provenance stamp: a response to a
/// PUBLIC-NAME request names the doorway whose bytes it carries in
/// `x-elohim-served-by`, whatever path produced it (serve, relay, shed,
/// refusal). Stamped here, at the one exit, so no early return inside
/// `handle_request` can forget it. With no membership configured this is
/// exactly `handle_request`.
///
/// It is also the one entry and the one exit for the request's method: the
/// method is classified here ONCE ([`MethodClass::admit`] — a HEAD is
/// dispatched as the GET it stands for), and a HEAD's body is stripped here
/// ONCE ([`MethodClass::finish`]), so no early return inside `handle_request`
/// can answer a HEAD differently from its GET.
async fn handle_request_under_names(
    state: Arc<AppState>,
    addr: SocketAddr,
    req: Request<Incoming>,
) -> Result<Response<BoxBody>, hyper::Error> {
    let (req, method_class) = MethodClass::admit(req);
    let public_name_served_by = {
        let membership = state.public_names.snapshot();
        if membership.is_empty() {
            None
        } else {
            let host = req
                .headers()
                .get(hyper::header::HOST)
                .and_then(|v| v.to_str().ok());
            membership
                .document(host)
                .map(|_| self_doorway_id(&state.args))
        }
    };
    let page_file_source = (method_class.is_read()
        && crate::server::membrane::is_page_file(req.uri().path()))
    .then(|| membrane_source(&state, &req, &addr));
    let mut response = handle_request(Arc::clone(&state), addr, req, method_class).await?;
    if let Some(source) = page_file_source.filter(|_| response.status() == StatusCode::NOT_FOUND) {
        let mut guard = match state.membrane_guard.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(), // fail-open on poison
        };
        crate::server::membrane::charge_page_file_miss(
            &mut guard,
            &crate::server::membrane::EdgeClock,
            &source,
        );
    }
    if let Some(self_id) = public_name_served_by {
        let served_by =
            crate::services::name_routing::standing::served_by_for_response(&response, &self_id);
        if let Ok(v) = hyper::header::HeaderValue::from_str(&served_by) {
            response
                .headers_mut()
                .insert(crate::services::name_routing::SERVED_BY_HEADER, v);
        }
    }
    Ok(method_class.finish(response))
}

/// Route incoming HTTP requests.
///
/// `req` arrives already admitted by [`MethodClass::admit`]: its method is the
/// DISPATCH method (a HEAD served as a GET reads `GET` here), and
/// `method_class` says what the client actually sent. Read-serving guards ask
/// `method_class.is_read()`; the match below dispatches on the dispatch method.
async fn handle_request(
    state: Arc<AppState>,
    addr: SocketAddr,
    req: Request<Incoming>,
    method_class: MethodClass,
) -> Result<Response<BoxBody>, hyper::Error> {
    let method = req.method().clone();
    // The method the CLIENT sent, for logs and observation records — `method`
    // is the dispatch method and reads GET for a HEAD.
    let method_str = if method_class.inbound_head() {
        Method::HEAD.to_string()
    } else {
        method.to_string()
    };
    let path = req.uri().path().to_string();
    // Captured once, up front: neither match arm below that reads it moves
    // `req` beforehand, and a cheap `HeaderValue` clone lets the EPR-router
    // shell arms (story 6.1 — validators, not caching, on mutable routes)
    // honour `If-None-Match` without borrowing `req` across the dispatch.
    let if_none_match = req.headers().get(hyper::header::IF_NONE_MATCH).cloned();

    // ── Request throughput accounting ──────────────────────────────────
    // Counted HERE, once per inbound request, and nowhere else. The counter
    // previously lived at a single handler (`routes::api::handle_api_request`),
    // so the REQUESTS tile reported one route's traffic as the whole doorway's.
    // Placed before the gates so a shed or refused request still counts as
    // received — the tile measures inbound load, not successful responses.
    state.request_counters.increment(request_category(&path));

    // Every guard and arm below matches the raw path, and the upstream client
    // re-parses it. A path those two would read differently goes no further.
    if crate::auth::path_is_ambiguous(&path) {
        return Ok(to_boxed(bad_request_response(
            "The path must not contain dot segments or backslashes",
        )));
    }

    // ── Wisdom-as-system-auth gate ─────────────────────────────────────────────
    // Fires before any routing for state-changing methods on gate-mapped paths.
    // In DevContext (Phase 1) the gate always allows — this is transparent to
    // existing callers. In ElohimActive phase it enforces relational wisdom on
    // every write that carries impact on others.
    if let Some(gate_resp) = apply_gate_check(&method, &path).await {
        return Ok(gate_resp);
    }

    // An upgrade request counts as one only where a WebSocket is really served.
    let is_upgrade = hyper_tungstenite::is_upgrade_request(&req)
        && serves_websocket(&method, &path, req.headers());

    // ── Pillar 2 / layer 3: membrane rate-limit policy ────────────────────────
    // Placed AFTER the wisdom gate and BEFORE the admission semaphore. Health,
    // /metrics, and WebSocket upgrades are already short-circuited above. A page's
    // own files are counted too, on a larger budget (`is_page_file`). The membrane only
    // fires when the caller SHOULD have reached routing — it doesn't replace the
    // semaphore but it sheds bad actors before they consume a slot.
    {
        if !admission_exempt(&path, is_upgrade) {
            if let Some(membrane_resp) = apply_membrane(&state, &req, &addr, &path).await {
                return Ok(membrane_resp);
            }
        }
    }

    // ── Household-fixture-only declared shed (story 3.1) ──────────────────────
    // Placed AFTER the membrane and BEFORE the admission semaphore — the same
    // neighbourhood as every other "does this doorway serve or shed" decision
    // on this path. Consulted for every path outside `dev_shed_exempt`'s
    // allow-list (health/admin/.well-known/federation), using the SAME
    // `catching_up::shed_response` builder the real admission and upstream
    // predicates use below, so the bytes a relaying sibling's
    // `fetch_from_holder` observes are a genuine catching-up shed with a
    // genuine `Retry-After` — the fixture supplies the CAUSE, never the
    // response. See `routes::admin_dev::handle_set_shed` for how the window
    // is set (household-fixture-only; never `dev_mode`).
    {
        if !routes::admin_dev::dev_shed_exempt(&path, admission_exempt(&path, is_upgrade)) {
            if let Some(retry_after_secs) = routes::admin_dev::check_and_clear(&state).await {
                return Ok(to_boxed(routes::catching_up::shed_response(
                    routes::catching_up::accepts_html(req.headers()),
                    retry_after_secs,
                    routes::catching_up::ShedCause::DevFixture,
                )));
            }
        }
    }

    // ── Pillar 2 / layer 2: global inbound admission ──────────────────────────
    // Placed AFTER the wisdom gate and BEFORE routing. Liveness, /version, and
    // WebSocket upgrades are exempt (admission_exempt) so /health stays
    // answerable while we shed. SHED (try_acquire_owned), never QUEUE — an
    // unbounded queue is just a slower wedge. The permit is bound at function
    // scope (`_admit`, a named binding, NOT bare `_`) so it is held across the
    // downstream forward_to_storage await for the whole request.
    let _admit = if admission_exempt(&path, is_upgrade) {
        None
    } else {
        // Reads (GET/HEAD) draw from a separate, larger pool than writes so a
        // write burst (proxied seed storm) can't starve cheap projection reads —
        // the `/epr/*` read-path shed in genesis #1272 E2E.
        let read_pool = method_class.admits_as_read();
        let sem = if read_pool {
            &state.read_semaphore
        } else {
            &state.inbound_semaphore
        };
        match Arc::clone(sem).try_acquire_owned() {
            Ok(permit) => Some(permit),
            Err(_) => {
                // Admission saturation is otherwise invisible to status-code
                // metrics on the happy path. Emit a distinct, greppable,
                // aggregation-countable signal (Plan D seam).
                tracing::warn!(
                    target: "admission_busy",
                    counter = "doorway_admission_shed_total",
                    path = %path,
                    pool = if read_pool { "read" } else { "write" },
                    available = sem.available_permits(),
                    "inbound admission at ceiling — shedding (503 + Retry-After)"
                );
                crate::metrics::inc_admission_shed();
                return Ok(to_boxed(catching_up_response(
                    routes::catching_up::accepts_html(req.headers()),
                    DOORWAY_ADMISSION_RETRY_AFTER_SECS,
                )));
            }
        }
    };

    // Extract observation session ID before req is consumed by the match block.
    // Used to fire-and-forget doorway-originated error contributions to storage.
    let observation_id: Option<String> = req
        .headers()
        .get("x-observation-id")
        .and_then(|v| v.to_str().ok())
        .filter(|id| is_observation_id(id))
        .map(|s| s.to_string());

    // Snapshot storage URL before state is moved into match arms.

    // ── Name-route relay snapshot ─────────────────────────────────────────────
    // Taken HERE because the dispatch match below consumes both `req` and
    // `method`. `is_read` (GET, or a HEAD served as one) outlives the move;
    // `RelayContext` carries the inbound hop header (the one-hop budget) and
    // the session headers a relay forwards as-is. See `relay_by_name`.
    let is_read = method_class.is_read();
    let relay_query: Option<String> = req.uri().query().map(|q| q.to_string());
    let relay_ctx = match RelayContext::from_request(&req) {
        Ok(context) => context,
        Err(reason) => {
            return Ok(to_boxed(
                Response::builder()
                    .status(StatusCode::BAD_REQUEST)
                    .header("content-type", "application/json")
                    .header("cache-control", "no-store")
                    .body(Full::new(Bytes::from(format!(r#"{{"error":"{reason}"}}"#))))
                    .expect("infallible invalid-host response"),
            ));
        }
    };
    // The dispatch match below MOVES `state` into its arms; hold an Arc for the
    // post-match relay (cheap refcount bump, not a state copy).
    let relay_state = Arc::clone(&state);

    // ── Public-name standing (serving-edge campaign story 2.2) ────────────────
    // After the membrane, the declared-shed fixture and admission — a doorway
    // that is shedding still answers its shed — and before any dispatch: a name
    // this doorway is not a member of is refused here, and a member whose head
    // is behind the holder's hands the request to the holder. `None` = serve
    // below exactly as before (not a public name, or a member serving it).
    if let Some(response) = answer_under_name_standing(
        &state,
        is_read,
        is_upgrade,
        &path,
        relay_query.as_deref(),
        &relay_ctx,
    )
    .await
    {
        return Ok(to_boxed(response));
    }

    // A refusal's relative project-epr record belongs to the exact doorway
    // whose current advertised contract named it. Resolve that one holder
    // before the generic local storage proxy: an unrelated stale local row may
    // answer 200 and still contradict the authoritative refusal.
    if is_read {
        if let Some(commitment_id) = exact_commitment_reference(&path) {
            if let Some(response) =
                relay_exact_commitment_reference(&state, &path, commitment_id, &relay_ctx).await
            {
                return Ok(to_boxed(response));
            }
        }
    }

    // Check if this is a signal subdomain request (signal.*.elohim.host)
    let host = request_host(req.headers());
    let is_signal_host = is_signal_host(host);

    info!("[{}] {} {} (host: {})", addr, method_str, path, host);

    // Signal subdomain: route /{pubkey} to signal handler (tx5 protocol)
    // Path should be /{pubkey} where pubkey has no additional slashes
    if is_signal_host && method == Method::GET && path.len() > 1 {
        let after_slash = &path[1..]; // Skip leading /
        if !after_slash.is_empty() && !after_slash.contains('/') {
            if hyper_tungstenite::is_upgrade_request(&req) {
                let resp = handle_signal_request(state, req, &path, addr).await;
                return Ok(resp);
            } else {
                return Ok(to_boxed(bad_request_response(
                    "Signal endpoint requires WebSocket upgrade",
                )));
            }
        }
    }

    // Handle auth routes (/auth/*) - only paths the auth layer owns.
    // Unowned /auth/* paths (e.g. /auth/portal) fall through to the EPR router.
    if is_auth_owned_path(&path) {
        if let Some(response) = routes::handle_auth_request(req, Arc::clone(&state)).await {
            return Ok(response);
        }
        return Ok(to_boxed(not_found_response(&path)));
    }

    // ── B13: EPR router — consult BEFORE the main match block ─────────────────
    //
    // Only fires for READS (GET, and a HEAD served as one — `MethodClass`) on
    // non-service paths. Service paths (health,
    // admin, api/v1/*, db/*, apps/*, etc.) are listed in `is_service_path` and
    // must reach their own explicit match arms — even when a root projection
    // (url_path = "/") is registered.
    //
    // WebSocket upgrades are also excluded: the EPR router only serves static
    // SPA/asset bundles, never WebSocket streams.
    if method_class.is_read()
        && !hyper_tungstenite::is_upgrade_request(&req)
        && !is_service_path(&path)
    {
        // Slice 3 alias law (spec §4): a notarized alias promise 302s BEFORE
        // mount dispatch — template aliases may live under a live mount
        // (e.g. /lamad/resource/{id}).
        if let Some(location) = state.epr_router.resolve_alias(&path) {
            tracing::debug!(path = %path, location = %location,
                "alias promise matched — 302 (redirects_from / redirectTemplates)");
            return Ok(to_boxed(
                Response::builder()
                    .status(StatusCode::FOUND)
                    .header("Location", location)
                    .header("cache-control", "public, max-age=300")
                    .body(Full::new(Bytes::new()))
                    .unwrap(),
            ));
        }
        if let Some(projection) = state.epr_router.dispatch(relay_ctx.host.as_deref(), &path) {
            tracing::debug!(
                path = %path,
                epr_id = %projection.epr_id,
                url_path = %projection.url_path,
                "EPR router matched — dispatching to projected bundle"
            );
            // ── Federation specificity ────────────────────────────────────────
            // Longest-prefix is decided across local contracts UNION the
            // name-route table, not local contracts alone. A doorway holding
            // the landing app at "/" would otherwise answer `GET /nrt-garden/`
            // with its own catch-all shell — 200, no marker, relay tier never
            // consulted — for a name a sibling holds the real contract for
            // (measured on the household mesh, run 20260912T211541Z). Ties go
            // to local; a local 404/shed still relays below, as before.
            // Checked BEFORE the SSR diversion so no V8 render is spent on
            // content this doorway does not hold the contract for.
            let exact_host = !projection.hostnames.is_empty();
            let local_mount = crate::services::name_routing::LocalMount {
                host: exact_host.then(|| {
                    crate::services::name_routing::RouteKey::new(
                        relay_ctx.host.as_deref(),
                        &projection.url_path,
                    )
                    .host
                    .expect("a hostname-bound projection matched a request host")
                }),
                url_path: projection.url_path.clone(),
            };
            if let Some(relayed) = relay_by_name(
                &state,
                is_read,
                &path,
                relay_query.as_deref(),
                &relay_ctx,
                crate::services::name_routing::RelayTrigger::LessSpecificThanHolder,
                // A more-specific sibling contract is a different mount, not
                // this mount's channel — nothing local resolves its channel.
                crate::services::name_routing::RelayChannel::Public,
                exact_host,
                Some(&local_mount),
            )
            .await
            {
                return Ok(to_boxed(relayed));
            }
            // The manifest `render` field is the agnostic SSR contract: a
            // projection whose path is ALSO declared render:"angular-ssr" must
            // serve through the V8 SSR engine (peer-capability-gated), not the
            // static projected bundle — the EPR router would otherwise shadow it
            // (Loki-verified: zero SSR renders reached the main-match arm). Also
            // consult the registry; ONLY the SsrRoute disposition diverts. Read-
            // only (the enclosing `method_class.is_read()` guard — a write is
            // `MethodClass::Write`, never `Read`), so a gated write can never
            // reach the SSR helper — the op-gate invariant holds.
            let dispo = classify_dispatch(&state.route_registry, &method, &path).await;
            if epr_should_serve_ssr(
                projection.channel,
                &dispo,
                state.renderer_registry.any_loaded(),
            ) {
                if let Disposition::SsrRoute { spec, endpoint } = dispo {
                    // SSR is the one byte path that does not enter
                    // `dispatch_to_projected_epr`, so it folds here. Ordinary
                    // projected-bundle dispatch folds inside that function —
                    // one membership read per request, never one before and
                    // another inside dispatch.
                    let standing = standing_from_request(&state, &req);
                    match crate::services::serve_eligibility::fold_for_projection(
                        &state,
                        &path,
                        &projection,
                        standing,
                    )
                    .await
                    {
                        crate::services::ServeEligibility::Serve => {}
                        crate::services::ServeEligibility::Refuse(refusal) => {
                            return Ok(to_boxed(
                                crate::services::serve_eligibility::refusal_response(&refusal),
                            ));
                        }
                        crate::services::ServeEligibility::Unavailable(unavailable) => {
                            return Ok(to_boxed(
                                crate::services::serve_eligibility::standing_unavailable_response(
                                    &unavailable,
                                ),
                            ));
                        }
                    }
                    // EVERY SSR shed/failure degrades to the projected bundle
                    // (chrome-carrying) — i.e. exactly today's EPR serving.
                    let reach = projection.reach.clone();
                    let mut ssr = serve_ssr_route(
                        &state,
                        req,
                        &path,
                        spec,
                        endpoint,
                        observation_id.as_deref(),
                        SsrFallback::ProjectedEpr(Box::new(projection)),
                    )
                    .await;
                    // The fold admitted this request above; an SSR render is
                    // the one serve path that answers WITHOUT passing through
                    // `dispatch_to_projected_epr`, so it states the admitting
                    // reach here or it would be the only serve that says
                    // nothing. (A degraded render falls back through the
                    // projected-bundle path, which stamps it already — hence
                    // the never-overwrite rule in `stamp_admitted_standing`.)
                    crate::services::stamp_admitted_standing(&mut ssr, &reach);
                    return Ok(to_boxed(ssr));
                }
                // Unreachable: epr_should_serve_ssr guaranteed SsrRoute.
            }
            // Any other disposition (StorageProxy / RegistryUnhandled / NotFound)
            // or a renderer-absent doorway: serve the projected bundle as today —
            // zero behavioral change for assets, deep links, SPA fallback, alias-
            // 302s, and the catch-all. Build the omnibar context once so the HTML
            // serve carries the trust surface.
            let chrome_context_json =
                build_chrome_context_json_for(&path, &req, Some(&projection.epr_id));
            let wants_html = routes::catching_up::accepts_html(req.headers());
            let standing = standing_from_request(&state, &req);
            // The head channel this name resolved to HERE, captured before the
            // projection is consumed. The candidate channel is the one channel
            // whose absence the holder states as a structured 404, and a name
            // this doorway can SHOW by relaying a holder's bytes must also be
            // withdrawable by relaying that holder's named absence.
            let relay_channel = match projection.channel {
                elohim_views::projection::Channel::Candidate => {
                    crate::services::name_routing::RelayChannel::Candidate
                }
                _ => crate::services::name_routing::RelayChannel::Public,
            };
            let local = dispatch_to_projected_epr(
                &state,
                &path,
                projection,
                &chrome_context_json,
                wants_html,
                standing,
                if_none_match.clone(),
            )
            .await;
            // We DO hold a contract for this root, so a 404 here is OUR
            // contract's honest answer about a missing asset — relaying it
            // would turn every stray asset request into a sibling round-trip.
            // Only a SHED (our primary + pool all 503) is worth a hop: the name
            // is served elsewhere by a holder of the same contract.
            if local.status() == StatusCode::SERVICE_UNAVAILABLE {
                if let Some(relayed) = relay_by_name(
                    &state,
                    is_read,
                    &path,
                    relay_query.as_deref(),
                    &relay_ctx,
                    crate::services::name_routing::RelayTrigger::LocalVerdict(local.status()),
                    relay_channel,
                    exact_host,
                    // No local mount filter: we hold a contract but cannot
                    // serve it. The exact-host boundary above still excludes
                    // unrelated wildcard holders for a named channel.
                    None,
                )
                .await
                {
                    return Ok(to_boxed(relayed));
                }
            }
            return Ok(to_boxed(local));
        }

        // A path covered only by hostname-bound projections is a closed name
        // namespace. If this Host has no local projection, try one exact
        // advertised sibling and otherwise answer 404 here; falling through to
        // the generic registry would let the root SSR/public fallback invent a
        // 503 (or bytes) for a name nobody declared.
        if relay_ctx.host.is_some() && local_path_requires_exact_host(&state.epr_router, &path) {
            if let Some(relayed) = relay_by_name(
                &state,
                is_read,
                &path,
                relay_query.as_deref(),
                &relay_ctx,
                crate::services::name_routing::RelayTrigger::LocalVerdict(StatusCode::NOT_FOUND),
                // No local projection matched this host, so this doorway
                // resolved no channel for the name and its refusal stays opaque.
                crate::services::name_routing::RelayChannel::Public,
                true,
                None,
            )
            .await
            {
                return Ok(to_boxed(relayed));
            }
            return Ok(to_boxed(closed_namespace_not_found_response()));
        }
    }

    // ── Operator actuators need Admin ──────────────────────────────────────────
    // Hosting, graduation, federation and refresh mutations: one gate, decided by
    // the declared permission ladder (Admin JWT or admin X-API-Key), never by
    // `dev_mode`. Runs before any body is read.
    if crate::auth::is_operator_actuator(&method, &path)
        || crate::auth::is_steward_signing_write(&method, &path)
    {
        if let Err(denied) =
            crate::auth::require_admin_permission(&state, &req, peer_is_loopback(&addr))
        {
            return Ok(to_boxed(denied));
        }
    }
    if crate::auth::is_canonical_head_write(&method, &path)
        || crate::auth::release_rows::is_release_row_write(&method, &path)
    {
        if let Err(denied) =
            routes::seed::require_seed_authority(&state, &req, peer_is_loopback(&addr))
        {
            return Ok(to_boxed(*denied));
        }
    }

    let response = match (method, path.as_str()) {
        // Startup progress probe - reports identity/storage/projection/root-app readiness
        (Method::GET, "/health/startup") => {
            to_boxed(routes::startup_check(Arc::clone(&state)).await)
        }

        // Serving probe - 503 when an upstream breaker is shedding. NOT a k8s
        // probe (see routes::health::serving_check): /health is liveness.
        (Method::GET, "/health/serving") => {
            to_boxed(routes::serving_check(Arc::clone(&state)).await)
        }

        // Liveness probe - returns 200 if doorway is running
        (Method::GET, "/health") | (Method::GET, "/healthz") => {
            to_boxed(routes::health_check(Arc::clone(&state)))
        }

        // Readiness probe - returns 200 only if conductor is connected
        // Use this for seeder pre-flight checks
        (Method::GET, "/ready") | (Method::GET, "/readyz") => {
            to_boxed(routes::readiness_check(Arc::clone(&state)))
        }

        // Version info for deployment verification
        (Method::GET, "/version") => to_boxed(routes::version_info()),

        // Prometheus exposition — doorway-local Operational metrics (the
        // complement surface; storage owns the per-node memory/corpus surface).
        // On the MAIN listener, admission-exempt, no auth (in-cluster scrape).
        // Needs doorway-specific logic (renders the in-process registry, not a
        // storage proxy) → an explicit arm above the registry fallback is correct.
        (Method::GET, "/metrics") => to_boxed(routes::handle_metrics()),

        // Runtime chrome static assets — the content-addressed `omni-element.js`
        // (the self-contained, runtime-served EPR omnibar client element).
        // Doorway-specific runtime chrome (same legitimate class as
        // bootstrap/signal/metrics — a surface the doorway OWNS and paints, NOT
        // a per-domain proxy of substrate truth). There is no storage endpoint
        // behind it and every doorway serves identical content-addressed bytes
        // from the linked elohim-render crate, so it must NOT flow through the
        // manifest registry. Explicit, documented exception ABOVE the wildcard
        // registry arm (see doorway/CLAUDE.md "No Per-Domain Proxy Files" and
        // server/CLAUDE.md). Content-addressed ⇒ immutable cache; unknown
        // /chrome/* path ⇒ 404.
        (Method::GET, p) if p.starts_with("/chrome/") => {
            to_boxed(routes::handle_chrome_asset(p))
        }

        // Comprehensive status (runtime stats, cluster health, storage diagnostics)
        (Method::GET, "/status") => to_boxed(routes::status_page(req, Arc::clone(&state)).await),
        (Method::GET, "/status.json") => to_boxed(routes::status_check(Arc::clone(&state)).await),

        // Debug stream WebSocket for real-time debugging
        (Method::GET, "/debug/stream") if hyper_tungstenite::is_upgrade_request(&req) => {
            return Ok(to_boxed(
                routes::handle_debug_stream(
                    req,
                    Arc::clone(&state.debug_hub),
                    state.args.storage_url.clone(),
                )
                .await,
            ));
        }

        // DID Document for federation discovery (W3C standard path)
        (Method::GET, "/.well-known/did.json") => {
            to_boxed(routes::handle_did_document(Arc::clone(&state)))
        }

        // DID Document at explicit path (alternative)
        (Method::GET, "/identity/did") | (Method::GET, "/identity/did.json") => {
            to_boxed(routes::handle_did_endpoint(Arc::clone(&state)))
        }

        // Universal-resolver DID resolution (W3C, universal-resolver-compatible).
        // did:key resolves locally/offline; did:elohim forwards to storage's
        // /db/identity/did/{did}; did:web and other methods → methodNotSupported.
        // DID bridge design §3.5. TWO-GATE: this arm MUST have a matching entry in
        // `is_service_path` (the "/1.0/" prefix) or the EPR router shadows it to
        // the SPA bundle (the /auth/portal shadow trap).
        (Method::GET, p) if p == "/1.0/identifiers" || p.starts_with("/1.0/identifiers/") => {
            let did_param = p.strip_prefix("/1.0/identifiers/").unwrap_or("");
            let accept = req
                .headers()
                .get("accept")
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_string());
            to_boxed(
                routes::handle_universal_resolver(Arc::clone(&state), did_param, accept).await,
            )
        }

        // Auth discovery — the origin-relative document an app reads instead of
        // carrying auth config. Deliberately under /.well-known/ (already in
        // is_service_path) so an unknown path 404s honestly; /auth/config falls
        // through to the SPA and hands clients a parse error instead.
        (Method::GET, "/.well-known/elohim-auth") => {
            let inm = req
                .headers()
                .get(hyper::header::IF_NONE_MATCH)
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned);
            to_boxed(routes::auth_discovery::handle_auth_discovery(
                Arc::clone(&state),
                inm.as_deref(),
            ))
        }

        // Doorway public signing keys (JWKS format) for federation
        (Method::GET, "/.well-known/doorway-keys") => {
            to_boxed(routes::handle_doorway_keys(Arc::clone(&state)))
        }

        // Federation doorway listing
        (Method::GET, "/api/v1/federation/doorways") => {
            to_boxed(routes::handle_federation_doorways(Arc::clone(&state)).await)
        }

        // P2P peer discovery for desktop steward bootstrap
        (Method::GET, "/api/v1/federation/p2p-peers") => {
            to_boxed(routes::handle_federation_p2p_peers(Arc::clone(&state)).await)
        }

        // Cross-edge EPR-head coherence — this edge's self-fingerprint (CIDv1
        // dag-cbor digest). Detect-only; F-DEPLOY/F-EDGE consume the route.
        (Method::GET, "/api/v1/federation/coherence") => to_boxed(
            routes::coherence::handle_federation_coherence(Arc::clone(&state)).await,
        ),

        // Doorbell — story 4.2 slice 1: a sibling rings this doorway on its
        // own digest change so this doorway learns within seconds, without
        // waiting on the 60s discovery poll. See
        // `services::federation_doorbell` / `routes::coherence::handle_doorbell`.
        (Method::POST, "/api/v1/federation/doorbell") => {
            // Bounded like every other small-JSON mutator (`admin_dev`,
            // `p2p_manifests`): the body is `{doorwayId, digest}`, and this
            // route is reachable by any peer before the peer-cache check runs,
            // so an unbounded `collect()` here is an allocation any caller can
            // size.
            let body = match http_body_util::Limited::new(
                req.into_body(),
                routes::coherence::MAX_DOORBELL_BODY_BYTES,
            )
            .collect()
            .await
            {
                Ok(collected) => collected.to_bytes(),
                Err(e) => {
                    warn!("Doorbell body rejected: {}", e);
                    return Ok(to_boxed(
                        Response::builder()
                            .status(StatusCode::PAYLOAD_TOO_LARGE)
                            .header("Content-Type", "application/json")
                            .body(Full::new(Bytes::from(format!(
                                "{{\"error\":\"request body exceeds {} bytes\"}}",
                                routes::coherence::MAX_DOORBELL_BODY_BYTES
                            ))))
                            .unwrap(),
                    ));
                }
            };
            return Ok(to_boxed(
                routes::coherence::handle_doorbell(Arc::clone(&state), body).await,
            ));
        }

        // Hosted-at binding resolution (T2.2). Doorway-specific logic (single
        // storage read + honest 404/502 split), so it earns an explicit arm
        // rather than a registry declaration. `/api/` is already covered by
        // `is_service_path`, which keeps the EPR router from shadowing this to
        // the SPA bundle — the /auth/portal incident shape. Guarded by
        // `is_service_path_covers_hosted_binding`.
        (Method::GET, p) if p.starts_with("/api/v1/federation/hosted-binding/") => {
            let agent = p.trim_start_matches("/api/v1/federation/hosted-binding/");
            to_boxed(routes::handle_federation_hosted_binding(Arc::clone(&state), agent).await)
        }

        // ====================================================================
        // Threshold (operator dashboard) - Angular SPA at /threshold/*
        // ====================================================================
        (Method::GET, p) if p.starts_with("/threshold") => {
            to_boxed(routes::handle_threshold_request(req, &state.args.threshold_url, p).await)
        }

        // ====================================================================
        // Holochain conductor WebSocket proxies
        // New paths: /hc/admin, /hc/app/{port}
        // Legacy paths: /, /admin, /app/{port} (kept for backwards compatibility)
        // ====================================================================

        // Chaperone: server-side Holochain connection setup (replaces admin WS dance)
        (Method::POST, "/hc/connect") => {
            return Ok(to_boxed(
                crate::conductor::chaperone::handle_hc_connect(req, Arc::clone(&state)).await,
            ));
        }

        // WebSocket upgrade for admin interface (NEW: /hc/admin)
        //
        // NO route-level posture gate. Authorization is decided in exactly one
        // place — `websocket::extract_permission` — which refuses with 401
        // unless the caller presents a credential or is the native local-first
        // operator (loopback + pre-coordination + no declared JWT_SECRET).
        //
        // This arm used to read `if !state.args.dev_mode { 403 }`. Since
        // `DEV_MODE: "true"` is set on all five deployed manifests, the intended
        // production 403 never fired anywhere it mattered, and the "disabled in
        // production" message described a state the fleet was never in.
        (Method::GET, "/hc/admin") => {
            if hyper_tungstenite::is_upgrade_request(&req) {
                to_boxed(websocket::handle_admin_upgrade(state, req, peer_is_loopback(&addr)).await)
            } else {
                to_boxed(bad_request_response(
                    "WebSocket upgrade required for /hc/admin",
                ))
            }
        }

        // WebSocket upgrade for app interface (NEW: /hc/app/{port})
        (Method::GET, p) if p.starts_with("/hc/app/") => {
            if hyper_tungstenite::is_upgrade_request(&req) {
                // Extract port from /hc/app/:port
                let port_str = p.strip_prefix("/hc/app/").unwrap_or("");
                match port_str.parse::<u16>() {
                    Ok(port) if state.args.is_valid_app_port(port) => {
                        to_boxed(websocket::handle_app_upgrade(state, req, port).await)
                    }
                    _ => to_boxed(bad_request_response("Invalid app port")),
                }
            } else {
                to_boxed(bad_request_response(
                    "WebSocket upgrade required for /hc/app/{port}",
                ))
            }
        }

        // Root path: report a missing site if the EPR router did not serve a root projection.
        // Preserve WebSocket upgrade for admin in dev mode (legacy path).
        (Method::GET, "/") => {
            if hyper_tungstenite::is_upgrade_request(&req) {
                // Same single authorization decision as /hc/admin — see that arm.
                debug!("Legacy WebSocket path used - consider migrating to /hc/admin");
                to_boxed(websocket::handle_admin_upgrade(state, req, peer_is_loopback(&addr)).await)
            } else {
                // Post-B14: ROOT_APP_SLUG is gone. The EPR router (consulted earlier in
                // handle_request) serves "/" when a projection exists for url_path="/".
                // This fallback knows the requested site was not served, not why.
                // Report projection/federation counts without inferring a conductor
                // outage; a healthy substrate may simply have no root app staged.
                let routes_loaded = state.epr_router.len();
                let generation = state.epr_router.generation();
                let federation_peers =
                    crate::services::federation::get_peer_urls(&state.peer_url_list)
                        .await
                        .len();
                to_boxed(root_unavailable_response(
                    routes_loaded,
                    generation,
                    federation_peers,
                ))
            }
        }

        // /admin: always redirect to /threshold (operator dashboard moved)
        (Method::GET, "/admin") => to_boxed(
            Response::builder()
                .status(StatusCode::TEMPORARY_REDIRECT)
                .header("Location", "/threshold")
                .body(Full::new(Bytes::from(
                    r#"<html><body>Redirecting to <a href="/threshold">/threshold</a></body></html>"#,
                )))
                .unwrap(),
        ),

        // WebSocket upgrade for app interface (LEGACY: /app/{port} - deprecated, use /hc/app/{port})
        (Method::GET, p) if p.starts_with("/app/") => {
            if hyper_tungstenite::is_upgrade_request(&req) {
                debug!("Legacy WebSocket path used - consider migrating to /hc/app/{{port}}");
                // Extract port from /app/:port
                let port_str = p.strip_prefix("/app/").unwrap_or("");
                match port_str.parse::<u16>() {
                    Ok(port) if state.args.is_valid_app_port(port) => {
                        to_boxed(websocket::handle_app_upgrade(state, req, port).await)
                    }
                    _ => to_boxed(bad_request_response("Invalid app port")),
                }
            } else {
                to_boxed(not_found_response(p))
            }
        }

        // ====================================================================
        // Admin API endpoints for Shefa compute resources dashboard
        // ====================================================================

        // Feature flags — which optional services are active on this instance
        // No auth required: clients use this for upfront capability discovery
        (Method::GET, "/admin/capabilities") => {
            to_boxed(routes::handle_capabilities(Arc::clone(&state)).await)
        }

        // Render capability profile — SSR bundle inventory + renderer kinds derived at startup.
        // No auth required: storage peers pull this to discover SSR availability.
        (Method::GET, "/admin/capability") => {
            to_boxed(routes::handle_admin_capability(Arc::clone(&state)).await)
        }

        // Render-trace feed-forward aggregate (terminal classes + latency)
        (Method::GET, "/admin/render-stats") => {
            to_boxed(routes::handle_admin_render_stats(Arc::clone(&state)).await)
        }

        // Unified self-healing read model — Cat C node-local Operational state
        // (genesis/docs/superpowers/specs/2026-06-13-actuatable-self-healing-control-plane-design.md §6). Composed fresh
        // per request from in-process snapshots + on-demand projector fetch.
        // Legitimate doorway-local aggregate (NOT a per-domain proxy): fails the
        // swap test by design — a node serves its OWN runtime state, same class
        // as /admin/capability + /admin/render-stats. No auth (operator-only is
        // an ingress property). PENDING sibling keys (autoPreset/admission/
        // upstreams) are null/empty with FOLLOW-ON wire-up seams.
        (Method::GET, "/admin/self-healing") => {
            to_boxed(routes::handle_self_healing(Arc::clone(&state)).await)
        }

        // Conductor pool visibility (available on ALL instances)
        (Method::GET, "/admin/conductors") => {
            to_boxed(routes::handle_list_conductors(&req, Arc::clone(&state)).await)
        }

        // Route registry visibility — which routes are live and from which source
        (Method::GET, "/admin/routes") => {
            to_boxed(routes::handle_route_registry(Arc::clone(&state)).await)
        }

        // Route registry actuation twin — re-fetch every configured storage
        // peer's /manifest and recompile its routes in place. Closes the
        // boot-only registration gap: a storage deploy that ADDS a route no
        // longer needs a doorway restart to become reachable through it.
        (Method::POST, "/admin/steward-peers/refresh") => {
            to_boxed(routes::handle_steward_peers_refresh(Arc::clone(&state)).await)
        }

        // SSR bundle-head reconcile actuation (Track-4 T4-1): run one pass that
        // re-resolves each served slug's declared serverBlobCid and hot-swaps
        // the isolate on a mismatch — converge-to-declared-head without a
        // doorway restart. Actuation twin of the background reconcile tick;
        // same operator-seat class as /admin/steward-peers/refresh. Covered by
        // is_service_path via the "/admin" prefix (POST, so the GET-only EPR
        // router never shadows it regardless).
        (Method::POST, "/admin/ssr-bundle/refresh") => {
            to_boxed(routes::handle_ssr_bundle_refresh(Arc::clone(&state)).await)
        }

        // Kitsune2 bootstrap coherence read-model (Cat-C node-local Operational
        // state): spaces/agents held + backend (mem|mongo). With the shared
        // mongo backend live, this is the surface that shows the genesis pair
        // converged on ONE bootstrap table. Same class as /admin/self-healing.
        (Method::GET, "/admin/bootstrap-coherence") => to_boxed(
            routes::bootstrap_coherence::handle_bootstrap_coherence(Arc::clone(&state)).await,
        ),

        // Conductor agents listing
        (Method::GET, p) if p.starts_with("/admin/conductors/") && p.ends_with("/agents") => {
            let conductor_id = p
                .strip_prefix("/admin/conductors/")
                .and_then(|s| s.strip_suffix("/agents"))
                .unwrap_or("");
            to_boxed(routes::handle_conductor_agents(&req, Arc::clone(&state), conductor_id).await)
        }

        // Manual agent→conductor assignment
        (Method::POST, "/admin/conductors/assign") => {
            return Ok(to_boxed(
                routes::handle_assign_agent(req, Arc::clone(&state)).await,
            ));
        }

        // Hosted users — manual provisioning
        (Method::POST, "/admin/hosted-users") => {
            return Ok(to_boxed(
                routes::handle_provision_user(req, Arc::clone(&state)).await,
            ));
        }

        // Provisioning recovery — operator-only: the handler checks the admin
        // credential, and the POST also passes the operator-actuator gate above.
        // GET reads the intent log's state; POST rebuilds records and mappings
        // from the conductors. Covered by is_service_path via "/admin".
        (Method::GET, "/admin/provisioning/recover") => {
            to_boxed(routes::handle_provisioning_status(&req, Arc::clone(&state)).await)
        }
        (Method::POST, "/admin/provisioning/recover") => {
            return Ok(to_boxed(
                routes::handle_provisioning_recover(req, Arc::clone(&state)).await,
            ));
        }

        // Hosted users — list users with conductor assignments
        (Method::GET, "/admin/hosted-users") => {
            to_boxed(routes::handle_list_hosted_users(Arc::clone(&state)).await)
        }

        // Hosted users — deprovision an agent
        (Method::DELETE, p) if p.starts_with("/admin/hosted-users/") => {
            let agent_key = p.strip_prefix("/admin/hosted-users/").unwrap_or("");
            to_boxed(routes::handle_deprovision_user(Arc::clone(&state), agent_key).await)
        }

        // Pipeline — user lifecycle funnel counts
        (Method::GET, "/admin/pipeline") => {
            to_boxed(routes::handle_admin_pipeline(Arc::clone(&state)).await)
        }

        // Dashboard topology — operator panel aggregate (Phase 5 T35)
        // DoorwayDashboardView: storage stewards + federation peers +
        // projection coverage + public surface. Composed per request from
        // RouteRegistry / PeerCache / ContentCache snapshots.
        (Method::GET, "/admin/dashboard/topology") => {
            to_boxed(routes::handle_admin_dashboard_topology(Arc::clone(&state)).await)
        }

        // Graduation endpoints — conductor retirement for steward users
        (Method::GET, "/admin/graduation/pending") => {
            to_boxed(routes::handle_graduation_pending(Arc::clone(&state)).await)
        }
        (Method::GET, "/admin/graduation/completed") => {
            to_boxed(routes::handle_graduation_completed(Arc::clone(&state)).await)
        }
        (Method::POST, p) if p.starts_with("/admin/graduation/force/") => {
            let agent_key = p.strip_prefix("/admin/graduation/force/").unwrap_or("");
            to_boxed(routes::handle_force_graduation(Arc::clone(&state), agent_key).await)
        }

        // Federation peer admin — configured peer URLs with add/remove/refresh
        (Method::GET, "/admin/federation/peers") => {
            to_boxed(routes::handle_admin_federation_peers(Arc::clone(&state)).await)
        }
        (Method::POST, "/admin/federation/peers/refresh") => {
            to_boxed(routes::handle_admin_refresh_federation_peers(Arc::clone(&state)).await)
        }
        (Method::POST, "/admin/federation/deregister") => {
            to_boxed(routes::handle_admin_federation_deregister(&req, Arc::clone(&state)).await)
        }
        (Method::POST, "/admin/federation/peers") => {
            let body = match req.collect().await {
                Ok(collected) => collected.to_bytes(),
                Err(e) => {
                    warn!("Federation peer add body error: {}", e);
                    return Ok(to_boxed(bad_request_response(
                        "Failed to read request body",
                    )));
                }
            };
            return Ok(to_boxed(
                routes::handle_admin_add_federation_peer(Arc::clone(&state), body).await,
            ));
        }
        (Method::DELETE, "/admin/federation/peers") => {
            let body = match req.collect().await {
                Ok(collected) => collected.to_bytes(),
                Err(e) => {
                    warn!("Federation peer remove body error: {}", e);
                    return Ok(to_boxed(bad_request_response(
                        "Failed to read request body",
                    )));
                }
            };
            return Ok(to_boxed(
                routes::handle_admin_remove_federation_peer(Arc::clone(&state), body).await,
            ));
        }

        // Agent conductor lookup.
        // The key is percent-DECODED before the registry lookup: agent pub keys
        // are standard base64, so `/` and `=` arrive as `%2F` / `%3D` and the
        // registry (keyed by the real base64 string — see main.rs agent
        // discovery, which registers both the STANDARD and URL_SAFE_NO_PAD
        // encodings) would otherwise miss a key it is genuinely hosting.
        (Method::GET, p) if p.starts_with("/admin/agents/") && p.ends_with("/conductor") => {
            let agent_key = decode_path_segment(
                p.strip_prefix("/admin/agents/")
                    .and_then(|s| s.strip_suffix("/conductor"))
                    .unwrap_or(""),
            );
            to_boxed(routes::handle_agent_conductor(&req, Arc::clone(&state), &agent_key).await)
        }

        // List all nodes with detailed resource and social metrics
        (Method::GET, "/admin/nodes") => to_boxed(routes::handle_nodes(Arc::clone(&state)).await),

        // Get specific node details
        (Method::GET, p) if p.starts_with("/admin/nodes/") => {
            let node_id = p.strip_prefix("/admin/nodes/").unwrap_or("");
            to_boxed(routes::handle_node_by_id(Arc::clone(&state), node_id).await)
        }

        // Cluster-wide aggregated metrics
        (Method::GET, "/admin/cluster") => {
            to_boxed(routes::handle_cluster_metrics(Arc::clone(&state)).await)
        }

        // Resource utilization summary
        (Method::GET, "/admin/resources") => {
            to_boxed(routes::handle_resources(Arc::clone(&state)).await)
        }

        // Custodian network overview
        (Method::GET, "/admin/custodians") => {
            to_boxed(routes::handle_custodians(Arc::clone(&state)).await)
        }

        // Real-time WebSocket feed for dashboard
        (Method::GET, "/admin/ws") => {
            if hyper_tungstenite::is_upgrade_request(&req) {
                to_boxed(routes::handle_dashboard_ws(Arc::clone(&state), req).await)
            } else {
                to_boxed(bad_request_response(
                    "WebSocket upgrade required for /admin/ws",
                ))
            }
        }

        // Admin seed routes for bulk upload
        // PUT /admin/seed/blob[/{cid}] - Upload blob to projection cache; the byte
        // CID rides the path or `X-Content-Address` (see `handle_seed_blob`).
        (Method::PUT, p) if p == "/admin/seed/blob" || p.starts_with("/admin/seed/blob/") => {
            to_boxed(
                routes::handle_seed_blob(req, Arc::clone(&state), peer_is_loopback(&addr)).await,
            )
        }
        // HEAD /admin/seed/blob/{cid} - Check if blob exists. A native HEAD:
        // `MethodClass` dispatches it as HEAD because `native_head` names it.
        (Method::HEAD, p) if native_head(p) == Some(NativeHead::SeedBlobExists) => {
            let address = p.strip_prefix("/admin/seed/blob/").unwrap_or("");
            to_boxed(routes::handle_check_blob(address, Arc::clone(&state)).await)
        }
        // Admin cache control API — observe and toggle projection/app-file caches
        // Used by delivery diagnostics tests to prove fallback behavior
        (Method::GET, "/admin/cache/stats") => {
            to_boxed(routes::admin_cache::cache_stats(Arc::clone(&state)).await)
        }
        (Method::POST, "/admin/cache/disable") => {
            match routes::seed::require_seed_authority(&state, &req, peer_is_loopback(&addr)) {
                Ok(()) => to_boxed(routes::admin_cache::cache_disable(Arc::clone(&state)).await),
                Err(resp) => to_boxed(*resp),
            }
        }
        (Method::POST, "/admin/cache/enable") => {
            match routes::seed::require_seed_authority(&state, &req, peer_is_loopback(&addr)) {
                Ok(()) => to_boxed(routes::admin_cache::cache_enable(Arc::clone(&state)).await),
                Err(resp) => to_boxed(*resp),
            }
        }
        (Method::POST, p) if p.starts_with("/admin/cache/clear/") => {
            match routes::seed::require_seed_authority(&state, &req, peer_is_loopback(&addr)) {
                Ok(()) => {
                    let slug = p.strip_prefix("/admin/cache/clear/").unwrap_or("");
                    to_boxed(routes::admin_cache::cache_clear_slug(Arc::clone(&state), slug).await)
                }
                Err(resp) => to_boxed(*resp),
            }
        }
        (Method::POST, "/admin/cache/warm") => {
            match routes::seed::require_seed_authority(&state, &req, peer_is_loopback(&addr)) {
                Ok(()) => to_boxed(routes::admin_cache::cache_warm(Arc::clone(&state)).await),
                Err(resp) => to_boxed(*resp),
            }
        }

        // ====================================================================
        // DEV/FIXTURE ONLY — doorway-local portal-host health override.
        // Gated on the DECLARED network stage being Simulacra AND a loopback
        // caller (routes::admin_dev::fixture_surface_gate — the SAME predicate
        // PUT /admin/dev/shed uses); deliberately NOT dev_mode, which is true
        // on every deployed manifest including public alpha. Lets a2o fixtures
        // assert a portal host reachable/unreachable without standing up a real
        // server at a non-resolving .example origin. Doorway-local OPERATIONAL
        // state — never touches the notarized portal_hosts entry.
        // ====================================================================
        (Method::PUT, "/admin/dev/portal-health") => to_boxed(
            routes::admin_dev::handle_set_portal_health(
                req,
                Arc::clone(&state),
                peer_is_loopback(&addr),
            )
            .await,
        ),

        // ====================================================================
        // DEV/FIXTURE ONLY — household-fixture declared shed (story 3.1).
        // Gated on the DECLARED network stage being Simulacra AND a loopback
        // caller — deliberately NOT dev_mode, which is true on every deployed
        // manifest including public alpha. See routes::admin_dev's module doc
        // and handle_set_shed's doc comment for the full eight-question gate
        // rationale.
        // ====================================================================
        (Method::PUT, "/admin/dev/shed") => to_boxed(
            routes::admin_dev::handle_set_shed(req, Arc::clone(&state), peer_is_loopback(&addr))
                .await,
        ),

        // ====================================================================
        // DEV/FIXTURE ONLY — household-fixture declared deafness to doorbells
        // (story 4.2 slice 1). SAME fixture_surface_gate as PUT /admin/dev/shed
        // — deliberately NOT dev_mode. Scenario 3's counterfactual control:
        // proves scenario 1's speed came from the doorbell, not a lucky poll
        // tick.
        // ====================================================================
        (Method::PUT, "/admin/dev/federation-deaf") => to_boxed(
            routes::admin_dev::handle_set_federation_deaf(
                req,
                Arc::clone(&state),
                peer_is_loopback(&addr),
            )
            .await,
        ),

        // ====================================================================
        // Admin User Management API
        // Requires Admin permission via JWT token
        // ====================================================================
        (_, p) if p.starts_with("/admin/users") => {
            to_boxed(routes::handle_admin_users_request(req, Arc::clone(&state), p).await)
        }

        // Bootstrap service routes (X-Op header protocol)
        // POST /bootstrap with X-Op header, or legacy path-based routing
        (Method::POST, p) if p == "/bootstrap" || p.starts_with("/bootstrap/") => {
            handle_bootstrap_request(state, req, &path).await
        }

        // Kitsune2 bootstrap protocol (HC 0.6 conductors):
        //   PUT /bootstrap/{spaceB64Url}/{agentB64Url}  — publish agent info
        //   GET /bootstrap/{spaceB64Url}                — list agent infos
        // Before 2026-06-12 these fell through the route registry to 404 and
        // conductor-plane peer discovery never worked (each conductor was its
        // own DHT island — the custody-convergence root cause).
        (Method::PUT, p) if p.starts_with("/bootstrap/") => {
            handle_k2_bootstrap_put(state, req, &path).await
        }
        (Method::GET, p) if p.starts_with("/bootstrap/") => {
            handle_k2_bootstrap_get(state, &path).await
        }

        // Bootstrap ping (GET for health check)
        (Method::GET, "/bootstrap") => to_boxed(
            Response::builder()
                .status(StatusCode::OK)
                .header("Content-Type", "text/plain")
                .body(Full::new(Bytes::from("OK")))
                .unwrap(),
        ),

        // Doorway-specific redaction + path rewrite: never expose the raw
        // operator-local /admin/adoption through the manifest registry.
        (Method::GET, "/db/p2p/adoption") => to_boxed(
            routes::storage_proxy::adoption_summary_for_peers(
                state.args.storage_url.as_deref(),
                &state.args.declared_storage_peers(),
                req.uri().query(),
                &state.storage_proxy_client,
                &state.upstream_breakers,
            )
            .await,
        ),

        // Transport-manifest bootstrap projection (T0'): the same web2
        // bootstrap seam one layer down. A PURE-IROH storage node never hears
        // the libp2p `elohim/transport/manifest` gossip, so it has no way to
        // learn peers to dial; it announces here and reads the set back.
        // Ephemeral (Cat C), signature-authenticated, no auth header — see
        // `routes::p2p_manifests`. These arms sit ABOVE the route-registry
        // fallthrough so `/p2p/manifests` is doorway-owned and never proxied
        // to storage (unlike `/p2p/status`, which storage declares).
        (Method::POST, "/p2p/manifests") => {
            to_boxed(routes::handle_post_manifest(req, Arc::clone(&state)).await)
        }
        (Method::GET, "/p2p/manifests") => {
            to_boxed(routes::handle_get_manifests(Arc::clone(&state)).await)
        }

        // Signal service WebSocket (SBD protocol)
        (Method::GET, p) if p.starts_with("/signal/") => {
            if hyper_tungstenite::is_upgrade_request(&req) {
                handle_signal_request(state, req, &path, addr).await
            } else {
                to_boxed(bad_request_response(
                    "Signal endpoint requires WebSocket upgrade",
                ))
            }
        }

        // Streaming API routes (HLS/DASH)
        (Method::GET, p) if p.starts_with("/api/stream/") => {
            // Construct base URL from host header
            let host = req
                .headers()
                .get("host")
                .and_then(|h| h.to_str().ok())
                .unwrap_or("localhost");
            let scheme = if host.contains("localhost") || host.starts_with("127.") {
                "http"
            } else {
                "https"
            };
            let base_url = format!("{scheme}://{host}");
            to_boxed(routes::handle_stream_request(state, p, &base_url).await)
        }

        // Blob verification endpoint
        (Method::POST, "/api/blob/verify") => handle_blob_verify(state, req).await,

        // Note: GET/HEAD /blob/{hash} is handled by the wildcard `classify_dispatch`
        // arm via the storage manifest's blob_proxy registration. Legacy /store/{hash}
        // and /api/blob/{hash} dispatch arms were removed in the 2026-04-30 vocabulary
        // cleanup. See genesis/graphos/vocabulary.md.

        // Cache API routes: GET /api/v1/cache/{type}/{id?}
        (Method::GET, p) if p.starts_with("/api/v1/cache/") => {
            let query = req.uri().query();
            // Extract auth header and remote IP for reach-aware serving
            let auth_header = req
                .headers()
                .get("authorization")
                .and_then(|h| h.to_str().ok())
                .map(|s| s.to_string());
            let remote_ip = addr.ip();
            to_boxed(
                routes::handle_api_request(state, p, query, Some(remote_ip), auth_header).await,
            )
        }

        // WebSocket import progress (proxy to elohim-storage)
        // GET /import/progress - WebSocket upgrade for real-time progress
        (Method::GET, "/import/progress") if hyper_tungstenite::is_upgrade_request(&req) => {
            info!("WebSocket upgrade request for /import/progress");
            return Ok(to_boxed(
                routes::handle_import_progress_ws(req, state.args.storage_url.clone()).await,
            ));
        }

        // Dynamic import routes (forwarded to elohim-storage)
        // POST /import/{batch_type} - queue import → forward to storage
        // GET /import/{batch_type}/{batch_id} - get status → forward to storage
        (method, p)
            if matches!(method, Method::POST | Method::GET) && p.starts_with("/import/") =>
        {
            // Parse import path: /import/{batch_type} or /import/{batch_type}/{batch_id}
            let remainder = p.strip_prefix("/import/").unwrap_or("");
            if remainder.is_empty() {
                return Ok(to_boxed(
                    Response::builder()
                        .status(StatusCode::BAD_REQUEST)
                        .header("Content-Type", "application/json")
                        .body(Full::new(Bytes::from(
                            r#"{"error": "Missing batch_type in path"}"#,
                        )))
                        .unwrap(),
                ));
            }

            let parts: Vec<&str> = remainder.splitn(2, '/').collect();
            let batch_type = parts[0].to_string();
            let batch_id = parts.get(1).map(|s| s.to_string());

            info!(
                batch_type = %batch_type,
                batch_id = ?batch_id,
                storage_url = ?state.args.storage_url,
                "Forwarding import request to elohim-storage"
            );

            return Ok(to_boxed(
                routes::handle_import_request(
                    req,
                    &state,
                    batch_type,
                    batch_id,
                )
                .await,
            ));
        }

        // /db/* routes — handled by the dynamic route registry below.
        //
        // Removed 2026-05-25 as part of Pattern Z anti-pattern cleanup
        // (genesis/docs/superpowers/specs/2026-05-23-doorway-access-tier-patterns.md).
        // The old hardcoded short-circuit (handle_db_request in routes/db.rs)
        // was the 14th instance of the per-domain proxy anti-pattern that
        // doorway/CLAUDE.md says was deleted: "We deleted 13 identical
        // proxy files that violated this rule. They must never come back."
        // Storage's build_manifest() declares 28+ /db/* routes
        // (elohim/elohim-storage/src/http.rs ~L9248+); the route registry
        // compiles them as StorageProxy entries and forward_to_storage
        // (storage_proxy.rs) handles all methods (GET/POST/PUT/PATCH/
        // DELETE/HEAD) with the same CORP cross-origin header parity.
        // Net change: -1 hand-maintained method list, +1 manifest-driven
        // route table.

        // Account API routes — handled by dynamic registry fallback below

        // Delivery capability probe (must match before GET /apps/)
        // HEAD /apps/{app_id}/_capability — lightweight probe, no body
        // A native HEAD: `MethodClass` dispatches it as HEAD because
        // `native_head` names it.
        (Method::HEAD, p) if native_head(p) == Some(NativeHead::AppCapability) => {
            debug!(path = %p, "Handling app capability probe");
            return Ok(to_boxed(
                routes::handle_app_capability(Arc::clone(&state), p).await,
            ));
        }

        // HTML5 App serving routes (projection cache → elohim-storage fallback)
        // GET /apps/{app_id}/{path} - Serve files from HTML5 app ZIPs
        (Method::GET, p) if p.starts_with("/apps/") => {
            // THE NAMED GAP. `handle_app_request` answers by
            // `{slug}:{file}:{blob_cid}` straight out of the Mongo-backed
            // app-file cache — bytes that outlive the pod and that no reach
            // check ever stood in front of. Re-ask the fold first, against the
            // CURRENT projection row for this address.
            let admitted_reach = if let Some(address) = addressed_segment(p, "/apps/") {
                match fold_for_addressed_serve(&state, &req, p, address).await {
                    Ok(reach) => reach,
                    Err(blocked) => return Ok(to_boxed(*blocked)),
                }
            } else {
                None
            };
            debug!(path = %p, "Handling app request (projection cache)");
            let mut response = routes::handle_app_request(Arc::clone(&state), p, req.headers()).await;
            stamp_addressed_admission(&mut response, admitted_reach.as_deref());
            return Ok(to_boxed(response));
        }

        // Sitemap (spec §7.5): a derived projection of the routing table —
        // mounts plus claimed commons entries. Event-invalidated by the EPR
        // router generation; it cannot drift from dispatch.
        (Method::GET, "/sitemap.xml") => {
            // Derive the public origin from the Host header (the canonical
            // doorway-origin pattern used by the streaming/SEO arms — no
            // public_url/external_url field exists on Args).
            let host = req
                .headers()
                .get("host")
                .and_then(|h| h.to_str().ok())
                .unwrap_or("localhost");
            let scheme = if host.contains("localhost") || host.starts_with("127.") {
                "http"
            } else {
                "https"
            };
            let base_url = format!("{scheme}://{host}");
            to_boxed(serve_sitemap(&state, &base_url).await)
        }

        // Universal EPR address (§12.1): /epr/{id} → root bundle (shell epr/:id route).
        (Method::GET, p) if p == "/epr" || p.starts_with("/epr/") => {
            let chrome_context_json = build_chrome_context_json(p, &req);
            let wants_html = routes::catching_up::accepts_html(req.headers());
            return Ok(to_boxed(
                dispatch_epr_universal(
                    &state,
                    p,
                    relay_ctx.host.as_deref(),
                    &chrome_context_json,
                    wants_html,
                    standing_from_request(&state, &req),
                    if_none_match.clone(),
                )
                .await,
            ));
        }

        // EPR Head proxy routes (proxied to elohim-storage)
        // GET /epr-head/{id} - Three-pillar metadata envelope (DAG-CBOR).
        // Read only: PUT is a this-machine act on the peer (storage refuses
        // a remote caller), and a doorway on the peer's own loopback would
        // otherwise carry anyone's write in as the machine's own.
        (Method::GET, p) if p.starts_with("/epr-head/") => {
            let id = p.strip_prefix("/epr-head/").unwrap_or("");
            debug!(path = %p, id = %id, "Forwarding EPR Head request to elohim-storage");
            let storage_url = match &state.args.storage_url {
                Some(url) => url,
                None => {
                    return Ok(to_boxed(
                        Response::builder()
                            .status(StatusCode::SERVICE_UNAVAILABLE)
                            .header("Content-Type", "application/json")
                            .body(Full::new(Bytes::from(
                                r#"{"error":"Storage URL not configured"}"#,
                            )))
                            .unwrap(),
                    ));
                }
            };
            match routes::handle_epr_head_request(req, storage_url, id).await {
                Ok(resp) => to_boxed(resp),
                Err(e) => {
                    error!(error = %e, "EPR Head proxy failed");
                    to_boxed(
                        Response::builder()
                            .status(StatusCode::BAD_GATEWAY)
                            .header("Content-Type", "application/json")
                            .body(Full::new(Bytes::from(format!(
                                r#"{{"error":"EPR Head proxy failed: {e}"}}"#
                            ))))
                            .unwrap(),
                    )
                }
            }
        }

        // ====================================================================
        // Domain API Routes (v1) — business logic layer
        // ====================================================================

        // Collective governance
        (_, p) if crate::auth::at_or_under(p, "/api/v1/collectives") => {
            return Ok(to_boxed(
                routes::handle_collectives_request(req, Arc::clone(&state), p).await,
            ));
        }

        // Human-scoped collectives (cross-domain route)
        (Method::GET, p) if p.starts_with("/api/v1/humans/") && p.ends_with("/collectives") => {
            return Ok(to_boxed(
                routes::handle_collectives_request(req, Arc::clone(&state), p).await,
            ));
        }

        // The fair-trade receipt for a serve — what was traded for a visit and
        // who was credited. Doorway-operational (the answer depends on WHICH
        // doorway was asked and WHICH holder relayed), unauthenticated (it names
        // who was CREDITED, never who was SERVED), and matched BEFORE the
        // storage-proxy fallthrough so `/api/v1/receipt/…` is never shipped to
        // storage as an unknown route.
        (Method::GET, p) if routes::match_receipt_route(p).is_some() => {
            let epr_id = routes::match_receipt_route(p).expect("matched above");
            let query = req.uri().query().map(str::to_string);
            return Ok(to_boxed(
                routes::handle_receipt_request(
                    Arc::clone(&state),
                    &epr_id,
                    query.as_deref(),
                    relay_ctx.hop_seen,
                )
                .await,
            ));
        }

        // Redress with teeth: a visitor's challenge to a standing becomes a
        // witnessed commitment with a named party who owes an answer. The
        // doorway CARRIES it — it never decides who owes, and it never answers
        // on the collective's behalf. See `routes::challenge`.
        (Method::POST, crate::services::CHALLENGE_ROUTE) => {
            return Ok(to_boxed(
                routes::handle_challenge_post(Arc::clone(&state), req, relay_ctx.hop_seen).await,
            ));
        }

        // …and the same chrome reads the owed response and its due date back,
        // live, so state/finished/overdue are current rather than whatever was
        // true when the challenge was sent.
        (Method::GET, p) if routes::match_challenge_read(p).is_some() => {
            let commitment_id = routes::match_challenge_read(p).expect("matched above");
            return Ok(to_boxed(
                routes::handle_challenge_read(
                    Arc::clone(&state),
                    &commitment_id,
                    relay_ctx.hop_seen,
                )
                .await,
            ));
        }

        // Journal routing (intent analysis + suggestion generation)
        (Method::POST, "/api/v1/journal/analyze") => {
            return Ok(to_boxed(
                routes::handle_journal_analyze(req, Arc::clone(&state)).await,
            ));
        }

        (Method::POST, "/api/v1/journal/suggest") => {
            return Ok(to_boxed(
                routes::handle_journal_suggest(req, Arc::clone(&state)).await,
            ));
        }

        // Elohim Agent invocation
        (_, p) if crate::auth::at_or_under(p, "/api/v1/elohim") => {
            return Ok(to_boxed(
                routes::handle_elohim_agent_request(req, Arc::clone(&state), p, peer_is_loopback(&addr))
                    .await,
            ));
        }

        // Identity API proxy — must come before /identity/did to avoid shadowing
        (_, p) if crate::auth::at_or_under(p, "/api/v1/identity") => {
            return Ok(to_boxed(
                routes::handle_identity_api_request(req, Arc::clone(&state), p).await,
            ));
        }

        // pkarr resolver endpoint — cutover gate #10 (n0 mitigation step 2).
        // Doorway-specific because the bytes terminate inside doorway's LRU
        // cache; not a storage-proxy concern.
        (m, p) if p.starts_with("/pkarr/") => {
            let key = &p["/pkarr/".len()..];
            let svc = match state.pkarr_resolver.as_ref() {
                Some(s) => Arc::clone(s),
                None => {
                    return Ok(to_boxed(
                        Response::builder()
                            .status(StatusCode::NOT_FOUND)
                            .header("content-type", "text/plain; charset=utf-8")
                            .body(Full::new(Bytes::from(
                                "pkarr resolver not enabled on this doorway",
                            )))
                            .expect("response builds"),
                    ));
                }
            };
            match m {
                Method::GET => {
                    let ims = req
                        .headers()
                        .get(hyper::header::IF_MODIFIED_SINCE)
                        .and_then(|v| v.to_str().ok())
                        .map(|s| s.to_string());
                    return Ok(to_boxed(
                        routes::pkarr_resolver::handle_get_pkarr(svc, key, ims.as_deref()).await,
                    ));
                }
                Method::PUT => {
                    let body_bytes = match req.collect().await {
                        Ok(collected) => collected.to_bytes(),
                        Err(e) => {
                            warn!("pkarr PUT body read error: {}", e);
                            return Ok(to_boxed(bad_request_response("Failed to read body")));
                        }
                    };
                    // Enforce size cap before passing to handler (handler double-checks).
                    if body_bytes.len() as u64
                        > pkarr::SignedPacket::MAX_BYTES + 1
                    {
                        return Ok(to_boxed(
                            Response::builder()
                                .status(StatusCode::PAYLOAD_TOO_LARGE)
                                .body(Full::new(Bytes::new()))
                                .expect("response builds"),
                        ));
                    }
                    return Ok(to_boxed(
                        routes::pkarr_resolver::handle_put_pkarr(
                            svc,
                            key,
                            body_bytes,
                            None,
                        )
                        .await,
                    ));
                }
                _ => {
                    return Ok(to_boxed(
                        Response::builder()
                            .status(StatusCode::METHOD_NOT_ALLOWED)
                            .body(Full::new(Bytes::new()))
                            .expect("response builds"),
                    ));
                }
            }
        }

        // ====================================================================
        // Dynamic Route Registry + Manifest-driven SSR + SPA fallback.
        //
        // Task 13: manifest-driven SSR dispatch replaces the temporary
        // /render-test/* hardcoded arm. Any route declared in elohim-storage's
        // manifest with `render = "angular-ssr"` is dispatched through the
        // in-process Renderer when SSR_BUNDLE_PATH is configured at startup.
        // Routes without a render spec, and all other registry-matched routes,
        // fall through to the existing StorageProxy forwarder.
        //
        // Dispatch priority:
        //   1. Registry match + render_spec set + renderer available → SSR render
        //   2. Registry match + render_spec set + no renderer → StorageProxy fallback
        //   3. Registry match + no render_spec → StorageProxy
        //   4. Registry miss → 404
        //      (Root-path dispatch is handled by the EPR router above this match block;
        //       ROOT_APP_SLUG is gone — the projection whose url_path="/" is the root.)
        // ====================================================================
        (_, p) => {
            // Breakers threaded in so a content-addressed `/blob/<hash>` read
            // selects a steward peer that is actually serving instead of being
            // shed for the primary's whole cooldown. Selection only — the
            // forward below is still to ONE endpoint.
            let dispo = classify_dispatch_with_breakers(
                &state.route_registry,
                req.method(),
                p,
                Some(state.upstream_breakers.as_ref()),
            )
            .await;

            match dispo {
                Disposition::SsrRoute { spec, endpoint } => {
                    // Manifest-driven SSR dispatch (Task 13). The whole SSR body —
                    // auth-mode gate, render semaphore, cache, per-request
                    // fetcher+credential, render trace/stats, chrome splice, and
                    // every fallback — lives in `serve_ssr_route` and is shared
                    // with the EPR-router dispatch site (no duplication). This arm
                    // passes SsrFallback::Registry: sheds go to the CSR shell,
                    // spec-parse / renderer-absent forward to storage — the
                    // pre-existing behavior, unchanged.
                    //
                    // OP-GATE INVARIANT (full statement on serve_ssr_route): a
                    // gated write (`POST /db/content*`) never classifies as
                    // SsrRoute (no server-controlled render_spec), so the helper's
                    // un-gated forward_to_storage fallback can never serve one.
                    // Pinned by `gated_writes_classify_as_storage_proxy_not_ssr`.
                    // Do NOT add the gate here; keep gated writes out.
                    return Ok(to_boxed(
                        serve_ssr_route(
                            &state,
                            req,
                            p,
                            spec,
                            endpoint,
                            observation_id.as_deref(),
                            SsrFallback::Registry,
                        )
                        .await,
                    ));
                }

                Disposition::StorageProxy { endpoint } => {
                    debug!(path = %p, %endpoint, "Registry-routed to storage proxy");
                    // Resolve agent_cid from the bearer's claims (alpha-substrate:
                    // claims.human_id IS agent_cid). Storage's view services use
                    // X-Agent-Cid for identity-scoped views (`/cluster`,
                    // `/peer-topology`, `/reciprocity`) and reach gating on private
                    // blobs. Visitor / invalid-bearer paths get None and storage
                    // falls back to its local_sessions resolution or visitor branch.
                    let agent_cid_owned = resolve_agent_cid_from_request(&state, &req);
                    let agent_id_owned = resolve_agent_key_from_request(&state, &req);
                    let voucher = state.vouch_for(&req);
                    let ctx = routes::ForwardCtx {
                        voucher: voucher.as_ref(),
                        agent_cid: agent_cid_owned.as_deref(),
                        agent_id: agent_id_owned.as_deref(),
                        pantry: Some(state.freshness_pantry.as_ref()),
                        stage: Some(state.network_stage),
                        ..Default::default()
                    };
                    // Blob paths get cache-aware forwarding; all other registry
                    // routes use the generic forwarder unchanged.
                    if p.starts_with("/blob/") {
                        // A blob read is pure content addressing: it names no
                        // mount and consults no router, so a narrowing never
                        // reached it. When the hash IS a head of something this
                        // doorway mounts, the fold governs it like any other
                        // serve of that EPR.
                        if let Some(admitted) = addressed_blob_cid(p) {
                            // Admission by full decode, before the fold or storage
                            // sees it: the typed 400 storage answers, at the edge.
                            let address = match admitted {
                                Ok(cid) => cid.to_string(),
                                Err(error) => {
                                    return Ok(to_boxed(routes::invalid_byte_cid_response(
                                        &error,
                                    )))
                                }
                            };
                            let admitted_reach =
                                match fold_for_addressed_serve(&state, &req, p, &address).await {
                                    Ok(reach) => reach,
                                    Err(blocked) => return Ok(to_boxed(*blocked)),
                                };
                            let mut response = routes::forward_blob_to_storage(
                                req,
                                &endpoint,
                                p,
                                Arc::clone(&state.cache),
                                &state.storage_proxy_client,
                                &state.upstream_breakers,
                                ctx,
                            )
                            .await;
                            stamp_addressed_admission(
                                &mut response,
                                admitted_reach.as_deref(),
                            );
                            return Ok(to_boxed(response));
                        }
                        return Ok(to_boxed(
                            routes::forward_blob_to_storage(
                                req,
                                &endpoint,
                                p,
                                Arc::clone(&state.cache),
                                &state.storage_proxy_client,
                                &state.upstream_breakers,
                                ctx,
                            )
                            .await,
                        ));
                    }

                    // ── delegates-compute op-gate ─────────────────────────────
                    // Gate POST /db/content{,/bulk} (capability "orchestrate-node",
                    // mode from DELEGATES_COMPUTE_OP_GATE) and the operator runtime
                    // verbs POST /api/v1/operator/* (per-verb capability, ALWAYS
                    // Enforce — born-gated route class; dev_mode does not soften it).
                    // Off → no storage call (exact passthrough; operator verbs never
                    // see Off).  Observe → log verdict, always forward.
                    // Enforce → allowed → forward; denied|error → 403 fail-closed.
                    let mut verified_performer_for_forward: Option<String> = None;
                    {
                        let configured_mode = state.args.op_gate_mode.clone();
                        let gate_mode = effective_op_gate_mode(&configured_mode, p);
                        let capability = op_gate_capability(req.method(), p);
                        // Unknown /api/v1/operator/* verb: fail closed rather than
                        // forwarding an ungated mutation to storage.
                        if is_operator_verb_path(p) && capability.is_none() {
                            warn!(
                                path = %p,
                                "op-gate: unknown operator verb; denying (fail-closed)"
                            );
                            return Ok(to_boxed(make_op_gate_forbidden()));
                        }
                        let gated_capability = if gate_mode == OpGateMode::Off {
                            None
                        } else {
                            capability
                        };
                        if let Some(capability) = gated_capability {
                            // performer = doorway-verified agent_pub_key (grant-recipient
                            // namespace; see resolve_op_gate_performer_from_request — and
                            // never the client X-Agent-Cid header, which is trivially
                            // spoofable — C8).
                            // The authorize call runs ONLY when a performer exists; the
                            // no-credential case branches by mode (D2: observe is a
                            // non-blocking shadow stage — log the would-deny but never
                            // block; only enforce fails closed).
                            let op_gate_performer =
                                resolve_op_gate_performer_from_request(&state, &req);
                            match op_gate_performer.as_ref() {
                                Some(performer) => {
                                    let performer = performer.clone();
                                    // Forward the user's own Bearer (D6: storage logs requester identity).
                                    let bearer = extract_bearer_from_req(&req);
                                    let verdict = call_authorize_operation(
                                        &state.storage_proxy_client,
                                        bearer.as_deref(),
                                        &performer,
                                        capability,
                                        &endpoint,
                                    )
                                    .await;
                                    let allowed_result: Result<bool, String> = match &verdict {
                                        Ok(v) => Ok(v.allowed),
                                        Err(e) => Err(e.clone()),
                                    };
                                    match compute_op_gate_decision(
                                        &gate_mode,
                                        req.method(),
                                        p,
                                        &allowed_result,
                                    ) {
                                        OpGateDecision::Allow => {
                                            // Operator verbs: storage re-authorizes
                                            // for itself; hand it the verified
                                            // performer on the internal hop.
                                            if is_operator_verb_path(p) {
                                                verified_performer_for_forward =
                                                    Some(performer.clone());
                                            }
                                        }
                                        OpGateDecision::AllowWithWarn => {
                                            let summary = match &verdict {
                                                Ok(v) if v.allowed => {
                                                    format!("would-allow: {}", v.reason)
                                                }
                                                Ok(v) => format!("would-deny: {}", v.reason),
                                                Err(e) => format!("would-deny (error): {e}"),
                                            };
                                            warn!(
                                                path = %p,
                                                %performer,
                                                %summary,
                                                "op-gate OBSERVE"
                                            );
                                        }
                                        OpGateDecision::Deny403 => {
                                            match &verdict {
                                                Ok(v) => warn!(
                                                    path = %p,
                                                    %performer,
                                                    reason = %v.reason,
                                                    "op-gate ENFORCE deny"
                                                ),
                                                Err(e) => warn!(
                                                    path = %p,
                                                    %performer,
                                                    error = %e,
                                                    "op-gate ENFORCE deny (infra error)"
                                                ),
                                            }
                                            return Ok(to_boxed(make_op_gate_forbidden()));
                                        }
                                    }
                                }
                                None => {
                                    // No verified credential ⇒ no performer to authorize.
                                    // Observe must NOT block (D2: log the would-deny and
                                    // forward); only Enforce fails closed with a 403.
                                    match no_credential_decision(&gate_mode) {
                                        NoCredentialDecision::Forward => {
                                            warn!(
                                                path = %p,
                                                "op-gate OBSERVE: no verified credential; \
                                                 would-deny (forwarding)"
                                            );
                                            // fall through to forward
                                        }
                                        NoCredentialDecision::Deny => {
                                            warn!(
                                                path = %p,
                                                "op-gate: no verified credential; denying (fail-closed)"
                                            );
                                            return Ok(to_boxed(make_op_gate_forbidden()));
                                        }
                                    }
                                }
                            }
                        }
                    }
                    // ── end op-gate ───────────────────────────────────────────

                    // Compute-payload custody: carry the verified session's
                    // agent key so storage can check its own hosted-cell
                    // promise. This prefix only; never a client header.
                    if is_compute_payload_path(p) {
                        let claims = resolve_verified_claims_from_request(&state, &req);
                        verified_performer_for_forward = compute_payload_performer(
                            claims.as_ref().map(|c| c.agent_pub_key.as_str()),
                        );
                    }

                    // Strip the internal-hop performer header from every inbound
                    // request (a client-supplied value must never reach storage).
                    // The doorway-verified performer for an allowed operator verb
                    // rides ForwardCtx instead — forward_to_storage rebuilds the
                    // outbound request from an allowlist, so a header injected on
                    // the inbound hyper request would be silently dropped there
                    // (that drop is exactly how the operator verb answered
                    // `no-verified-performer` end-to-end, 2026-08-19).
                    let mut req = req;
                    req.headers_mut().remove(X_ELOHIM_VERIFIED_PERFORMER);
                    if let Some(vp) = verified_performer_for_forward.as_deref() {
                        if hyper::header::HeaderValue::from_str(vp).is_err() {
                            // A performer that can't ride a header can't be
                            // authorized downstream — refuse rather than forward
                            // an unattributed operator mutation.
                            warn!(
                                path = %p,
                                "op-gate: performer not header-safe; denying"
                            );
                            return Ok(to_boxed(make_op_gate_forbidden()));
                        }
                    }
                    let ctx = routes::ForwardCtx {
                        verified_performer: verified_performer_for_forward.as_deref(),
                        ..ctx
                    };

                    let req = match admit_content_write(&state, req, peer_is_loopback(&addr)).await
                    {
                        Ok(req) => req,
                        Err(refused) => return Ok(to_boxed(*refused)),
                    };
                    return Ok(to_boxed(
                        routes::forward_to_storage(
                            req,
                            &endpoint,
                            p,
                            &state.storage_proxy_client,
                            &state.upstream_breakers,
                            ctx,
                        )
                        .await,
                    ));
                }
                Disposition::RegistryUnhandled => {
                    debug!(path = %p, "Registry matched but target type not yet handled");
                    to_boxed(not_found_response(p))
                }
                Disposition::NotFound => {
                    debug!(path = %p, "No registry match and no SPA fallback");
                    to_boxed(not_found_response(p))
                }
            }
        }
    };

    // ── Name-routed one-hop relay ─────────────────────────────────────────────
    // A public name is a DHT fact, not a DNS fact: when this doorway holds no
    // projection contract for the requested root (404) — or its own primary and
    // pool are shedding (503) — the registry fold names the doorways that DO
    // hold a live contract, and ONE hop is forwarded to the first live holder.
    // `None` means nothing was relayed and the local response stands verbatim.
    let response = match relay_by_name(
        &relay_state,
        is_read,
        &path,
        relay_query.as_deref(),
        &relay_ctx,
        crate::services::name_routing::RelayTrigger::LocalVerdict(response.status()),
        // Nothing here resolved a projection, so no channel was resolved either.
        crate::services::name_routing::RelayChannel::Public,
        relay_ctx.host.is_some() && local_path_requires_exact_host(&relay_state.epr_router, &path),
        // We hold no mount for this request (404) or could not serve it (503),
        // so there is nothing to be more specific than.
        None,
    )
    .await
    {
        Some(relayed) => to_boxed(relayed),
        None => response,
    };

    // Fire-and-forget: contribute doorway-originated errors to the observation session.
    // Only fires when the client sent X-Observation-Id AND doorway itself produced a 4xx/5xx
    // (i.e. errors before the request ever reached elohim-storage, such as registry misses,
    // auth failures at the gateway level, or conductor unavailability).
    if let Some(ref obs_id) = observation_id {
        let status = response.status().as_u16();
        if status >= 400 {
            maybe_contribute_observation(&relay_state, obs_id, &method_str, &path, status);
        }
    }

    Ok(response)
}

/// Fire-and-forget: contribute a doorway observation entry to storage.
///
/// Called when doorway itself produces a 4xx/5xx response — i.e. errors that occur
/// before the request reaches elohim-storage (registry misses, auth failures, conductor
/// unavailability). Doorway observes things storage can't see; this surfaces them into
/// the same observation session the client is tracking.
///
/// The spawn is intentionally detached — we never await it. A failure to deliver the
/// observation entry must never affect the original response.
fn maybe_contribute_observation(
    state: &Arc<AppState>,
    observation_id: &str,
    method: &str,
    path: &str,
    status_code: u16,
) {
    let Some(storage_url) = state.args.storage_url.as_deref() else {
        return;
    };
    let category = "route";
    let severity = if status_code >= 500 {
        "error"
    } else {
        "warning"
    };
    let message = format!("Doorway returned {status_code} before reaching storage");
    let url = format!(
        "{}/api/v1/observations/{}/entries",
        storage_url.trim_end_matches('/'),
        observation_id
    );
    let body = serde_json::json!({
        "origin": "doorway",
        "category": category,
        "severity": severity,
        "method": method,
        "path": path,
        "statusCode": status_code,
        "message": message
    });

    let state = Arc::clone(state);
    tokio::spawn(async move {
        let entry = reqwest::Client::new()
            .post(&url)
            .header("Content-Type", "application/json")
            .body(body.to_string());
        // The doorway's own note: no person wrote it.
        let voucher = state.vouch(Caller::default());
        let _ = caller_statement::send(entry, voucher.as_ref()).await;
    });
}

/// Handle a kitsune2 bootstrap PUT: `PUT /bootstrap/{spaceB64Url}/{agentB64Url}`.
///
/// Body is the JSON-encoded signed agent info; validation (path/body match,
/// timing windows, ed25519 signature) lives in `bootstrap::k2`.
async fn handle_k2_bootstrap_put(
    state: Arc<AppState>,
    req: Request<Incoming>,
    path: &str,
) -> Response<BoxBody> {
    let Some(store) = state.bootstrap.as_ref().map(Arc::clone) else {
        return to_boxed(service_unavailable_response(
            "Bootstrap service not enabled",
        ));
    };

    let rest = path.strip_prefix("/bootstrap/").unwrap_or("");
    let segments: Vec<&str> = rest.split('/').collect();
    if segments.len() != 2 || segments.iter().any(|s| s.is_empty()) {
        return to_boxed(bad_request_response(
            "Expected PUT /bootstrap/{space}/{agent}",
        ));
    }
    let (space_b64, agent_b64) = (segments[0].to_string(), segments[1].to_string());

    let body = match req.collect().await {
        Ok(collected) => collected.to_bytes(),
        Err(e) => {
            warn!("k2 bootstrap PUT body error: {}", e);
            return to_boxed(bad_request_response("Failed to read request body"));
        }
    };

    match store
        .k2()
        .put_at(
            &space_b64,
            &agent_b64,
            &body,
            crate::bootstrap::k2::current_time_micros(),
        )
        .await
    {
        Ok(outcome) => {
            debug!(
                "k2 bootstrap PUT {:?} space={} agent={}",
                outcome, space_b64, agent_b64
            );
            to_boxed(
                Response::builder()
                    .status(StatusCode::OK)
                    .header("Content-Type", "application/json")
                    .body(Full::new(Bytes::from("{}")))
                    .unwrap(),
            )
        }
        Err(e) => {
            warn!(
                "k2 bootstrap PUT rejected space={} agent={}: {}",
                space_b64, agent_b64, e
            );
            to_boxed(bad_request_response(&e))
        }
    }
}

/// Handle a kitsune2 bootstrap GET: `GET /bootstrap/{spaceB64Url}` — returns
/// the JSON array of signed agent infos currently held for the space.
async fn handle_k2_bootstrap_get(state: Arc<AppState>, path: &str) -> Response<BoxBody> {
    let Some(store) = state.bootstrap.as_ref().map(Arc::clone) else {
        return to_boxed(service_unavailable_response(
            "Bootstrap service not enabled",
        ));
    };

    let rest = path.strip_prefix("/bootstrap/").unwrap_or("");
    if rest.is_empty() || rest.contains('/') {
        return to_boxed(bad_request_response("Expected GET /bootstrap/{space}"));
    }

    let body = store
        .k2()
        .get_at(rest, crate::bootstrap::k2::current_time_micros())
        .await;
    to_boxed(
        Response::builder()
            .status(StatusCode::OK)
            .header("Content-Type", "application/json")
            .body(Full::new(Bytes::from(body)))
            .unwrap(),
    )
}

/// Handle bootstrap service requests
/// Supports both X-Op header protocol (POST /bootstrap) and legacy path-based routing
async fn handle_bootstrap_request(
    state: Arc<AppState>,
    req: Request<Incoming>,
    path: &str,
) -> Response<BoxBody> {
    // Check if bootstrap is enabled
    let store = match &state.bootstrap {
        Some(s) => Arc::clone(s),
        None => {
            return to_boxed(
                Response::builder()
                    .status(StatusCode::SERVICE_UNAVAILABLE)
                    .header("Content-Type", "application/json")
                    .body(Full::new(Bytes::from(
                        r#"{"error": "Bootstrap service not enabled"}"#,
                    )))
                    .unwrap(),
            );
        }
    };

    // Extract network type from query params (?net=tx5 or default to tx5)
    // Do this before consuming the request body
    let query_string = req.uri().query().map(|s| s.to_string());
    let network = query_string
        .as_ref()
        .and_then(|q| {
            q.split('&')
                .find(|p| p.starts_with("net="))
                .and_then(|p| p.strip_prefix("net="))
        })
        .unwrap_or("tx5");

    // Determine operation: check X-Op header first, then fall back to path
    let x_op = req
        .headers()
        .get("X-Op")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_lowercase());

    let op = if let Some(ref header_op) = x_op {
        header_op.as_str()
    } else {
        // Legacy path-based routing: /bootstrap/put, /bootstrap/random, /bootstrap/now
        path.strip_prefix("/bootstrap/").unwrap_or("")
    };

    debug!(
        "Bootstrap request: op={}, network={}, x_op={:?}",
        op, network, x_op
    );

    // Read request body
    let body = match req.collect().await {
        Ok(collected) => collected.to_bytes(),
        Err(e) => {
            warn!("Bootstrap request body error: {}", e);
            return to_boxed(
                Response::builder()
                    .status(StatusCode::BAD_REQUEST)
                    .header("Content-Type", "application/json")
                    .body(Full::new(Bytes::from(
                        r#"{"error": "Failed to read request body"}"#,
                    )))
                    .unwrap(),
            );
        }
    };

    // Route to appropriate handler
    let response = match op {
        "put" => bootstrap::handle_put(store, body, network).await,
        "random" => bootstrap::handle_random(store, body, network).await,
        "now" => bootstrap::handle_now().await,
        "" => {
            // POST /bootstrap without X-Op header - invalid
            Response::builder()
                .status(StatusCode::BAD_REQUEST)
                .header("Content-Type", "application/json")
                .body(Full::new(Bytes::from(
                    r#"{"error": "Missing X-Op header or path operation"}"#,
                )))
                .unwrap()
        }
        _ => Response::builder()
            .status(StatusCode::NOT_FOUND)
            .header("Content-Type", "application/json")
            .body(Full::new(Bytes::from(format!(
                r#"{{"error": "Unknown bootstrap operation: {op}"}}"#
            ))))
            .unwrap(),
    };

    to_boxed(response)
}

/// Handle signal service WebSocket upgrade
async fn handle_signal_request(
    state: Arc<AppState>,
    req: Request<Incoming>,
    path: &str,
    addr: SocketAddr,
) -> Response<BoxBody> {
    // Check if signal is enabled
    let store = match &state.signal {
        Some(s) => Arc::clone(s),
        None => {
            return to_boxed(
                Response::builder()
                    .status(StatusCode::SERVICE_UNAVAILABLE)
                    .header("Content-Type", "application/json")
                    .body(Full::new(Bytes::from(
                        r#"{"error": "Signal service not enabled"}"#,
                    )))
                    .unwrap(),
            );
        }
    };

    // Extract pubkey from path: /signal/{pubkey} or /{pubkey} (signal subdomain)
    let pub_key_str = path
        .strip_prefix("/signal/")
        .or_else(|| path.strip_prefix("/"))
        .unwrap_or("");
    if pub_key_str.is_empty() {
        return to_boxed(bad_request_response("Missing public key in path"));
    }

    // Handle the WebSocket upgrade
    to_boxed(signal::handle_signal_upgrade(store, req, pub_key_str, addr, &state.args).await)
}

/// Handle blob verification request (POST /api/blob/verify)
///
/// This endpoint checks bytes against a claimed CID under the profile that CID
/// declares (`verify_cid_any`), as part of defense-in-depth:
/// - Primary: Client uses WASM or SubtleCrypto for local verification
/// - Fallback: Client sends blob to server for authoritative verification
async fn handle_blob_verify(state: Arc<AppState>, req: Request<Incoming>) -> Response<BoxBody> {
    // Read request body
    let body = match req.collect().await {
        Ok(collected) => collected.to_bytes(),
        Err(e) => {
            warn!("Blob verify request body error: {}", e);
            return to_boxed(
                Response::builder()
                    .status(StatusCode::BAD_REQUEST)
                    .header("Content-Type", "application/json")
                    .body(Full::new(Bytes::from(
                        r#"{"error": "Failed to read request body"}"#,
                    )))
                    .unwrap(),
            );
        }
    };

    // Parse JSON request
    let request: VerifyBlobRequest = match serde_json::from_slice(&body) {
        Ok(r) => r,
        Err(e) => {
            warn!("Blob verify JSON parse error: {}", e);
            return to_boxed(
                Response::builder()
                    .status(StatusCode::BAD_REQUEST)
                    .header("Content-Type", "application/json")
                    .body(Full::new(Bytes::from(format!(
                        r#"{{"error": "Invalid JSON: {e}"}}"#
                    ))))
                    .unwrap(),
            );
        }
    };

    debug!(
        expected_cid = %request.expected_cid,
        has_data = request.data_base64.is_some(),
        has_url = request.fetch_url.is_some(),
        content_id = ?request.content_id,
        "Processing blob verification request"
    );

    // Process verification
    let response = state.verification.handle_request(request).await;

    // Serialize response
    let json_body = match serde_json::to_string(&response) {
        Ok(j) => j,
        Err(e) => {
            error!("Failed to serialize verification response: {}", e);
            return to_boxed(
                Response::builder()
                    .status(StatusCode::INTERNAL_SERVER_ERROR)
                    .header("Content-Type", "application/json")
                    .body(Full::new(Bytes::from(
                        r#"{"error": "Internal serialization error"}"#,
                    )))
                    .unwrap(),
            );
        }
    };

    to_boxed(
        Response::builder()
            .status(StatusCode::OK)
            .header("Content-Type", "application/json")
            .header("Cache-Control", "no-store")
            .body(Full::new(Bytes::from(json_body)))
            .unwrap(),
    )
}

/// Convert a Full<Bytes> body to BoxBody
fn to_boxed(response: Response<Full<Bytes>>) -> Response<BoxBody> {
    response.map(|body| body.map_err(|never| match never {}).boxed())
}

/// Admit a content write whose body may name a release row or field
/// ([`crate::auth::release_rows`]); every other request passes unread.
///
/// Seed authority is asked first, so the pipeline's own writes are forwarded
/// as they stream in. Otherwise the body is read here first: 413 over the limit,
/// 400 when it is not a body storage would parse, 401/403 when it publishes a
/// release.
async fn admit_content_write(
    state: &AppState,
    req: Request<Incoming>,
    peer_is_loopback: bool,
) -> Result<Request<Either<Incoming, Full<Bytes>>>, Box<Response<Full<Bytes>>>> {
    use crate::auth::release_rows::{ContentWrite, MAX_CONTENT_WRITE_BYTES};

    let Some(write) = ContentWrite::of(req.method(), req.uri().path()) else {
        return Ok(req.map(Either::Left));
    };
    let Err(denied) = routes::seed::require_seed_authority(state, &req, peer_is_loopback) else {
        return Ok(req.map(Either::Left));
    };
    let (parts, body) = req.into_parts();
    let body = match Limited::new(body, MAX_CONTENT_WRITE_BYTES).collect().await {
        Ok(collected) => collected.to_bytes(),
        Err(e) if e.is::<http_body_util::LengthLimitError>() => {
            return Err(Box::new(error_json(
                StatusCode::PAYLOAD_TOO_LARGE,
                &format!("content write exceeds {MAX_CONTENT_WRITE_BYTES} bytes"),
            )));
        }
        Err(_) => {
            return Err(Box::new(bad_request_response(
                "Failed to read request body",
            )))
        }
    };
    match write.publishes_release(&body) {
        Ok(false) => Ok(Request::from_parts(parts, Either::Right(Full::new(body)))),
        Ok(true) => Err(denied),
        Err(e) => Err(Box::new(bad_request_response(&format!(
            "Invalid JSON: {e}"
        )))),
    }
}

fn error_json(status: StatusCode, message: &str) -> Response<Full<Bytes>> {
    Response::builder()
        .status(status)
        .header("Content-Type", "application/json")
        .body(Full::new(Bytes::from(
            serde_json::json!({ "error": message }).to_string(),
        )))
        .unwrap()
}

/// Not found response
fn not_found_response(path: &str) -> Response<Full<Bytes>> {
    let body = serde_json::json!({
        "error": "Not Found",
        "path": path,
        "hint": "Use WebSocket connection to /admin or /app/:port"
    });

    Response::builder()
        .status(StatusCode::NOT_FOUND)
        .header("Content-Type", "application/json")
        .body(Full::new(Bytes::from(body.to_string())))
        .unwrap()
}

/// An undeclared Host in a closed projection namespace must not reflect the
/// requested path. A staged bundle's unique asset name is itself release
/// information, even when the response correctly refuses it with 404.
fn closed_namespace_not_found_response() -> Response<Full<Bytes>> {
    let body = serde_json::json!({ "error": "Not Found" });

    Response::builder()
        .status(StatusCode::NOT_FOUND)
        .header("Content-Type", "application/json")
        .body(Full::new(Bytes::from(body.to_string())))
        .unwrap()
}

/// Service unavailable response
fn service_unavailable_response(message: &str) -> Response<Full<Bytes>> {
    let body = serde_json::json!({
        "error": "Service Unavailable",
        "message": message
    });

    Response::builder()
        .status(StatusCode::SERVICE_UNAVAILABLE)
        .header("Content-Type", "application/json")
        .body(Full::new(Bytes::from(body.to_string())))
        .unwrap()
}

/// An observation id goes into the URL of a storage write the doorway makes
/// itself, so only an id-shaped value is used; anything else is dropped.
fn is_observation_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Bad request response
fn bad_request_response(message: &str) -> Response<Full<Bytes>> {
    let body = serde_json::json!({
        "error": "Bad Request",
        "message": message
    });

    Response::builder()
        .status(StatusCode::BAD_REQUEST)
        .header("Content-Type", "application/json")
        .body(Full::new(Bytes::from(body.to_string())))
        .unwrap()
}

/// The kernel-observed loopback predicate every auth-adjacent gate in this
/// crate keys on (never `X-Forwarded-For` — see `doorway-auth-posture-declared-stage`).
///
/// Canonicalises first (`IpAddr::to_canonical()`): a doorway that ever binds a
/// dual-stack listener (`[::]`) sees an IPv4 loopback caller as the
/// IPv4-mapped-IPv6 form `::ffff:127.0.0.1`, which `Ipv6Addr::is_loopback()`
/// does NOT recognise as loopback on its own (only the bare `::1` is). Every
/// `SocketAddr` this crate hands the predicate comes from a live
/// `TcpListener::accept()` peer address, so there is no "absent" case to
/// refuse — the type itself guarantees one is always present.
fn peer_is_loopback(addr: &SocketAddr) -> bool {
    addr.ip().to_canonical().is_loopback()
}

fn request_host(headers: &hyper::HeaderMap) -> &str {
    headers
        .get("host")
        .and_then(|h| h.to_str().ok())
        .unwrap_or("")
}

fn is_signal_host(host: &str) -> bool {
    host.starts_with("signal.") || host.contains(".signal.")
}

/// Does the dispatch below answer an upgrade on this path with a WebSocket?
/// Upgrade headers anywhere else are an ordinary request and are counted as one.
/// A new WebSocket route must be added here, or it takes an admission slot for
/// as long as its socket is open.
fn serves_websocket(method: &Method, path: &str, headers: &hyper::HeaderMap) -> bool {
    if *method != Method::GET {
        return false;
    }
    matches!(
        path,
        "/" | "/hc/admin" | "/admin/ws" | "/debug/stream" | "/import/progress"
    ) || path.starts_with("/hc/app/")
        || path.starts_with("/app/")
        || path.starts_with("/signal/")
        || (is_signal_host(request_host(headers))
            && path
                .strip_prefix('/')
                .is_some_and(|rest| !rest.contains('/')))
}

/// True ONLY for paths that must NEVER be shed by the inbound admission gate:
/// the liveness/health family, /version, and a served WebSocket upgrade
/// (`serves_websocket`). Exempt paths
/// take NO permit (`_admit = None`) — upgrades (signal, /debug/stream) are
/// long-lived relays that must not occupy a bounded admission slot for their
/// whole socket lifetime, and liveness must answer even at zero permits.
/// Everything else — proxy, api, blob, apps, SPA/EPR — is gated. Deliberately
/// NARROW: gating on `!is_service_path` would exempt /api,/db,/blob,/apps and
/// gut the gate.
fn admission_exempt(path: &str, is_upgrade: bool) -> bool {
    if is_upgrade {
        return true;
    }
    matches!(
        path,
        "/health"
            | "/healthz"
            | "/health/startup"
            // 503 here IS the signal. Shedding it under admission pressure
            // would make the probe indistinguishable from the fault it reports.
            | "/health/serving"
            | "/ready"
            | "/readyz"
            | "/version"
            // A scrape endpoint that gets 503'd under admission pressure is dead
            // exactly when you need it — never shed /metrics.
            | "/metrics"
    )
}

/// Propagated-backpressure shed response for the inbound admission gate:
/// 503 + Retry-After, content-negotiated (browser navigations get the staged
/// recovery page; everything else the structured
/// `{status:"catching-up", retryAfter:N}` JSON). Never a bare drop/hang/502.
fn catching_up_response(wants_html: bool, retry_after_secs: u64) -> Response<Full<Bytes>> {
    routes::catching_up::shed_response(
        wants_html,
        retry_after_secs,
        routes::catching_up::ShedCause::Admission,
    )
}

// ─── Membrane policy stage ────────────────────────────────────────────────────

/// Who the membrane counts this request against: the signed-in person, or the client address.
fn membrane_source(state: &AppState, req: &Request<Incoming>, addr: &SocketAddr) -> String {
    use crate::server::membrane::{client_ip_from_xff, derive_source};

    let xff = req
        .headers()
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok());
    let client_ip = client_ip_from_xff(xff, addr, state.trusted_proxy_hops);
    let human_id = resolve_agent_cid_from_request(state, req);
    derive_source(human_id.as_deref(), &client_ip)
}

/// Apply the membrane rate-limit policy for one inbound request.
///
/// Returns `Some(response)` when the request must be short-circuited (Challenge
/// or Deny); `None` when the caller should continue dispatching (Allow or Shape —
/// Shape applies a brief sleep then returns None).
///
/// The Mutex lock is held ONLY for the synchronous `assess` call, then dropped
/// before any `.await`.  This satisfies two requirements:
///   1. `std::sync::MutexGuard` cannot cross an await boundary (won't compile).
///   2. Fail-open on poison: `into_inner()` recovers the guard rather than
///      panicking the entire request handler.
async fn apply_membrane(
    state: &AppState,
    req: &Request<Incoming>,
    addr: &SocketAddr,
    path: &str,
) -> Option<Response<BoxBody>> {
    use crate::server::membrane::{assess_request, EdgeClock};
    use elohim_peer_fabric::guard::{Clock, Verdict};

    let source = membrane_source(state, req, addr);
    let is_read = matches!(*req.method(), Method::GET | Method::HEAD);

    // ── Assess under lock; drop lock before any await ─────────────────────
    let verdict = {
        let mut guard = match state.membrane_guard.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(), // fail-open on poison
        };
        let clk = EdgeClock;
        let now = clk.now_secs();
        guard.maybe_sweep(now);
        assess_request(
            &mut guard,
            &clk,
            &state.membrane_cfg,
            is_read,
            path,
            &source,
        )
    };

    match verdict {
        Verdict::Allow => {
            crate::metrics::inc_membrane_verdict("allow");
            None
        }
        Verdict::Shape { delay_ms } => {
            crate::metrics::inc_membrane_verdict("shape");
            tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
            None
        }
        Verdict::Challenge => {
            crate::metrics::inc_membrane_verdict("challenge");
            // No ban is in force: the count is over the last window, so that is how long it can hold.
            let retry_after = state.membrane_cfg.window_secs;
            Some(to_boxed(
                Response::builder()
                    .status(StatusCode::TOO_MANY_REQUESTS)
                    .header("Content-Type", "application/json")
                    .header("Retry-After", retry_after.to_string())
                    .header("x-membrane", "challenge")
                    .body(Full::new(Bytes::from(
                        serde_json::json!({
                            "error": "Too Many Requests",
                            "retryAfter": retry_after,
                        })
                        .to_string(),
                    )))
                    .unwrap(),
            ))
        }
        Verdict::Deny => {
            crate::metrics::inc_membrane_verdict("deny");
            Some(to_boxed(
                Response::builder()
                    .status(StatusCode::FORBIDDEN)
                    .header("Content-Type", "application/json")
                    .header("x-membrane", "deny")
                    .body(Full::new(Bytes::from(
                        serde_json::json!({ "error": "Forbidden" }).to_string(),
                    )))
                    .unwrap(),
            ))
        }
    }
}

// ─── SSR helpers ──────────────────────────────────────────────────────────────

/// SSR success response with the observability header contract:
/// - x-render-cache: MISS / HIT (existing)
/// - x-ssr-rendered: 1 (always on success)
/// - x-ssr-renderer: e.g. "angular-ssr" (when capability is present)
/// - x-ssr-bundle-version: e.g. "lamad-app@1.0.3" (when capability is present)
///
/// `capability` is the doorway's published RenderCapabilityProfile (None
/// when the doorway hasn't derived one — typical for ssr-without-claim
/// deployments). When None, only x-render-cache and x-ssr-rendered are
/// emitted; bundle/renderer headers are omitted rather than guessed.
fn ssr_html_response_with_observability(
    html: String,
    cache_status: &str,
    capability: Option<&crate::render::types::RenderCapabilityProfile>,
    trace: Option<&elohim_render::RenderTrace>,
    chrome_context_json: Option<&str>,
) -> Response<Full<Bytes>> {
    // Native runtime chrome: splice the omnibar element loader + an inline JSON
    // context island into the finalized SSR HTML, immediately before </body>.
    // The element self-mounts client-side, identically to the Tauri/CSR paths.
    // `inject_element` escapes the JSON so it cannot break out of the island.
    let html = match chrome_context_json {
        Some(ctx) => elohim_render::inject_element(&html, ctx),
        None => html,
    };
    let mut builder = Response::builder()
        .status(StatusCode::OK)
        .header("content-type", "text/html; charset=utf-8")
        .header("cache-control", "no-store")
        .header("x-render-cache", cache_status)
        .header("x-ssr-rendered", "1");
    // Render-trace observability (fresh renders only — a cache HIT has no live
    // trace). `x-ssr-terminal` is the rendered-empty-vs-stalled cut; `x-ssr-wall-ms`
    // is the per-peer latency signal that feeds compute-commitment tuning.
    if let Some(trace) = trace {
        builder = builder
            .header("x-ssr-terminal", trace.terminal.as_str())
            .header("x-ssr-fetches", trace.fetches.len().to_string())
            .header("x-ssr-wall-ms", trace.wall_ms.to_string());
        if !trace.trace_id.is_empty() {
            if let Ok(v) = hyper::header::HeaderValue::from_str(&trace.trace_id) {
                builder = builder.header("x-ssr-trace-id", v);
            }
        }
    }
    if let Some(claim) = capability {
        if let Some(bundle) = claim.bundles.first() {
            builder = builder.header(
                "x-ssr-bundle-version",
                format!("{}@{}", bundle.name, bundle.version),
            );
            // The renderer's serialized wire-shape is the kebab-case enum
            // value, the same string that appears in storage's manifest.
            let renderer_str = match bundle.renderer {
                crate::render::types::RendererKind::AngularSsr => "angular-ssr",
                crate::render::types::RendererKind::ReactRsc => "react-rsc",
                crate::render::types::RendererKind::VueSsr => "vue-ssr",
                crate::render::types::RendererKind::SvelteSsr => "svelte-ssr",
                crate::render::types::RendererKind::LitSsr => "lit-ssr",
                crate::render::types::RendererKind::StaticHtml => "static-html",
            };
            builder = builder.header("x-ssr-renderer", renderer_str);
        }
    }
    builder.body(Full::new(Bytes::from(html))).unwrap()
}

/// SPA shell fallback that surfaces the render error in an `x-ssr-error`
/// header for ops/debug visibility. Empty `err` omits the header.
///
/// Header values must be ASCII-printable; we sanitize CR/LF/non-ASCII to `?`
/// so a panic message containing newlines doesn't trip hyper's validation.
fn ssr_spa_shell_fallback_with_error(
    err: &str,
    chrome_context_json: Option<&str>,
) -> Response<Full<Bytes>> {
    let mut resp = ssr_spa_shell_fallback_with_skip_reason(None, chrome_context_json);
    if !err.is_empty() {
        let sanitized: String = err
            .chars()
            .map(|c| {
                if (0x20..=0x7e).contains(&(c as u32)) {
                    c
                } else {
                    '?'
                }
            })
            .take(512)
            .collect();
        if let Ok(value) = hyper::header::HeaderValue::from_str(&sanitized) {
            resp.headers_mut().insert("x-ssr-error", value);
        }
    }
    resp
}

/// SPA shell fallback that records WHY SSR was skipped. Returned when:
/// - SSR-eligible route but the doorway's auth_modes don't include the
///   request's posture (`auth-mode-not-supported`)
/// - Concurrency limit reached (`overflow`)
/// - Renderer absent for a route that requires SSR (`bundle-not-loaded`)
///
/// `skip_reason: None` is the generic fallback (no `x-ssr-skipped` header,
/// just the SPA shell + `x-ssr-rendered: 0`).
fn ssr_spa_shell_fallback_with_skip_reason(
    skip_reason: Option<&str>,
    chrome_context_json: Option<&str>,
) -> Response<Full<Bytes>> {
    const SHELL: &str = concat!(
        "<!doctype html><html><body>",
        "<app-root></app-root>",
        "<script>console.log('SSR fallback \u{2014} CSR will hydrate')</script>",
        "</body></html>",
    );
    // Native runtime chrome: the CSR fallback is still an HTML serve, so it must
    // carry the omnibar trust surface too. The element self-mounts client-side
    // before Angular hydrates, identically to the SSR-success path. Already
    // `no-store`, so no cache-control divergence for the injected island.
    let body: Bytes = match chrome_context_json {
        Some(ctx) => Bytes::from(elohim_render::inject_element(SHELL, ctx)),
        None => Bytes::from_static(SHELL.as_bytes()),
    };
    let mut builder = Response::builder()
        .status(StatusCode::OK)
        .header("Content-Type", "text/html; charset=utf-8")
        .header("Cache-Control", "no-store")
        .header("x-ssr-rendered", "0");
    if let Some(reason) = skip_reason {
        builder = builder.header("x-ssr-skipped", reason);
    }
    builder.body(Full::new(body)).unwrap()
}

// ─── Gate layer tests ─────────────────────────────────────────────────────────

#[cfg(test)]
mod ssr_session_tests {
    use super::*;
    use hyper::header::{HeaderValue, AUTHORIZATION, COOKIE};

    fn req_with_headers(headers: &[(&str, &str)]) -> Request<Bytes> {
        let mut builder = Request::builder().uri("/lamad/concept/abc");
        for (k, v) in headers {
            builder = builder.header(*k, *v);
        }
        builder.body(Bytes::new()).unwrap()
    }

    #[test]
    fn anonymous_request_returns_none() {
        let req = req_with_headers(&[]);
        assert!(build_ssr_user_credential(&req).is_none());
    }

    #[test]
    fn authorization_bearer_is_forwarded() {
        let req = req_with_headers(&[("authorization", "Bearer token-xyz")]);
        let cred = build_ssr_user_credential(&req).expect("some");
        assert_eq!(cred.header_name, "Authorization");
        assert_eq!(cred.header_value, "Bearer token-xyz");
    }

    #[test]
    fn doorway_session_cookie_is_forwarded() {
        let req = req_with_headers(&[("cookie", "doorway_session=abc; theme=dark")]);
        let cred = build_ssr_user_credential(&req).expect("some");
        assert_eq!(cred.header_name, "Cookie");
        assert!(cred.header_value.contains("doorway_session=abc"));
    }

    #[test]
    fn steward_attestation_cookie_is_forwarded() {
        let req = req_with_headers(&[("cookie", "steward_attestation=xyz; locale=en")]);
        let cred = build_ssr_user_credential(&req).expect("some");
        assert_eq!(cred.header_name, "Cookie");
        assert!(cred.header_value.contains("steward_attestation=xyz"));
    }

    #[test]
    fn unknown_cookies_are_not_forwarded() {
        let req = req_with_headers(&[("cookie", "theme=dark; locale=en")]);
        assert!(build_ssr_user_credential(&req).is_none());
    }

    #[test]
    fn authorization_takes_precedence_over_cookie() {
        let req = req_with_headers(&[
            ("authorization", "Bearer t"),
            ("cookie", "doorway_session=abc"),
        ]);
        let cred = build_ssr_user_credential(&req).expect("some");
        assert_eq!(cred.header_name, "Authorization");
    }

    #[test]
    fn non_utf8_authorization_falls_through() {
        // Bytes that don't form valid UTF-8 — to_str() returns Err
        let mut req = req_with_headers(&[]);
        req.headers_mut().insert(
            AUTHORIZATION,
            HeaderValue::from_bytes(&[0xFF, 0xFE, 0xFD]).unwrap(),
        );
        assert!(build_ssr_user_credential(&req).is_none());
    }

    #[test]
    fn non_utf8_cookie_falls_through() {
        let mut req = req_with_headers(&[]);
        req.headers_mut()
            .insert(COOKIE, HeaderValue::from_bytes(&[0xFF, 0xFE]).unwrap());
        assert!(build_ssr_user_credential(&req).is_none());
    }

    // ── native chrome context island (the doorway inject path) ──────────────

    fn req_for(path: &str, headers: &[(&str, &str)]) -> Request<Bytes> {
        let mut builder = Request::builder().uri(path);
        for (k, v) in headers {
            builder = builder.header(*k, *v);
        }
        builder.body(Bytes::new()).unwrap()
    }

    #[test]
    fn chrome_context_slug_is_last_path_segment() {
        let req = req_for("/lamad/concept/abc", &[]);
        let ctx = build_chrome_context_json("/lamad/concept/abc", &req);
        let v: serde_json::Value = serde_json::from_str(&ctx).unwrap();
        assert_eq!(v["slug"], "abc");
        // Anonymous request → not authenticated.
        assert_eq!(v["authenticated"], false);
    }

    #[test]
    fn chrome_context_root_resolves_to_landing_slug() {
        let req = req_for("/", &[]);
        let ctx = build_chrome_context_json("/", &req);
        let v: serde_json::Value = serde_json::from_str(&ctx).unwrap();
        assert_eq!(v["slug"], "elohim-host-landing");
    }

    #[test]
    fn chrome_context_authenticated_when_credential_present() {
        let req = req_for("/lamad/concept/x", &[("authorization", "Bearer t")]);
        let ctx = build_chrome_context_json("/lamad/concept/x", &req);
        let v: serde_json::Value = serde_json::from_str(&ctx).unwrap();
        assert_eq!(v["authenticated"], true);
    }

    #[test]
    fn chrome_context_trailing_slash_ignored() {
        let req = req_for("/resource/cid123/", &[]);
        let ctx = build_chrome_context_json("/resource/cid123/", &req);
        let v: serde_json::Value = serde_json::from_str(&ctx).unwrap();
        assert_eq!(v["slug"], "cid123");
    }

    #[test]
    fn ssr_response_injects_the_omnibar_element() {
        // The finalized SSR response splices the element loader + context island
        // before </body>. We exercise the real response builder with a context.
        let ctx = r#"{"slug":"abc","authenticated":false}"#;
        let resp = ssr_html_response_with_observability(
            "<html><body><app-root></app-root></body></html>".to_string(),
            "HIT",
            None,
            None,
            Some(ctx),
        );
        let body = futures::executor::block_on(async {
            resp.into_body().collect().await.unwrap().to_bytes()
        });
        let html = String::from_utf8(body.to_vec()).unwrap();
        assert!(
            html.contains("id=\"elohim-omni-context\""),
            "island present: {html}"
        );
        assert!(html.contains("omni-element."), "loader present: {html}");
        // Injected before </body>, document intact.
        let island_at = html.find("elohim-omni-context").unwrap();
        let body_close = html.rfind("</body>").unwrap();
        assert!(island_at < body_close);
        assert!(html.contains("<app-root></app-root>"));
    }

    #[test]
    fn ssr_response_without_context_is_unchanged() {
        // No chrome context → no inject (the non-SSR-chrome path stays clean).
        let resp = ssr_html_response_with_observability(
            "<html><body>plain</body></html>".to_string(),
            "MISS",
            None,
            None,
            None,
        );
        let body = futures::executor::block_on(async {
            resp.into_body().collect().await.unwrap().to_bytes()
        });
        let html = String::from_utf8(body.to_vec()).unwrap();
        assert!(
            !html.contains("elohim-omni-context"),
            "no island injected: {html}"
        );
        assert_eq!(html, "<html><body>plain</body></html>");
    }

    // ── maybe_inject_chrome (the EPR-router HTML serve path) ─────────────────

    #[test]
    fn epr_html_page_gets_exactly_one_island_and_loader() {
        // An HTML 200 proxied through the EPR router (`dispatch_to_projected_epr`)
        // carries the omnibar chrome — exactly one island + one loader, before
        // </body>, in order.
        let ctx = r#"{"slug":"elohim-host-landing","authenticated":false}"#;
        let (out, injected) = maybe_inject_chrome(
            200,
            "text/html; charset=utf-8",
            Bytes::from_static(b"<!doctype html><html><body><app-root></app-root></body></html>"),
            ctx,
        );
        assert!(injected, "an HTML 200 must inject chrome");
        let html = String::from_utf8(out.to_vec()).unwrap();
        assert_eq!(
            html.matches("id=\"elohim-omni-context\"").count(),
            1,
            "exactly one context island: {html}"
        );
        assert_eq!(
            html.matches("omni-element.").count(),
            1,
            "exactly one element loader: {html}"
        );
        let island_at = html.find("elohim-omni-context").unwrap();
        let loader_at = html.find("omni-element.").unwrap();
        let body_close = html.rfind("</body>").unwrap();
        assert!(island_at < body_close, "island precedes </body>");
        assert!(loader_at < body_close, "loader precedes </body>");
        assert!(island_at < loader_at, "island precedes loader");
        assert!(html.contains("<app-root></app-root>"), "document survives");
    }

    #[test]
    fn epr_asset_body_is_byte_identical() {
        // A JS/CSS asset (non-HTML content-type) flows through the same proxy —
        // the bytes must be untouched (a mangled asset breaks the SPA).
        let js = b"export const x = 1; // </body> lookalike, must not trip inject";
        let (out, injected) = maybe_inject_chrome(
            200,
            "application/javascript",
            Bytes::from_static(js),
            r#"{"slug":"x"}"#,
        );
        assert!(!injected, "non-HTML must not inject");
        assert_eq!(out.as_ref(), js.as_ref(), "asset bytes byte-identical");
    }

    #[test]
    fn epr_non_2xx_html_is_untouched() {
        // A non-2xx HTML body (e.g. storage 404/503 error page) is not a servable
        // page — pass it through unmodified.
        let err_html = Bytes::from_static(b"<html><body>not found</body></html>");
        let (out, injected) =
            maybe_inject_chrome(404, "text/html; charset=utf-8", err_html.clone(), "{}");
        assert!(!injected, "non-2xx must not inject");
        assert_eq!(out, err_html, "error-page bytes untouched");
    }

    #[test]
    fn epr_invalid_utf8_html_is_untouched() {
        // Invalid-UTF-8 `text/html` must be served unmodified — never fail the
        // response over an un-injectable page.
        let bad = Bytes::from_static(&[0xff, 0xfe, b'<', b'b', b'o', b'd', b'y', b'>']);
        let (out, injected) = maybe_inject_chrome(200, "text/html", bad.clone(), "{}");
        assert!(!injected, "invalid UTF-8 must not inject");
        assert_eq!(out, bad, "invalid-UTF-8 bytes untouched");
    }

    // ── CSR fallback shells now carry the chrome island ──────────────────────

    #[test]
    fn fallback_shell_injects_chrome_when_context_present() {
        // The SSR error/shed/auth-mode CSR fallback is still an HTML serve — with
        // a context it carries exactly one island + loader before </body>.
        let ctx = r#"{"slug":"abc","authenticated":false}"#;
        let resp = ssr_spa_shell_fallback_with_skip_reason(Some("overflow"), Some(ctx));
        let body = futures::executor::block_on(async {
            resp.into_body().collect().await.unwrap().to_bytes()
        });
        let html = String::from_utf8(body.to_vec()).unwrap();
        assert_eq!(
            html.matches("id=\"elohim-omni-context\"").count(),
            1,
            "{html}"
        );
        assert_eq!(html.matches("omni-element.").count(), 1, "{html}");
        let island_at = html.find("elohim-omni-context").unwrap();
        let body_close = html.rfind("</body>").unwrap();
        assert!(island_at < body_close, "island precedes </body>: {html}");
    }

    #[test]
    fn fallback_shell_is_clean_without_context() {
        // No context → the shell is unchanged (defensive: the None path stays the
        // original bytes).
        let resp = ssr_spa_shell_fallback_with_skip_reason(None, None);
        let body = futures::executor::block_on(async {
            resp.into_body().collect().await.unwrap().to_bytes()
        });
        let html = String::from_utf8(body.to_vec()).unwrap();
        assert!(!html.contains("elohim-omni-context"), "no island: {html}");
        assert!(
            html.contains("<app-root></app-root>"),
            "shell intact: {html}"
        );
    }

    #[test]
    fn fallback_error_shell_injects_and_carries_error_header() {
        // The error fallback both surfaces `x-ssr-error` AND carries the island.
        let ctx = r#"{"slug":"z","authenticated":true}"#;
        let resp = ssr_spa_shell_fallback_with_error("boom", Some(ctx));
        assert_eq!(
            resp.headers().get("x-ssr-error").unwrap(),
            "boom",
            "error header preserved"
        );
        let body = futures::executor::block_on(async {
            resp.into_body().collect().await.unwrap().to_bytes()
        });
        let html = String::from_utf8(body.to_vec()).unwrap();
        assert!(
            html.contains("id=\"elohim-omni-context\""),
            "island present: {html}"
        );
    }

    // ── EPR→SSR fallback (the projected-bundle path) ─────────────────────────

    #[test]
    fn ssr_fallback_reason_skip_strings() {
        // The x-ssr-skipped vocabulary the EPR fallback tags responses with.
        assert_eq!(
            SsrFallbackReason::AuthModeUnsupported.as_skip_str(),
            "auth-mode-not-supported"
        );
        assert_eq!(SsrFallbackReason::Overflow.as_skip_str(), "overflow");
        assert_eq!(
            SsrFallbackReason::SpecParseError.as_skip_str(),
            "spec-parse-error"
        );
        assert_eq!(
            SsrFallbackReason::RendererAbsent.as_skip_str(),
            "renderer-absent"
        );
        assert_eq!(
            SsrFallbackReason::RenderError("boom".to_string()).as_skip_str(),
            "render-error"
        );
        assert_eq!(
            SsrFallbackReason::ErrorBackoff.as_skip_str(),
            "error-backoff"
        );
        // The granular shell-compose vocabulary: the predecessor single
        // "shell-unavailable" hid a cross-app selector bug (every /lamad
        // request burned a wrong-app V8 render) and an upstream fetch stall
        // behind one opaque string. Each seam now names itself.
        assert_eq!(
            SsrFallbackReason::RendererAppMismatch.as_skip_str(),
            "renderer-app-mismatch"
        );
        assert_eq!(
            SsrFallbackReason::ShellNoProjection.as_skip_str(),
            "shell-no-projection"
        );
        assert_eq!(
            SsrFallbackReason::ShellBreakerOpen.as_skip_str(),
            "shell-breaker-open"
        );
        assert_eq!(
            SsrFallbackReason::ShellFetchFailed.as_skip_str(),
            "shell-fetch-failed"
        );
        assert_eq!(
            SsrFallbackReason::BrowserShellBehind.as_skip_str(),
            "browser-shell-behind"
        );
        // No served head — skip the upstream fetch entirely rather than
        // gambling the full EPR_DISPATCH_TIMEOUT_SECS wall. See the variant
        // doc comment for the measured 10.0s stall this closes.
        assert_eq!(SsrFallbackReason::WarmupEmpty.as_skip_str(), "warmup-empty");
        assert_eq!(
            SsrFallbackReason::Compose(elohim_render::ComposeError::ShellRootMissing {
                tag: "lamad-root".into()
            })
            .as_skip_str(),
            "shell-root-missing"
        );
        assert_eq!(
            SsrFallbackReason::Compose(elohim_render::ComposeError::RenderedRootNotFound)
                .as_skip_str(),
            "render-root-missing"
        );
    }

    // The renderer-app gate decisions (exact-match renders, unserved app is a
    // mismatch shed, unknown-app image-baked bundle keeps legacy allow) are
    // pinned in crate::render::registry tests — the gate and the renderer
    // lookup share RendererRegistry::select, so those tests cover this
    // dispatch's decision surface too.

    #[test]
    fn warm_shell_serve_is_marked_and_a_confirmed_head_drops_the_marker() {
        // The wire half of Task 3.4. A shell served from the doorway's own
        // last-reconciled projection is TRUE content that may be one behind, so
        // it says so; a shell confirmed against the upstream this request says
        // nothing — which is how the marker DROPS the moment the upstream
        // answers again (the reconcile-upgrade path, observable from outside).
        let body = || {
            Response::builder()
                .status(200)
                .header("content-type", "text/html; charset=utf-8")
                .body(Full::new(Bytes::from_static(b"<app-root></app-root>")))
                .unwrap()
        };

        let warm = with_bundle_provenance_header(body(), ShellProvenance::LastReconciled);
        assert_eq!(
            warm.headers().get("x-elohim-bundle").unwrap(),
            "last-reconciled",
            "a cache-served shell must declare its staleness class"
        );
        // The freshness vocabulary rides ALONGSIDE, not instead of.
        assert_eq!(
            warm.headers()
                .get(crate::routes::storage_proxy::X_ELOHIM_FRESHNESS)
                .unwrap(),
            "amber",
            "a warm shell is amber in the same vocabulary the storage proxy uses"
        );
        assert_eq!(warm.status(), 200);

        let fresh = with_bundle_provenance_header(body(), ShellProvenance::DeclaredHead);
        assert!(
            fresh.headers().get("x-elohim-bundle").is_none(),
            "a shell confirmed against the upstream carries no staleness marker"
        );
        assert!(
            fresh
                .headers()
                .get(crate::routes::storage_proxy::X_ELOHIM_FRESHNESS)
                .is_none(),
            "an upstream-confirmed shell claims no freshness colour of its own"
        );

        // The third word in the vocabulary (2026-09-04): bytes read from the
        // upstream by SLUG, because the projection declared no head to bind
        // to. A fetch happened, so it is not `last-reconciled` — but nothing
        // confirmed a head, so it must NOT borrow the confirmed-head silence.
        let slug = with_bundle_provenance_header(body(), ShellProvenance::SlugResolved);
        assert_eq!(
            slug.headers().get("x-elohim-bundle").unwrap(),
            "slug-resolved",
            "an unconfirmed read declares itself rather than passing as at-head"
        );
        assert_eq!(
            slug.headers()
                .get(crate::routes::storage_proxy::X_ELOHIM_FRESHNESS)
                .unwrap(),
            "amber",
            "any non-confirmed shell is amber in the shared freshness vocabulary"
        );
    }

    /// The FOURTH word (2026-09-08), and the one the blank-page incident needed:
    /// a shell whose head this doorway could not confirm DELIVERABLE. Additive —
    /// `last-reconciled` and `slug-resolved` above are untouched, so every a2o
    /// reader of those keeps reading them.
    #[test]
    fn an_unconfirmed_head_names_its_reason_on_the_wire() {
        use crate::render::coherence::BehindReason;
        let body = || {
            Response::builder()
                .status(200)
                .header("content-type", "text/html; charset=utf-8")
                .body(Full::new(Bytes::from_static(b"<app-root></app-root>")))
                .unwrap()
        };

        let behind = with_bundle_provenance_header(
            body(),
            ShellProvenance::Behind(BehindReason::MissingAsset("main-AVSOD6V6.js".into())),
        );
        assert_eq!(
            behind.headers().get("x-elohim-bundle").unwrap(),
            "behind;missing-asset:main-AVSOD6V6.js",
            "the 2026-09-08 page named exactly this script and 404'd it — say so"
        );
        assert_eq!(
            behind
                .headers()
                .get(crate::routes::storage_proxy::X_ELOHIM_FRESHNESS)
                .unwrap(),
            "amber",
            "the existing freshness marker stays alongside the new vocabulary"
        );
        assert_eq!(behind.status(), 200, "the bytes in hand still serve");

        for (reason, wire) in [
            (BehindReason::HeadUnknown, "behind;head-unknown"),
            (
                BehindReason::StorageUnreachable,
                "behind;storage-unreachable",
            ),
            (BehindReason::StaleProjection, "behind;stale-projection"),
        ] {
            let resp = with_bundle_provenance_header(body(), ShellProvenance::Behind(reason));
            assert_eq!(resp.headers().get("x-elohim-bundle").unwrap(), wire);
        }
    }

    /// No warm bytes, no archive, no readable upstream: the honest answer is a
    /// 503 with a page, NEVER a blank 200. A shell referencing a 404'd script is
    /// still a 200, which is why 2026-09-08 read as success to every automated
    /// reader for 15 hours.
    #[tokio::test]
    async fn no_coherent_shell_answers_503_with_a_converging_page_never_a_blank_200() {
        use crate::render::coherence::BehindReason;
        let resp = converging_shell_response(
            CONVERGING_SHELL_RETRY_AFTER_SECS,
            &BehindReason::StorageUnreachable,
        );

        assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(resp.headers().get("Retry-After").unwrap(), "20");
        assert_eq!(CONVERGING_SHELL_RETRY_AFTER_SECS, 20);
        assert_eq!(
            resp.headers().get("content-type").unwrap(),
            "text/html; charset=utf-8",
            "a browser navigation gets a page, not a JSON body"
        );
        assert_eq!(
            resp.headers().get("x-elohim-bundle").unwrap(),
            "behind;storage-unreachable",
            "the shed names WHY there was nothing coherent to serve"
        );
        assert_eq!(resp.headers().get("Cache-Control").unwrap(), "no-store");

        let body = resp.into_body().collect().await.unwrap().to_bytes();
        let body = String::from_utf8(body.to_vec()).unwrap();
        assert!(!body.is_empty(), "never a blank response");
        assert!(body.to_lowercase().contains("converging"));
    }

    #[test]
    fn epr_ssr_fallback_carries_skip_header_and_single_island() {
        // The EPR→SSR fallback serves the projected bundle: the chrome island is
        // spliced INSIDE dispatch_to_projected_epr (via maybe_inject_chrome), and
        // the response is tagged x-ssr-skipped:<reason>. Exercise the pure
        // composition without a live storage/renderer: inject once (as the proxy
        // does), then tag — the island stays exactly-one and the header lands.
        let ctx = r#"{"slug":"elohim-host-landing","authenticated":false}"#;
        let (body, injected) = maybe_inject_chrome(
            200,
            "text/html; charset=utf-8",
            Bytes::from_static(b"<!doctype html><html><body><app-root></app-root></body></html>"),
            ctx,
        );
        assert!(injected, "the proxied HTML page must inject chrome");
        let resp = Response::builder()
            .status(200)
            .header("content-type", "text/html; charset=utf-8")
            .body(Full::new(body))
            .unwrap();
        let tagged = with_ssr_skipped_header(resp, &SsrFallbackReason::Overflow);
        assert_eq!(
            tagged.headers().get("x-ssr-skipped").unwrap(),
            "overflow",
            "fallback carries the skip reason"
        );
        let out = futures::executor::block_on(async {
            tagged.into_body().collect().await.unwrap().to_bytes()
        });
        let html = String::from_utf8(out.to_vec()).unwrap();
        assert_eq!(
            html.matches("id=\"elohim-omni-context\"").count(),
            1,
            "exactly one context island survives the fallback: {html}"
        );
        assert_eq!(
            html.matches("omni-element.").count(),
            1,
            "exactly one element loader: {html}"
        );
    }
}

#[cfg(test)]
mod gate_layer_tests {
    use super::*;

    // Path-inference correctness tests live in gate_client::tower::path_tests.
    // doorway delegates to gate_client::infer_event_from_path — no duplication needed.

    // ── apply_gate_check: transparency in DevContext ──────────────────────────

    #[tokio::test]
    async fn get_requests_bypass_gate() {
        // GET is read-only — gate must never fire.
        let result = apply_gate_check(&Method::GET, "/content").await;
        assert!(
            result.is_none(),
            "GET /content must pass through gate (read-only)"
        );
    }

    #[tokio::test]
    async fn post_to_unmapped_path_passes_through() {
        // POST on a path the gate does not recognise falls through (Phase 1 contract).
        let result = apply_gate_check(&Method::POST, "/db/content/bulk").await;
        assert!(
            result.is_none(),
            "POST to unmapped path must fall through gate"
        );
    }

    #[tokio::test]
    async fn post_to_mapped_path_passes_through_in_dev_context() {
        // In DevContext the gate always returns Allow.
        // apply_gate_check must return None so routing continues unchanged.
        let result = apply_gate_check(&Method::POST, "/content").await;
        assert!(
            result.is_none(),
            "POST /content must pass through in DevContext (gate always allows)"
        );
    }

    #[tokio::test]
    async fn put_to_mapped_path_passes_through_in_dev_context() {
        let result = apply_gate_check(&Method::PUT, "/attestation").await;
        assert!(
            result.is_none(),
            "PUT /attestation must pass through in DevContext"
        );
    }

    #[tokio::test]
    async fn post_to_content_does_not_short_circuit_in_dev_context() {
        // Regression: the gate must not produce a 403 for normal writes in DevContext.
        // This is the key transparency assertion — existing callers are unaffected.
        let result = apply_gate_check(&Method::POST, "/content").await;
        assert!(
            result.is_none(),
            "DevContext gate must not short-circuit POST /content"
        );
    }

    // ── Phase 7 E2E: Decline path through doorway apply_gate_check ────────────
    //
    // These tests exercise the full Decline/Escalate code paths in doorway's
    // `apply_gate_check` using the gate-client testing override.  They prove
    // that the doorway seam correctly translates gate decisions into HTTP
    // responses without requiring a live conductor.
    //
    // What IS verified:
    //   - Decline → 403, x-gate-verdict: decline, JSON body with grounds
    //   - Escalate → 202, x-gate-verdict: escalate, JSON body with target
    //   - Path inference (POST /content → ContentPublish, POST /attestation → AttestationWrite)
    //
    // What IS NOT verified:
    //   - Real DHT commit (no conductor running)
    //   - Real elohim-agent wisdom evaluation (DevContext always returns Allow;
    //     these tests inject overrides via gate-client's testing shim)
    //   - HTTP proxy to elohim-storage (no storage instance)

    #[tokio::test]
    async fn decline_produces_403_with_gate_verdict_header_and_grounds() {
        // Inject a Decline via the gate-client testing override.
        gate_client::__test_set_decision_override(Some(gate_client::testing::mock_decline(
            "harmful-content",
            "content violates existential safety principle — Phase 7 E2E probe",
        )));

        let result = apply_gate_check(&Method::POST, "/content").await;

        let resp = result
            .expect("Decline must produce Some(response) — apply_gate_check must short-circuit");
        assert_eq!(
            resp.status(),
            StatusCode::FORBIDDEN,
            "Decline must produce 403 Forbidden"
        );

        let verdict = resp
            .headers()
            .get("x-gate-verdict")
            .expect("x-gate-verdict header must be present on Decline response");
        assert_eq!(
            verdict, "decline",
            "x-gate-verdict header must be 'decline'"
        );

        let body_bytes = resp
            .into_body()
            .collect()
            .await
            .expect("body must be readable")
            .to_bytes();
        let body = String::from_utf8_lossy(&body_bytes);
        assert!(
            body.contains("harmful-content"),
            "body must carry the grounds category; got: {body}"
        );
        assert!(
            body.contains("\"gate\":\"declined\"") || body.contains("\"gate\": \"declined\""),
            "body must carry gate:declined marker; got: {body}"
        );
    }

    #[tokio::test]
    async fn escalate_produces_202_with_gate_verdict_header_and_target() {
        use gate_client::types::{EscalationTarget, Severity};

        gate_client::__test_set_decision_override(Some(gate_client::testing::mock_escalate(
            EscalationTarget::AppSteward {
                steward_id: "steward-phase7".to_string(),
            },
            Severity::High,
        )));

        let result = apply_gate_check(&Method::POST, "/attestation").await;

        let resp = result
            .expect("Escalate must produce Some(response) — apply_gate_check must short-circuit");
        assert_eq!(
            resp.status(),
            StatusCode::ACCEPTED,
            "Escalate must produce 202 Accepted"
        );

        let verdict = resp
            .headers()
            .get("x-gate-verdict")
            .expect("x-gate-verdict header must be present on Escalate response");
        assert_eq!(
            verdict, "escalate",
            "x-gate-verdict header must be 'escalate'"
        );

        let body_bytes = resp
            .into_body()
            .collect()
            .await
            .expect("body must be readable")
            .to_bytes();
        let body = String::from_utf8_lossy(&body_bytes);
        assert!(
            body.contains("\"gate\":\"escalated\"") || body.contains("\"gate\": \"escalated\""),
            "body must carry gate:escalated marker; got: {body}"
        );
    }

    // ── Path-inference correctness: doorway delegates to gate_client ──────────

    #[tokio::test]
    async fn post_to_attestation_infers_attestation_write() {
        // Verify path inference works for the attestation path (POST /attestation
        // → AttestationWrite event).  DevContext returns Allow → None from
        // apply_gate_check, which means routing continues unchanged.
        let result = apply_gate_check(&Method::POST, "/attestation").await;
        assert!(
            result.is_none(),
            "POST /attestation must pass through in DevContext (gate infers AttestationWrite)"
        );
    }

    #[tokio::test]
    async fn decline_on_unmapped_path_is_never_reached_because_gate_skips_unmapped() {
        // Even if a Decline were injected, an unmapped path never calls check()
        // so the override is never consumed. apply_gate_check returns None.
        gate_client::__test_set_decision_override(Some(gate_client::testing::mock_decline(
            "should-not-fire",
            "gate skips unmapped paths",
        )));

        let result = apply_gate_check(&Method::POST, "/db/stats").await;
        assert!(
            result.is_none(),
            "Unmapped paths must skip gate entirely; decline override was not consumed"
        );

        // Clean up the unused override so it doesn't bleed into subsequent tests.
        gate_client::__test_set_decision_override(None);
    }
}

#[cfg(test)]
mod dispatch_classification_tests {
    //! Contract tests for `classify_dispatch`.
    //!
    //! These tests pin the dispatch contract that fixes the recurring
    //! /blob/<hash> regression: any path the registry has compiled is routed
    //! by the registry, regardless of prefix. Adding `blob_proxy` /
    //! `stream_proxy` / future manifest path families to elohim-storage's
    //! manifest must NOT require a doorway code change to make them routable.

    use super::{
        classify_dispatch, classify_dispatch_with_breakers, epr_should_serve_ssr,
        render_output_is_empty, Disposition,
    };
    use crate::routes::UpstreamBreakers;
    use crate::services::RouteRegistry;
    use doorway_client::HttpMethod;
    use hyper::Method;

    const PRIMARY: &str = "http://matthew:8090";
    const POOL_PEER: &str = "http://jessica:8090";

    /// Two steward peers, both installing the same manifest — so both contribute
    /// their own `/blob/:hash` route AND their own `/db/humans` route. Priority
    /// is declared primary-first, mirroring boot on the household mesh.
    async fn two_peer_registry() -> RouteRegistry {
        use doorway_client::{BlobProxyConfig, DoorwayRoutes, Route};
        let registry = RouteRegistry::with_defaults();
        registry
            .declare_peer_priority(&[PRIMARY.to_string(), POOL_PEER.to_string()])
            .await;
        let manifest = DoorwayRoutes {
            routes: vec![Route::get("/db/humans").handler("list_humans").build()],
            blob_proxy: Some(BlobProxyConfig {
                base_path: "/blob".to_string(),
                ..Default::default()
            }),
            ..Default::default()
        };
        // Install in REVERSE declared order on purpose: priority, not arrival,
        // must decide who the primary is.
        registry.install_steward_routes(POOL_PEER, &manifest).await;
        registry.install_steward_routes(PRIMARY, &manifest).await;
        registry
    }

    fn endpoint_of(dispo: &Disposition) -> &str {
        match dispo {
            Disposition::StorageProxy { endpoint } => endpoint,
            Disposition::SsrRoute { endpoint, .. } => endpoint,
            other => panic!("expected a storage-bearing disposition, got {other:?}"),
        }
    }

    /// Open `endpoint`'s circuit: one recorded failure on a threshold-1 breaker.
    fn open_circuit(breakers: &UpstreamBreakers, endpoint: &str) {
        breakers.record(endpoint, false);
        assert!(
            breakers.would_shed(endpoint),
            "{endpoint} must read as shedding after the failure threshold"
        );
    }

    #[tokio::test]
    async fn blob_read_stays_on_the_primary_while_it_is_serving() {
        // No failover when nothing is wrong: the declared primary wins, and the
        // pool peer never sees the read.
        let registry = two_peer_registry().await;
        let breakers = UpstreamBreakers::new(1, 30);
        let dispo = classify_dispatch_with_breakers(
            &registry,
            &Method::GET,
            "/blob/bafkr4ic4zyhz6nttt7mnjh6wzd6ufhj44hviewaw7kmm7fijkja2e3vyei",
            Some(&breakers),
        )
        .await;
        assert_eq!(
            endpoint_of(&dispo),
            PRIMARY,
            "a healthy primary must keep every blob read"
        );
    }

    #[tokio::test]
    async fn blob_read_rides_past_a_shedding_primary_to_a_holder_that_serves() {
        // THE DEFECT. Primary's circuit is Open (peer paused / three timeouts).
        // The bytes are content-addressed and the pool peer holds them, so the
        // ONE target this request forwards to must be the pool peer — not a 503
        // for the whole cooldown.
        let registry = two_peer_registry().await;
        let breakers = UpstreamBreakers::new(1, 30);
        open_circuit(&breakers, PRIMARY);

        let before = crate::metrics::BLOB_TARGET_FAILOVER_TOTAL.get();
        let dispo = classify_dispatch_with_breakers(
            &registry,
            &Method::GET,
            "/blob/bafkr4ic4zyhz6nttt7mnjh6wzd6ufhj44hviewaw7kmm7fijkja2e3vyei",
            Some(&breakers),
        )
        .await;
        assert_eq!(
            endpoint_of(&dispo),
            POOL_PEER,
            "a shedding primary must hand the blob read to a sibling holder"
        );
        assert_eq!(
            crate::metrics::BLOB_TARGET_FAILOVER_TOTAL.get(),
            before + 1,
            "a re-selection must be counted (doorway_blob_target_failover_total)"
        );
    }

    #[tokio::test]
    async fn blob_read_falls_back_to_the_primary_when_the_whole_pool_sheds() {
        // No holder is serving: keep the declared primary so the caller takes
        // today's shed path (guarded trial + catching-up 503). Never None, never
        // a 404 — the failure must stay the failure we already handle.
        let registry = two_peer_registry().await;
        let breakers = UpstreamBreakers::new(1, 30);
        open_circuit(&breakers, PRIMARY);
        open_circuit(&breakers, POOL_PEER);

        let dispo = classify_dispatch_with_breakers(
            &registry,
            &Method::GET,
            "/blob/bafkr4ic4zyhz6nttt7mnjh6wzd6ufhj44hviewaw7kmm7fijkja2e3vyei",
            Some(&breakers),
        )
        .await;
        assert_eq!(
            endpoint_of(&dispo),
            PRIMARY,
            "an all-shedding pool falls back to the declared primary"
        );
    }

    #[tokio::test]
    async fn projections_never_float_between_peers_even_when_the_primary_sheds() {
        // The single-target gospel, sharpened: `/db/*` is a PER-PEER view, not
        // content-addressed. Floating it would serve jessica's 3-row projection
        // under alpha-A's URL — the exact drift `declare_peer_priority` exists
        // to stop. A shedding primary still owns the route.
        let registry = two_peer_registry().await;
        let breakers = UpstreamBreakers::new(1, 30);
        open_circuit(&breakers, PRIMARY);

        let dispo =
            classify_dispatch_with_breakers(&registry, &Method::GET, "/db/humans", Some(&breakers))
                .await;
        assert_eq!(
            endpoint_of(&dispo),
            PRIMARY,
            "non-content-addressed routes must NOT fail over between peers"
        );
    }

    #[tokio::test]
    async fn selection_never_consumes_the_half_open_trial() {
        // Mirror of `would_shed_never_consumes_the_half_open_trial`: selection is
        // a PLANNER. If it gated (is_open / begin) it would consume the one
        // half-open trial with nothing to record the outcome, latching the
        // breaker on every route of that peer. Fixed twice already; pinned here
        // at the new call site.
        let registry = two_peer_registry().await;
        let breakers = UpstreamBreakers::new(1, 0); // trial available immediately
        breakers.record(PRIMARY, false);

        for _ in 0..25 {
            let _ = classify_dispatch_with_breakers(
                &registry,
                &Method::GET,
                "/blob/bafkr4ic4zyhz6nttt7mnjh6wzd6ufhj44hviewaw7kmm7fijkja2e3vyei",
                Some(&breakers),
            )
            .await;
        }

        assert!(
            breakers.begin(PRIMARY).is_some(),
            "selection must leave the half-open trial for the guarded caller"
        );
    }

    #[tokio::test]
    async fn classify_dispatch_without_breakers_keeps_first_match() {
        // The `None` delegation is behaviour-preserving: the EPR-router probe
        // site classifies exactly as it did before failover existed.
        let registry = two_peer_registry().await;
        let dispo = classify_dispatch(
            &registry,
            &Method::GET,
            "/blob/bafkr4ic4zyhz6nttt7mnjh6wzd6ufhj44hviewaw7kmm7fijkja2e3vyei",
        )
        .await;
        assert_eq!(endpoint_of(&dispo), PRIMARY);
    }

    /// Inject a `StorageProxy` route at `path` into a fresh registry.
    /// Mimics what `register_steward_peer` does internally after fetching
    /// the manifest — see `route_registry.rs:671-687`.
    async fn registry_with_storage_route(method: HttpMethod, path: &str) -> RouteRegistry {
        use crate::services::route_registry::{CompiledRoute, RouteSource, RouteTarget};
        let registry = RouteRegistry::with_defaults();
        let route = CompiledRoute {
            method,
            path: path.to_string(),
            source: RouteSource::StewardPeer {
                storage_url: "http://storage:8090".to_string(),
            },
            target: RouteTarget::StorageProxy {
                endpoint: "http://storage:8090".to_string(),
            },
            auth_required: false,
            cache_ttl_secs: 0,
            rate_limit_rpm: 0,
            render_spec: None,
        };
        let mut compiled = registry.compiled_routes.write().await;
        compiled.push(route);
        drop(compiled);
        registry
    }

    #[tokio::test]
    async fn blob_path_dispatches_to_storage_proxy() {
        // Regression: the recurring thumbnail bug. /blob/<hash> must reach
        // the registry and be classified as StorageProxy, not fall through
        // to a SPA bootstrap path.
        let registry = registry_with_storage_route(HttpMethod::Get, "/blob/:hash").await;
        let dispo = classify_dispatch(
            &registry,
            &Method::GET,
            "/blob/bafkr4ihm4wnjcf5lwxbys33uq6nv6atjh5hdtxnui35oc5fdl54rflgasy",
        )
        .await;
        assert!(
            matches!(&dispo, Disposition::StorageProxy { endpoint } if endpoint == "http://storage:8090"),
            "GET /blob/<hash> must classify as StorageProxy, got {dispo:?}"
        );
    }

    #[tokio::test]
    async fn arbitrary_new_prefix_reaches_registry() {
        // The durable contract: a hypothetical future manifest path family
        // (e.g. /thumbnails/, /shards/, anything outside /api/v1/+/account/)
        // must route through the registry without a doorway code change.
        let registry = registry_with_storage_route(HttpMethod::Get, "/future/:id").await;
        let dispo = classify_dispatch(&registry, &Method::GET, "/future/some-id").await;
        assert!(
            matches!(dispo, Disposition::StorageProxy { .. }),
            "Any registry-compiled path must route through the registry"
        );
    }

    #[tokio::test]
    async fn unregistered_get_returns_not_found() {
        // Root-path / SPA dispatch is handled by the EPR router (B11–B13) before
        // classify_dispatch is reached. Unregistered paths that slip through here
        // must return NotFound — there is no ROOT_APP_SLUG slug fallback.
        let registry = RouteRegistry::with_defaults();
        let dispo = classify_dispatch(&registry, &Method::GET, "/learn/some-path-id").await;
        assert_eq!(
            dispo,
            Disposition::NotFound,
            "Unregistered GET with no registry match must return NotFound (EPR router handles root)"
        );
    }

    #[tokio::test]
    async fn unregistered_post_returns_not_found() {
        // API misses must 404 (not serve HTML). Without this, an unknown
        // POST /api/v1/foo would render the SPA bootstrap to a JSON client.
        let registry = RouteRegistry::with_defaults();
        let dispo = classify_dispatch(&registry, &Method::POST, "/api/v1/no-such-route").await;
        assert_eq!(
            dispo,
            Disposition::NotFound,
            "Unregistered non-GET must 404, never SPA"
        );
    }

    /// Helper: inject a `StorageProxy` route with a render_spec into a fresh registry.
    async fn registry_with_ssr_route(method: HttpMethod, path: &str, spec: &str) -> RouteRegistry {
        use crate::services::route_registry::{CompiledRoute, RouteSource, RouteTarget};
        let registry = RouteRegistry::with_defaults();
        let route = CompiledRoute {
            method,
            path: path.to_string(),
            source: RouteSource::StewardPeer {
                storage_url: "http://storage:8090".to_string(),
            },
            target: RouteTarget::StorageProxy {
                endpoint: "http://storage:8090".to_string(),
            },
            auth_required: false,
            cache_ttl_secs: 0,
            rate_limit_rpm: 0,
            render_spec: Some(spec.to_string()),
        };
        let mut compiled = registry.compiled_routes.write().await;
        compiled.push(route);
        drop(compiled);
        registry
    }

    #[tokio::test]
    async fn classify_dispatch_returns_ssr_route_when_render_spec_set() {
        // Regression contract: routes with render_spec must classify as SsrRoute,
        // not StorageProxy, so the caller can dispatch through the in-process renderer.
        let registry =
            registry_with_ssr_route(HttpMethod::Get, "/lamad/concept/:id", "angular-ssr").await;
        let dispo = classify_dispatch(&registry, &Method::GET, "/lamad/concept/abc").await;
        match dispo {
            Disposition::SsrRoute { spec, .. } => {
                assert_eq!(
                    spec, "angular-ssr",
                    "render_spec must propagate to SsrRoute"
                )
            }
            other => panic!("expected SsrRoute, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn gated_writes_classify_as_storage_proxy_not_ssr() {
        // Op-gate placement contract: the delegates-compute op-gate lives ONLY in
        // the StorageProxy disposition arm. The SsrRoute arm has its own
        // forward_to_storage fallbacks with NO gate and NO method guard, so a
        // gated write must NEVER classify as SsrRoute. Today `POST /db/content*`
        // carries no server-controlled render_spec, so it classifies as
        // StorageProxy — this test fails the day a manifest change adds a render
        // field to a content-write route (the latent un-gating regression).
        for path in ["/db/content", "/db/content/bulk"] {
            let registry = registry_with_storage_route(HttpMethod::Post, path).await;
            let dispo = classify_dispatch(&registry, &Method::POST, path).await;
            assert!(
                matches!(dispo, Disposition::StorageProxy { .. }),
                "POST {path} must classify as StorageProxy (gated arm), never SsrRoute; got {dispo:?}"
            );
        }
    }

    #[tokio::test]
    async fn landing_routes_that_epr_router_also_serves_still_classify_ssr() {
        // EPR-router SSR divert (rollout step 5): the four landing routes the EPR
        // router mounts (render:"angular-ssr") must still classify as SsrRoute so
        // the EPR-dispatch block can route them through the V8 SSR engine.
        // classify_dispatch consults ONLY the registry — the EPR match is
        // orthogonal — so a route BOTH mounted and rendered still yields SsrRoute
        // + the render spec (the pin for the divert's classify contract).
        let cases = [
            ("/lamad/concept/:id", "/lamad/concept/abc"),
            ("/lamad/path/:slug", "/lamad/path/intro"),
            ("/lamad/path/:slug/step/:n", "/lamad/path/intro/step/2"),
        ];
        for (registered, concrete) in cases {
            let registry =
                registry_with_ssr_route(HttpMethod::Get, registered, "angular-ssr").await;
            let dispo = classify_dispatch(&registry, &Method::GET, concrete).await;
            assert!(
                matches!(&dispo, Disposition::SsrRoute { spec, .. } if spec == "angular-ssr"),
                "{registered} must classify as SsrRoute for the EPR SSR divert; got {dispo:?}"
            );
        }
    }

    #[test]
    fn epr_diverts_to_ssr_only_when_ssr_route_and_renderer_present() {
        use elohim_views::projection::Channel;
        // The EPR-dispatch decision (pure, no HTTP): divert to the V8 SSR engine
        // iff the disposition is SsrRoute AND a renderer is loaded. Every other
        // combination serves the projected bundle (today's exact behavior).
        let ssr = Disposition::SsrRoute {
            spec: "angular-ssr".to_string(),
            endpoint: "http://storage:8090".to_string(),
        };
        let proxy = Disposition::StorageProxy {
            endpoint: "http://storage:8090".to_string(),
        };
        // SsrRoute + renderer → divert.
        assert!(epr_should_serve_ssr(Channel::Converged, &ssr, true));
        // A candidate projection always reaches its exact staged CID path,
        // even when the same slug has an SSR route and a renderer is loaded.
        assert!(!epr_should_serve_ssr(Channel::Candidate, &ssr, true));
        // SsrRoute but NO renderer → projected bundle (cheapest path, today's behavior).
        assert!(!epr_should_serve_ssr(Channel::Converged, &ssr, false));
        // Non-SSR dispositions never divert, renderer present or not.
        assert!(!epr_should_serve_ssr(Channel::Converged, &proxy, true));
        assert!(!epr_should_serve_ssr(
            Channel::Converged,
            &Disposition::RegistryUnhandled,
            true
        ));
        assert!(!epr_should_serve_ssr(
            Channel::Converged,
            &Disposition::NotFound,
            true
        ));
    }

    #[test]
    fn render_output_is_empty_flags_production_empty_shell() {
        // The exact structure of the 2026-07-04 blank landing page: a render that
        // "succeeded" but activated no route component — the <router-outlet> is
        // followed only by comment nodes before </app-root>.
        let empty = "<!DOCTYPE html><html><head><meta charset=\"utf-8\"></head>\
            <body><!--nghm--><app-root ng-version=\"19.2.19\" ngh=\"0\">\
            <a href=\"#main-content\" class=\"skip-link\">Skip to main content</a>\
            <!----><router-outlet _ngcontent-ng-c2521897509=\"\"></router-outlet><!----></app-root>\
            <script id=\"ng-state\" type=\"application/json\">{}</script></body></html>";
        assert!(
            render_output_is_empty(empty),
            "an outlet with no element sibling (only comment nodes) must read as empty"
        );
    }

    #[test]
    fn render_output_is_empty_false_for_activated_route() {
        // A healthy Angular SSR render places the activated route component as an
        // element sibling immediately after the outlet.
        let healthy =
            "<app-root><router-outlet></router-outlet><app-home>content</app-home></app-root>";
        assert!(
            !render_output_is_empty(healthy),
            "an outlet followed by an element sibling is an activated (healthy) render"
        );
    }

    #[test]
    fn render_output_is_empty_false_when_no_router_outlet() {
        // A document with no <router-outlet cannot be judged — never gate it (a
        // raw error page or non-Angular response must serve as-is).
        let no_outlet = "<!DOCTYPE html><html><body><h1>Some other page</h1></body></html>";
        assert!(
            !render_output_is_empty(no_outlet),
            "a document with no router-outlet must not be gated"
        );
    }

    #[test]
    fn render_output_is_empty_true_for_only_comments_and_whitespace() {
        // Comment nodes (including the empty <!---->) and whitespace after the
        // outlet are stripped: they are not an activated component.
        let only_comments =
            "<app-root><router-outlet></router-outlet>\n  <!----> <!-- ng --> \n</app-root>";
        assert!(
            render_output_is_empty(only_comments),
            "an outlet followed only by comments/whitespace must read as empty"
        );
    }

    #[test]
    fn render_output_is_empty_false_for_outlet_with_attributes() {
        // The real outlet carries _ngcontent attributes; the sibling element
        // carries them too. Attribute forms must not defeat sibling detection.
        let activated = "<router-outlet _ngcontent-ng-c123=\"\"></router-outlet>\
            <elohim-landing _ngcontent-ng-c123=\"\">x</elohim-landing>";
        assert!(
            !render_output_is_empty(activated),
            "attribute-bearing outlet + element sibling is an activated render"
        );
    }
}

#[cfg(test)]
mod epr_universal_tests {
    use super::*;

    // §12.1: /epr is reserved — a service path, never a projection mount.
    #[test]
    fn epr_prefix_is_a_service_path() {
        assert!(is_service_path("/epr"));
        assert!(is_service_path("/epr/manifesto-foundations"));
        assert!(is_service_path("/epr/foundations-christian-technology"));
    }

    #[test]
    fn epr_head_remains_a_service_path() {
        // /epr-head/ does NOT start with "/epr/" — the two prefixes are disjoint.
        assert!(is_service_path("/epr-head/manifesto"));
    }

    #[test]
    fn epr_reservation_rejects_projection_mounts() {
        assert!(is_reserved_url_path("/epr"));
        assert!(is_reserved_url_path("/epr/anything"));
        assert!(is_reserved_url_path("/db"));
        assert!(is_reserved_url_path("/api/v1"));
        // The root mount and the portal mount stay legal.
        assert!(!is_reserved_url_path("/"));
        assert!(!is_reserved_url_path("/auth/portal"));
        assert!(!is_reserved_url_path("/lamad"));
    }
}

#[cfg(test)]
mod epr_claims_dispatch_tests {
    use super::*;

    // EPR Slice 1 — the universal `/epr/{id}` claims-302 is DEMOTED (operator
    // decision 2026-06-08). The universal address now serves the shell
    // UNCONDITIONALLY (bare `/epr/{id}` and `/epr/{id}/raw` alike) — a claimed,
    // commons-reach type that USED to 302 to its pretty pillar mount
    // (`/lamad/path/{id}`) now reaches the lens-complete shell viewer instead of
    // bouncing to the knowledge-only pillar. The doorway no longer consults head
    // facts, content type, or the claims table on the universal-address path;
    // the only branch left is "root projection present → serve shell; absent →
    // /threshold". These tests INVERT the Slice-0 tests (which asserted
    // RedirectToMount for claimed commons/public types).

    /// A commons-reach `/lamad` mount that CLAIMS the `path` content type — i.e.
    /// exactly the projection that minted the `/lamad/path/{id}` 302 the old
    /// universal-address behavior produced. Used to prove the demotion: even with
    /// this claim live, the universal address serves the shell, never the mount.
    fn router_with_path_claiming_root() -> crate::projection::EprRouter {
        use elohim_views::projection::{
            EprProjectionView, ProjectionMode, RouteClaimGrant, RouteClaimTemplate,
        };
        let router = crate::projection::EprRouter::new();
        let mut lamad = EprProjectionView {
            commitment_id: "test-lamad".into(),
            epr_id: "lamad".into(),
            doorway_id: "doorway:test".into(),
            // Root mount: the bundle the shell is served from for /epr/{id}.
            url_path: "/".into(),
            hostnames: vec![],
            channel: elohim_views::projection::Channel::Converged,
            mode: ProjectionMode::Cached,
            reach: "commons".into(),
            base_href: "/".into(),
            entry_file: "index.html".into(),
            spa_fallback: true,
            redirects_from: vec![],
            redirect_templates: vec![],
            route_claims: None,
            preview_epr_ref: None,
            gate_hints: vec![],
            dead_end: false,
            steward_direct_endpoint: None,
            responsive_reach: None,
            hosting_agreement_id: None,
            seeded_at: "2026-06-06T00:00:00Z".into(),
            seeded_by: "test".into(),
        };
        // Claim the `path` content type — the would-302 condition of Slice 0.
        lamad.route_claims = Some(RouteClaimGrant {
            schema_version: 1,
            claims_manifest_cid: None,
            claims: vec![RouteClaimTemplate {
                content_type: "path".into(),
                template: "path/{id}".into(),
                fragments: Default::default(),
            }],
        });
        router.replace_all(vec![lamad]);
        router
    }

    #[test]
    fn universal_address_serves_shell_for_claimed_commons_type() {
        // INVERTS classify_redirects_claimed_commons: a claimed `path` (commons)
        // no longer 302s to /lamad/path/{id}; the universal address resolves to
        // the ROOT projection (the shell). The claim is still in the table (the
        // sitemap uses it) — it just no longer drives a universal-address 302.
        let router = router_with_path_claiming_root();
        // Sanity: the claim IS live (so this is genuinely the would-302 case).
        // The claim mounts under the claiming projection's url_path (the root
        // mount `/` here, so the minted location is `/path/abc`). The point is
        // only that a claimed-mount location EXISTS — the demoted universal
        // address no longer turns it into a 302; the sitemap still uses it.
        assert_eq!(
            router.claimed_mount_location("path", "abc"),
            Some("/path/abc".to_string()),
            "claim must remain in the table (sitemap depends on it)"
        );
        let root = epr_universal_root(&router, None);
        assert!(
            root.is_some(),
            "universal /epr/{{id}} for a claimed commons type now serves the shell (root projection), not a mount 302"
        );
        assert_eq!(root.unwrap().url_path, "/");
    }

    #[test]
    fn universal_address_serves_shell_regardless_of_subview() {
        // The doorway no longer distinguishes the subview: bare /epr/{id} and
        // /epr/{id}/raw both serve the shell (the shell's Angular routing does the
        // distinguishing). One outcome for the universal address: serve the root.
        let router = router_with_path_claiming_root();
        // The resolver is purely root-driven — the same root regardless of which
        // /epr/* path the request carried (bare, /raw, or any subview).
        assert!(epr_universal_root(&router, None).is_some());
    }

    #[test]
    fn universal_address_falls_back_to_threshold_without_root() {
        // Unchanged behavior: no ROOT projection registered → None, which the
        // dispatcher turns into a 302 to /threshold (the operator dashboard).
        let router = crate::projection::EprRouter::new();
        assert!(
            epr_universal_root(&router, None).is_none(),
            "no root projection → fall back to /threshold"
        );
    }

    #[test]
    fn sitemap_xml_renders_mounts_and_claimed_entries() {
        use elohim_views::projection::{
            EprProjectionView, ProjectionMode, RouteClaimGrant, RouteClaimTemplate,
        };
        let router = crate::projection::epr_router::EprRouter::new();
        let mut lamad = EprProjectionView {
            commitment_id: "test-lamad".into(),
            epr_id: "lamad".into(),
            doorway_id: "doorway:test".into(),
            url_path: "/lamad".into(),
            hostnames: vec![],
            channel: elohim_views::projection::Channel::Converged,
            mode: ProjectionMode::Cached,
            reach: "commons".into(),
            base_href: "/lamad/".into(),
            entry_file: "index.html".into(),
            spa_fallback: true,
            redirects_from: vec![],
            redirect_templates: vec![],
            route_claims: None,
            preview_epr_ref: None,
            gate_hints: vec![],
            dead_end: false,
            steward_direct_endpoint: None,
            responsive_reach: None,
            hosting_agreement_id: None,
            seeded_at: "2026-06-06T00:00:00Z".into(),
            seeded_by: "test".into(),
        };
        // give it the path claim as in Task 8's claim_binding test
        lamad.route_claims = Some(RouteClaimGrant {
            schema_version: 1,
            claims_manifest_cid: None,
            claims: vec![RouteClaimTemplate {
                content_type: "path".into(),
                template: "path/{id}".into(),
                fragments: Default::default(),
            }],
        });
        router.replace_all(vec![lamad]);
        let xml = render_sitemap(
            &router,
            "https://alpha.elohim.host",
            &[(
                "path".to_string(),
                vec!["foundations-christian-technology".to_string()],
            )],
        );
        assert!(xml.contains("<loc>https://alpha.elohim.host/lamad</loc>"));
        assert!(xml.contains(
            "<loc>https://alpha.elohim.host/lamad/path/foundations-christian-technology</loc>"
        ));
        assert!(xml.starts_with("<?xml"));
    }
}

#[cfg(test)]
mod admission_tests {
    use super::*;

    #[test]
    fn binding_the_archive_lights_the_warm_shell_and_the_invariant_holds() {
        // THE WIRING RAIL. `with_pool`/`with_services` — the only constructors
        // main.rs uses — build `warm_shell` as inert(), because no archive
        // exists yet. The archive arrives later, in `init_projection`. For the
        // whole of Task 3.4's deployed life nothing rebuilt the store at that
        // point, so every production doorway ran a DISABLED shell cache while
        // its boot log cheerfully reported `hydrated: 0` and `/` paid two
        // sequential EPR_DISPATCH_TIMEOUT_SECS fetches per navigation.
        let args = <crate::config::Args as clap::Parser>::parse_from([
            "doorway",
            "--listen",
            "127.0.0.1:0",
        ]);
        let mut state = AppState::new(args);

        // Construction-time shape: no archive, inert store — consistent.
        assert!(state.app_file_cache.is_none());
        assert!(!state.warm_shell.is_archive_backed());

        // Binding with no archive is a no-op, never a panic.
        state.bind_warm_shell_to_archive();
        assert!(!state.warm_shell.is_archive_backed());

        // THE INVARIANT: an archive present implies an archive-backed store.
        assert_eq!(
            state.app_file_cache.is_some(),
            state.warm_shell.is_archive_backed(),
            "app_file_cache.is_some() must imply warm_shell.is_archive_backed()"
        );
    }

    /// THE RED-TEAM FINDING, PINNED. A dual-stack listener (`[::]`) sees an
    /// IPv4 loopback caller as `::ffff:127.0.0.1` — the IPv4-mapped-IPv6 form
    /// — which `Ipv6Addr::is_loopback()` does NOT recognise on its own (only
    /// bare `::1`). `peer_is_loopback` canonicalises first so every
    /// auth-adjacent gate in this crate keeps working if the household
    /// doorway ever binds dual-stack.
    #[test]
    fn peer_is_loopback_recognizes_every_loopback_spelling() {
        use std::net::SocketAddr;
        for addr in ["127.0.0.1:9999", "[::1]:9999", "[::ffff:127.0.0.1]:9999"] {
            let socket: SocketAddr = addr.parse().unwrap();
            assert!(
                peer_is_loopback(&socket),
                "{addr} must canonicalise to a recognised loopback address"
            );
        }
    }

    #[test]
    fn peer_is_loopback_refuses_every_non_loopback_spelling() {
        use std::net::SocketAddr;
        for addr in [
            "[::ffff:10.0.0.1]:9999", // mapped private, NOT loopback
            "203.0.113.5:9999",       // public v4 (TEST-NET-3)
            "[2001:db8::1]:9999",     // public v6 (documentation range)
        ] {
            let socket: SocketAddr = addr.parse().unwrap();
            assert!(
                !peer_is_loopback(&socket),
                "{addr} must NOT be recognised as loopback"
            );
        }
    }

    #[test]
    fn liveness_paths_are_exempt() {
        for p in [
            "/health",
            "/healthz",
            "/health/startup",
            "/health/serving",
            "/ready",
            "/readyz",
            "/version",
        ] {
            assert!(admission_exempt(p, false), "{p} must be admission-exempt");
        }
    }

    #[test]
    fn upgrades_are_exempt() {
        assert!(
            admission_exempt("/some-signal-pubkey", true),
            "WS upgrades hold the socket; never gate"
        );
        assert!(admission_exempt("/debug/stream", true));
    }

    #[test]
    fn only_a_served_websocket_counts_as_an_upgrade() {
        let mut headers = hyper::HeaderMap::new();
        let served = |p: &str, h: &hyper::HeaderMap| serves_websocket(&Method::GET, p, h);
        for p in [
            "/",
            "/hc/admin",
            "/hc/app/4445",
            "/app/4445",
            "/admin/ws",
            "/debug/stream",
            "/import/progress",
            "/signal/some-pubkey",
        ] {
            assert!(served(p, &headers), "{p} serves a WebSocket");
            assert!(!serves_websocket(&Method::POST, p, &headers), "POST {p}");
        }
        for p in [
            "/db/content",
            "/api/v1/commitments",
            "/blob/x",
            "/some-pubkey",
        ] {
            assert!(!served(p, &headers), "{p} serves no WebSocket");
        }
        headers.insert("host", "signal.example.host".parse().unwrap());
        assert!(served("/some-pubkey", &headers));
        assert!(!served("/db/content", &headers));
        assert!(!served("", &headers));
    }

    #[test]
    fn metrics_is_admission_exempt() {
        // A scrape endpoint that gets 503'd under admission pressure is dead
        // exactly when you need it.
        assert!(
            admission_exempt("/metrics", false),
            "/metrics must be exempt"
        );
    }

    #[test]
    fn flood_surface_is_gated() {
        // The whole point: proxy/api/blob/apps traffic is NOT exempt.
        for p in [
            "/api/v1/cache/x",
            "/db/content/y",
            "/blob/bafkr4id7gieig6j2opbu2jn62lacqp3mhmgec4ikeclqk4lkaebbhkyw7i",
            "/apps/foo",
            "/lamad",
        ] {
            assert!(
                !admission_exempt(p, false),
                "{p} must be gated (not exempt)"
            );
        }
    }

    #[test]
    fn catching_up_is_503_with_retry_after_and_body() {
        let resp = catching_up_response(false, 2);
        assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(resp.headers().get("Retry-After").unwrap(), "2");
        assert_eq!(
            resp.headers().get("Content-Type").unwrap(),
            "application/json"
        );
    }

    #[test]
    fn catching_up_html_variant_for_browser_navigations() {
        let resp = catching_up_response(true, 2);
        assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(resp.headers().get("Retry-After").unwrap(), "2");
        assert!(resp
            .headers()
            .get("Content-Type")
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("text/html"));
    }

    #[test]
    fn zero_permit_semaphore_sheds_nonexempt() {
        // Models the gate: a zero-permit semaphore fails try_acquire_owned ->
        // the gate returns catching_up; an exempt path is never consulted.
        let sem = std::sync::Arc::new(tokio::sync::Semaphore::new(0));
        assert!(
            std::sync::Arc::clone(&sem).try_acquire_owned().is_err(),
            "0 permits => shed"
        );
    }

    #[test]
    fn appstate_has_inbound_admission_fields() {
        // Assert the semaphore is usable + a fresh breaker is closed.
        let sem = std::sync::Arc::new(tokio::sync::Semaphore::new(DEFAULT_MAX_INFLIGHT));
        assert!(
            sem.available_permits() >= MIN_MAX_INFLIGHT,
            "ceiling floored"
        );
        let breakers = std::sync::Arc::new(crate::routes::UpstreamBreakers::default());
        assert!(
            !breakers.is_open_admitting_trial("http://x:8090"),
            "fresh breaker closed"
        );
    }

    #[test]
    fn health_never_shed_even_at_zero_permits() {
        // Compose the gate decision exactly as handle_request does: exempt paths
        // bypass the semaphore entirely, so a 0-permit ceiling cannot shed them.
        let sem = std::sync::Arc::new(tokio::sync::Semaphore::new(0));
        for p in [
            "/health",
            "/healthz",
            "/health/startup",
            "/health/serving",
            "/ready",
            "/readyz",
            "/version",
        ] {
            let exempt = admission_exempt(p, false);
            assert!(exempt, "{p} must be exempt");
            let would_shed = !exempt && std::sync::Arc::clone(&sem).try_acquire_owned().is_err();
            assert!(!would_shed, "{p} must NOT shed at 0 permits");
        }
        // Control: a gated path DOES shed at 0 permits.
        let gated = "/api/v1/cache/x";
        let would_shed = !admission_exempt(gated, false)
            && std::sync::Arc::clone(&sem).try_acquire_owned().is_err();
        assert!(would_shed, "gated path must shed at 0 permits");
    }
}

#[cfg(test)]
mod op_gate_tests {
    //! Unit tests for the delegates-compute op-gate decision matrix.
    //!
    //! `compute_op_gate_decision` is a pure function over (mode, method, path, verdict);
    //! these tests pin the full mode × path × verdict matrix without any I/O.
    //!
    //! Self-review invariant: the gated path set MUST match the routes that call
    //! `distribute_shards` in elohim-storage (`/db/content` and `/db/content/bulk`).

    use super::{
        compute_op_gate_decision, no_credential_decision, NoCredentialDecision, OpGateDecision,
    };
    use crate::config::OpGateMode;
    use hyper::Method;

    // ── enforce mode ──────────────────────────────────────────────────────────

    #[test]
    fn enforce_allowed_yields_allow() {
        let verdict = Ok(true);
        assert_eq!(
            compute_op_gate_decision(&OpGateMode::Enforce, &Method::POST, "/db/content", &verdict),
            OpGateDecision::Allow,
            "enforce + allowed:true must forward"
        );
    }

    #[test]
    fn enforce_denied_yields_deny403() {
        let verdict = Ok(false);
        assert_eq!(
            compute_op_gate_decision(&OpGateMode::Enforce, &Method::POST, "/db/content", &verdict),
            OpGateDecision::Deny403,
            "enforce + allowed:false must 403"
        );
    }

    #[test]
    fn enforce_error_yields_deny403_fail_closed() {
        // Infra/transport error in enforce mode → fail-closed (deny).
        let verdict: Result<bool, String> = Err("storage unreachable".into());
        assert_eq!(
            compute_op_gate_decision(&OpGateMode::Enforce, &Method::POST, "/db/content", &verdict),
            OpGateDecision::Deny403,
            "enforce + infra error must deny (fail-closed)"
        );
    }

    // ── observe mode ──────────────────────────────────────────────────────────

    #[test]
    fn observe_denied_yields_allow_with_warn() {
        let verdict = Ok(false);
        assert_eq!(
            compute_op_gate_decision(&OpGateMode::Observe, &Method::POST, "/db/content", &verdict),
            OpGateDecision::AllowWithWarn,
            "observe + denied must log and forward"
        );
    }

    #[test]
    fn observe_error_yields_allow_with_warn() {
        let verdict: Result<bool, String> = Err("storage unreachable".into());
        assert_eq!(
            compute_op_gate_decision(&OpGateMode::Observe, &Method::POST, "/db/content", &verdict),
            OpGateDecision::AllowWithWarn,
            "observe mode always forwards (even on infra error)"
        );
    }

    // ── off mode ──────────────────────────────────────────────────────────────

    #[test]
    fn off_yields_allow_for_any_verdict() {
        // off must short-circuit before any storage call; these tests assert the
        // decision is Allow regardless of what the verdict would be. The outer
        // dispatch code is structured so the verdict is never computed when Off.
        for verdict in [Ok(true), Ok(false), Err("irrelevant".to_string())] {
            assert_eq!(
                compute_op_gate_decision(&OpGateMode::Off, &Method::POST, "/db/content", &verdict),
                OpGateDecision::Allow,
                "off mode must always allow (no storage call)"
            );
        }
    }

    // ── path gating ───────────────────────────────────────────────────────────

    #[test]
    fn content_path_is_gated_in_enforce_denied() {
        let verdict = Ok(false);
        assert_eq!(
            compute_op_gate_decision(&OpGateMode::Enforce, &Method::POST, "/db/content", &verdict),
            OpGateDecision::Deny403,
            "/db/content must be gated"
        );
    }

    #[test]
    fn bulk_path_is_gated_identically_to_content() {
        // C5: /db/content/bulk spawns distribute_shards — gate must match /db/content.
        let verdict = Ok(false);
        assert_eq!(
            compute_op_gate_decision(
                &OpGateMode::Enforce,
                &Method::POST,
                "/db/content/bulk",
                &verdict
            ),
            OpGateDecision::Deny403,
            "/db/content/bulk must be gated identically to /db/content"
        );
    }

    #[test]
    fn non_matching_path_not_gated() {
        // Paths outside the gated set must never be gated, regardless of mode.
        let verdict = Ok(false);
        assert_eq!(
            compute_op_gate_decision(&OpGateMode::Enforce, &Method::POST, "/db/other", &verdict),
            OpGateDecision::Allow,
            "/db/other must never be gated"
        );
    }

    #[test]
    fn get_method_not_gated_even_on_content_path() {
        // GET requests are read-only — never gated, even on the content paths.
        let verdict = Ok(false);
        assert_eq!(
            compute_op_gate_decision(&OpGateMode::Enforce, &Method::GET, "/db/content", &verdict),
            OpGateDecision::Allow,
            "GET /db/content must never be gated"
        );
    }

    // ── config: CHE_FACING boot-refusals ─────────────────────────────────────

    #[test]
    fn che_facing_requires_enforce_mode() {
        use crate::config::Args;
        use clap::Parser;
        // Simulate CHE_FACING=1 with the wrong mode — validate() must reject.
        let args = Args::try_parse_from([
            "doorway",
            "--che-facing",
            "--delegates-compute-op-gate",
            "off",
            "--jwt-secret",
            "a-secret-that-is-at-least-32-chars-long",
        ])
        .expect("parse must succeed");
        let err = args
            .validate()
            .expect_err("che_facing+off must be rejected");
        assert!(
            err.contains("enforce"),
            "error must mention enforce; got: {err}"
        );
    }

    #[test]
    fn che_facing_requires_jwt_secret_32_chars() {
        use crate::config::Args;
        use clap::Parser;
        let args = Args::try_parse_from([
            "doorway",
            "--che-facing",
            "--delegates-compute-op-gate",
            "enforce",
            "--jwt-secret",
            "short",
        ])
        .expect("parse must succeed");
        let err = args
            .validate()
            .expect_err("short jwt_secret must be rejected");
        assert!(
            err.contains("32"),
            "error must mention 32 chars; got: {err}"
        );
    }

    #[test]
    fn che_facing_rejects_dev_mode() {
        use crate::config::Args;
        use clap::Parser;
        let args = Args::try_parse_from([
            "doorway",
            "--che-facing",
            "--dev-mode",
            "--delegates-compute-op-gate",
            "enforce",
            "--jwt-secret",
            "a-secret-that-is-at-least-32-chars-long",
        ])
        .expect("parse must succeed");
        let err = args
            .validate()
            .expect_err("che_facing+dev_mode must be rejected");
        assert!(
            err.contains("DEV_MODE"),
            "error must mention DEV_MODE; got: {err}"
        );
    }

    #[test]
    fn che_facing_passes_with_correct_config() {
        use crate::config::Args;
        use clap::Parser;
        let args = Args::try_parse_from([
            "doorway",
            "--che-facing",
            "--delegates-compute-op-gate",
            "enforce",
            "--jwt-secret",
            "a-secret-that-is-at-least-32-chars-long",
        ])
        .expect("parse must succeed");
        assert!(
            args.validate().is_ok(),
            "CHE_FACING with enforce+jwt_secret(32+) must pass"
        );
    }

    // ── no-credential branch (mode-dependent) ─────────────────────────────────

    #[test]
    fn no_credential_observe_forwards_not_blocks() {
        // D2: observe is a non-blocking shadow stage. A no-credential write must
        // forward (log the would-deny), never 403 — that's enforce's job.
        assert_eq!(
            no_credential_decision(&OpGateMode::Observe),
            NoCredentialDecision::Forward,
            "observe + no credential must forward (never block)"
        );
    }

    #[test]
    fn no_credential_enforce_denies() {
        // Enforce fails closed: no verified performer ⇒ 403.
        assert_eq!(
            no_credential_decision(&OpGateMode::Enforce),
            NoCredentialDecision::Deny,
            "enforce + no credential must deny (fail-closed)"
        );
    }

    #[test]
    fn no_credential_off_forwards() {
        // Off never reaches the gate, but the helper must be total: treat as Forward.
        assert_eq!(
            no_credential_decision(&OpGateMode::Off),
            NoCredentialDecision::Forward,
            "off maps to forward for totality (gate never fires in Off)"
        );
    }

    // ── operator runtime verbs (operator-runtime-surface slice 1) ────────────

    use super::{effective_op_gate_mode, is_operator_verb_path, op_gate_capability};

    #[test]
    fn operator_reconcile_maps_to_its_own_capability() {
        assert_eq!(
            op_gate_capability(&Method::POST, "/api/v1/operator/reconcile"),
            Some("operator-reconcile"),
            "the operator verb carries a per-verb capability, not orchestrate-node"
        );
        // Content writes keep the original capability.
        assert_eq!(
            op_gate_capability(&Method::POST, "/db/content"),
            Some("orchestrate-node")
        );
        // Non-POST and unknown paths are not capability-gated here.
        assert_eq!(
            op_gate_capability(&Method::GET, "/api/v1/operator/reconcile"),
            None
        );
        assert_eq!(
            op_gate_capability(&Method::POST, "/api/v1/operator/unknown"),
            None
        );
    }

    #[test]
    fn operator_paths_force_enforce_regardless_of_configured_mode() {
        for configured in [OpGateMode::Off, OpGateMode::Observe, OpGateMode::Enforce] {
            assert_eq!(
                effective_op_gate_mode(&configured, "/api/v1/operator/reconcile"),
                OpGateMode::Enforce,
                "operator verbs are a born-gated class: {configured:?} must not soften them"
            );
        }
        // Non-operator paths keep the configured mode.
        assert_eq!(
            effective_op_gate_mode(&OpGateMode::Observe, "/db/content"),
            OpGateMode::Observe
        );
    }

    #[test]
    fn operator_verb_denied_verdict_is_fail_closed() {
        let verdict = Ok(false);
        assert_eq!(
            compute_op_gate_decision(
                &OpGateMode::Enforce,
                &Method::POST,
                "/api/v1/operator/reconcile",
                &verdict
            ),
            OpGateDecision::Deny403,
            "a caller without an active grant must be refused"
        );
        let infra: Result<bool, String> = Err("storage unreachable".into());
        assert_eq!(
            compute_op_gate_decision(
                &OpGateMode::Enforce,
                &Method::POST,
                "/api/v1/operator/reconcile",
                &infra
            ),
            OpGateDecision::Deny403,
            "infra failure on an operator verb must deny (fail-closed)"
        );
    }

    #[test]
    fn operator_verb_allowed_verdict_forwards() {
        let verdict = Ok(true);
        assert_eq!(
            compute_op_gate_decision(
                &OpGateMode::Enforce,
                &Method::POST,
                "/api/v1/operator/reconcile",
                &verdict
            ),
            OpGateDecision::Allow,
            "a commitment holder's verb must forward to the peer"
        );
    }

    #[test]
    fn unknown_operator_paths_are_recognized_for_fail_closed_handling() {
        // The dispatch path denies any /api/v1/operator/* whose verb has no
        // registered capability — this pins the recognizer both helpers share.
        assert!(is_operator_verb_path("/api/v1/operator/reconcile"));
        assert!(is_operator_verb_path("/api/v1/operator/anything-future"));
        assert!(!is_operator_verb_path("/api/v1/operators"));
        assert!(!is_operator_verb_path("/db/content"));
    }
}

#[cfg(test)]
mod op_gate_performer_tests {
    //! The op-gate performer must be the identity a `delegates-compute` grant
    //! names as `recipient`: the verified JWT's `agent_pub_key` (`uhCAk…`),
    //! never the doorway-local `human_id` UUID. Pinned red 2026-08-19 by the
    //! operator-runtime-surface positive path: the grant lever seeds
    //! `recipient = login.agentPubKey` while the gate authorized
    //! `performer = claims.human_id`, so a granted holder was 403'd
    //! ("no active delegates-compute grant for (performer, capability)").

    use super::{resolve_agent_cid_from_request, resolve_op_gate_performer_from_request, AppState};
    use crate::auth::{JwtValidator, TokenInput};
    use crate::config::Args;
    use clap::Parser;
    use http_body_util::Empty;
    use hyper::body::Bytes;
    use hyper::Request;

    const TEST_SECRET: &str = "test-secret-that-is-at-least-32-characters-long";

    fn test_state() -> AppState {
        let mut args = Args::parse_from(["doorway", "--listen", "127.0.0.1:0"]);
        args.dev_mode = false;
        args.jwt_secret = Some(TEST_SECRET.to_string());
        AppState::new(args)
    }

    fn bearer_jwt(human_id: &str, agent_pub_key: &str) -> String {
        let validator = JwtValidator::new(TEST_SECRET.into(), 3600).unwrap();
        validator
            .generate_token(TokenInput {
                human_id: human_id.into(),
                agent_pub_key: agent_pub_key.into(),
                identifier: "steward@example.com".into(),
                permission_level: crate::auth::PermissionLevel::Authenticated,
                session_id: None,
                doorway_id: None,
                doorway_url: None,
                conductor_id: None,
                installed_app_id: None,
                is_steward: false,
                has_local_conductor: false,
            })
            .unwrap()
    }

    fn req_with_bearer(token: Option<&str>) -> Request<Empty<Bytes>> {
        let mut builder = Request::builder()
            .method("POST")
            .uri("/api/v1/operator/reconcile");
        if let Some(t) = token {
            builder = builder.header(hyper::header::AUTHORIZATION, format!("Bearer {t}"));
        }
        builder.body(Empty::<Bytes>::new()).unwrap()
    }

    #[test]
    fn op_gate_performer_is_the_agent_pub_key_not_the_human_id() {
        let state = test_state();
        let token = bearer_jwt("ba3a0a01-doorway-user-uuid", "uhCAkTestAgentKey");
        let req = req_with_bearer(Some(&token));
        assert_eq!(
            resolve_op_gate_performer_from_request(&state, &req).as_deref(),
            Some("uhCAkTestAgentKey"),
            "the performer authorized against a delegates-compute grant must be \
             the grant-recipient namespace (agent_pub_key), not the doorway UUID"
        );
    }

    #[test]
    fn op_gate_performer_falls_back_to_human_id_when_agent_key_absent() {
        // Legacy/visitor-shaped tokens carry an empty agent_pub_key; the gate
        // still needs a stable performer to (correctly) find no grant for.
        let state = test_state();
        let token = bearer_jwt("ba3a0a01-doorway-user-uuid", "");
        let req = req_with_bearer(Some(&token));
        assert_eq!(
            resolve_op_gate_performer_from_request(&state, &req).as_deref(),
            Some("ba3a0a01-doorway-user-uuid"),
        );
    }

    #[test]
    fn op_gate_performer_is_none_without_a_credential() {
        let state = test_state();
        let req = req_with_bearer(None);
        assert_eq!(resolve_op_gate_performer_from_request(&state, &req), None);
    }

    #[test]
    fn agent_cid_resolver_semantics_are_unchanged() {
        // The shared resolver keeps returning human_id — its three existing
        // call sites (ForwardCtx X-Agent-Cid views, membrane keying) are out
        // of scope for the op-gate cure; see the backlog capture in
        // genesis/data/timeline/backlog/ for the namespace mismatch it carries.
        let state = test_state();
        let token = bearer_jwt("ba3a0a01-doorway-user-uuid", "uhCAkTestAgentKey");
        let req = req_with_bearer(Some(&token));
        assert_eq!(
            resolve_agent_cid_from_request(&state, &req).as_deref(),
            Some("ba3a0a01-doorway-user-uuid"),
        );
    }
}

/// Full-stack regression coverage for the "root projection shadows every
/// service path" incident shape (the `/auth/portal` trap, recurring). Every
/// other guard for this shape in this file exercises `is_service_path` in
/// isolation; NONE of them drive an actual request through `handle_request`
/// with a root ("/") EPR projection registered in the router the way a
/// household doorway running `just mesh prologue` really has one. That gap
/// is exactly how a real household mesh proved `GET /status` served the SPA
/// shell instead of `routes::status_page` while every unit-level
/// `is_service_path("/status")` assertion kept passing — the predicate was
/// never wrong, so predicate-only tests could never have caught the caller
/// reaching a different code path than the one the predicate gates. This
/// module drives one real TCP connection through `handle_request` per case,
/// against an `AppState` whose `EprRouter` holds a live root mount, and
/// proves every `is_service_path` family member still reaches its OWN
/// explicit handler rather than the projected root bundle.
#[cfg(test)]
mod root_projection_shadow_regression_tests {
    use super::*;
    use crate::config::Args;
    use clap::Parser;
    use doorway_client::HttpMethod;

    /// A root ("/") commons projection with SPA fallback on — the exact shape
    /// every household doorway holds once `just mesh prologue` stages the
    /// landing app. If the router ever gets consulted for a service path,
    /// THIS is the projection that would answer instead.
    fn root_projection() -> elohim_views::projection::EprProjectionView {
        use elohim_views::projection::{EprProjectionView, ProjectionMode};
        EprProjectionView {
            commitment_id: "test-root".into(),
            epr_id: "elohim-host-landing".into(),
            doorway_id: "doorway:test".into(),
            url_path: "/".into(),
            hostnames: vec![],
            channel: elohim_views::projection::Channel::Converged,
            mode: ProjectionMode::Cached,
            reach: "commons".into(),
            base_href: "/".into(),
            entry_file: "index.html".into(),
            spa_fallback: true,
            redirects_from: vec![],
            redirect_templates: vec![],
            route_claims: None,
            preview_epr_ref: None,
            gate_hints: vec![],
            dead_end: false,
            steward_direct_endpoint: None,
            responsive_reach: None,
            hosting_agreement_id: None,
            seeded_at: "2026-06-06T00:00:00Z".into(),
            seeded_by: "test".into(),
        }
    }

    /// Binds a real ephemeral TCP listener and serves `handle_request` on it —
    /// the SAME `service_fn`/`http1::Builder` shape as `run()`'s accept loop,
    /// minus everything that isn't needed to drive one request at a time.
    async fn spawn_test_doorway(state: Arc<AppState>) -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind ephemeral test listener");
        let local_addr = listener.local_addr().expect("listener local_addr");
        tokio::spawn(async move {
            loop {
                let (stream, peer_addr) = match listener.accept().await {
                    Ok(pair) => pair,
                    Err(_) => return,
                };
                let state = Arc::clone(&state);
                tokio::spawn(async move {
                    let io = TokioIo::new(stream);
                    let service = service_fn(move |req: Request<Incoming>| {
                        let state = Arc::clone(&state);
                        async move { handle_request_under_names(state, peer_addr, req).await }
                    });
                    let _ = http1::Builder::new().serve_connection(io, service).await;
                });
            }
        });
        local_addr
    }

    fn state_with_root_projection() -> Arc<AppState> {
        let args = Args::parse_from(["doorway", "--listen", "127.0.0.1:0"]);
        let state = AppState::new(args);
        state.epr_router.replace_all(vec![root_projection()]);
        Arc::new(state)
    }

    /// One GET through a real listener, with a hard 5s timeout: a shadowed
    /// service path dispatching into the projected-bundle machinery (no
    /// storage configured) must fail loud in a test, never hang the suite.
    async fn get(addr: SocketAddr, path: &str) -> reqwest::Response {
        tokio::time::timeout(
            std::time::Duration::from_secs(5),
            reqwest::Client::new()
                .get(format!("http://{addr}{path}"))
                .send(),
        )
        .await
        .unwrap_or_else(|_| panic!("GET {path} did not answer within 5s — likely shadowed into the projected-bundle dispatch path instead of its own service handler"))
        .unwrap_or_else(|e| panic!("GET {path} transport error: {e}"))
    }

    async fn get_as_host(addr: SocketAddr, path: &str, host: &str) -> reqwest::Response {
        tokio::time::timeout(
            std::time::Duration::from_secs(5),
            reqwest::Client::new()
                .get(format!("http://{addr}{path}"))
                .header("host", host)
                .send(),
        )
        .await
        .unwrap_or_else(|_| panic!("GET {path} as {host} did not answer within 5s"))
        .unwrap_or_else(|e| panic!("GET {path} as {host} transport error: {e}"))
    }

    /// One PUT with a JSON body through a real listener — same shape as
    /// `get`, for the admin_dev fixture routes.
    async fn put_json(addr: SocketAddr, path: &str, body: serde_json::Value) -> reqwest::Response {
        tokio::time::timeout(
            std::time::Duration::from_secs(5),
            reqwest::Client::new()
                .put(format!("http://{addr}{path}"))
                .json(&body)
                .send(),
        )
        .await
        .unwrap_or_else(|_| panic!("PUT {path} did not answer within 5s"))
        .unwrap_or_else(|e| panic!("PUT {path} transport error: {e}"))
    }

    // ── Operator actuators: Admin required, through the real dispatch ──────

    async fn send_actuator(
        addr: SocketAddr,
        method: &str,
        path: &str,
        header: Option<(&str, String)>,
    ) -> u16 {
        let client = reqwest::Client::new();
        let mut rb = client.request(
            reqwest::Method::from_bytes(method.as_bytes()).unwrap(),
            format!("http://{addr}{path}"),
        );
        if let Some((k, v)) = header {
            rb = rb.header(k, v);
        }
        tokio::time::timeout(std::time::Duration::from_secs(5), rb.send())
            .await
            .unwrap_or_else(|_| panic!("{method} {path} did not answer within 5s"))
            .unwrap_or_else(|e| panic!("{method} {path} transport error: {e}"))
            .status()
            .as_u16()
    }

    #[tokio::test]
    async fn operator_actuators_refuse_callers_below_admin_through_dispatch() {
        use crate::auth::{JwtValidator, PermissionLevel, TokenInput};
        const SECRET: &str = "test-secret-that-is-at-least-32-characters-long";
        let mut args = Args::parse_from(["doorway", "--listen", "127.0.0.1:0"]);
        args.api_key_admin = Some("test-admin-key".to_string());
        args.jwt_secret = Some(SECRET.to_string());
        let mut state = AppState::new(args);
        // The test peer is loopback; retire the pre-coordination on-the-box
        // grant so anonymity is genuinely anonymous.
        state.network_stage = seam_contracts::freshness::NetworkStage::Coordinated;
        let addr = spawn_test_doorway(Arc::new(state)).await;

        let jwt = |level| {
            JwtValidator::new(SECRET.into(), 3600)
                .unwrap()
                .generate_token(TokenInput {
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
                })
                .unwrap()
        };
        let low = jwt(PermissionLevel::Authenticated);
        let admin = jwt(PermissionLevel::Admin);

        for (m, p) in [
            ("POST", "/admin/hosted-users"),
            ("DELETE", "/admin/hosted-users/uhCAkagent"),
            ("POST", "/admin/graduation/force/uhCAkagent"),
            ("POST", "/admin/federation/peers"),
            ("DELETE", "/admin/federation/peers"),
            ("POST", "/admin/federation/peers/refresh"),
            ("POST", "/admin/steward-peers/refresh"),
            ("POST", "/admin/ssr-bundle/refresh"),
            ("POST", "/admin/provisioning/recover"),
        ] {
            assert_eq!(send_actuator(addr, m, p, None).await, 401, "{m} {p} anon");
            assert_eq!(
                send_actuator(addr, m, p, Some(("authorization", format!("Bearer {low}")))).await,
                403,
                "{m} {p} ordinary jwt"
            );
            for (what, h) in [
                ("admin jwt", ("authorization", format!("Bearer {admin}"))),
                ("admin key", ("x-api-key", "test-admin-key".to_string())),
            ] {
                // Admission only: the handler behind the guard needs a live
                // conductor / federation / storage that this listener lacks,
                // so the mutation's own status (200/404/503/...) is not
                // pinned here; a guard refusal is exactly 401/403, which is
                // the pair asserted absent (exact statuses for the refused
                // callers are asserted above).
                let s = send_actuator(addr, m, p, Some(h)).await;
                assert!(
                    !matches!(s, 401 | 403),
                    "{m} {p} {what} was refused by the guard: {s}"
                );
            }
        }
    }

    /// A storage that records every request and answers 200 `{}`.
    async fn recording_storage() -> (SocketAddr, Arc<std::sync::Mutex<Vec<(Method, String)>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let seen: Arc<std::sync::Mutex<Vec<(Method, String)>>> = Arc::default();
        let recorded = Arc::clone(&seen);
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let seen = Arc::clone(&recorded);
                tokio::spawn(async move {
                    let service = service_fn(move |req: Request<Incoming>| {
                        seen.lock()
                            .unwrap()
                            .push((req.method().clone(), req.uri().path().to_string()));
                        async {
                            Ok::<_, std::convert::Infallible>(
                                Response::builder()
                                    .status(StatusCode::OK)
                                    .header("Content-Type", "application/json")
                                    .body(Full::new(Bytes::from("{}")))
                                    .unwrap(),
                            )
                        }
                    });
                    let _ = http1::Builder::new()
                        .serve_connection(TokioIo::new(stream), service)
                        .await;
                });
            }
        });
        (addr, seen)
    }

    /// A doorway past pre-coordination (so the loopback test peer is an
    /// ordinary caller) in front of `storage`, with `routes` declared by it.
    async fn doorway_over_storage(
        storage: SocketAddr,
        routes: &[(HttpMethod, &str)],
    ) -> SocketAddr {
        doorway_with_agent(storage, format!("http://{storage}"), routes).await
    }

    /// The same doorway, with its agent sidecar at `agent_url`.
    async fn doorway_with_agent(
        storage: SocketAddr,
        agent_url: String,
        routes: &[(HttpMethod, &str)],
    ) -> SocketAddr {
        use crate::services::route_registry::{CompiledRoute, RouteSource, RouteTarget};
        let endpoint = format!("http://{storage}");
        let mut args = Args::parse_from(["doorway", "--listen", "127.0.0.1:0"]);
        args.storage_url = Some(endpoint.clone());
        args.elohim_agent_url = agent_url;
        args.elohim_node_url = String::new();
        args.api_key_admin = Some("test-admin-key".to_string());
        args.api_key_authenticated = Some("test-member-key".to_string());
        let mut state = AppState::new(args);
        state.network_stage = seam_contracts::freshness::NetworkStage::Coordinated;
        state
            .route_registry
            .compiled_routes
            .write()
            .await
            .extend(routes.iter().map(|(method, path)| CompiledRoute {
                method: *method,
                path: path.to_string(),
                source: RouteSource::StewardPeer {
                    storage_url: endpoint.clone(),
                },
                target: RouteTarget::StorageProxy {
                    endpoint: endpoint.clone(),
                },
                auth_required: true,
                cache_ttl_secs: 0,
                rate_limit_rpm: 0,
                render_spec: None,
            }));
        spawn_test_doorway(Arc::new(state)).await
    }

    #[tokio::test]
    async fn steward_signing_writes_reach_storage_only_for_the_operator() {
        let (storage, seen) = recording_storage().await;
        let addr = doorway_over_storage(
            storage,
            &[
                (HttpMethod::Post, "/api/v1/commitments"),
                (HttpMethod::Get, "/api/v1/commitments"),
                (HttpMethod::Patch, "/api/v1/commitments/:id"),
                (HttpMethod::Post, "/api/v1/feedback/operations"),
                (HttpMethod::Post, "/api/v1/collective"),
                (HttpMethod::Post, "/api/v1/collab/agreement"),
                (HttpMethod::Delete, "/api/v1/pins/:id"),
                (HttpMethod::Post, "/account/import"),
                (HttpMethod::Post, "/p2p/sync-mode"),
                (HttpMethod::Post, "/p2p/network-class"),
                (HttpMethod::Post, "/db/content/:id/canonical-head"),
            ],
        )
        .await;
        for (m, p) in [
            ("POST", "/api/v1/commitments"),
            ("PATCH", "/api/v1/commitments/c-1"),
            ("POST", "/api/v1/feedback/operations"),
            ("POST", "/api/v1/collective"),
            ("POST", "/api/v1/collab/agreement"),
            ("DELETE", "/api/v1/pins/p-1"),
            ("POST", "/api/v1/identity/heal"),
            ("POST", "/account/import"),
            ("POST", "/p2p/sync-mode"),
            ("POST", "/p2p/network-class"),
            ("POST", "/db/content/x/canonical-head"),
        ] {
            seen.lock().unwrap().clear();
            assert_eq!(send_actuator(addr, m, p, None).await, 401, "{m} {p} anon");
            let member = Some(("x-api-key", "test-member-key".to_string()));
            assert_eq!(send_actuator(addr, m, p, member).await, 403, "{m} {p}");
            assert!(
                seen.lock().unwrap().is_empty(),
                "{m} {p}: a refused write must not reach storage"
            );
            let admin = Some(("x-api-key", "test-admin-key".to_string()));
            let status = send_actuator(addr, m, p, admin).await;
            let writes = seen
                .lock()
                .unwrap()
                .iter()
                .filter(|(method, path)| method.as_str() == m && path == p)
                .count();
            assert_eq!((status, writes), (200, 1), "{m} {p} operator");
        }
        // No storage URL is involved in the import arm's refusal.
        assert_eq!(
            send_actuator(addr, "POST", "/import/content", None).await,
            401
        );
        // Reading commitments stays open.
        assert_eq!(
            send_actuator(addr, "GET", "/api/v1/commitments", None).await,
            200
        );
    }

    /// Every way this doorway writes to storage, through the real dispatch: the
    /// write states the caller this doorway verified, and nothing the caller
    /// brought under that name arrives.
    #[tokio::test]
    async fn every_write_to_storage_states_the_verified_caller() {
        use crate::auth::{JwtValidator, PermissionLevel, TokenInput};
        use crate::services::caller_statement::test_support::{read, Node};
        use crate::services::caller_statement::CALLER_HEADER;
        use crate::services::route_registry::{CompiledRoute, RouteSource, RouteTarget};
        const SECRET: &str = "test-secret-that-is-at-least-32-characters-long";
        const NODE: &str = "12D3KooWNode";

        let node = Node::start(Some(NODE)).await;
        let key = ed25519_dalek::SigningKey::from_bytes(&[7; 32]);
        let mut args = Args::parse_from(["doorway", "--listen", "127.0.0.1:0"]);
        args.storage_url = Some(node.url.clone());
        args.elohim_node_url = String::new();
        args.jwt_secret = Some(SECRET.to_string());
        args.api_key_admin = Some("test-admin-key".to_string());
        args.api_key_seed = Some("test-seed-key".to_string());
        let mut state = AppState::new(args);
        // Pre-coordination, so the loopback test peer is also the on-the-box
        // caller: that standing must not turn into a statement about them.
        state.network_stage = seam_contracts::freshness::NetworkStage::Bootstrap;
        state.node_signing_key = Some(key.clone());
        for (method, path) in [
            (HttpMethod::Post, "/db/content"),
            (HttpMethod::Delete, "/db/content/:id"),
            (HttpMethod::Get, "/db/content/:id"),
        ] {
            state
                .route_registry
                .compiled_routes
                .write()
                .await
                .push(CompiledRoute {
                    method,
                    path: path.to_string(),
                    source: RouteSource::StewardPeer {
                        storage_url: node.url.clone(),
                    },
                    target: RouteTarget::StorageProxy {
                        endpoint: node.url.clone(),
                    },
                    auth_required: true,
                    cache_ttl_secs: 0,
                    rate_limit_rpm: 0,
                    render_spec: None,
                });
        }
        let addr = spawn_test_doorway(Arc::new(state)).await;

        let token = JwtValidator::new(SECRET.into(), 3600)
            .unwrap()
            .generate_token(TokenInput {
                human_id: "human-susan".into(),
                agent_pub_key: "uhCAkSusan".into(),
                identifier: "susan@example.com".into(),
                permission_level: PermissionLevel::Authenticated,
                session_id: None,
                doorway_id: None,
                doorway_url: None,
                conductor_id: None,
                installed_app_id: None,
                is_steward: false,
                has_local_conductor: false,
            })
            .unwrap();
        let susan = ("authorization", format!("Bearer {token}"));
        let admin = ("x-api-key", "test-admin-key".to_string());
        let seed = ("x-api-key", "test-seed-key".to_string());
        let cid = elohim_address::compute_bytes_cid(b"bytes").to_string();
        let blob = format!("/blob/{cid}");
        let import =
            r#"{"blob_cid":"bafkr4i","total_items":1,"schema_version":1,"batch_id":"b-1"}"#;

        // (method, path, body, credential, path at storage, sub, key, role)
        type Row<'a> = (
            &'a str,
            &'a str,
            &'a str,
            Option<&'a (&'a str, String)>,
            &'a str,
            Option<&'a str>,
            Option<&'a str>,
            Option<&'a str>,
        );
        let person = (Some("human-susan"), Some("uhCAkSusan"));
        let rows: [Row<'_>; 9] = [
            (
                "POST",
                "/db/content",
                r#"{"id":"a"}"#,
                Some(&susan),
                "/db/content",
                person.0,
                person.1,
                None,
            ),
            (
                "DELETE",
                "/db/content/a",
                "",
                Some(&susan),
                "/db/content/a",
                person.0,
                person.1,
                None,
            ),
            (
                "PUT",
                "/api/v1/identity/me",
                "{}",
                Some(&susan),
                "/api/v1/identity/me",
                person.0,
                person.1,
                None,
            ),
            (
                "POST",
                "/api/v1/collectives",
                "{}",
                Some(&susan),
                "/db/collectives",
                person.0,
                person.1,
                None,
            ),
            (
                "POST",
                "/db/content",
                r#"{"id":"a"}"#,
                None,
                "/db/content",
                None,
                None,
                None,
            ),
            (
                "POST",
                "/db/content",
                r#"{"id":"a"}"#,
                Some(&seed),
                "/db/content",
                None,
                None,
                Some("seed"),
            ),
            (
                "POST",
                "/api/v1/identity/heal",
                "{}",
                Some(&admin),
                "/api/v1/identity/heal",
                None,
                None,
                Some("operator"),
            ),
            (
                "POST",
                "/import/content",
                import,
                Some(&admin),
                "/import/queue",
                None,
                None,
                Some("operator"),
            ),
            (
                "PUT",
                "/admin/seed/blob",
                "bytes",
                Some(&seed),
                &blob,
                None,
                None,
                Some("seed"),
            ),
        ];
        let client = reqwest::Client::new();
        for (method, path, body, credential, at_storage, sub, agent_key, role) in rows {
            node.received.lock().unwrap().clear();
            let mut request = client
                .request(method.parse().unwrap(), format!("http://{addr}{path}"))
                .header("content-type", "application/json")
                .header("x-content-address", cid.as_str())
                .header(CALLER_HEADER, "forged.by.caller")
                .body(body.to_string());
            if let Some((name, value)) = credential {
                request = request.header(*name, value);
            }
            let status = request.send().await.unwrap().status();
            assert!(status.is_success(), "{method} {path}: {status}");
            let write = node.take_write();
            assert_eq!(write.path, at_storage, "{method} {path}");
            let claims = read(&write, &key.verifying_key(), NODE)
                .unwrap_or_else(|why| panic!("{method} {path}: {why}"));
            let said = (
                claims["sub"].as_str(),
                claims["key"].as_str(),
                claims["role"].as_str(),
            );
            assert_eq!(said, (sub, agent_key, role), "{method} {path}");
            assert_eq!(write.headers["forwarded"], "for=unknown", "{method} {path}");
        }

        // A read brings no statement, and passes none on.
        node.received.lock().unwrap().clear();
        client
            .get(format!("http://{addr}/db/content/a"))
            .header(CALLER_HEADER, "forged.by.caller")
            .header(susan.0, &susan.1)
            .send()
            .await
            .unwrap();
        let read_on = node.last();
        assert!(!read_on.headers.contains_key(CALLER_HEADER));
        assert_eq!(read_on.headers["forwarded"], "for=unknown");

        // The doorway's own note about a request it refused.
        node.received.lock().unwrap().clear();
        client
            .get(format!("http://{addr}/api/v1/no-such-route"))
            .header("x-observation-id", "run-1")
            .header(susan.0, &susan.1)
            .send()
            .await
            .unwrap();
        for _ in 0..100 {
            if !node.received.lock().unwrap().is_empty() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        let note = node.take_write();
        let claims = read(&note, &key.verifying_key(), NODE).unwrap();
        assert!(claims["sub"].is_null() && claims.get("role").is_none());
        assert!(!note.headers.contains_key("forwarded"));
    }

    type Recorded = Arc<std::sync::Mutex<Vec<(Method, String, Bytes)>>>;

    /// A storage that keeps the body of every request and answers 200 `{}`.
    async fn body_recording_storage() -> (SocketAddr, Recorded) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let seen = Recorded::default();
        let recorded = Arc::clone(&seen);
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let seen = Arc::clone(&recorded);
                tokio::spawn(async move {
                    let service = service_fn(move |req: Request<Incoming>| {
                        let seen = Arc::clone(&seen);
                        async move {
                            let (method, path) =
                                (req.method().clone(), req.uri().path().to_string());
                            let body = req.into_body().collect().await?.to_bytes();
                            seen.lock().unwrap().push((method, path, body));
                            Ok::<_, hyper::Error>(Response::new(Full::new(Bytes::from("{}"))))
                        }
                    });
                    let _ = http1::Builder::new()
                        .serve_connection(TokioIo::new(stream), service)
                        .await;
                });
            }
        });
        (addr, seen)
    }

    /// A doorway as the fleet runs one: its callers arrive from another host,
    /// it has its own operator key, and it accepts the pipeline's seed key.
    async fn fleet_doorway(storage: SocketAddr, admin_key: &str) -> SocketAddr {
        use crate::services::route_registry::{CompiledRoute, RouteSource, RouteTarget};
        let endpoint = format!("http://{storage}");
        let mut args = Args::parse_from(["doorway", "--listen", "127.0.0.1:0"]);
        args.storage_url = Some(endpoint.clone());
        args.elohim_node_url = String::new();
        args.api_key_admin = Some(admin_key.to_string());
        args.api_key_authenticated = Some("test-member-key".to_string());
        args.api_key_seed = Some("test-seed-key".to_string());
        let mut state = AppState::new(args);
        state.network_stage = seam_contracts::freshness::NetworkStage::Bootstrap;
        state.route_registry.compiled_routes.write().await.extend(
            [
                (HttpMethod::Post, "/db/content"),
                (HttpMethod::Post, "/db/content/bulk"),
                (HttpMethod::Get, "/db/content/:id"),
                (HttpMethod::Patch, "/db/content/:id"),
                (HttpMethod::Delete, "/db/content/:id"),
                (HttpMethod::Post, "/db/content/:id/schedule"),
                (HttpMethod::Post, "/db/content/:id/head"),
                (HttpMethod::Post, "/db/content/:id/canonical-head"),
            ]
            .map(|(method, path)| CompiledRoute {
                method,
                path: path.to_string(),
                source: RouteSource::StewardPeer {
                    storage_url: endpoint.clone(),
                },
                target: RouteTarget::StorageProxy {
                    endpoint: endpoint.clone(),
                },
                auth_required: true,
                cache_ttl_secs: 0,
                rate_limit_rpm: 0,
                render_spec: None,
            }),
        );
        let state = Arc::new(state);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let state = Arc::clone(&state);
                tokio::spawn(async move {
                    let elsewhere = SocketAddr::from(([203, 0, 113, 9], 40_000));
                    let service = service_fn(move |req: Request<Incoming>| {
                        handle_request_under_names(Arc::clone(&state), elsewhere, req)
                    });
                    let _ = http1::Builder::new()
                        .serve_connection(TokioIo::new(stream), service)
                        .await;
                });
            }
        });
        addr
    }

    async fn send_body(
        addr: SocketAddr,
        method: &str,
        path: &str,
        key: Option<&str>,
        body: impl Into<reqwest::Body>,
    ) -> u16 {
        let mut request = reqwest::Client::new()
            .request(
                reqwest::Method::from_bytes(method.as_bytes()).unwrap(),
                format!("http://{addr}{path}"),
            )
            .timeout(std::time::Duration::from_secs(30))
            .header("content-type", "application/json")
            .body(body);
        if let Some(key) = key {
            request = request.header("x-api-key", key);
        }
        request
            .send()
            .await
            .unwrap_or_else(|e| panic!("{method} {path}: {e}"))
            .status()
            .as_u16()
    }

    /// Two doorways with different operators over one storage.
    async fn two_fleet_doorways() -> ([SocketAddr; 2], Recorded) {
        let (storage, seen) = body_recording_storage().await;
        let a = fleet_doorway(storage, "admin-key-of-a").await;
        let b = fleet_doorway(storage, "admin-key-of-b").await;
        ([a, b], seen)
    }

    const CHANNEL: &str = "runtime:app-bundle:alpha:dev";

    #[tokio::test]
    async fn release_rows_are_written_with_the_seed_key_at_every_doorway() {
        let (doorways, seen) = two_fleet_doorways().await;
        let row = |id: &str| serde_json::json!({"id": id, "title": "t"});
        let mut writes: Vec<(&str, String, String)> = Vec::new();
        for id in [
            CHANNEL,
            "runtime%3Aapp-bundle%3Aalpha%3Adev",
            "%72untime:app-bundle:alpha:dev",
            "elohim-host-landing",
            "lamad-spa",
        ] {
            writes.push(("PATCH", format!("/db/content/{id}"), "{}".into()));
            writes.push(("DELETE", format!("/db/content/{id}"), String::new()));
            for suffix in ["schedule", "head", "canonical-head"] {
                writes.push(("POST", format!("/db/content/{id}/{suffix}"), "{}".into()));
            }
        }
        for id in [CHANNEL, "elohim-host-landing", "lamad-spa"] {
            writes.push(("POST", "/db/content".into(), row(id).to_string()));
            for batch in [
                vec![row(id)],
                vec![row(id), row("a"), row("b")],
                vec![row("a"), row("b"), row(id)],
            ] {
                let batch = serde_json::Value::from(batch).to_string();
                writes.push(("POST", "/db/content/bulk".into(), batch));
            }
        }
        for field in [
            r#"{"blobCid":"b"}"#,
            r#"{"serverBlobCid":"b"}"#,
            r#"{"metadata":{"releaseChannel":"c"}}"#,
            r#"{"metadata":{"serverBlobCid":"b"}}"#,
        ] {
            writes.push(("PATCH", "/db/content/story-1".into(), field.into()));
        }
        for (method, path, body) in &writes {
            for addr in doorways {
                for (key, expected) in [
                    (None, 401),
                    (Some("not-the-seed-key"), 401),
                    (Some("test-member-key"), 403),
                ] {
                    seen.lock().unwrap().clear();
                    let status = send_body(addr, method, path, key, body.clone()).await;
                    assert_eq!(status, expected, "{method} {path} {body} {key:?}");
                    assert!(seen.lock().unwrap().is_empty(), "{method} {path} {body}");
                }
                let status = send_body(addr, method, path, Some("test-seed-key"), body.clone());
                assert_eq!(status.await, 200, "{method} {path} {body}");
                assert_eq!(seen.lock().unwrap().len(), 1, "{method} {path} {body}");
            }
        }
    }

    /// The bodies the app sends.
    #[tokio::test]
    async fn everyday_writes_reach_storage_byte_for_byte() {
        let (doorways, seen) = two_fleet_doorways().await;
        let journal = concat!(
            r#"{ "id":"j-1", "title":"Café \u00e9", "schemaVersion":1,"blobCid":null,"#,
            r#""contentSizeBytes":null,"metadata":{"sourceJournalId":"j-0"},"createdBy":null,"tags":[]}"#
        );
        let issue = concat!(
            r#"{"id":"issue-1","title":"Issue: x","contentType":"issue-report","blobCid":null,"#,
            r#""metadata":{"category":"bug","linkedWorkStoryId":null},"reach":null}"#
        );
        let story = concat!(
            r#"{"id":"story-1","title":"s","contentType":"work-story","reach":"private","#,
            r#""metadata":{"projectId":"p","status":"backlog"},"tags":[],"notAField":1}"#
        );
        let batch = format!("[{story},\n{issue}]");
        for (method, path, body) in [
            ("POST", "/db/content", journal),
            ("POST", "/db/content", issue),
            ("POST", "/db/content", story),
            ("POST", "/db/content/bulk", batch.as_str()),
            (
                "PATCH",
                "/db/content/story-1",
                r#"{"metadata":{"status":"done"}}"#,
            ),
            (
                "PATCH",
                "/db/content/j-0",
                r#"{"metadata":{"journalFolder":"a/b"}}"#,
            ),
            (
                "PATCH",
                "/db/content/j-0",
                r#"{"contentBody":"runtime:","title":"t"}"#,
            ),
            ("DELETE", "/db/content/story-1", ""),
            ("POST", "/db/content/story-1/schedule", r#"{"any":"thing"}"#),
        ] {
            for addr in doorways {
                for key in ["test-member-key", "test-seed-key"] {
                    seen.lock().unwrap().clear();
                    let status = send_body(addr, method, path, Some(key), body.to_string()).await;
                    assert_eq!(status, 200, "{method} {path} {key}");
                    let expected = (
                        Method::from_bytes(method.as_bytes()).unwrap(),
                        path.to_string(),
                        Bytes::copy_from_slice(body.as_bytes()),
                    );
                    assert_eq!(*seen.lock().unwrap(), [expected], "{method} {path} {key}");
                }
            }
        }
    }

    #[tokio::test]
    async fn a_content_body_that_cannot_be_read_goes_no_further() {
        use crate::auth::release_rows::MAX_CONTENT_WRITE_BYTES;
        let (doorways, seen) = two_fleet_doorways().await;
        let too_long = format!(r#"{{"title":"{}"}}"#, "x".repeat(MAX_CONTENT_WRITE_BYTES));
        for addr in doorways {
            let key = Some("test-member-key");
            for (method, path) in [
                ("POST", "/db/content"),
                ("POST", "/db/content/bulk"),
                ("PATCH", "/db/content/story-1"),
            ] {
                let status = send_body(addr, method, path, key, "{not json").await;
                assert_eq!(status, 400, "{method} {path}");
            }
            // Sent in chunks, so no declared length gives the size away.
            let chunks = too_long.as_bytes().chunks(64 * 1024);
            let chunks: Vec<_> = chunks
                .map(|c| Ok::<_, std::io::Error>(Bytes::copy_from_slice(c)))
                .collect();
            let body = reqwest::Body::wrap_stream(futures_util::stream::iter(chunks));
            let status = send_body(addr, "PATCH", "/db/content/story-1", key, body).await;
            assert_eq!(status, 413);
        }
        assert!(seen.lock().unwrap().is_empty());
    }

    /// The writes one release makes, in the order the pipeline makes them.
    #[tokio::test]
    async fn a_release_publishes_through_either_doorway() {
        let (doorways, seen) = two_fleet_doorways().await;
        let encoded = "/db/content/runtime%3Aapp-bundle%3Aalpha%3Adev";
        let plain = "/db/content/runtime:app-bundle:alpha:dev";
        let slug = "/db/content/lamad-spa";
        let create = format!(r#"[{{"id":"{CHANNEL}","title":"c","reach":"commons"}}]"#);
        let steps: Vec<(&str, String, &str)> = vec![
            ("GET", encoded.into(), ""),
            ("POST", "/db/content/bulk".into(), create.as_str()),
            ("PATCH", encoded.into(), r#"{"reach":"commons"}"#),
            (
                "PATCH",
                slug.into(),
                r#"{"reach":"commons","metadata":{"releaseChannel":"runtime:app-bundle:alpha:dev"}}"#,
            ),
            (
                "POST",
                format!("{slug}/canonical-head"),
                r#"{"headActionHash":"uhCkk"}"#,
            ),
            (
                "PATCH",
                encoded.into(),
                r#"{"reach":"commons","metadata":{"kind":"release-manifest","manifest":{}}}"#,
            ),
            (
                "POST",
                format!("{plain}/canonical-head"),
                r#"{"headActionHash":"uhCkk"}"#,
            ),
        ];
        for addr in doorways {
            seen.lock().unwrap().clear();
            for (method, path, body) in &steps {
                let key = Some("test-seed-key");
                let status = send_body(addr, method, path, key, body.to_string()).await;
                assert_eq!(status, 200, "{method} {path}");
            }
            let recorded = seen.lock().unwrap();
            let forwarded: Vec<(&str, &str, &[u8])> = recorded
                .iter()
                .map(|(m, p, b)| (m.as_str(), p.as_str(), b.as_ref()))
                .collect();
            let sent: Vec<(&str, &str, &[u8])> = steps
                .iter()
                .map(|(m, p, b)| (*m, p.as_str(), b.as_bytes()))
                .collect();
            assert_eq!(forwarded, sent);
        }
    }

    /// The status line and head of one raw request. Raw, because an HTTP client
    /// would normalize the path before sending it.
    async fn raw(addr: SocketAddr, method: &str, path: &str, header: &str) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        let request = format!(
            "{method} {path} HTTP/1.1\r\nHost: x\r\n{header}Content-Length: 2\r\nConnection: close\r\n\r\n{{}}"
        );
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut answer = Vec::new();
        tokio::time::timeout(
            std::time::Duration::from_secs(5),
            stream.read_to_end(&mut answer),
        )
        .await
        .expect("answered within 5s")
        .unwrap();
        String::from_utf8_lossy(&answer).into_owned()
    }

    const MEMBER: &str = "X-API-Key: test-member-key\r\n";

    #[tokio::test]
    async fn a_path_with_two_readings_never_reaches_storage() {
        let (storage, seen) = recording_storage().await;
        let addr = doorway_over_storage(storage, &[(HttpMethod::Post, "/api/v1/x/:a/:b")]).await;
        for path in [
            "/api/v1/x/../commitments",
            "/api/v1/x/%2e%2E/commitments",
            "/api/v1/identity/../commitments",
            "/api/v1/collectives/../commitments",
        ] {
            let answer = raw(addr, "POST", path, "").await;
            assert!(answer.starts_with("HTTP/1.1 400"), "{path}: {answer}");
        }
        assert!(seen.lock().unwrap().is_empty(), "{:?}", seen.lock());
    }

    /// A route's name followed by anything but `/` is another path, not that route.
    #[tokio::test]
    async fn a_name_that_only_begins_like_a_route_is_not_that_route() {
        let (storage, seen) = recording_storage().await;
        let addr = doorway_over_storage(storage, &[]).await;
        for path in [
            format!("/api/v1/elohim@{storage}/api/v1/commitments"),
            format!("/api/v1/elohim@{storage}/health"),
            "/api/v1/elohimx/health".to_string(),
            "/api/v1/collectivesx/content/a/canonical-head".to_string(),
            "/api/v1/collectivesx/content".to_string(),
            "/api/v1/identityx/heal".to_string(),
        ] {
            for header in ["", MEMBER] {
                for method in ["GET", "POST"] {
                    let answer = raw(addr, method, &path, header).await;
                    assert!(
                        !answer.starts_with("HTTP/1.1 2"),
                        "{method} {path}: {answer}"
                    );
                }
            }
        }
        assert!(seen.lock().unwrap().is_empty(), "{:?}", seen.lock());
        // The routes themselves still answer.
        for path in ["/api/v1/collectives", "/api/v1/identity/me"] {
            let answer = raw(addr, "GET", path, "").await;
            assert!(answer.starts_with("HTTP/1.1 200"), "{path}: {answer}");
        }
    }

    #[tokio::test]
    async fn only_the_named_health_paths_reach_the_agent_without_sign_in() {
        let (agent, seen) = recording_storage().await;
        let addr = doorway_over_storage(agent, &[]).await;
        for path in ["/api/v1/elohim/health", "/api/v1/elohim/invoke/health"] {
            let answer = raw(addr, "GET", path, "").await;
            assert!(answer.starts_with("HTTP/1.1 200"), "{path}: {answer}");
        }
        assert_eq!(seen.lock().unwrap().len(), 2);
        for path in ["/api/v1/elohim/invoke", "/api/v1/elohim/other/health"] {
            let answer = raw(addr, "POST", path, "").await;
            assert!(answer.starts_with("HTTP/1.1 401"), "{path}: {answer}");
        }
        assert_eq!(seen.lock().unwrap().len(), 2);
        let answer = raw(addr, "POST", "/api/v1/elohim/invoke", MEMBER).await;
        assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    }

    #[tokio::test]
    async fn a_redirect_from_the_agent_is_not_followed() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let (storage, seen) = recording_storage().await;
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let agent = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let _ = stream.read(&mut [0u8; 2048]).await;
                let answer = format!(
                    "HTTP/1.1 302 Found\r\nLocation: http://{storage}/moved\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                let _ = stream.write_all(answer.as_bytes()).await;
            }
        });
        let addr = doorway_with_agent(storage, format!("http://{agent}"), &[]).await;
        let answer = raw(addr, "GET", "/api/v1/elohim/health", "").await;
        assert!(answer.starts_with("HTTP/1.1 302"), "{answer}");
        assert!(seen.lock().unwrap().is_empty(), "{:?}", seen.lock());
    }

    #[test]
    fn an_observation_id_is_id_shaped() {
        assert!(is_observation_id("0b9d1c0e-6a55-4f0e-9c1e-2f1f0a7f3c11"));
        assert!(is_observation_id("run_12"));
        for bad in ["", "a/b", "../x", "a?b", "a#b", "a b", &"x".repeat(65)] {
            assert!(!is_observation_id(bad), "{bad:?}");
        }
    }

    // ── /auth/register node/device arm, through the real dispatch ──────────

    async fn register_through(
        addr: SocketAddr,
        body: serde_json::Value,
    ) -> (u16, serde_json::Value) {
        let response = tokio::time::timeout(
            std::time::Duration::from_secs(10),
            reqwest::Client::new()
                .post(format!("http://{addr}/auth/register"))
                .json(&body)
                .send(),
        )
        .await
        .expect("register answered within 10s")
        .expect("register transport");
        let status = response.status().as_u16();
        let value = response
            .json::<serde_json::Value>()
            .await
            .unwrap_or(serde_json::Value::Null);
        (status, value)
    }

    async fn doorway_over_registry(registry: crate::conductor::ConductorRegistry) -> SocketAddr {
        let mut args = Args::parse_from(["doorway", "--listen", "127.0.0.1:0"]);
        // dev mode with no Mongo: the registration's simplified flow answers
        // after the agency-phase arm has decided, so the arm is what is tested.
        args.dev_mode = true;
        args.jwt_secret = Some("test-secret-that-is-at-least-32-characters-long".to_string());
        let mut state = AppState::new(args);
        state.conductor_registry = Some(Arc::new(registry));
        spawn_test_doorway(Arc::new(state)).await
    }

    fn device_registration(identifier: &str, agent_pub_key: &str) -> serde_json::Value {
        serde_json::json!({
            "identifier": identifier,
            "password": "a-long-enough-password-1",
            "agencyPhase": "device",
            "agentPubKey": agent_pub_key,
        })
    }

    #[tokio::test]
    async fn node_device_registration_answers_201_403_or_503_through_dispatch() {
        use crate::conductor::provision_intent::ProvisionIntent;
        use crate::conductor::{ConductorInfo, ConductorRegistry};

        // 201: records intact, nobody hosted under the identifier, a key nobody
        // holds. The account answers to the caller's own key.
        let addr = doorway_over_registry(ConductorRegistry::new(None).await).await;
        let (status, body) = register_through(
            addr,
            device_registration("pod@example.com", "uhCAkpeerownkey"),
        )
        .await;
        assert_eq!(status, 201, "{body}");
        assert_eq!(body["agentPubKey"], "uhCAkpeerownkey", "{body}");

        // 403: this doorway holds a live hosted record for the identifier.
        let registry = ConductorRegistry::new(None).await;
        assert!(registry
            .intents()
            .insert_new(&ProvisionIntent::intended(
                "hosted@example.com",
                "conductor-0",
                "elohim-conductor-0-hosted",
            ))
            .await
            .unwrap());
        registry
            .register_agent(
                "uhCAkhostedvictim",
                "conductor-0",
                "elohim-conductor-0-victim",
            )
            .await
            .unwrap();
        let addr = doorway_over_registry(registry).await;
        let (status, body) = register_through(
            addr,
            device_registration("hosted@example.com", "uhCAkpeer2"),
        )
        .await;
        assert_eq!(status, 403, "{body}");
        assert_eq!(body["code"], "IDENTITY_RECOVERY_REFUSED", "{body}");

        // 403: a fresh identifier naming someone else's hosted agent key.
        let (status, body) = register_through(
            addr,
            device_registration("fresh@example.com", "uhCAkhostedvictim"),
        )
        .await;
        assert_eq!(status, 403, "{body}");
        assert_eq!(body["code"], "AGENT_KEY_ALREADY_BOUND", "{body}");

        // 503: the store gate is on, the records were empty at boot and a
        // conductor has not answered what it hosts — "no record" is not
        // "nobody".
        let unanswered = || async {
            let registry = ConductorRegistry::new(None).await;
            registry.register_conductor(ConductorInfo {
                conductor_id: "conductor-0".to_string(),
                conductor_url: "ws://c0:4445".to_string(),
                admin_url: "ws://c0:4444".to_string(),
                capacity_used: 0,
                capacity_max: 10,
            });
            registry.track_store_loss(Some(0));
            registry
        };
        let addr = doorway_over_registry(unanswered().await.with_store_gate(true)).await;
        let (status, body) =
            register_through(addr, device_registration("later@example.com", "uhCAkpeer3")).await;
        assert_eq!(status, 503, "{body}");
        assert_eq!(body["code"], "PROVISIONING_NOT_READY", "{body}");

        // 201: the same unanswered verdict with the store gate off (the
        // default) refuses nobody — the registration that works today still
        // works.
        let addr = doorway_over_registry(unanswered().await).await;
        let (status, body) =
            register_through(addr, device_registration("later@example.com", "uhCAkpeer3")).await;
        assert_eq!(status, 201, "{body}");
        assert_eq!(body["agentPubKey"], "uhCAkpeer3", "{body}");
    }

    // ── Story 2.2: public-name standing through a real listener ────────────

    fn state_with_public_names(
        extra_args: &[&str],
        documents: Vec<crate::services::name_routing::standing::PublicNameDocument>,
    ) -> Arc<AppState> {
        let mut argv = vec![
            "doorway",
            "--listen",
            "127.0.0.1:0",
            "--doorway-id",
            "self-doorway",
            "--doorway-url",
            "http://self.test",
        ];
        argv.extend_from_slice(extra_args);
        let state = AppState::new(Args::parse_from(argv));
        state.epr_router.replace_all(vec![root_projection()]);
        state.public_names.install(
            crate::services::name_routing::standing::PublicNameMembership::from_documents(
                documents,
            ),
        );
        Arc::new(state)
    }

    fn name_doc(
        name: &str,
        members: &[(&str, &str)],
    ) -> crate::services::name_routing::standing::PublicNameDocument {
        crate::services::name_routing::standing::PublicNameDocument {
            name: name.to_string(),
            members: members
                .iter()
                .map(
                    |(owner, origin)| crate::services::name_routing::standing::PublicNameMember {
                        owner: owner.to_string(),
                        origin: origin.to_string(),
                    },
                )
                .collect(),
        }
    }

    const SERVED_BY: &str = crate::services::name_routing::SERVED_BY_HEADER;

    #[tokio::test]
    async fn name_routing_without_a_membership_dir_nothing_changes() {
        let addr = spawn_test_doorway(state_with_root_projection()).await;
        let response = get_as_host(addr, "/api/v1/federation/coherence", "elohim.local").await;
        assert_eq!(response.status(), StatusCode::OK);
        assert!(response.headers().get(SERVED_BY).is_none());
        let root = get_as_host(addr, "/", "elohim.local").await;
        assert_ne!(root.status(), StatusCode::MISDIRECTED_REQUEST);
        assert!(root.headers().get(SERVED_BY).is_none());
    }

    #[tokio::test]
    async fn name_routing_the_doorways_own_origin_is_not_a_public_name() {
        let state = state_with_public_names(
            &[],
            vec![name_doc("elohim.local", &[("other", "http://other.test")])],
        );
        let addr = spawn_test_doorway(state).await;
        let own = addr.to_string();
        let response = get_as_host(addr, "/", &own).await;
        assert_ne!(response.status(), StatusCode::MISDIRECTED_REQUEST);
        assert!(response.headers().get(SERVED_BY).is_none());
    }

    #[tokio::test]
    async fn name_routing_a_name_this_doorway_does_not_stand_for_is_421_naming_members() {
        let state = state_with_public_names(
            &[],
            vec![name_doc(
                "elohim.local",
                &[("alpha", "http://alpha.test"), ("apex", "http://apex.test")],
            )],
        );
        let addr = spawn_test_doorway(state).await;
        let response = get_as_host(addr, "/", "elohim.local").await;
        assert_eq!(response.status(), StatusCode::MISDIRECTED_REQUEST);
        assert_eq!(response.headers()[SERVED_BY], "self-doorway");
        let body: serde_json::Value = response.json().await.expect("421 body is JSON");
        assert_eq!(body["name"], "elohim.local");
        assert_eq!(
            body["members"],
            serde_json::json!([
                {"owner": "alpha", "origin": "http://alpha.test"},
                {"owner": "apex", "origin": "http://apex.test"}
            ])
        );
        // Operational surfaces answer whatever Host the caller used.
        let coherence = get_as_host(addr, "/api/v1/federation/coherence", "elohim.local").await;
        assert_eq!(coherence.status(), StatusCode::OK);
        assert_eq!(coherence.headers()[SERVED_BY], "self-doorway");
    }

    #[tokio::test]
    async fn name_routing_the_holder_answers_its_name_and_names_itself() {
        let state = state_with_public_names(
            &[],
            vec![name_doc(
                "elohim.local",
                &[("self", "http://self.test/"), ("apex", "http://apex.test")],
            )],
        );
        let addr = spawn_test_doorway(state).await;
        let response = get_as_host(addr, "/api/v1/federation/coherence", "Elohim.Local:8889").await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[SERVED_BY], "self-doorway");
        let root = get_as_host(addr, "/", "elohim.local").await;
        assert_ne!(root.status(), StatusCode::MISDIRECTED_REQUEST);
        assert_eq!(root.headers()[SERVED_BY], "self-doorway");
    }

    #[tokio::test]
    async fn name_routing_a_withdrawn_candidate_serves_when_the_holder_is_unreachable() {
        // The holder's origin refuses connections, so the one hop fails and
        // this doorway answers itself instead of refusing its own name.
        let state = state_with_public_names(
            &["--public-names", "elohim.local"],
            vec![name_doc("elohim.local", &[("apex", "http://127.0.0.1:1")])],
        );
        let addr = spawn_test_doorway(state).await;
        let response = get_as_host(addr, "/", "elohim.local").await;
        assert_ne!(response.status(), StatusCode::MISDIRECTED_REQUEST);
        assert_eq!(response.headers()[SERVED_BY], "self-doorway");
    }

    /// An upgrade on `/` is not counted against the request limit, so it must
    /// end at the socket handler and never at the holder's page.
    #[tokio::test]
    async fn name_routing_a_websocket_upgrade_is_never_relayed_to_the_holder() {
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let holder = MockServer::start().await;
        Mock::given(wiremock::matchers::method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_string("the holder's page"))
            .mount(&holder)
            .await;
        let state = state_with_public_names(
            &["--public-names", "elohim.local"],
            vec![name_doc("elohim.local", &[("apex", &holder.uri())])],
        );
        let addr = spawn_test_doorway(state).await;
        let page = get_as_host(addr, "/", "elohim.local").await;
        assert_eq!(page.text().await.unwrap(), "the holder's page");
        let asked = holder.received_requests().await.unwrap().len();

        let _ = reqwest::Client::new()
            .get(format!("http://{addr}/"))
            .header("host", "elohim.local")
            .header("connection", "Upgrade")
            .header("upgrade", "websocket")
            .header("sec-websocket-version", "13")
            .header("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ==")
            .timeout(std::time::Duration::from_secs(5))
            .send()
            .await
            .expect("the socket handler answers");
        assert_eq!(holder.received_requests().await.unwrap().len(), asked);
    }

    #[tokio::test]
    async fn malformed_present_host_returns_400_before_wildcard_relay() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let wildcard = MockServer::start().await;
        Mock::given(wiremock::matchers::method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_string("public-A"))
            .mount(&wildcard)
            .await;
        let state = state_with_root_projection();
        let mut scoped = root_projection();
        scoped.hostnames = vec!["candidate.example".into()];
        state.epr_router.replace_all(vec![scoped]);
        state.name_routes.replace_all(
            vec![crate::services::name_routing::HolderContract::any_host(
                "wildcard",
                &wildcard.uri(),
                "/",
            )],
            std::collections::HashMap::new(),
        );
        let addr = spawn_test_doorway(state).await;

        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream
            .write_all(b"GET / HTTP/1.1\r\nHost: \xff\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        let mut response = Vec::new();
        stream.read_to_end(&mut response).await.unwrap();

        assert!(
            response.starts_with(b"HTTP/1.1 400"),
            "malformed Host must fail closed: {}",
            String::from_utf8_lossy(&response)
        );
        assert!(
            wildcard.received_requests().await.unwrap().is_empty(),
            "the wildcard holder must not receive malformed-host traffic"
        );
    }

    #[tokio::test]
    async fn unknown_host_in_a_closed_namespace_never_reaches_generic_ssr_or_wildcard_relay() {
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let wildcard = MockServer::start().await;
        Mock::given(wiremock::matchers::method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_string("wrong-public-root"))
            .mount(&wildcard)
            .await;
        let state = state_with_root_projection();
        let mut scoped = root_projection();
        scoped.hostnames = vec!["candidate.example".into()];
        state.epr_router.replace_all(vec![scoped]);
        state.name_routes.replace_all(
            vec![crate::services::name_routing::HolderContract::any_host(
                "wildcard",
                &wildcard.uri(),
                "/",
            )],
            std::collections::HashMap::new(),
        );
        let addr = spawn_test_doorway(state).await;

        let staged_asset = "/main.candidate-b-secret.js";
        let response = get_as_host(addr, staged_asset, "unrelated.example").await;
        assert_eq!(response.status(), reqwest::StatusCode::NOT_FOUND);
        let body = response.text().await.unwrap();
        assert!(
            !body.contains(staged_asset),
            "closed-name refusal must not reflect staged asset identity: {body}"
        );
        assert!(
            wildcard.received_requests().await.unwrap().is_empty(),
            "closed hostname namespaces never widen to a wildcard holder"
        );
    }

    #[tokio::test]
    async fn known_remote_host_in_a_closed_namespace_still_relays_exactly_once() {
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let remote = MockServer::start().await;
        Mock::given(wiremock::matchers::method("GET"))
            .and(wiremock::matchers::header("host", "remote.example"))
            .and(wiremock::matchers::header(
                crate::services::name_routing::FEDERATION_HOP_HEADER,
                "1",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_string("remote-root"))
            .expect(1)
            .mount(&remote)
            .await;
        let state = state_with_root_projection();
        let mut scoped = root_projection();
        scoped.hostnames = vec!["candidate.example".into()];
        state.epr_router.replace_all(vec![scoped]);
        state.name_routes.replace_all(
            vec![crate::services::name_routing::HolderContract {
                host: Some("remote.example".into()),
                ..crate::services::name_routing::HolderContract::any_host(
                    "remote",
                    &remote.uri(),
                    "/",
                )
            }],
            std::collections::HashMap::new(),
        );
        let addr = spawn_test_doorway(state).await;

        let response = get_as_host(addr, "/", "remote.example").await;
        assert_eq!(response.status(), reqwest::StatusCode::OK);
        assert_eq!(response.text().await.unwrap(), "remote-root");
        remote.verify().await;
    }

    #[tokio::test]
    async fn named_http_request_resolves_an_any_host_exact_commitment_contract() {
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let holder = MockServer::start().await;
        Mock::given(wiremock::matchers::method("GET"))
            .and(wiremock::matchers::path("/api/v1/commitments/contract_123"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "id": "contract_123",
                "action": "project-epr",
                "inScopeOf": ["doorway:alpha|epr:garden-epr"]
            })))
            .expect(1)
            .mount(&holder)
            .await;
        let state = state_with_root_projection();
        state.name_routes.replace_all(
            vec![crate::services::name_routing::HolderContract::any_host(
                "alpha",
                &holder.uri(),
                "/",
            )
            .with_projection(Some("contract_123".into()), Some("garden-epr".into()))],
            std::collections::HashMap::new(),
        );
        let addr = spawn_test_doorway(state).await;

        let response =
            get_as_host(addr, "/api/v1/commitments/contract_123", "localhost:8889").await;
        assert_eq!(response.status(), reqwest::StatusCode::OK);
        let body: serde_json::Value = response.json().await.unwrap();
        assert_eq!(body["id"], "contract_123");
        holder.verify().await;
    }

    #[tokio::test]
    async fn exact_advertised_holder_precedes_a_stale_local_commitment_200() {
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let local = MockServer::start().await;
        Mock::given(wiremock::matchers::method("GET"))
            .and(wiremock::matchers::path("/api/v1/commitments/contract_123"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "id": "contract_123",
                "action": "project-epr",
                "inScopeOf": ["doorway:stale", "epr:stale-epr"]
            })))
            .expect(0)
            .mount(&local)
            .await;
        let holder = MockServer::start().await;
        Mock::given(wiremock::matchers::method("GET"))
            .and(wiremock::matchers::path("/api/v1/commitments/contract_123"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "id": "contract_123",
                "action": "project-epr",
                "inScopeOf": ["doorway:alpha|epr:garden-epr"]
            })))
            .expect(1)
            .mount(&holder)
            .await;

        let mut args = Args::parse_from(["doorway", "--listen", "127.0.0.1:0"]);
        args.storage_url = Some(local.uri());
        let state = Arc::new(AppState::new(args));
        state.name_routes.replace_all(
            vec![crate::services::name_routing::HolderContract::any_host(
                "alpha",
                &holder.uri(),
                "/",
            )
            .with_projection(Some("contract_123".into()), Some("garden-epr".into()))],
            std::collections::HashMap::new(),
        );
        let addr = spawn_test_doorway(state).await;

        let response =
            get_as_host(addr, "/api/v1/commitments/contract_123", "localhost:8889").await;
        assert_eq!(response.status(), reqwest::StatusCode::OK);
        assert_eq!(
            response
                .headers()
                .get(crate::services::name_routing::NAME_ROUTE_HEADER)
                .and_then(|value| value.to_str().ok()),
            Some("relay:alpha")
        );
        let body: serde_json::Value = response.json().await.unwrap();
        assert_eq!(body["inScopeOf"][0], "doorway:alpha|epr:garden-epr");
        local.verify().await;
        holder.verify().await;
    }

    /// The incident scenario itself: `/status` must reach `routes::status_page`
    /// (identifiable by its Askama template title), never the root projection.
    #[tokio::test]
    async fn status_is_not_shadowed_by_root_projection() {
        let addr = spawn_test_doorway(state_with_root_projection()).await;
        let resp = get(addr, "/status").await;
        assert_eq!(resp.status(), reqwest::StatusCode::OK);
        let body = resp.text().await.expect("response body");
        assert!(
            body.contains("Doorway Status"),
            "GET /status must serve routes::status_page's Askama template, not the \
             root EPR projection's SPA bundle — got: {body:.200}"
        );
    }

    /// Parametrised over the whole `is_service_path` family named in the
    /// `/auth/portal` shadow-guard comments scattered through this file —
    /// each one already has an `is_service_path` unit assertion; this proves
    /// the SAME guarantee survives an actual `handle_request` dispatch with a
    /// live root mount in the router, not just the predicate in isolation.
    /// Every path here must answer with something other than a bare 200
    /// `text/html` SPA shell (content-type is the only signal every one of
    /// these routes — health/JSON/proxy/404 alike — shares in its negation).
    #[tokio::test]
    async fn service_paths_are_never_answered_by_the_spa_shell() {
        let addr = spawn_test_doorway(state_with_root_projection()).await;
        for path in [
            "/status",
            "/status.json",
            "/health",
            "/healthz",
            "/ready",
            "/readyz",
            "/version",
            "/metrics",
            "/p2p/status",
            "/p2p",
            "/db/schema",
            "/api/v1/federation/doorways",
            "/auth/login",
            // NOT "/threshold": that arm proxies to `state.args.threshold_url`
            // (a real external Angular dev server in some environments), so its
            // response is legitimately `text/html` SPA-shaped content on its
            // own account — the body-heuristic below would false-positive on
            // it. Its own-arm-reachability is covered by `is_service_path`'s
            // dedicated prefix coverage instead.
            "/epr-head/does-not-exist",
            "/.well-known/did.json",
        ] {
            let resp = get(addr, path).await;
            let content_type = resp
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_string();
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            let looks_like_spa_shell = content_type.starts_with("text/html")
                && (body.contains("<app-root") || body.contains("id=\"app\""));
            assert!(
                !looks_like_spa_shell,
                "{path} must reach its own service handler, not the root EPR \
                 projection's SPA shell (status={status}, content-type={content_type})"
            );
        }
    }

    /// `PUT /epr-head/{id}` is never carried to storage: the doorway reads
    /// heads, it does not write them. A GET still reaches storage, so the
    /// mock proves the arm (not a dead storage) is what kept the PUT out.
    #[tokio::test]
    async fn epr_head_put_is_not_proxied() {
        use std::sync::Mutex;
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let storage = listener.local_addr().unwrap();
        let seen: Arc<Mutex<Vec<(Method, String)>>> = Arc::default();
        let seen_by_storage = Arc::clone(&seen);
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let seen = Arc::clone(&seen_by_storage);
                tokio::spawn(async move {
                    let service = service_fn(move |req: Request<Incoming>| {
                        seen.lock()
                            .unwrap()
                            .push((req.method().clone(), req.uri().path().to_string()));
                        async {
                            Ok::<_, std::convert::Infallible>(
                                Response::builder()
                                    .status(StatusCode::OK)
                                    .header("Content-Type", "application/json")
                                    .body(Full::new(Bytes::from("{}")))
                                    .unwrap(),
                            )
                        }
                    });
                    let _ = http1::Builder::new()
                        .serve_connection(TokioIo::new(stream), service)
                        .await;
                });
            }
        });
        let mut args = Args::parse_from(["doorway", "--listen", "127.0.0.1:0"]);
        args.storage_url = Some(format!("http://{storage}"));
        let addr = spawn_test_doorway(Arc::new(AppState::new(args))).await;

        let put = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            reqwest::Client::new()
                .put(format!("http://{addr}/epr-head/some-concept"))
                .header("content-type", "application/json")
                .body(r#"{"id":"x","content":"c","lamad":{"title":"t","contentType":"concept"}}"#)
                .send(),
        )
        .await
        .expect("PUT answered within 5s")
        .expect("PUT transport");
        assert!(
            !put.status().is_success(),
            "a PUT of a head must not succeed through the doorway: {}",
            put.status()
        );
        let get = get(addr, "/epr-head/some-concept").await;
        assert_eq!(get.status(), reqwest::StatusCode::OK);

        let seen = seen.lock().unwrap().clone();
        assert!(
            !seen.iter().any(|(m, _)| *m == Method::PUT),
            "storage must never see the PUT: {seen:?}"
        );
        assert!(
            seen.iter()
                .any(|(m, p)| *m == Method::GET && p == "/epr-head/some-concept"),
            "the GET still reaches storage: {seen:?}"
        );
    }

    // ── HEAD is served exactly as GET (MethodClass) ─────────────────────────

    /// One request of `method` through a real listener: status, headers, and
    /// the body bytes as received.
    async fn send_method(
        addr: SocketAddr,
        method: reqwest::Method,
        path: &str,
    ) -> (reqwest::StatusCode, reqwest::header::HeaderMap, Bytes) {
        let response = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            reqwest::Client::new()
                .request(method.clone(), format!("http://{addr}{path}"))
                .send(),
        )
        .await
        .unwrap_or_else(|_| panic!("{method} {path} did not answer within 5s"))
        .unwrap_or_else(|e| panic!("{method} {path} transport error: {e}"));
        let status = response.status();
        let headers = response.headers().clone();
        let body = response.bytes().await.expect("response body");
        (status, headers, body)
    }

    /// A doorway in front of a storage that answers GET ONLY, holding the
    /// landing projection at "/", a registry StorageProxy read route and the
    /// manifest blob proxy. Storage answering GET only means a HEAD that
    /// reached storage as a HEAD would 404 there — so HEAD/GET parity below
    /// also proves a HEAD is forwarded as the GET it stands for.
    async fn doorway_over_get_only_storage() -> (SocketAddr, wiremock::MockServer, String) {
        use doorway_client::{BlobProxyConfig, DoorwayRoutes, Route};
        use wiremock::matchers::{method, path, path_regex};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let blob_bytes: &[u8] = b"head-parity blob bytes";
        let blob_cid = elohim_address::compute_bytes_cid(blob_bytes).to_string();
        let storage = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path(format!("/blob/{blob_cid}")))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("content-type", "application/octet-stream")
                    .insert_header(crate::routes::CONTENT_ADDRESS_HEADER, blob_cid.as_str())
                    .set_body_bytes(blob_bytes),
            )
            .mount(&storage)
            .await;
        Mock::given(method("GET"))
            .and(path("/db/humans"))
            .respond_with(
                // `set_body_raw`, not `set_body_string`: the latter stamps
                // `text/plain` over any content-type set beside it.
                ResponseTemplate::new(200).set_body_raw(r#"{"humans":[]}"#, "application/json"),
            )
            .mount(&storage)
            .await;
        Mock::given(method("GET"))
            .and(path_regex("^/apps/"))
            .respond_with(ResponseTemplate::new(200).set_body_raw(
                "<html><body><app-root></app-root></body></html>",
                "text/html",
            ))
            .mount(&storage)
            .await;

        let mut args = Args::parse_from(["doorway", "--listen", "127.0.0.1:0"]);
        args.storage_url = Some(storage.uri());
        let state = AppState::new(args);
        state.epr_router.replace_all(vec![root_projection()]);
        let manifest = DoorwayRoutes {
            routes: vec![Route::get("/db/humans").handler("list_humans").build()],
            blob_proxy: Some(BlobProxyConfig {
                base_path: "/blob".to_string(),
                ..Default::default()
            }),
            ..Default::default()
        };
        state
            .route_registry
            .install_steward_routes(&storage.uri(), &manifest)
            .await;
        let addr = spawn_test_doorway(Arc::new(state)).await;
        (addr, storage, format!("/blob/{blob_cid}"))
    }

    /// THE REGRESSION (alpha, 2026-11): `HEAD /` and `HEAD /lamad/` answered
    /// 404 application/json while `GET` answered 200 — the EPR router fired
    /// for GET only, so every HEAD probe read the landing as missing. For
    /// every read route family this doorway serves, a HEAD must answer with
    /// the GET's status and headers and an empty body.
    #[tokio::test]
    async fn head_answers_with_the_get_status_and_headers_on_every_read_route_family() {
        let (addr, storage, blob_path) = doorway_over_get_only_storage().await;
        for (family, path, must_serve) in [
            ("EPR-router root projection", "/", true),
            ("EPR-router SPA deep link under the root", "/lamad/", true),
            ("registry StorageProxy read route", "/db/humans", true),
            ("manifest blob read", blob_path.as_str(), true),
            // Status depends on what this bare fixture can reach (no
            // conductor), so only parity is pinned — the point is that a
            // HEAD gets the SAME answer, whatever it is.
            ("health", "/health", false),
            ("version", "/version", true),
        ] {
            let (get_status, get_headers, get_body) =
                send_method(addr, reqwest::Method::GET, path).await;
            let (head_status, head_headers, head_body) =
                send_method(addr, reqwest::Method::HEAD, path).await;
            if must_serve {
                assert_eq!(
                    get_status,
                    reqwest::StatusCode::OK,
                    "{family}: the GET {path} itself must serve, or parity proves nothing \
                     — got {get_status}: {get_body:?}"
                );
            }
            assert_eq!(
                head_status, get_status,
                "{family}: HEAD {path} must answer with GET's status"
            );
            assert_eq!(
                head_headers.get("content-type"),
                get_headers.get("content-type"),
                "{family}: HEAD {path} must carry GET's content-type"
            );
            assert_eq!(
                head_headers.get(crate::routes::CONTENT_ADDRESS_HEADER),
                get_headers.get(crate::routes::CONTENT_ADDRESS_HEADER),
                "{family}: HEAD {path} must carry GET's X-Content-Address"
            );
            assert!(
                head_body.is_empty(),
                "{family}: HEAD {path} carries no content: {head_body:?}"
            );
        }
        let received = storage.received_requests().await.expect("recording on");
        assert!(
            received.iter().all(|r| r.method.as_str() == "GET"),
            "every HEAD reaches storage as the GET it stands for: {:?}",
            received
                .iter()
                .map(|r| format!("{} {}", r.method, r.url.path()))
                .collect::<Vec<_>>()
        );
        assert!(
            received.iter().any(|r| r.url.path() == blob_path.as_str()),
            "the blob read must reach storage (not only a pantry hit)"
        );
    }

    /// The focused alpha defect: the landing projection at "/" answers a HEAD
    /// with 200, not the registry's 404 application/json.
    #[tokio::test]
    async fn head_of_the_root_projection_answers_200_not_the_registry_404() {
        let (addr, _storage, _) = doorway_over_get_only_storage().await;
        let (status, headers, body) = send_method(addr, reqwest::Method::HEAD, "/").await;
        assert_eq!(
            status,
            reqwest::StatusCode::OK,
            "HEAD / must serve the landing"
        );
        let content_type = headers
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default();
        assert!(
            content_type.starts_with("text/html"),
            "HEAD / describes the landing shell, not a JSON 404: {content_type}"
        );
        assert!(body.is_empty(), "HEAD / carries no content: {body:?}");
    }

    /// A bare `AppState` at the default declared stage — deliberately NO root
    /// EPR projection, so an unmatched path 404s cleanly instead of engaging
    /// the SSR/converging-shell machinery (which has its own, unrelated,
    /// fixed-window 503 when no warm shell has materialized — using this
    /// state class keeps the shed-fixture test unambiguous about which
    /// mechanism produced a given 503).
    fn plain_state() -> Arc<AppState> {
        let args = Args::parse_from(["doorway", "--listen", "127.0.0.1:0"]);
        Arc::new(AppState::new(args))
    }

    /// `plain_state` at the household's own declared stage.
    fn simulacra_plain_state() -> Arc<AppState> {
        let args = Args::parse_from(["doorway", "--listen", "127.0.0.1:0"]);
        let mut state = AppState::new(args);
        state.network_stage = seam_contracts::freshness::NetworkStage::Simulacra;
        Arc::new(state)
    }

    /// WIRE-LEVEL proof for `PUT /admin/dev/shed` (story 3.1): the gate closed
    /// at the crate's default (`Bootstrap`) declared stage even though the
    /// caller over this real TCP connection IS loopback — proving the STAGE
    /// half of `admin_dev::fixture_surface_gate` through the actual HTTP
    /// dispatch, not just the pure predicate in isolation. Then, at the
    /// household's own declared `Simulacra` stage, setting the window makes an
    /// UNRELATED ordinary request actually shed 503 with a real `Retry-After`
    /// — end to end proof that the fixture reaches the same
    /// `catching_up::shed_response` builder every genuine shed predicate uses
    /// — and clearing it resumes normal (non-503) serving with no further
    /// call needed once the window elapses.
    #[tokio::test]
    async fn shed_fixture_wire_level_gate_and_a_real_request_is_shed() {
        // (a) Closed at the default declared stage.
        let closed_addr = spawn_test_doorway(plain_state()).await;
        let refused = put_json(
            closed_addr,
            "/admin/dev/shed",
            serde_json::json!({ "retryAfterSecs": 5 }),
        )
        .await;
        assert_eq!(
            refused.status(),
            reqwest::StatusCode::FORBIDDEN,
            "the default (non-Simulacra) declared stage must refuse the fixture even for a \
             loopback caller"
        );

        // (b) Open at the household's own declared stage.
        let open_addr = spawn_test_doorway(simulacra_plain_state()).await;
        let set = put_json(
            open_addr,
            "/admin/dev/shed",
            serde_json::json!({ "retryAfterSecs": 5 }),
        )
        .await;
        assert_eq!(set.status(), reqwest::StatusCode::OK);

        // An UNRELATED ordinary path, not the fixture route itself, is now
        // genuinely shed.
        let shed = get(open_addr, "/some-unrelated-path").await;
        assert_eq!(shed.status(), reqwest::StatusCode::SERVICE_UNAVAILABLE);
        let retry_after: u64 = shed
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .expect("a genuine shed must carry Retry-After")
            .to_str()
            .unwrap()
            .parse()
            .expect("Retry-After must be a plain integer, matching every real shed");
        assert!(
            (1..=5).contains(&retry_after),
            "Retry-After must be <= the requested window and > 0, got {retry_after}"
        );

        // Clearing it resumes normal serving — the same path is no longer shed.
        let cleared = put_json(
            open_addr,
            "/admin/dev/shed",
            serde_json::json!({ "retryAfterSecs": 0 }),
        )
        .await;
        assert_eq!(cleared.status(), reqwest::StatusCode::OK);
        let resumed = get(open_addr, "/some-unrelated-path").await;
        assert_eq!(
            resumed.status(),
            reqwest::StatusCode::NOT_FOUND,
            "clearing the fixture must resume normal serving immediately — on this bare \
             AppState an unmatched path's honest answer is 404, not a lingering 503"
        );

        // `/health` must never be shed, even while the fixture is active.
        let set_again = put_json(
            open_addr,
            "/admin/dev/shed",
            serde_json::json!({ "retryAfterSecs": 5 }),
        )
        .await;
        assert_eq!(set_again.status(), reqwest::StatusCode::OK);
        let health = get(open_addr, "/health").await;
        assert_ne!(
            health.status(),
            reqwest::StatusCode::SERVICE_UNAVAILABLE,
            "/health must stay answerable while the fixture is active"
        );
    }

    /// Wire-level PATH VARIANTS, PINNED (red-team item 6): a trailing slash,
    /// a case change, and a percent-encoded spelling of `/admin/dev/shed`
    /// must NOT reach `handle_set_shed` — Rust's `match` on the exact string
    /// `"/admin/dev/shed"` is case- and slash-sensitive by construction, so
    /// these fall through to the ordinary dispatch tail. On this bare
    /// `plain_state()` (no registry, no root projection) that tail's honest
    /// answer is 404 — never the fixture's 200/403 FIXTURE_ONLY shape, and
    /// never a genuine shed either (proving a lookalike path was never
    /// silently treated as the real route).
    #[tokio::test]
    async fn path_variants_of_the_shed_route_are_not_routed_to_the_handler() {
        let addr = spawn_test_doorway(simulacra_plain_state()).await;
        for variant in [
            "/admin/dev/shed/",
            "/ADMIN/dev/shed",
            "/admin/dev%2Fshed",
            "/admin/dev/shed%2F",
        ] {
            let resp = put_json(addr, variant, serde_json::json!({ "retryAfterSecs": 5 })).await;
            assert_eq!(
                resp.status(),
                reqwest::StatusCode::NOT_FOUND,
                "{variant} must not be routed to handle_set_shed (got {})",
                resp.status()
            );
        }
        // None of the lookalikes may have set a standing window either.
        let probe = get(addr, "/some-unrelated-path").await;
        assert_ne!(
            probe.status(),
            reqwest::StatusCode::SERVICE_UNAVAILABLE,
            "a lookalike path must never have armed the fixture"
        );
    }

    /// The global admission-shed counter (`doorway_admission_shed_total`) is
    /// M4's signal for REAL inbound-admission backpressure. The dev-fixture
    /// shed is a different cause entirely (`ShedCause::DevFixture`) and must
    /// never inflate that counter, or a household run would misread a staged
    /// fixture as genuine admission pressure.
    #[tokio::test]
    async fn a_dev_fixture_shed_never_increments_admission_shed_total() {
        let addr = spawn_test_doorway(simulacra_plain_state()).await;
        let before = crate::metrics::admission_shed_total();

        let set = put_json(
            addr,
            "/admin/dev/shed",
            serde_json::json!({ "retryAfterSecs": 5 }),
        )
        .await;
        assert_eq!(set.status(), reqwest::StatusCode::OK);

        let shed = get(addr, "/some-unrelated-path").await;
        assert_eq!(shed.status(), reqwest::StatusCode::SERVICE_UNAVAILABLE);

        let after = crate::metrics::admission_shed_total();
        assert_eq!(
            after, before,
            "a dev-fixture shed must not increment doorway_admission_shed_total"
        );
    }
}
