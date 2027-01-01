//! EPR REST controller — routes under /api/v1/epr.
//!
//! Routes talk to an EprStore trait so P2P federation (Phase 2c) can be added
//! without route changes. Phase 2a ships FederatedEprStore with the libp2p
//! bridge stubbed — all calls fall through to LocalEprStore.
//!
//! Route table:
//!   GET  /api/v1/epr                        → list_epr
//!   GET  /api/v1/epr/:cid                   → get_epr
//!   GET  /api/v1/epr/:cid/envelope          → get_envelope
//!   GET  /api/v1/epr/:cid/payload           → get_payload
//!   GET  /api/v1/epr/:cid/verify            → get_verify
//!   GET  /api/v1/epr/:cid/providers         → get_providers
//!   GET  /api/v1/epr/:cid/nav-context       → get_nav_context
//!   PUT  /api/v1/epr/:cid                   → put_epr
//!
//! Phase 3.5 — Light Up the Graph (T17/T19):
//! FeedbackSignal arrival fan-out is wired in `put_epr`. When a FeedbackSignal
//! EPR arrives, the fan-out (project_signal + back_prop_one_hop + flood_feedback)
//! runs if the EPR is not local-origin. Dependencies (outbound_sink,
//! gossip_publisher, manifest_registry, sealing_keys) are injected via
//! `EprFanOutCtx`; T22 will wire real values from `main.rs`. Until then,
//! call sites pass `None` and the fan-out steps are skipped gracefully.

use std::sync::Arc;

use bytes::Bytes;
use http_body_util::Full;
use hyper::{body::Incoming, Method, Request, Response, StatusCode};

use elohim_facings::folds::epr_content;

use crate::db::{AppContext, DbPool};
use crate::error::StorageError;
use crate::services::back_prop::OutboundSink;
use crate::services::epr_service::FetchedEpr;
use crate::services::epr_store::{default_epr_store, EprStore};
use crate::services::gossip_flood::GossipPublisher;
use crate::services::manifest_registry::ManifestRegistry;
use crate::services::response;
use crate::views::{EprEnvelopeView, EprSignatureView, EprView};

use super::get_conn;

// ---------------------------------------------------------------------------
// T17: Local-origin dedup helper
// ---------------------------------------------------------------------------

/// Returns true if the FeedbackSignal was sent by us (local node) — used to
/// skip back-prop / flood / project fan-out to avoid loops when our own
/// gossip-flood arrives back to us.
///
/// Comparison is a simple string equality on the peer ID. The caller passes
/// the `signed_by` field from the EPR envelope and the local node's peer ID
/// as reported by the swarm.
fn is_local_origin(envelope_signed_by: &str, local_peer_id: &str) -> bool {
    envelope_signed_by == local_peer_id
}

// ---------------------------------------------------------------------------
// T19: FeedbackSignal fan-out context
//
// Carries the optional runtime dependencies for the FeedbackSignal fan-out in
// `put_epr`. Fields are `None` until T22 wires the real values from `main.rs`.
// All fan-out steps that require a `None` field are silently skipped.
// ---------------------------------------------------------------------------

/// Optional runtime context for FeedbackSignal arrival fan-out.
///
/// All fields default to `None`. T22 constructs and injects a fully-wired
/// instance from `main.rs` startup. Call sites that do not need fan-out
/// (tests, non-P2P paths) continue passing `None`.
pub struct EprFanOutCtx {
    /// Manifest registry providing the active standing-policy debit weights.
    pub manifest_registry: Option<Arc<ManifestRegistry>>,
    /// Outbound sink for back-prop one-hop sends (LibP2POutboundSink in production).
    pub outbound_sink: Option<Arc<dyn OutboundSink>>,
    /// Gossip publisher for flood-feedback broadcasts (LibP2PGossipPublisher in production).
    pub gossip_publisher: Option<Arc<dyn GossipPublisher>>,
    /// Sealing PUBLIC keys for `record_predecessor` (stores predecessor under 2-of-2).
    pub sealing_keys: Option<Arc<SealingKeyPair>>,
    /// Unsealing key bundle for `back_prop_one_hop` (both pub+priv keys required to
    /// decrypt predecessor records). Absent in dev/test environments where key files
    /// are not configured.
    ///
    /// TODO(T22-followup): Load from a persistent node-key file or PKCS#11 provider.
    /// For local dev this is populated from ephemeral keys generated at startup.
    pub unsealing_keys: Option<Arc<UnsealingKeyBundle>>,
    /// Local peer ID (base58 multibase) for local-origin dedup.
    pub local_peer_id: Option<String>,
    /// Local agent pubkey (ed25519 raw bytes) passed as evaluator to project_signal.
    pub local_pubkey: Option<Vec<u8>>,
    /// CID of the active standing-policy manifest for standing projector provenance.
    pub standing_policy_cid: Option<String>,
    /// This node's OWN content-cell DNA hash (accountable-correction §1).
    ///
    /// A `feedback-signal` act reference naming a different DNA hash is
    /// REFUSED: carrying and fetching from another space is explicitly not
    /// slice 1. `None` means the node cannot scope a reference, so it admits
    /// nothing — an honest refusal rather than a guess.
    pub local_content_dna_hash: Option<String>,
    /// Graph engine for post-put EprHead projection (graph-native feature).
    ///
    /// When `Some`, a successful `PUT /api/v1/epr` decodes the atom's canonical
    /// bytes as an `EprHead` and calls `GraphProjector::project_head` after the
    /// diesel transaction commits (sequential semantics per spec §6.2). Graph
    /// errors are logged at `warn!` and never bubble to the HTTP response.
    #[cfg(feature = "graph-native")]
    pub graph_engine: Option<std::sync::Arc<crate::graph::engine::GraphEngine>>,
}

/// Private-key bundle for back_prop unsealing.
///
/// Wraps the four key components that `back_prop::UnsealingKeys` borrows.
/// Stored in `Arc<UnsealingKeyBundle>` on the fan-out context so the key
/// material is heap-allocated and reference-counted, never copied by value.
///
/// TODO(T22-followup): in production these should be loaded from a persisted
/// node-key file (or HSM/PKCS#11 slot). Current dev path: ephemeral keys
/// generated from deterministic seeds at startup (safe for dev/test; NOT for
/// production use where predecessor records must survive process restart).
pub struct UnsealingKeyBundle {
    pub mishpat_pk: crate::services::sealed_against_self::MishpatQuorumPubKey,
    pub mishpat_sk: crate::services::sealed_against_self::MishpatQuorumSecretKey,
    pub imagodei_pk: crate::services::sealed_against_self::ImagodeiPubKey,
    pub imagodei_sk: crate::services::sealed_against_self::ImagodeiSecretKey,
}

/// Public-key pair for `record_predecessor` sealing.
///
/// Wraps the two keys that `back_prop::SealingPubKeys` borrows. We own them
/// here so they can be stored in `Arc<SealingKeyPair>` on the fan-out context.
pub struct SealingKeyPair {
    pub mishpat_pk: crate::services::sealed_against_self::MishpatQuorumPubKey,
    pub imagodei_pk: crate::services::sealed_against_self::ImagodeiPubKey,
}

// ---------------------------------------------------------------------------
// Dispatcher — matches existing controller signature convention
// ---------------------------------------------------------------------------

/// Handle `/api/v1/epr*` requests.
///
/// `swarm_tx` is threaded from `HttpServer` so that `PUT /api/v1/epr/:cid`
/// can issue `KadStartProviding` after a successful local put (D.2). When
/// `None` (no P2P swarm configured) Kad advertisement is silently skipped.
///
/// `fan_out_ctx` carries the optional Phase 3.5 dependencies for FeedbackSignal
/// fan-out. Pass `None` until T22 wires the real values from `main.rs`.
pub async fn handle(
    req: Request<Incoming>,
    method: Method,
    resource_path: &str,
    pool: &DbPool,
    ctx: &AppContext,
    swarm_tx: Option<tokio::sync::mpsc::Sender<crate::p2p::P2PCommand>>,
    fan_out_ctx: Option<Arc<EprFanOutCtx>>,
) -> Result<Response<Full<Bytes>>, StorageError> {
    // Normalise: strip leading slash, giving us "", "abc123", "abc123/envelope" …
    let path = resource_path.trim_start_matches('/');

    match (&method, path) {
        // GET /api/v1/epr
        (&Method::GET, "") => list_epr(req, pool, ctx).await,

        // PUT /api/v1/epr/:cid  (content-addressed idempotent put)
        (&Method::PUT, cid) if !cid.is_empty() && !cid.contains('/') => {
            put_epr(req, cid, pool, ctx, swarm_tx, fan_out_ctx).await
        }

        // GET /api/v1/epr/:cid/envelope
        (&Method::GET, p) if p.ends_with("/envelope") && p.split('/').count() == 2 => {
            let cid = p.trim_end_matches("/envelope");
            get_envelope(req, cid, pool, ctx).await
        }

        // GET /api/v1/epr/:cid/payload
        (&Method::GET, p) if p.ends_with("/payload") && p.split('/').count() == 2 => {
            let cid = p.trim_end_matches("/payload");
            get_payload(req, cid, pool, ctx).await
        }

        // GET /api/v1/epr/:cid/verify
        (&Method::GET, p) if p.ends_with("/verify") && p.split('/').count() == 2 => {
            let cid = p.trim_end_matches("/verify");
            get_verify(req, cid, pool, ctx).await
        }

        // GET /api/v1/epr/:cid/providers
        (&Method::GET, p) if p.ends_with("/providers") && p.split('/').count() == 2 => {
            let cid = p.trim_end_matches("/providers");
            get_providers(req, cid, pool, ctx, swarm_tx).await
        }

        // GET /api/v1/epr/:cid/nav-context
        (&Method::GET, p) if p.ends_with("/nav-context") && p.split('/').count() == 2 => {
            let cid = p.trim_end_matches("/nav-context");
            get_nav_context(req, cid, pool, ctx).await
        }

        // GET /api/v1/epr/:cid/raw — EPR-content facing inspector (Category C read-only)
        (&Method::GET, p) if p.ends_with("/raw") && p.split('/').count() == 2 => {
            let cid = p.trim_end_matches("/raw");
            get_epr_raw(req, cid, pool, ctx).await
        }

        // GET /api/v1/epr/:scope/lens-market — plural-Mishpat lens market (S7).
        // NOTE: the `:scope` segment here is the EPR SLUG-ID (e.g. `epr:lamad-spa`,
        // plan A3), NOT a dag-cbor CID like the other epr sub-resources. The market
        // is a read-projection of the A-class `lenses` table keyed on `governs_epr`.
        (&Method::GET, p) if is_lens_market_path(p) => {
            let scope = p.trim_end_matches("/lens-market");
            get_lens_market(scope, pool).await
        }

        // GET /api/v1/epr/:cid  (plain CID — must not contain '/')
        (&Method::GET, cid) if !cid.contains('/') => get_epr(req, cid, pool, ctx).await,

        _ => Ok(response::not_found(&format!(
            "Unknown epr route: {} /api/v1/epr/{}",
            method, path
        ))),
    }
}

// ---------------------------------------------------------------------------
// View builders
// ---------------------------------------------------------------------------

pub(crate) fn to_envelope_view(fetched: &FetchedEpr) -> EprEnvelopeView {
    // Leg-pivot fold lifted into the pure facings crate (DB-free). Map the diesel
    // `EprCouplingRow` onto the crate's DB-free `CouplingRow`, then fold — the same
    // thin-adapter pattern every lens uses (the pure fold cannot take a diesel row).
    // Byte-identical to the prior inline kernel (verbatim arms + same iteration order).
    let coupling = epr_content::fold_coupling_legs(
        &fetched
            .coupling
            .iter()
            .map(|r| epr_content::CouplingRow {
                epr_cid: r.epr_cid.clone(),
                leg: r.leg.clone(),
                target_cid: r.target_cid.clone(),
            })
            .collect::<Vec<_>>(),
    );

    let proof = crate::services::epr_service::unpack_proof(
        &fetched.atom.proof_bytes,
        &fetched.atom.proof_algorithm,
    );
    EprEnvelopeView {
        cid: fetched.atom.cid.clone(),
        kind: fetched.atom.kind.clone(),
        schema_ref: fetched.atom.schema_ref.clone(),
        schema_key: fetched.atom.schema_key.clone(),
        reach: fetched.atom.reach.clone(),
        coupling,
        claims: fetched.claims.iter().map(|c| c.claim_cid.clone()).collect(),
        supersedes: fetched.atom.supersedes.clone(),
        superseded_by: fetched.superseded_by.clone(),
        issued_at: fetched.atom.issued_at.clone(),
        proof: EprSignatureView {
            signer: fetched.atom.signer_cid.clone(),
            envelope: elohim_views::EprSignatureEnvelopeView {
                scheme: proof.scheme,
                key: hex::encode(&proof.key),
                sig: hex::encode(&proof.sig),
            },
        },
    }
}

fn to_epr_view(fetched: &FetchedEpr, include_canonical: bool) -> EprView {
    EprView {
        envelope: to_envelope_view(fetched),
        payload: hex::encode(&fetched.atom.payload_bytes),
        canonical_bytes: if include_canonical {
            Some(hex::encode(&fetched.atom.canonical_bytes))
        } else {
            None
        },
    }
}

// ---------------------------------------------------------------------------
// Reach enforcement (envelope-level, no payload parse)
// ---------------------------------------------------------------------------

/// Returns true when the EPR's reach is visible to the caller.
///
/// Phase 2a: commons + public = anyone. Everything else requires an authenticated
/// caller (non-empty Authorization header). Real identity check is deferred to
/// Phase 2b middleware. 404 (not 403) is returned on denial so that EPR existence
/// cannot be probed by unauthenticated callers.
fn reach_visible_to(reach: &str, req: &Request<Incoming>) -> bool {
    match reach {
        "commons" | "public" => true,
        _ => req
            .headers()
            .get(hyper::header::AUTHORIZATION)
            .and_then(|h| h.to_str().ok())
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false),
    }
}

// ---------------------------------------------------------------------------
// GET /api/v1/epr/:cid
// ---------------------------------------------------------------------------

async fn get_epr(
    req: Request<Incoming>,
    cid: &str,
    pool: &DbPool,
    ctx: &AppContext,
) -> Result<Response<Full<Bytes>>, StorageError> {
    let include_canonical = req
        .uri()
        .query()
        .map(|q| q.contains("includeCanonical=true"))
        .unwrap_or(false);

    let store = default_epr_store(None, None, None, ctx.local_libp2p_peer_id.clone());
    let mut conn = get_conn(pool)?;

    let Some(outcome) = store.fetch(&mut conn, cid)? else {
        return Ok(response::not_found(&format!("epr not found: {cid}")));
    };
    if !reach_visible_to(&outcome.fetched.atom.reach, &req) {
        return Ok(response::not_found(&format!("epr not found: {cid}")));
    }

    let view = to_epr_view(&outcome.fetched, include_canonical);
    let body =
        serde_json::to_vec(&view).map_err(|e| StorageError::Database(format!("serialize: {e}")))?;

    Ok(Response::builder()
        .status(StatusCode::OK)
        .header(hyper::header::CONTENT_TYPE, "application/json")
        .header("X-Epr-Source", outcome.source.header_value())
        .body(Full::new(Bytes::from(body)))
        .unwrap())
}

// ---------------------------------------------------------------------------
// GET /api/v1/epr/:cid/envelope
// ---------------------------------------------------------------------------

async fn get_envelope(
    req: Request<Incoming>,
    cid: &str,
    pool: &DbPool,
    ctx: &AppContext,
) -> Result<Response<Full<Bytes>>, StorageError> {
    let store = default_epr_store(None, None, None, ctx.local_libp2p_peer_id.clone());
    let mut conn = get_conn(pool)?;

    let Some(outcome) = store.fetch(&mut conn, cid)? else {
        return Ok(response::not_found(&format!("epr not found: {cid}")));
    };
    if !reach_visible_to(&outcome.fetched.atom.reach, &req) {
        return Ok(response::not_found(&format!("epr not found: {cid}")));
    }

    let body = serde_json::to_vec(&to_envelope_view(&outcome.fetched))
        .map_err(|e| StorageError::Database(format!("serialize: {e}")))?;

    Ok(Response::builder()
        .status(StatusCode::OK)
        .header(hyper::header::CONTENT_TYPE, "application/json")
        .header("X-Epr-Source", outcome.source.header_value())
        .body(Full::new(Bytes::from(body)))
        .unwrap())
}

// ---------------------------------------------------------------------------
// GET /api/v1/epr/:cid/payload
// ---------------------------------------------------------------------------

async fn get_payload(
    req: Request<Incoming>,
    cid: &str,
    pool: &DbPool,
    ctx: &AppContext,
) -> Result<Response<Full<Bytes>>, StorageError> {
    let store = default_epr_store(None, None, None, ctx.local_libp2p_peer_id.clone());
    let mut conn = get_conn(pool)?;

    let Some(outcome) = store.fetch(&mut conn, cid)? else {
        return Ok(response::not_found(&format!("epr not found: {cid}")));
    };
    if !reach_visible_to(&outcome.fetched.atom.reach, &req) {
        return Ok(response::not_found(&format!("epr not found: {cid}")));
    }

    // Raw bytes; Content-Type = application/octet-stream.
    // Phase 3 will look up the real MIME via the manifest schema resolver.
    Ok(Response::builder()
        .status(StatusCode::OK)
        .header(hyper::header::CONTENT_TYPE, "application/octet-stream")
        .header("X-Epr-Cid", &outcome.fetched.atom.cid)
        .header("X-Epr-Source", outcome.source.header_value())
        .body(Full::new(Bytes::from(
            outcome.fetched.atom.payload_bytes.clone(),
        )))
        .unwrap())
}

// ---------------------------------------------------------------------------
// GET /api/v1/epr/:cid/verify?publicKey=<hex>
// ---------------------------------------------------------------------------

async fn get_verify(
    req: Request<Incoming>,
    cid: &str,
    pool: &DbPool,
    ctx: &AppContext,
) -> Result<Response<Full<Bytes>>, StorageError> {
    // Caller provides publicKey as hex in query string:
    //   GET /api/v1/epr/:cid/verify?publicKey=<64-hex>
    let query = req.uri().query().unwrap_or("");
    let Some(pk_hex) = query.split('&').find_map(|p| p.strip_prefix("publicKey=")) else {
        return Ok(response::bad_request("publicKey query parameter required"));
    };

    let Ok(pk_bytes) = hex::decode(pk_hex) else {
        return Ok(response::bad_request("publicKey must be valid hex"));
    };
    if pk_bytes.len() != 32 {
        return Ok(response::bad_request("publicKey must decode to 32 bytes"));
    }
    let mut pk = [0u8; 32];
    pk.copy_from_slice(&pk_bytes);

    let store = default_epr_store(None, None, None, ctx.local_libp2p_peer_id.clone());
    let mut conn = get_conn(pool)?;

    // Reach check: if the EPR isn't visible to the caller, return 404.
    let Some(outcome) = store.fetch(&mut conn, cid)? else {
        return Ok(response::not_found(&format!("epr not found: {cid}")));
    };
    if !reach_visible_to(&outcome.fetched.atom.reach, &req) {
        return Ok(response::not_found(&format!("epr not found: {cid}")));
    }

    let report = store.verify(&mut conn, cid, &pk)?;

    let view = crate::views::EprVerifyView {
        cid: report.cid,
        verified: report.verified,
        stages_run: report.stages_run,
        stages_skipped: report.stages_skipped,
        error: report.error.map(|e| crate::views::EprVerifyErrorView {
            stage: e.stage,
            message: e.message,
        }),
    };

    let body =
        serde_json::to_vec(&view).map_err(|e| StorageError::Database(format!("serialize: {e}")))?;

    Ok(Response::builder()
        .status(StatusCode::OK)
        .header(hyper::header::CONTENT_TYPE, "application/json")
        .header("X-Epr-Source", outcome.source.header_value())
        .body(Full::new(Bytes::from(body)))
        .unwrap())
}

// ---------------------------------------------------------------------------
// GET /api/v1/epr/:cid/providers
// ---------------------------------------------------------------------------

async fn get_providers(
    req: Request<Incoming>,
    cid: &str,
    pool: &DbPool,
    ctx: &AppContext,
    swarm_tx: Option<tokio::sync::mpsc::Sender<crate::p2p::P2PCommand>>,
) -> Result<Response<Full<Bytes>>, StorageError> {
    // D.7: pass local PeerId so FederatedEprStore deduplicates self from providers list
    let store = default_epr_store(
        swarm_tx,
        Some(pool.clone()),
        None,
        ctx.local_libp2p_peer_id.clone(),
    );

    // Reach check: we need to know the atom's reach to enforce, but if the
    // atom isn't locally known and we can't reach peers yet (Phase 2c), we
    // can't enforce reach before returning providers. For Phase 2a: if the
    // atom isn't local, return [] (no-op disclosure).
    let fetched = get_conn(pool).and_then(|mut conn| store.fetch(&mut conn, cid))?;
    if let Some(outcome) = fetched {
        if !reach_visible_to(&outcome.fetched.atom.reach, &req) {
            return Ok(response::not_found(&format!("epr not found: {cid}")));
        }
    }

    let providers = store.providers(pool, cid)?;
    let provider_strings: Vec<String> = providers.into_iter().map(|p| p.peer_id).collect();

    let view = crate::views::EprProvidersView {
        cid: cid.to_string(),
        providers: provider_strings,
    };
    let body =
        serde_json::to_vec(&view).map_err(|e| StorageError::Database(format!("serialize: {e}")))?;

    Ok(Response::builder()
        .status(StatusCode::OK)
        .header(hyper::header::CONTENT_TYPE, "application/json")
        .body(Full::new(Bytes::from(body)))
        .unwrap())
}

// ---------------------------------------------------------------------------
// PUT /api/v1/epr/:cid  (idempotent content-addressed put)
// ---------------------------------------------------------------------------

async fn put_epr(
    req: Request<Incoming>,
    path_cid: &str,
    pool: &DbPool,
    ctx: &AppContext,
    swarm_tx: Option<tokio::sync::mpsc::Sender<crate::p2p::P2PCommand>>,
    fan_out_ctx: Option<Arc<EprFanOutCtx>>,
) -> Result<Response<Full<Bytes>>, StorageError> {
    use elohim_epr::{Coupling, Envelope, Epr, EprKind, Reach, Signature, SignatureEnvelope};
    use std::str::FromStr;

    let input: crate::views::EprPublishInput = super::parse_body(req).await?;

    // Path CID must match envelope CID — enforces the content-addressed contract
    // at the route level.
    if input.envelope.cid != path_cid {
        return Ok(response::bad_request(&format!(
            "path cid {} does not match envelope cid {}",
            path_cid, input.envelope.cid
        )));
    }

    // Rehydrate the Rust Epr from wire view.
    let cid = cid::Cid::from_str(&input.envelope.cid)
        .map_err(|e| StorageError::InvalidInput(format!("bad cid: {e}")))?;
    let schema_ref = cid::Cid::from_str(&input.envelope.schema_ref)
        .map_err(|e| StorageError::InvalidInput(format!("bad schemaRef: {e}")))?;
    let signer = cid::Cid::from_str(&input.envelope.proof.signer)
        .map_err(|e| StorageError::InvalidInput(format!("bad signer: {e}")))?;

    let kind = match input.envelope.kind.as_str() {
        "Content" => EprKind::Content,
        "Agent" => EprKind::Agent,
        "Manifest" => EprKind::Manifest,
        "Claim" => EprKind::Claim,
        "Observation" => EprKind::Observation,
        "EconomicEvent" => EprKind::EconomicEvent,
        "Commitment" => EprKind::Commitment,
        "Attestation" => EprKind::Attestation,
        "Delegation" => EprKind::Delegation,
        "FeedbackSignal" => EprKind::FeedbackSignal,
        // AttentionTending / WitnessedInteraction wire names per elohim-epr's
        // canonical kind_canonical() (elohim/epr/src/envelope.rs) — no
        // pub as_str()/FromStr is exposed on EprKind, so these arms are kept
        // local and must be matched against that source, not re-derived.
        "AttentionTending" => EprKind::AttentionTending,
        "WitnessedInteraction" => EprKind::WitnessedInteraction,
        other => return Ok(response::bad_request(&format!("unknown kind: {other}"))),
    };

    let reach = match input.envelope.reach.as_str() {
        "private" => Reach::Private,
        "self" => Reach::SelfScope,
        "intimate" => Reach::Intimate,
        "trusted" => Reach::Trusted,
        "familiar" => Reach::Familiar,
        "community" => Reach::Community,
        "public" => Reach::Public,
        "commons" => Reach::Commons,
        other => return Ok(response::bad_request(&format!("unknown reach: {other}"))),
    };

    let coupling = Coupling {
        knowledge: input
            .envelope
            .coupling
            .knowledge
            .as_deref()
            .map(cid::Cid::from_str)
            .transpose()
            .map_err(|e| StorageError::InvalidInput(format!("bad knowledge cid: {e}")))?,
        value: input
            .envelope
            .coupling
            .value
            .as_deref()
            .map(cid::Cid::from_str)
            .transpose()
            .map_err(|e| StorageError::InvalidInput(format!("bad value cid: {e}")))?,
        governance: input
            .envelope
            .coupling
            .governance
            .as_deref()
            .map(cid::Cid::from_str)
            .transpose()
            .map_err(|e| StorageError::InvalidInput(format!("bad governance cid: {e}")))?,
    };

    let claims = input
        .envelope
        .claims
        .iter()
        .map(|s| cid::Cid::from_str(s))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| StorageError::InvalidInput(format!("bad claims cid: {e}")))?;

    let supersedes = input
        .envelope
        .supersedes
        .as_deref()
        .map(cid::Cid::from_str)
        .transpose()
        .map_err(|e| StorageError::InvalidInput(format!("bad supersedes cid: {e}")))?;

    let sig_bytes = hex::decode(&input.envelope.proof.envelope.sig)
        .map_err(|e| StorageError::InvalidInput(format!("bad signature hex: {e}")))?;
    let key_bytes = hex::decode(&input.envelope.proof.envelope.key)
        .map_err(|e| StorageError::InvalidInput(format!("bad proof key hex: {e}")))?;
    // The scheme travels as its code; one this build does not implement is held
    // (not accepted) at ingest, never refused here.
    let scheme = input.envelope.proof.envelope.scheme;
    // Only the length of a scheme this build implements is checked here; a
    // held scheme travels on and is held (not accepted) at ingest.
    if scheme == 0 && sig_bytes.len() != 64 {
        return Ok(response::bad_request("signature must decode to 64 bytes"));
    }

    // issued_at is an RFC3339 String in the wire view. Parse for the Envelope.
    let issued_at = chrono::DateTime::parse_from_rfc3339(&input.envelope.issued_at)
        .map_err(|e| StorageError::InvalidInput(format!("bad issuedAt: {e}")))?
        .with_timezone(&chrono::Utc);

    let envelope = Envelope {
        cid,
        kind,
        schema_ref,
        schema_key: input.envelope.schema_key,
        reach,
        coupling,
        claims,
        supersedes,
        superseded_by: None, // server-derived
        issued_at,
        proof: Signature::new(
            signer,
            SignatureEnvelope {
                scheme,
                key: key_bytes,
                sig: sig_bytes,
            },
        ),
    };

    // Capture `signer` field BEFORE the envelope is moved into Epr.
    // Used for local-origin dedup in the T19 FeedbackSignal fan-out below.
    let envelope_signer = input.envelope.proof.signer.clone();

    // Z.D substrate-correct validation (Sprint 1 Task 7): if a republish-epr
    // EconomicEvent accompanies the envelope, validate bounds before persisting.
    if let Some(event_view) = &input.event {
        if event_view.action == "republish-epr" {
            // Serialize the event view to JSON for the validator (which works on
            // serde_json::Value to match the schema-driven validator surface).
            let event_json = serde_json::to_value(event_view)
                .map_err(|e| StorageError::InvalidInput(format!("serialize event: {e}")))?;

            // Derive the EPR identity for scope checking. Prefer the envelope's
            // coupling.knowledge field (the EPR's stable knowledge-side identity);
            // fall back to the envelope CID (which changes per republish, but the
            // bounds_validator can still scope-check it if the Commitment uses
            // wildcard "*" or includes this specific CID).
            let target_epr_id = input
                .envelope
                .coupling
                .knowledge
                .as_deref()
                .unwrap_or(&input.envelope.cid)
                .to_string();

            // Build the substrate fetcher + rate-history wrappers from the
            // available dependencies.
            //
            // P1 (storage as reconciliation controller): bounds-checks read the
            // read-optimised `mishpat_commitments` projection — NOT a live
            // conductor. The `ProjectionCommitmentFetcher` is the production
            // fetcher the diagnostics_bounds route already uses; `pool` is a
            // parameter here, so we wire it directly.
            let fetcher =
                crate::services::commitment_fetcher::ProjectionCommitmentFetcher::new(pool.clone());
            let rate = crate::services::rate_history::DieselRateHistory { pool: pool.clone() };
            let result = crate::services::republish_epr_validator::validate_republish_epr(
                &event_json,
                &fetcher,
                &rate,
                &target_epr_id,
            )
            .await;
            // Error-class mapping: a Schema/Bounds failure is the CALLER's fault
            // (malformed event or a genuine policy violation) → 400. An infra
            // failure reaching the commitment store (db pool/query) is NOT the
            // caller's fault → 503, matching the pre-change behaviour of the
            // formerly-hardcoded `None` arm. The `Unavailable` arm is the seam
            // that recovers this distinction (see republish_epr_validator.rs).
            use crate::services::republish_epr_validator::ValidationError;
            match result {
                Ok(()) => {}
                Err(ValidationError::Unavailable(msg)) => {
                    return Ok(response::service_unavailable(&format!(
                        "republish-epr bounds check unavailable: {msg}"
                    )));
                }
                Err(e @ (ValidationError::Schema(_) | ValidationError::Bounds(_))) => {
                    return Ok(response::bad_request(&format!(
                        "republish-epr validation failed: {e}"
                    )));
                }
            }
        }
    }

    // Decode payload bytes once; shared by Epr construction and fan-out decode.
    let raw_payload = hex::decode(&input.payload)
        .map_err(|e| StorageError::InvalidInput(format!("bad payload hex: {e}")))?;

    let epr = Epr {
        envelope,
        payload: raw_payload.clone(),
    };

    // D.4: pass pool so FederatedEprStore can resolve signer_is_known_agent.
    // local_agent_cid is None until the conductor signing client is wired (see TODO).
    // D.7: pass local PeerId for self-dedup consistency with get_providers.
    let store = default_epr_store(
        swarm_tx,
        Some(pool.clone()),
        None,
        ctx.local_libp2p_peer_id.clone(),
    );
    let mut conn = get_conn(pool)?;
    let result = store.put(&mut conn, epr)?;

    // Phase 2 graph-native fan-out: after diesel commits, project EprHead into CozoDB.
    // Sequential semantics: diesel first, graph second (spec §6.2). Graph errors are
    // non-fatal — logged at warn level and never bubbled to the HTTP response.
    //
    // EprHead is decoded from payload_bytes (Content-kind EPRs carry the EprHead JSON as
    // payload). Other kinds (EconomicEvent, FeedbackSignal, etc.) have non-EprHead payloads
    // and are silently skipped on decode failure — they don't belong in the content graph.
    #[cfg(feature = "graph-native")]
    if kind == EprKind::Content {
        if let Some(engine) = fan_out_ctx.as_ref().and_then(|f| f.graph_engine.as_ref()) {
            match crate::db::epr_atoms::fetch_atom_by_cid(&mut conn, &result.cid) {
                Ok(Some(atom)) => {
                    match crate::epr_codec::decode_epr_head(&atom.payload_bytes) {
                        Ok(head) => {
                            let projector = crate::graph::projector::GraphProjector::new(engine);
                            if let Err(e) = projector.project_head(&result.cid, &head) {
                                tracing::warn!(cid = %result.cid, err = %e, "put_epr: graph projection failed (non-fatal)");
                            }
                            // If this atom supersedes a predecessor, write the SUPERSEDES edge.
                            if let Some(ref predecessor) = atom.supersedes {
                                if let Err(e) =
                                    projector.project_supersedence(predecessor, &result.cid)
                                {
                                    tracing::warn!(predecessor = %predecessor, successor = %result.cid, err = %e, "put_epr: graph supersedence edge failed (non-fatal)");
                                }
                            }
                        }
                        Err(e) => {
                            tracing::warn!(cid = %result.cid, err = %e, "put_epr: EprHead decode from payload_bytes failed (non-fatal)");
                        }
                    }
                }
                Ok(None) => {
                    tracing::warn!(cid = %result.cid, "put_epr: atom not found after put — graph projection skipped");
                }
                Err(e) => {
                    tracing::warn!(cid = %result.cid, err = %e, "put_epr: fetch for graph projection failed (non-fatal)");
                }
            }
        }
    }

    // T18 / T22 wiring landed: see p2p/mod.rs::handle_epr_atom_request —
    // Content-kind Announce ingests record sender PeerId via
    // services::back_prop::record_predecessor (W2A, closes T18 and T22).
    //
    // HTTP put_epr (this function) does NOT record predecessors because the
    // caller is the local HTTP client, not a remote peer; back-prop is for
    // cross-peer content provenance. The sender PeerId is only available at
    // the libp2p protocol boundary (EprAtomRequest::Announce handler).

    // Phase 3.5 — Light Up the Graph T19: FeedbackSignal arrival fan-out.
    //
    // When a FeedbackSignal EPR arrives from a REMOTE peer (not our own message
    // looping back), run three downstream effects:
    //   1. project_signal  — update standing_view (DB write, non-fatal on error)
    //   2. back_prop_one_hop — forward signal to sealed predecessors (best-effort)
    //   3. flood_feedback  — gossip-flood to content reach topic (best-effort)
    //
    // All three steps are skipped when their runtime dependency is None (T22 not yet
    // wired). DB errors from step 1 are logged and continued; network errors from
    // steps 2-3 are logged at warn level and never bubble to the HTTP response.
    if kind == EprKind::FeedbackSignal {
        let local_peer_id_for_dedup = fan_out_ctx
            .as_ref()
            .and_then(|f| f.local_peer_id.as_deref())
            .unwrap_or("");

        if !is_local_origin(&envelope_signer, local_peer_id_for_dedup)
            || local_peer_id_for_dedup.is_empty()
        {
            // Decode payload as FeedbackSignal via rmp_serde (MessagePack).
            // Per memory: use rmp_serde, never serde_json::Value, to avoid
            // SerializedBytes boundary corruption.
            match rmp_serde::from_slice::<crate::p2p::feedback_signal::FeedbackSignal>(&raw_payload)
            {
                Ok(signal) => {
                    // 1. ADMIT — never debit here (accountable-correction
                    //    contract §7 cutover).
                    //
                    //    This used to call `standing_projector::project_signal`,
                    //    which debited `standing_view` the moment a signal
                    //    arrived: an ALLEGATION debited someone, immediately,
                    //    against the SIGNAL'S SIGNER, on the word of whoever
                    //    sent the message. `signed_by` here is a claim, and the
                    //    signature is over the SEMANTIC bytes, not over the
                    //    action — the sender is not the authority.
                    //
                    //    The act is now ENQUEUED for the projector to fetch and
                    //    verify (§1) before anything moves. A correction alone
                    //    contributes zero; only an acceptance by the target's
                    //    exact root author does.
                    if let Some(fan_out) = fan_out_ctx.as_ref() {
                        match crate::services::feedback_projector::admit_notified_signal(
                            &mut conn,
                            signal.act_ref.as_ref(),
                            fan_out.local_content_dna_hash.as_deref(),
                        ) {
                            Ok(true) => tracing::debug!(
                                %path_cid,
                                "put_epr: feedback act enqueued for fetch-and-verify"
                            ),
                            Ok(false) => tracing::debug!(
                                %path_cid,
                                "put_epr: feedback signal carries no act reference — not \
                                 projected; discovery still finds the act"
                            ),
                            Err(e) => tracing::warn!(
                                ?e,
                                %path_cid,
                                "put_epr: feedback act refused (non-fatal)"
                            ),
                        }

                        // 2. back_prop_one_hop — best-effort, unseals predecessor records
                        //    and forwards signal one hop upstream. Skipped if unsealing
                        //    keys or outbound sink are absent.
                        if let (Some(bundle), Some(sink)) = (
                            fan_out.unsealing_keys.as_ref(),
                            fan_out.outbound_sink.as_ref(),
                        ) {
                            let unseal = crate::services::back_prop::UnsealingKeys {
                                mishpat_pk: &bundle.mishpat_pk,
                                mishpat_sk: &bundle.mishpat_sk,
                                imagodei_pk: &bundle.imagodei_pk,
                                imagodei_sk: &bundle.imagodei_sk,
                            };
                            let local_id = fan_out.local_peer_id.as_deref();
                            match crate::services::back_prop::back_prop_one_hop(
                                &mut conn,
                                &signal,
                                sink.as_ref(),
                                &unseal,
                                local_id,
                            ) {
                                Ok(forwarded) if !forwarded.is_empty() => {
                                    tracing::debug!(
                                        %path_cid,
                                        peers = forwarded.len(),
                                        "put_epr: back_prop_one_hop forwarded signal"
                                    );
                                }
                                Ok(_) => {} // no predecessors recorded or origin
                                Err(e) => {
                                    tracing::warn!(
                                        ?e,
                                        %path_cid,
                                        "put_epr: back_prop_one_hop failed (non-fatal)"
                                    );
                                }
                            }
                        }

                        // 3. flood_feedback — best-effort publish on content reach topic.
                        if let Some(publisher) = fan_out.gossip_publisher.as_ref() {
                            let topic = format!("/elohim/feedback-signal/{}", signal.target_cid);
                            // signal_cid: derive a stable identifier from the EPR CID we just ingested.
                            if let Err(e) = crate::services::gossip_flood::flood_feedback(
                                &signal,
                                path_cid,
                                &topic,
                                publisher.as_ref(),
                            ) {
                                tracing::warn!(
                                    ?e,
                                    %path_cid,
                                    "put_epr: flood_feedback failed (non-fatal)"
                                );
                            }
                        }
                    }
                }
                Err(e) => {
                    tracing::warn!(
                        ?e,
                        %path_cid,
                        "put_epr: FeedbackSignal payload decode failed — skipping fan-out"
                    );
                }
            }
        } else {
            tracing::debug!(
                %path_cid,
                "put_epr: FeedbackSignal local-origin — skipping fan-out"
            );
        }
    }

    // Idempotent: 200 on both new and exact-match re-put. Mismatched bytes under
    // the same CID are rejected as InvalidInput by LocalEprStore::put.
    let body = serde_json::to_vec(&result)
        .map_err(|e| StorageError::Database(format!("serialize: {e}")))?;
    Ok(Response::builder()
        .status(StatusCode::OK)
        .header(hyper::header::CONTENT_TYPE, "application/json")
        .body(Full::new(Bytes::from(body)))
        .unwrap())
}

// ---------------------------------------------------------------------------
// GET /api/v1/epr  (list with filters + pagination)
// ---------------------------------------------------------------------------

async fn list_epr(
    req: Request<Incoming>,
    pool: &DbPool,
    _ctx: &AppContext,
) -> Result<Response<Full<Bytes>>, StorageError> {
    use crate::db::epr_atoms::EprListQuery;

    let query = req.uri().query().unwrap_or("");

    let caller_authed = req
        .headers()
        .get(hyper::header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);

    let mut list_query = EprListQuery {
        limit: 50,
        ..Default::default()
    };

    for kv in query.split('&') {
        if let Some(v) = kv.strip_prefix("kind=") {
            list_query.kind = Some(v.into());
        } else if let Some(v) = kv.strip_prefix("reach=") {
            list_query.reach = Some(v.into());
        } else if let Some(v) = kv.strip_prefix("schemaRef=") {
            list_query.schema_ref = Some(v.into());
        } else if let Some(v) = kv.strip_prefix("after=") {
            list_query.after_cid = Some(v.into());
        } else if let Some(v) = kv.strip_prefix("limit=") {
            if let Ok(n) = v.parse::<i64>() {
                list_query.limit = n.clamp(1, 200);
            }
        }
    }

    // Unauthed callers: restrict to commons/public.
    if !caller_authed {
        if let Some(r) = &list_query.reach {
            if !matches!(r.as_str(), "commons" | "public") {
                // Caller asked for a restricted reach they cannot access — return empty.
                return Ok(response::ok(&crate::views::EprListView {
                    items: vec![],
                    next_cursor: None,
                }));
            }
        } else {
            // No reach filter supplied — default to commons so unauthenticated callers
            // only see public-domain EPRs. Authed callers see everything by default.
            list_query.reach = Some("commons".into());
        }
    }

    let store = default_epr_store(None, None, None, None);
    let mut conn = get_conn(pool)?;
    let (atoms, next_cursor) = store.list(&mut conn, &list_query)?;

    // Rehydrate each atom to build EprEnvelopeView (N+1 is acceptable for Phase 2a;
    // page size is clamped to 200, and a joined query can land in Phase 2b if needed).
    let mut items: Vec<EprEnvelopeView> = Vec::with_capacity(atoms.len());
    for atom in &atoms {
        if let Some(outcome) = store.fetch(&mut conn, &atom.cid)? {
            items.push(to_envelope_view(&outcome.fetched));
        }
    }

    Ok(response::ok(&crate::views::EprListView {
        items,
        next_cursor,
    }))
}

// ---------------------------------------------------------------------------
// GET /api/v1/epr/:cid/nav-context
// ---------------------------------------------------------------------------

async fn get_nav_context(
    req: Request<Incoming>,
    cid: &str,
    pool: &DbPool,
    ctx: &AppContext,
) -> Result<Response<Full<Bytes>>, StorageError> {
    let mut conn = get_conn(pool)?;

    // Reach check on the focal atom: load directly to check reach before
    // delegating to the projection service.
    let store = crate::services::epr_store::default_epr_store(
        None,
        None,
        None,
        ctx.local_libp2p_peer_id.clone(),
    );
    if let Some(outcome) = store.fetch(&mut conn, cid)? {
        if !reach_visible_to(&outcome.fetched.atom.reach, &req) {
            return Ok(response::not_found(&format!("epr not found: {cid}")));
        }
    }

    match crate::services::epr_nav_context_view::project(&mut conn, cid)? {
        None => Ok(response::not_found(&format!("epr not found: {cid}"))),
        Some(view) => {
            let body = serde_json::to_vec(&view)
                .map_err(|e| StorageError::Database(format!("serialize: {e}")))?;
            Ok(Response::builder()
                .status(hyper::StatusCode::OK)
                .header(hyper::header::CONTENT_TYPE, "application/json")
                .body(Full::new(Bytes::from(body)))
                .unwrap())
        }
    }
}

// ---------------------------------------------------------------------------
// GET /api/v1/epr/:cid/raw — EPR-content facing inspector (Category C read-only)
// ---------------------------------------------------------------------------

/// Pure route-classifier for the content-chrome facing (route-shadow guard):
/// exactly `{id}/chrome`, two segments.
pub(crate) fn is_chrome_facing_path(path: &str) -> bool {
    path.ends_with("/chrome") && path.split('/').count() == 2 && !path.starts_with('/')
}

/// Pure route-classifier for the content-address signal intake:
/// exactly `{id}/signals`, two segments.
pub(crate) fn is_content_signals_path(path: &str) -> bool {
    path.ends_with("/signals") && path.split('/').count() == 2 && !path.starts_with('/')
}

/// GET /api/v1/epr/:id/chrome — every reading the protocol chrome shows for one
/// record (dispatched from `api::handle_api_request` only with the content
/// chrome on), folded by `elohim_facings::folds::content_chrome` from the record and
/// the projections it composes (`services::content_chrome_facing`).
///
/// **Ephemeral (Category C):** recomputed on every request from the Notarized
/// record and its projections, and never stored. The record is judged by the
/// same reach verifier as `GET /db/content/{id}`; an unknown or unservable record
/// is 404.
pub(crate) async fn get_chrome_facing(
    req: &Request<Incoming>,
    id: &str,
    pool: &DbPool,
    ctx: &AppContext,
) -> Result<Response<Full<Bytes>>, StorageError> {
    use crate::services::content_chrome_facing as facing;
    let now = crate::db::models::current_timestamp();
    let Some((view, record)) = facing::build_facing(
        pool,
        ctx,
        id,
        facing::peer_status_staleness_secs(),
        &now,
        crate::services::content_witness::node_probe(),
    )
    .await?
    else {
        return Ok(response::not_found(&format!("no record for {id}")));
    };
    let agent_cid = super::account::extract_agent_cid_explicit(req);
    let mut conn = get_conn(pool)?;
    if let Some(refused) = super::content_reach_gate::reach_refusal(
        &mut conn,
        ctx,
        &record.id,
        &record.reach,
        agent_cid.as_deref(),
        None,
    ) {
        return Ok(refused);
    }
    Ok(response::ok(&view))
}

/// POST /api/v1/epr/:id/signals — record what content was seen doing that its
/// record did not declare (`services::content_signals`). `:id` is a record id or
/// a content address; the subject is always the content address. 202 with the
/// counts; 404 when no record answers to `:id`; 403 when the caller may not read
/// the record at its reach, or when its reach is narrower than the
/// observation's (see [`resolve_signal_subject`]); 429 when every report in the
/// body was past the per-address limit; 503 when this peer holds no agent key to
/// record under. Records locally only — the observation plane propagates.
#[expect(
    clippy::await_holding_invalid_type,
    reason = "the connection is taken after the body is read, and the append then waits only for this process's observation-log lock"
)]
pub async fn post_content_signals(
    req: Request<Incoming>,
    id: &str,
    pool: &DbPool,
    ctx: &AppContext,
    manager: &crate::observation::manager::ObservationManagerBackend,
    observer: Option<String>,
) -> Result<Response<Full<Bytes>>, StorageError> {
    use crate::services::content_signals as signals;
    use http_body_util::{BodyExt, Limited};

    let content_type = req
        .headers()
        .get(hyper::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    // What the path says about the report (relay headers, or the direct
    // request's own origin and client address) — recorded, never a refusal.
    let client = req
        .extensions()
        .get::<crate::http::CallerAddr>()
        .map(|addr| addr.0.ip());
    let envelope = signals::envelope_from_headers(req.headers(), client);
    // Who the request names (explicit `X-Agent-Cid`; a browser report names no
    // one) — judged by the record's reach before anything about it is revealed.
    let agent_cid = super::account::extract_agent_cid_explicit(&req);
    let body = match Limited::new(req.into_body(), signals::MAX_SIGNAL_BODY_BYTES + 1)
        .collect()
        .await
    {
        Ok(b) => b.to_bytes(),
        Err(_) => {
            return Ok(response::bad_request(&format!(
                "signal body unreadable or over {} bytes",
                signals::MAX_SIGNAL_BODY_BYTES
            )))
        }
    };
    let parsed = match signals::parse_signal_body(content_type.as_deref(), &body) {
        Ok(p) => p,
        Err(e) => return Ok(response::error_response(e)),
    };

    let mut conn = get_conn(pool)?;
    let subject = match resolve_signal_subject(&mut conn, ctx, id, agent_cid.as_deref())? {
        SignalSubjectResolution::Subject(subject) => subject,
        SignalSubjectResolution::Answer(answer) => return Ok(answer),
    };
    let address = subject.content_address.clone();
    let Some(observer) = observer.filter(|o| !o.is_empty()) else {
        return Ok(response::service_unavailable(
            "this peer holds no agent key to record the signal under",
        ));
    };
    let now = chrono::Utc::now();
    let outcome = signals::record_signals(
        manager,
        &mut conn,
        &observer,
        &subject,
        &envelope,
        &parsed,
        now.timestamp(),
        &now.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
        signals::rate_limiter(),
    )
    .await?;
    let body = serde_json::json!({
        "contentAddress": address,
        "recorded": outcome.recorded,
        "rateLimited": outcome.rate_limited,
    });
    let status = if outcome.recorded == 0 && outcome.rate_limited > 0 {
        StatusCode::TOO_MANY_REQUESTS
    } else {
        StatusCode::ACCEPTED
    };
    Ok(response::json_response(status, &body))
}

/// What a signal's `:id` resolves to: the subject to record against, or the
/// answer the route gives instead.
pub(crate) enum SignalSubjectResolution {
    Subject(crate::services::content_signals::SignalSubject),
    Answer(Response<Full<Bytes>>),
}

/// Resolve the record a signal names and decide whether the intake may name it.
///
/// Nothing about the record — its content address included — leaves this
/// function until two reach checks pass, in this order (each refusal is a 403,
/// never the address):
/// 1. the caller may read it: the SAME reach gate `GET /api/v1/epr/{id}/chrome`
///    and `GET /db/content/{id}` apply (`content_reach_gate::reach_refusal`), so
///    an anonymous browser report reaches only commons/public content, and a
///    caller without standing learns no more than the read route would tell it;
/// 2. its reach is no narrower than the observation it would become
///    (`content_signals::UNDECLARED_BEHAVIOUR_REACH`): the observation plane
///    carries the subject's content address at that reach, so recording a
///    narrower record would widen its address past its own reach. Only a caller
///    who may already read the record reaches this check, so naming the record's
///    reach here discloses nothing new.
///
/// An unknown `:id` and a record with no content address are both 404.
pub(crate) fn resolve_signal_subject(
    conn: &mut diesel::SqliteConnection,
    ctx: &AppContext,
    id: &str,
    agent_cid: Option<&str>,
) -> Result<SignalSubjectResolution, StorageError> {
    use crate::epr_service::reach_level_index;
    use crate::services::{content_chrome_facing as facing, content_signals as signals};

    let no_address = || {
        SignalSubjectResolution::Answer(response::not_found(&format!(
            "no content address for {id}: a signal names content this peer holds a record for"
        )))
    };
    let Some(record) = facing::resolve_record(conn, ctx, id)? else {
        return Ok(no_address());
    };
    if let Some(refused) = super::content_reach_gate::reach_refusal(
        conn,
        ctx,
        &record.id,
        &record.reach,
        agent_cid,
        None,
    ) {
        return Ok(SignalSubjectResolution::Answer(refused));
    }
    if reach_level_index(&record.reach) > reach_level_index(signals::UNDECLARED_BEHAVIOUR_REACH) {
        return Ok(SignalSubjectResolution::Answer(response::forbidden(
            &serde_json::json!({
                "error": "Reach narrower than the signal",
                "requiredReach": signals::UNDECLARED_BEHAVIOUR_REACH,
                "reason": format!(
                    "a signal is recorded as a {}-reach observation naming the content address; \
                     this record's reach is {}",
                    signals::UNDECLARED_BEHAVIOUR_REACH,
                    record.reach
                ),
            }),
        )));
    }
    let Some(address) = record.blob_cid.as_deref().and_then(facing::display_address) else {
        return Ok(no_address());
    };
    // Every name a report's document path may give this content.
    let mut names = vec![address.clone(), record.id.clone()];
    if let Some(addr) = record.blob_cid.as_deref() {
        names.extend(facing::canonical_address(addr));
        names.push(addr.to_string());
    }
    if let Some(slug) = record
        .content_body
        .as_deref()
        .map(lamad_types::Html5AppBody::from_json_str)
        .and_then(|b| b.slug)
    {
        names.push(slug);
    }
    names.sort();
    names.dedup();
    Ok(SignalSubjectResolution::Subject(signals::SignalSubject {
        content_address: address,
        record_id: Some(record.id),
        names,
    }))
}

/// Pure route-classifier for the lens-market sub-resource (route-shadow guard).
///
/// True iff `path` is exactly `{scope}/lens-market` (two segments). The `{scope}`
/// is the EPR slug-id; a bare CID, a `{cid}/envelope`, or a deeper path do NOT
/// match — so the lens-market arm cannot shadow (or be shadowed by) the other epr
/// routes. Tested directly (dispatch-as-pure-fn convention).
fn is_lens_market_path(path: &str) -> bool {
    path.ends_with("/lens-market") && path.split('/').count() == 2 && !path.starts_with('/')
}

/// GET /api/v1/epr/:scope/lens-market — assemble + serve the plural lens market.
///
/// A read-projection (Operational Category C) over the A-class `lenses` table for
/// the given EPR scope slug-id. An unknown scope returns `200` with an empty-but-
/// valid market (never `404`) — the market simply has no lenses yet. `computed_at`
/// is stamped here (the handler edge), keeping the service/fold layer deterministic.
async fn get_lens_market(
    scope: &str,
    pool: &DbPool,
) -> Result<Response<Full<Bytes>>, StorageError> {
    let mut conn = get_conn(pool)?;
    let computed_at = crate::db::models::current_timestamp();
    let view = crate::services::lens_facing::build_lens_market_view(&mut conn, scope, computed_at);
    Ok(response::ok(&view))
}

async fn get_epr_raw(
    req: Request<Incoming>,
    cid: &str,
    pool: &DbPool,
    ctx: &AppContext,
) -> Result<Response<Full<Bytes>>, StorageError> {
    let mut conn = get_conn(pool)?;

    // Reach check on the focal atom (same gate as the other epr reads): load
    // directly to check reach before delegating to the projection service.
    let store = crate::services::epr_store::default_epr_store(
        None,
        None,
        None,
        ctx.local_libp2p_peer_id.clone(),
    );
    if let Some(outcome) = store.fetch(&mut conn, cid)? {
        if !reach_visible_to(&outcome.fetched.atom.reach, &req) {
            return Ok(response::not_found(&format!("epr not found: {cid}")));
        }
    }

    match crate::services::epr_raw_view::project(&mut conn, cid)? {
        None => Ok(response::not_found(&format!("epr not found: {cid}"))),
        Some(view) => {
            let body = serde_json::to_vec(&view)
                .map_err(|e| StorageError::Database(format!("serialize: {e}")))?;
            Ok(Response::builder()
                .status(hyper::StatusCode::OK)
                .header(hyper::header::CONTENT_TYPE, "application/json")
                .body(Full::new(Bytes::from(body)))
                .unwrap())
        }
    }
}

// ---------------------------------------------------------------------------
// T17 unit tests — local-origin dedup helper
// ---------------------------------------------------------------------------

#[cfg(test)]
mod dedup_tests {
    use super::*;

    #[test]
    fn local_origin_match() {
        assert!(
            is_local_origin("12D3KooWXyz", "12D3KooWXyz"),
            "same peer ID should be identified as local origin"
        );
    }

    #[test]
    fn external_origin_no_match() {
        assert!(
            !is_local_origin("12D3KooWXyz", "12D3KooWQRS"),
            "different peer IDs should not be identified as local origin"
        );
    }

    #[test]
    fn empty_local_peer_id_is_not_local_origin() {
        // When local_peer_id is empty (T22 not yet wired), we treat the message
        // as external so fan-out is not skipped inadvertently.
        assert!(
            !is_local_origin("12D3KooWXyz", ""),
            "non-empty signed_by vs empty local_peer_id should NOT be local origin"
        );
    }

    // ---------------------------------------------------------------------------
    // S7 — lens-market route-shadow guard (dispatch-as-pure-fn convention).
    // ---------------------------------------------------------------------------

    #[test]
    fn lens_market_path_classifier_matches_only_the_market_route() {
        // The market route: `{scope}/lens-market` (scope = EPR slug-id, A3).
        assert!(is_lens_market_path("epr:lamad-spa/lens-market"));
        assert_eq!(
            "epr:lamad-spa/lens-market".trim_end_matches("/lens-market"),
            "epr:lamad-spa",
            "scope is extracted intact (colon-bearing slug-id survives)"
        );

        // Must NOT match — these belong to OTHER epr arms (no shadowing).
        assert!(!is_lens_market_path("bafyreiabc"), "bare CID → get_epr");
        assert!(
            !is_lens_market_path("bafyreiabc/envelope"),
            "envelope sub-resource"
        );
        assert!(!is_lens_market_path("bafyreiabc/raw"), "raw sub-resource");
        assert!(!is_lens_market_path(""), "list route");
        assert!(
            !is_lens_market_path("a/b/lens-market"),
            "deeper path is not the 2-segment market route"
        );
        assert!(
            !is_lens_market_path("lens-market"),
            "single segment without a scope is not the market route"
        );
    }

    // ---------------------------------------------------------------------------
    // Content chrome — facing + signal intake route-shadow guards.
    // ---------------------------------------------------------------------------

    #[test]
    fn chrome_and_signals_classifiers_match_only_their_routes() {
        assert!(is_chrome_facing_path("evolution-of-trust/chrome"));
        assert!(is_chrome_facing_path(
            "bafkr4ideg6z2yocgkez77nr3outtvdnvjdcvqrs5phnqh7jvtrwnlpm5qu/chrome"
        ));
        assert!(
            !is_chrome_facing_path("chrome"),
            "bare `chrome` is a CID lookup"
        );
        assert!(!is_chrome_facing_path("a/b/chrome"));
        assert!(!is_chrome_facing_path("bafyreiabc/raw"));
        assert!(
            !is_lens_market_path("x/chrome"),
            "lens-market never shadows chrome"
        );

        assert!(is_content_signals_path("evolution-of-trust/signals"));
        assert!(!is_content_signals_path("signals"));
        assert!(!is_content_signals_path("a/b/signals"));
        assert!(!is_chrome_facing_path("x/signals"));
    }
}

#[cfg(test)]
mod signal_subject_tests {
    use super::*;
    use crate::db::content_diesel;
    use crate::test_util::test_pool;

    /// A bundle byte CID (`compute_bytes_cid(b"evolution-of-trust bundle")`).
    const BUNDLE: &str = "bafkr4id3pqozc4vena2tgknk3ngx4llmg4jcqionp5tggl7aumv7rlsmxe";

    /// A servable html5-app record (amber floor: the libp2p publish marker).
    fn insert(conn: &mut diesel::SqliteConnection, id: &str, reach: &str, cid: &str) {
        use crate::db::diesel_schema::content::dsl as c;
        use diesel::prelude::*;
        let ctx = AppContext::default_lamad();
        content_diesel::create_content(
            conn,
            &ctx,
            content_diesel::CreateContentInput {
                id: id.to_string(),
                title: id.to_string(),
                description: None,
                content_type: "simulation".to_string(),
                content_format: "html5-app".to_string(),
                blob_cid: Some(cid.to_string()),
                content_size_bytes: None,
                metadata_json: None,
                reach: reach.to_string(),
                created_by: None,
                tags: vec![],
                content_body: Some(r#"{"slug":"evo","entryPoint":"index.html"}"#.to_string()),
                dht_anchor_hash: None,
            },
        )
        .unwrap();
        diesel::update(c::content.filter(c::id.eq(id)))
            .set(c::p2p_published_at.eq(Some("2026-10-15T00:00:00Z")))
            .execute(conn)
            .unwrap();
    }

    async fn answer_of(r: SignalSubjectResolution) -> (StatusCode, String) {
        match r {
            SignalSubjectResolution::Answer(resp) => {
                let status = resp.status();
                let body = http_body_util::BodyExt::collect(resp.into_body())
                    .await
                    .unwrap()
                    .to_bytes();
                (status, String::from_utf8_lossy(&body).into_owned())
            }
            SignalSubjectResolution::Subject(s) => panic!("expected a refusal, got {s:?}"),
        }
    }

    #[test]
    fn a_commons_record_resolves_for_an_anonymous_report() {
        let pool = test_pool();
        let mut conn = pool.get().unwrap();
        insert(&mut conn, "evolution-of-trust", "commons", BUNDLE);
        let ctx = AppContext::default_lamad();
        let SignalSubjectResolution::Subject(subject) =
            resolve_signal_subject(&mut conn, &ctx, "evolution-of-trust", None).unwrap()
        else {
            panic!("a commons record is a signal subject for anyone");
        };
        assert_eq!(subject.content_address, BUNDLE);
        assert_eq!(subject.record_id.as_deref(), Some("evolution-of-trust"));
        assert!(subject.names.contains(&BUNDLE.to_string()));
        assert!(subject.names.contains(&"evo".to_string()));
    }

    /// The finding this guards: an unauthenticated POST used to answer 202 with
    /// `contentAddress` for any servable record, whatever its reach.
    #[tokio::test]
    #[expect(
        clippy::await_holding_invalid_type,
        reason = "the answer's body is already in memory"
    )]
    async fn a_community_record_refuses_an_anonymous_report_without_its_address() {
        let pool = test_pool();
        let mut conn = pool.get().unwrap();
        insert(&mut conn, "household-notes", "community", BUNDLE);
        let ctx = AppContext::default_lamad();
        let address = crate::services::content_chrome_facing::display_address(BUNDLE).unwrap();
        for id in ["household-notes", address.as_str()] {
            let (status, body) =
                answer_of(resolve_signal_subject(&mut conn, &ctx, id, None).unwrap()).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{id}: {body}");
            assert!(!body.contains(&address), "{id}: the address leaked: {body}");
        }
        // A caller that names itself may read community content.
        assert!(matches!(
            resolve_signal_subject(&mut conn, &ctx, "household-notes", Some("uhCAkreader"))
                .unwrap(),
            SignalSubjectResolution::Subject(_)
        ));
    }

    /// A caller without standing meets the read route's own refusal first, so the
    /// intake tells it nothing about the record that `GET /db/content/{id}`
    /// would not (the intake check is an egress site; `tests/reach/egress_census.rs`).
    #[tokio::test]
    #[expect(
        clippy::await_holding_invalid_type,
        reason = "the answer's body is already in memory"
    )]
    async fn a_record_narrower_than_the_observation_is_refused_without_disclosing_it_to_a_caller_without_standing(
    ) {
        let pool = test_pool();
        let mut conn = pool.get().unwrap();
        insert(&mut conn, "a-will", "private", BUNDLE);
        let ctx = AppContext::default_lamad();
        for caller in [None, Some("uhCAkreader")] {
            let (status, body) =
                answer_of(resolve_signal_subject(&mut conn, &ctx, "a-will", caller).unwrap()).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{caller:?}: {body}");
            assert!(
                !body.contains("Reach narrower than the signal"),
                "{caller:?}: {body}"
            );
            assert!(!body.contains("this record's reach"), "{caller:?}: {body}");
            assert!(!body.contains(BUNDLE), "{body}");
        }
    }

    #[tokio::test]
    #[expect(
        clippy::await_holding_invalid_type,
        reason = "the answer's body is already in memory"
    )]
    async fn an_unknown_id_is_404() {
        let pool = test_pool();
        let mut conn = pool.get().unwrap();
        let ctx = AppContext::default_lamad();
        let (status, _) =
            answer_of(resolve_signal_subject(&mut conn, &ctx, "nobody-holds-this", None).unwrap())
                .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }
}
