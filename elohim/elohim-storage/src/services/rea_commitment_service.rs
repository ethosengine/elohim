//! REA Commitment service — business logic
//!
//! ## Substrate write paths (post 2026-05-26-substrate-rea-replication-fix.md)
//!
//! - `action == "project-epr"` → conductor-first round-trip via
//!   `conductor_writes::call_create_rea_commitment`. Closes the cross-peer
//!   replication gap that produced `/lamad` → 404 and stale x-content-address
//!   on alpha. Per `elohim/holochain/dna/CLAUDE.md` gospel: notarized types
//!   MUST round-trip through the local conductor so the post-commit signal
//!   fires and Holochain DHT gossip propagates the entry to other peers.
//!
//! - All other actions → diesel-direct (legacy, scoped out of this migration).
//!   The wire-shape divergence between `db::CreateReaCommitmentInput` and
//!   `shefa_types::CreateReaCommitmentInput` (`medium_of_exchange_id` is
//!   storage-only; `in_scope_of` is `Option<String>` vs `Vec<String>`; f32
//!   vs f64 numeric width) means a blanket migration would lose data for
//!   non-project-epr actions. Those migrate in a follow-up sprint.

use std::sync::Arc;

use elohim_epr::address::ByteCid;

use diesel::SqliteConnection;
use sha2::{Digest, Sha256};

use crate::api::get_conn;
use crate::db::context::AppContext;
use crate::db::rea_commitments::{
    self, CreateReaCommitmentInput, ReaCommitmentQuery, UpdateReaCommitmentState,
    CONDUCTOR_SOFT_ACTIONS, PROJECT_EPR_ACTION,
};
use crate::db::DbPool;
use crate::error::StorageError;
use crate::hc_client::HcClient;
#[cfg(test)]
use crate::rea_projection::{first_or_none, parse_json_strings};
use crate::services::conductor_writes;
use crate::services::custody_rotation::ArtifactRole;
use crate::services::events::{EventBus, StorageEvent};
use crate::views::ReaCommitmentView;
use elohim_views::projection::ProjectionMode;

pub struct ReaCommitmentService;

fn validate_project_epr_current_terms(metadata_json: &str) -> Result<(), StorageError> {
    shefa_types::validate_project_epr_current_terms(metadata_json)
        .map_err(StorageError::Validation)?;
    let meta: serde_json::Value = serde_json::from_str(metadata_json)
        .map_err(|e| StorageError::Validation(format!("metadataJson parse: {e}")))?;
    crate::db::rea_commitments::validate_project_epr_commitment(
        &crate::db::rea_commitments::ProjectEprValidationInput {
            url_path: meta
                .get("urlPath")
                .and_then(|v| v.as_str())
                .unwrap_or("/")
                .to_string(),
            mode: meta
                .get("mode")
                .cloned()
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or(ProjectionMode::Cached),
            reach: meta
                .get("reach")
                .and_then(|v| v.as_str())
                .unwrap_or("commons")
                .to_string(),
            preview_epr_ref: meta
                .get("previewEprRef")
                .and_then(|v| v.as_str())
                .map(String::from),
            gate_hints: meta
                .get("gateHints")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default(),
            dead_end: meta
                .get("deadEnd")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            steward_direct_endpoint: meta.get("stewardDirectEndpoint").and_then(|v| {
                (!v.is_null())
                    .then(|| serde_json::from_value(v.clone()).ok())
                    .flatten()
            }),
            redirects_from: meta
                .get("redirectsFrom")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default(),
            redirect_templates: meta
                .get("redirectTemplates")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default(),
            route_claims: meta.get("routeClaims").and_then(|v| {
                (!v.is_null())
                    .then(|| serde_json::from_value(v.clone()).ok())
                    .flatten()
            }),
        },
    )
}

fn require_project_epr_terms_applied(requested: &str, observed: &str) -> Result<(), StorageError> {
    let requested: serde_json::Value = serde_json::from_str(requested)
        .map_err(|e| StorageError::Validation(format!("metadataJson parse: {e}")))?;
    let observed: serde_json::Value = serde_json::from_str(observed).map_err(|e| {
        StorageError::InvalidInput(format!(
            "conductor returned malformed project-epr terms: {e}"
        ))
    })?;
    if requested != observed {
        return Err(StorageError::InvalidInput(
            "conductor did not apply the requested project-epr current terms; coordinator version unsupported or a newer observation won".into(),
        ));
    }
    Ok(())
}

/// Build the HTTP view through the commitment classification accessor so both
/// conductor-projected bare values and seeded JSON-list values retain their
/// classifications.
fn commitment_view(commitment: crate::db::models::ReaCommitment) -> ReaCommitmentView {
    let resource_classified_as = commitment
        .resource_classified_as
        .as_ref()
        .map(|_| commitment.classifications());

    ReaCommitmentView {
        resource_classified_as,
        ..ReaCommitmentView::from(commitment)
    }
}

/// Serialize automatic first-custody authoring inside one process. The
/// persistent id check below is the restart-safe guard; this lock closes the
/// smaller same-process race where two distribution tasks observe no projected
/// row before either conductor result has been eagerly projected.
static CUSTODY_AUTHOR_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnsureCustodyOutcome {
    CreatedAndActivated,
    ActivatedExisting,
    AlreadyActive,
}

/// Logical id shared by genesis, salvage, and runtime first-custody producers.
///
/// The DHT entry hash remains the notarized identity; this deterministic
/// logical id makes retries of one `(provider, receiver, exact blob address)`
/// tuple converge on the same projection row.
///
/// ## Convergence is only safe because the substrate guards the id
///
/// Determinism here means two INDEPENDENT authors can compute the same id —
/// this peer's runtime self-custody minter, and a seeder `POST` routed through
/// another peer's cell. An unconditional DHT create under both would put two
/// root `Create`s beneath one `commitment_id` anchor, and the DNA's bounded
/// observation then refuses that id forever ("multiple root Creates for ID")
/// for every read AND every write, with no in-DNA heal. Two live ids forked
/// exactly that way on the household mesh (2026-09-12).
///
/// The substrate now closes it: `content_store::create_rea_commitment` is an
/// ENSURE — it resolves the `commitment_id` anchor first and, when a root
/// already exists, returns that observation's lifecycle HEAD and creates
/// nothing. So a second author converges on the first author's commitment
/// instead of forking it. Two consequences for callers here: the returned
/// `state` may already be `active` (do not assume a fresh `"created"`), and the
/// returned commitment may be authored by another agent, in which case the
/// root-author-only `update_rea_commitment_state` will correctly refuse. The
/// guard narrows the fork window; it does not abolish it (two creates inside
/// one gossip interval can still race), so one author per undertaking remains
/// the durable discipline.
pub fn deterministic_custody_id(provider: &str, receiver: &str, blob_marker: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(format!("{provider}|{receiver}|{blob_marker}").as_bytes());
    let digest = hex::encode(hasher.finalize());
    format!("custody-blob-{}", &digest[..16])
}

/// The REA action a STANDING spool-custody commitment carries.
///
/// A custodian authors one of these on its OWN conductor toward a ward (the
/// authorship IS the counter-signature). It is not a per-blob promise: it is the
/// standing consent that
/// [`crate::services::spool_custody_author`] expands into one `custody-blob`
/// commitment per advertised death witness. Rides the existing elohim-DNA
/// `Commitment` entry type — no new entry type, no coordinator edit.
pub const SPOOL_CUSTODY_ACTION: &str = "custody-spool";

/// The single `resource_classified_as` entry a spool-custody commitment carries:
/// `spool:witness:<ward agent_cid>`.
///
/// The ward is named by its holochain `agent_cid` (`uhCAk…`) — NEVER a transport
/// id — so the classification joins the same namespace as
/// `rea_commitments.provider` / `humans.agent_pub_key`. Must stay byte-identical
/// to the seeder's `buildSpoolCustodyInput` (`genesis/seeder/src/seed-spool-custody.ts`).
pub fn spool_classification(ward_agent: &str) -> String {
    format!("spool:witness:{ward_agent}")
}

/// Deterministic logical id for a standing spool-custody commitment:
/// `custody-spool-<sha256(provider|receiver|spool:witness:<ward>)[..16]>`.
///
/// Same discipline as [`deterministic_custody_id`]: re-authoring one
/// `(provider, receiver, ward)` tuple converges on the same projection row, so a
/// retry is a no-op rather than a corrupt second row. A spool commitment's ward
/// IS its receiver, so callers normally pass `receiver` twice.
///
/// **Cross-language vector (pinned in both languages).**
/// `deterministic_spool_custody_id("uhCAkA", "uhCAkB", "uhCAkB")`
/// == `"custody-spool-4c267bbf6ea97775"` — the seeder's TypeScript
/// `buildSpoolCustodyInput` pins the identical vector.
pub fn deterministic_spool_custody_id(provider: &str, receiver: &str, ward: &str) -> String {
    let classification = spool_classification(ward);
    let mut hasher = Sha256::new();
    hasher.update(format!("{provider}|{receiver}|{classification}").as_bytes());
    let digest = hex::encode(hasher.finalize());
    format!("custody-spool-{}", &digest[..16])
}

/// Build the canonical storage-layer custody input from an exact manifest
/// address. Runtime callers pass `ShardManifest.blob_cid` (the byte CID)
/// directly; this function never resolves or prefers a content-row field.
pub fn build_custody_blob_input(
    blob_cid: &ByteCid,
    blob_size_bytes: u64,
    provider: &str,
    receiver: &str,
    content_id: Option<&str>,
    origin: &str,
) -> CreateReaCommitmentInput {
    let blob_marker = blob_cid.to_string();
    CreateReaCommitmentInput {
        id: Some(deterministic_custody_id(provider, receiver, &blob_marker)),
        action: "custody-blob".to_string(),
        provider: provider.to_string(),
        receiver: receiver.to_string(),
        resource_conforms_to: Some("blob".to_string()),
        resource_classified_as: Some(blob_marker.clone()),
        resource_quantity_value: Some(blob_size_bytes.min(f32::MAX as u64) as f32),
        resource_quantity_unit: Some("B".to_string()),
        note: Some(format!("{provider} commits self-custody of {blob_marker}")),
        metadata_json: Some(
            serde_json::json!({
                "origin": origin,
                "blobCid": blob_marker,
                "contentId": content_id,
                "artifactRole": ArtifactRole::Content.as_str(),
                "consentBasis": "node-self-stewardship-placement",
            })
            .to_string(),
        ),
        ..Default::default()
    }
}

struct CustodyPledge<'a> {
    action: &'a str,
    provider: &'a str,
    receiver: &'a str,
    state: &'a str,
    metadata_json: Option<&'a str>,
    id: &'a str,
}

/// Pure per-row decision for the stale-pledge cancellation sweep inside
/// [`ReaCommitmentService::ensure_active_self_custody`].
///
/// This runtime producer replaces the content bundle. Older pledges without a
/// role mean content, as in custody_rotation. Never retire the SSR sibling,
/// an unknown role, a proposal, or a settled pledge.
fn is_stale_self_custody_pledge(
    row: CustodyPledge<'_>,
    self_agent: &str,
    content_id: &str,
    current_id: &str,
) -> bool {
    if row.action != "custody-blob" {
        return false;
    }
    if row.provider != self_agent || row.receiver != self_agent {
        return false;
    }
    if row.id == current_id {
        return false;
    }
    if row.state != "active" {
        return false;
    }
    row.metadata_json
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(raw).ok())
        .is_some_and(|metadata| is_content_bundle(&metadata, content_id))
}

fn is_content_bundle(metadata: &serde_json::Value, content_id: &str) -> bool {
    metadata.get("contentId").and_then(|value| value.as_str()) == Some(content_id)
        && metadata
            .get("artifactRole")
            .is_none_or(|role| role.as_str() == Some(ArtifactRole::Content.as_str()))
}

impl ReaCommitmentService {
    /// Ensure the FIRST active self-custody commitment for a verified runtime
    /// placement.
    ///
    /// This is conductor-required: automatic self-stewardship must never
    /// degrade to an unanchored SQLite promise. The caller invokes it only
    /// after `record_self_held_shard` has verified local bytes and passes the
    /// generated manifest's exact blob address.
    pub async fn ensure_active_self_custody(
        pool: &DbPool,
        ctx: &AppContext,
        blob_cid: &ByteCid,
        blob_size_bytes: u64,
        provider: &str,
        content_id: Option<&str>,
        hc_lamad: &Arc<HcClient>,
    ) -> Result<EnsureCustodyOutcome, StorageError> {
        let _guard = CUSTODY_AUTHOR_LOCK.lock().await;
        let input = build_custody_blob_input(
            blob_cid,
            blob_size_bytes,
            provider,
            provider,
            content_id,
            "runtime-self-stewardship",
        );
        let id = input
            .id
            .as_deref()
            .expect("custody input always has a deterministic id")
            .to_string();

        use crate::chain_write_gate::{as_writer, with_change, ChangeWitness, WriterKind};
        // Every connection below is returned before the next conductor call.
        let existing = {
            let mut conn = get_conn(pool)?;
            Self::get_by_id(&mut conn, ctx, &id)?
        };
        let created = existing.is_none();
        // A projection miss is not proof of a new root. The conductor ensure
        // can return an existing, even withdrawn, head under this same id.
        let observed = if let Some(row) = existing {
            row
        } else {
            let absent = ChangeWitness::absent("self-custody commitment", existing.as_ref());
            as_writer(
                WriterKind::CustodyIntent,
                with_change(absent, Self::create(pool, ctx, input, None, Some(hc_lamad))),
            )
            .await?
        };
        if observed.finished
            || observed.dht_anchor_hash.is_none()
            || !matches!(observed.state.as_str(), "created" | "active")
        {
            return Err(StorageError::InvalidInput(format!(
                "cannot ensure self-custody for {id} from state {}",
                observed.state
            )));
        }
        let outcome = if observed.state == "active" {
            EnsureCustodyOutcome::AlreadyActive
        } else {
            if observed
                .metadata
                .as_ref()
                .and_then(|meta| meta.0.get("origin"))
                .and_then(|origin| origin.as_str())
                != Some("runtime-self-stewardship")
            {
                return Err(StorageError::InvalidInput(format!(
                    "cannot activate a different producer's pledge for {id}"
                )));
            }
            let update = UpdateReaCommitmentState {
                state: "active".to_string(),
                finished: None,
                metadata_json: None,
            };
            let activates = ChangeWitness::value_moves(
                "self-custody commitment state",
                Some(&observed.state),
                "active",
            );
            let activated = as_writer(
                WriterKind::CustodyIntent,
                with_change(
                    activates,
                    Self::update_state(pool, ctx, &id, &update, None, Some(hc_lamad)),
                ),
            )
            .await?;
            if activated.state != "active"
                || activated.finished
                || activated.dht_anchor_hash.is_none()
            {
                return Err(StorageError::InvalidInput(format!(
                    "self-custody did not activate for {id}"
                )));
            }
            if created {
                EnsureCustodyOutcome::CreatedAndActivated
            } else {
                EnsureCustodyOutcome::ActivatedExisting
            }
        };

        // A re-upload produces a new immutable artifact address and therefore a
        // new commitment id. Once that successor is active, retire any older
        // live custody promise for this same provider/content identity through
        // the existing notarized state-transition path. Retrying is safe: the
        // current row is recognized above, then stale cleanup runs again.
        if let Some(content_id) = content_id.filter(|id| {
            observed
                .metadata
                .as_ref()
                .is_some_and(|meta| is_content_bundle(&meta.0, id))
        }) {
            let query = ReaCommitmentQuery {
                action: Some("custody-blob".to_string()),
                provider: Some(provider.to_string()),
                receiver: Some(provider.to_string()),
                limit: 1_000,
                ..Default::default()
            };
            let stale = {
                let mut conn = get_conn(pool)?;
                rea_commitments::list_commitments(&mut conn, ctx, &query)?
            };
            for row in stale {
                if row.finished != 0
                    || !is_stale_self_custody_pledge(
                        CustodyPledge {
                            action: &row.action,
                            provider: &row.provider,
                            receiver: &row.receiver,
                            state: &row.state,
                            metadata_json: row.metadata_json.as_deref(),
                            id: &row.id,
                        },
                        provider,
                        content_id,
                        &id,
                    )
                {
                    continue;
                }
                let cancel = UpdateReaCommitmentState {
                    state: "cancelled".to_string(),
                    finished: None,
                    metadata_json: None,
                };
                let cancels = crate::chain_write_gate::ChangeWitness::value_moves(
                    "stale self-custody pledge state",
                    Some(row.state.as_str()),
                    "cancelled",
                );
                crate::chain_write_gate::as_writer(
                    crate::chain_write_gate::WriterKind::CustodyIntent,
                    crate::chain_write_gate::with_change(
                        cancels,
                        Self::update_state(pool, ctx, &row.id, &cancel, None, Some(hc_lamad)),
                    ),
                )
                .await?;
            }
        }

        Ok(outcome)
    }

    pub async fn create(
        pool: &DbPool,
        ctx: &AppContext,
        mut input: CreateReaCommitmentInput,
        events: Option<&EventBus>,
        hc_lamad: Option<&Arc<HcClient>>,
    ) -> Result<ReaCommitmentView, StorageError> {
        // The id is fixed before any write, so an error can name it: the zome
        // answers a repeated create of one id with the entry it already has.
        let id_chosen_here = input.id.is_none();
        let id = input
            .id
            .get_or_insert_with(|| uuid::Uuid::new_v4().to_string())
            .clone();
        if input.action == PROJECT_EPR_ACTION {
            // Spec §2.4 + §4: validate BEFORE the commitment row is built.
            // (Previously this validator existed but was never invoked — the
            // doc-comment's request-time claim was aspirational.)
            let meta: serde_json::Value = input
                .metadata_json
                .as_deref()
                .map(serde_json::from_str)
                .transpose()
                .map_err(|e| StorageError::Validation(format!("metadataJson parse: {e}")))?
                .unwrap_or(serde_json::Value::Null);
            let v_input = crate::db::rea_commitments::ProjectEprValidationInput {
                url_path: meta
                    .get("urlPath")
                    .and_then(|v| v.as_str())
                    .unwrap_or("/")
                    .to_string(),
                mode: meta
                    .get("mode")
                    .cloned()
                    .and_then(|v| serde_json::from_value(v).ok())
                    .unwrap_or(ProjectionMode::Cached),
                reach: meta
                    .get("reach")
                    .and_then(|v| v.as_str())
                    .unwrap_or("commons")
                    .to_string(),
                preview_epr_ref: meta
                    .get("previewEprRef")
                    .and_then(|v| v.as_str())
                    .map(String::from),
                gate_hints: meta
                    .get("gateHints")
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
                    .unwrap_or_default(),
                dead_end: meta
                    .get("deadEnd")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                steward_direct_endpoint: meta.get("stewardDirectEndpoint").and_then(|v| {
                    if v.is_null() {
                        None
                    } else {
                        serde_json::from_value(v.clone()).ok()
                    }
                }),
                redirects_from: meta
                    .get("redirectsFrom")
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
                    .unwrap_or_default(),
                redirect_templates: meta
                    .get("redirectTemplates")
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
                    .unwrap_or_default(),
                route_claims: meta.get("routeClaims").and_then(|v| {
                    if v.is_null() {
                        None
                    } else {
                        serde_json::from_value(v.clone()).ok()
                    }
                }),
            };
            crate::db::rea_commitments::validate_project_epr_commitment(&v_input)?;

            // Re-grant supersession (spec §3.2/§3.3). When the create names a
            // predecessor, the successor is committed normally (conductor when
            // connected, diesel-direct otherwise) and the predecessor is flipped
            // to `superseded` so only the current grant serves
            // (find_active_projections excludes superseded). We PRE-VALIDATE the
            // predecessor here so a double-supersede (409) or cross-scope/provider
            // mismatch fails fast, before any conductor round-trip. The mark
            // after the successor projects does not repeat that check: of two
            // concurrent re-grants that both passed it, both successors stay.
            if let Some(predecessor_id) = input.supersedes.clone() {
                if hc_lamad.is_none() {
                    // No conductor (local-dev / degraded): the diesel-direct
                    // supersession path is the single atomic truth function.
                    let mut conn = get_conn(pool)?;
                    return Self::create_via_supersession_diesel(&mut conn, ctx, input, events);
                }
                return Self::regrant(pool, ctx, input, &predecessor_id, |input| {
                    Self::create_via_conductor(pool, ctx, input, events, hc_lamad)
                })
                .await
                .map_err(|e| e.for_caller(&id, id_chosen_here));
            }

            return Self::create_via_conductor(pool, ctx, input, events, hc_lamad)
                .await
                .map_err(|e| e.for_caller(&id, id_chosen_here));
        }
        // Soft gate: conductor round-trip when connected, diesel fallback when not.
        // custody-blob is in the elohim DNA's REA_ACTIONS vocabulary so the zome
        // accepts it; local-dev / degraded environments have no conductor and must
        // still succeed. Mishpat-discriminated actions (delegates-compute) are
        // explicitly NOT here — they need a mishpat-role client (stage-2 work).
        if CONDUCTOR_SOFT_ACTIONS.contains(&input.action.as_str()) && hc_lamad.is_some() {
            return Self::create_via_conductor(pool, ctx, input, events, hc_lamad)
                .await
                .map_err(|e| e.for_caller(&id, id_chosen_here));
        }
        // Legacy diesel-direct path — preserved for non-project-epr actions
        // pending follow-up migration. See module docs.
        let mut conn = get_conn(pool)?;
        Self::create_via_diesel(&mut conn, ctx, input, events)
    }

    /// Re-grant through the conductor: check the predecessor, `notarize` the
    /// successor, then mark the predecessor superseded. A repeat with the same
    /// successor id completes a re-grant that stopped after `notarize`.
    async fn regrant<F, Fut>(
        pool: &DbPool,
        ctx: &AppContext,
        input: CreateReaCommitmentInput,
        predecessor_id: &str,
        notarize: F,
    ) -> Result<ReaCommitmentView, CreateFailure>
    where
        F: FnOnce(CreateReaCommitmentInput) -> Fut,
        Fut: std::future::Future<Output = Result<ReaCommitmentView, CreateFailure>>,
    {
        {
            let mut conn = get_conn(pool)?;
            rea_commitments::validate_supersession(&mut conn, ctx, &input)?;
        }
        let view = notarize(input).await?;
        crate::api::with_conn_again(pool, |conn| {
            rea_commitments::mark_superseded(conn, ctx, predecessor_id)
        })
        .await
        .map_err(|e| {
            tracing::error!(
                predecessor = %predecessor_id,
                successor = %view.id,
                error = %e,
                "the predecessor of a notarized successor is not marked superseded"
            );
            CreateFailure::Unfinished(e)
        })?;
        Ok(view)
    }

    /// Diesel-direct supersession create (no conductor): the predecessor mark and
    /// successor insert happen in one transaction via
    /// `rea_commitments::create_with_supersession`. Used in local-dev / degraded
    /// environments and exercised directly by the storage unit tests.
    fn create_via_supersession_diesel(
        conn: &mut SqliteConnection,
        ctx: &AppContext,
        input: CreateReaCommitmentInput,
        events: Option<&EventBus>,
    ) -> Result<ReaCommitmentView, StorageError> {
        let commitment = rea_commitments::create_with_supersession(conn, ctx, input)?;
        if let Some(bus) = events {
            if commitment.action == PROJECT_EPR_ACTION {
                bus.emit(StorageEvent::ProjectionRegistered {
                    commitment_id: commitment.id.clone(),
                });
            }
        }
        Ok(commitment_view(commitment))
    }

    fn create_via_diesel(
        conn: &mut SqliteConnection,
        ctx: &AppContext,
        input: CreateReaCommitmentInput,
        events: Option<&EventBus>,
    ) -> Result<ReaCommitmentView, StorageError> {
        let commitment = rea_commitments::create_commitment(conn, ctx, input)?;
        if let Some(bus) = events {
            if commitment.action == PROJECT_EPR_ACTION {
                bus.emit(StorageEvent::ProjectionRegistered {
                    commitment_id: commitment.id.clone(),
                });
            }
        }
        Ok(commitment_view(commitment))
    }

    async fn create_via_conductor(
        pool: &DbPool,
        ctx: &AppContext,
        input: CreateReaCommitmentInput,
        events: Option<&EventBus>,
        hc_lamad: Option<&Arc<HcClient>>,
    ) -> Result<ReaCommitmentView, CreateFailure> {
        let hc = hc_lamad.ok_or_else(|| {
            StorageError::Conductor(
                "lamad bridge unavailable — required for anchored commitment actions".into(),
            )
        })?;

        // `create` fixed the id; the DNA wire shape requires one.
        let id = input.id.clone().ok_or_else(|| {
            StorageError::Internal("a commitment reached the conductor without an id".into())
        })?;

        let shefa_input = to_shefa_input(&id, &input);

        // 1. Round-trip through the conductor. The post-commit handler at
        //    elohim/holochain/dna/elohim/zomes/content_store/src/lib.rs:10768
        //    emits ProjectionSignal::ReaCommitmentCommitted, which the
        //    in-process signal subscriber routes to
        //    rea_projection::project_signal — upsert with dht_anchor_hash.
        // No writer label here. This commitment speaks in the voice of whoever
        // called `create`: a person's POST, the custody rotation tick, the
        // node's own self-custody. Naming it at this depth made a person's
        // write read as a machine's.
        // Notarize nothing when there is no connection to project it with.
        drop(get_conn(pool)?);
        let output_bytes = conductor_writes::call_create_rea_commitment(hc, &shefa_input)
            .await
            .map_err(CreateFailure::of_call)?;

        // The acknowledged action is a hint for the same authenticated
        // prepare/CAS path used by signals and reconciliation.
        let output = rmp_serde::from_slice::<shefa_types::ReaCommitmentOutput>(&output_bytes)
            .map_err(|e| {
                StorageError::Internal(format!(
                    "conductor returned success for create_rea_commitment but \
                     output could not be decoded as ReaCommitmentOutput: {e}"
                ))
            })
            .map_err(CreateFailure::Unfinished)?;
        let commitment = Self::project_conductor_observation(pool, ctx, hc, &output)
            .await
            .map_err(CreateFailure::Unfinished)?;

        if let Some(bus) = events {
            bus.emit(StorageEvent::ProjectionRegistered {
                commitment_id: commitment.id.clone(),
            });
        }
        Ok(commitment_view(commitment))
    }

    pub fn get_by_id(
        conn: &mut SqliteConnection,
        ctx: &AppContext,
        id: &str,
    ) -> Result<Option<ReaCommitmentView>, StorageError> {
        rea_commitments::get_commitment(conn, ctx, id).map(|opt| opt.map(commitment_view))
    }

    pub fn list(
        conn: &mut SqliteConnection,
        ctx: &AppContext,
        query: &ReaCommitmentQuery,
    ) -> Result<Vec<ReaCommitmentView>, StorageError> {
        rea_commitments::list_commitments(conn, ctx, query)
            .map(|v| v.into_iter().map(commitment_view).collect())
    }

    pub fn get_by_agent(
        conn: &mut SqliteConnection,
        ctx: &AppContext,
        agent_id: &str,
        limit: i64,
    ) -> Result<Vec<ReaCommitmentView>, StorageError> {
        rea_commitments::get_commitments_for_agent(conn, ctx, agent_id, limit)
            .map(|v| v.into_iter().map(commitment_view).collect())
    }

    /// Whether an update actually changes the commitment's lifecycle state.
    ///
    /// A PATCH to the state the row already holds (finished unchanged) is an
    /// idempotent no-op. Re-notarizing it through the conductor churns a fresh
    /// ActionHash for no semantic gain and, under projector back-pressure, sheds
    /// as 503 {"status":"catching-up"} — the genesis "Seed Custody Commitments"
    /// stage went Unstable on exactly this, a reseed re-activating already-active
    /// rows. When this returns `false` the update skips the conductor round-trip
    /// and takes the cheap diesel-direct path. An anchored project-epr terms
    /// change is independently detected and notarized even at the same state.
    fn state_transition_changes(
        existing_state: &str,
        existing_finished: bool,
        update: &UpdateReaCommitmentState,
    ) -> bool {
        existing_state != update.state || update.finished.is_some_and(|f| f != existing_finished)
    }

    fn project_epr_terms_change(
        existing_metadata: Option<&str>,
        update: &UpdateReaCommitmentState,
    ) -> Result<bool, StorageError> {
        let Some(next_metadata) = update.metadata_json.as_deref() else {
            return Ok(false);
        };
        let existing_metadata = existing_metadata.ok_or_else(|| {
            StorageError::InvalidInput(
                "project-epr current terms require existing notarized metadata".into(),
            )
        })?;
        if !shefa_types::same_commitment_metadata(
            PROJECT_EPR_ACTION,
            existing_metadata,
            next_metadata,
        )
        .map_err(StorageError::Validation)?
        {
            return Err(StorageError::Validation(
                "project-epr PATCH may change only reach and gateHints".into(),
            ));
        }
        validate_project_epr_current_terms(next_metadata)?;
        let old: serde_json::Value = serde_json::from_str(existing_metadata)
            .map_err(|e| StorageError::Validation(format!("stored metadataJson parse: {e}")))?;
        let next: serde_json::Value = serde_json::from_str(next_metadata)
            .map_err(|e| StorageError::Validation(format!("metadataJson parse: {e}")))?;
        Ok(old != next)
    }

    fn project_epr_requires_conductor(
        existing_state: &str,
        existing_finished: bool,
        existing_metadata: Option<&str>,
        anchored: bool,
        update: &UpdateReaCommitmentState,
    ) -> Result<bool, StorageError> {
        let terms_change = Self::project_epr_terms_change(existing_metadata, update)?;
        if terms_change && !anchored {
            return Err(StorageError::InvalidInput(
                "project-epr current terms require an existing notarized commitment".into(),
            ));
        }
        Ok(
            Self::state_transition_changes(existing_state, existing_finished, update)
                || terms_change,
        )
    }

    /// Update commitment state.
    ///
    /// Like `create`, branches on the underlying commitment's action: for
    /// project-epr we round-trip through the conductor's
    /// content_store::update_rea_commitment_state coordinator (Task 6 of
    /// the substrate-rea-replication-fix plan); other actions take the
    /// legacy diesel-direct path. A no-op transition (same state, finished
    /// unchanged) takes the diesel-direct path unless an anchored project-epr
    /// update also carries a permitted current-terms change.
    pub async fn update_state(
        pool: &DbPool,
        ctx: &AppContext,
        id: &str,
        update: &UpdateReaCommitmentState,
        events: Option<&EventBus>,
        hc_lamad: Option<&Arc<HcClient>>,
    ) -> Result<ReaCommitmentView, StorageError> {
        // Need to know the existing commitment's action to decide path. The
        // diesel-direct write happens on the connection that read the row; for
        // the conductor path the connection is returned before the call.
        let routed = {
            let mut conn = get_conn(pool)?;
            let existing = rea_commitments::get_commitment(&mut conn, ctx, id)?
                .ok_or_else(|| StorageError::NotFound(format!("commitment {} not found", id)))?;

            // Idempotency: round-trip the conductor for a lifecycle transition or
            // an anchored project-epr current-terms change. Immutable undertaking
            // changes fail before either persistence path.
            let state_changes =
                Self::state_transition_changes(&existing.state, existing.finished == 1, update);
            let terms_need_conductor = existing.action == PROJECT_EPR_ACTION
                && Self::project_epr_requires_conductor(
                    &existing.state,
                    existing.finished == 1,
                    existing.metadata_json.as_deref(),
                    existing.dht_anchor_hash.is_some(),
                    update,
                )?;
            // Soft gate mirrors the create path: custody-blob round-trips the conductor
            // when one is connected (so state transitions are notarized on the DHT),
            // and falls back to diesel-direct when the conductor is absent.
            // update_state_via_conductor is action-generic (calls update_rea_commitment_state
            // with {id, state, finished}), so no custody-blob-specific zome risk.
            //
            // Soft actions only round-trip the conductor for rows that were
            // conductor-created (anchored). A rung-1 diesel row has NO DHT entry —
            // routing its update to the zome would error "no commitment found";
            // SQL stays authoritative for unanchored rows.
            // The `state_changes` conjunct routes an idempotent no-op to the
            // diesel-direct path below, never the sheddable conductor write.
            let soft_needs_conductor = CONDUCTOR_SOFT_ACTIONS.contains(&existing.action.as_str())
                && existing.dht_anchor_hash.is_some() // correctness: unanchored rows have no DHT entry
                && hc_lamad.is_some()
                && state_changes;
            if terms_need_conductor || soft_needs_conductor {
                Err(existing.action)
            } else {
                // Legacy diesel-direct path (also the idempotent no-op path).
                Ok(rea_commitments::update_commitment_state(
                    &mut conn, ctx, id, update,
                )?)
            }
        };
        let commitment = match routed {
            Ok(commitment) => commitment,
            Err(action) => {
                return Self::update_state_via_conductor(
                    pool, ctx, id, &action, update, events, hc_lamad,
                )
                .await;
            }
        };
        if let Some(bus) = events {
            if commitment.action == PROJECT_EPR_ACTION && update.state == "cancelled" {
                bus.emit(StorageEvent::ProjectionRevoked {
                    commitment_id: commitment.id.clone(),
                });
            }
        }
        Ok(commitment_view(commitment))
    }

    async fn project_conductor_observation(
        pool: &DbPool,
        ctx: &AppContext,
        hc: &Arc<HcClient>,
        output: &shefa_types::ReaCommitmentOutput,
    ) -> Result<crate::db::models::ReaCommitment, StorageError> {
        use crate::db::rea_commitment_lifecycle::{self, ApplyOutcome};
        use crate::services::rea_commitment_projection;
        let id = &output.commitment.id;
        // Snapshot first, then the authority read with no connection held, then
        // the compare in `apply_prepared`.
        let expected = {
            let mut conn = get_conn(pool)?;
            rea_commitment_lifecycle::snapshot(&mut conn, ctx, id)?
        };
        let prepared =
            rea_commitment_projection::prepare(hc, id, &output.action_hash.to_string(), expected)
                .await?;
        let mut conn = get_conn(pool)?;
        if let Some(prepared) = prepared {
            if rea_commitment_projection::apply_prepared(&mut conn, ctx, prepared)?
                == ApplyOutcome::Deferred
            {
                return Err(StorageError::InvalidInput(
                    "REA projection changed during authority read; deferred".into(),
                ));
            }
        }
        rea_commitments::get_commitment(&mut conn, ctx, id)?.ok_or_else(|| {
            StorageError::InvalidInput("REA projection unavailable after conductor write".into())
        })
    }

    async fn update_state_via_conductor(
        pool: &DbPool,
        ctx: &AppContext,
        id: &str,
        action: &str,
        update: &UpdateReaCommitmentState,
        events: Option<&EventBus>,
        hc_lamad: Option<&Arc<HcClient>>,
    ) -> Result<ReaCommitmentView, StorageError> {
        let hc = hc_lamad.ok_or_else(|| {
            StorageError::Conductor(
                "lamad bridge unavailable — required for project-epr commitment updates".into(),
            )
        })?;

        let zome_input = shefa_types::UpdateReaCommitmentStateInput {
            id: id.to_string(),
            state: update.state.clone(),
            finished: update.finished,
            project_epr_current_terms_json: (action == PROJECT_EPR_ACTION)
                .then(|| update.metadata_json.clone())
                .flatten(),
        };

        // No writer label here, for the reason `create` carries none.
        let output_bytes =
            conductor_writes::call_update_rea_commitment_state(hc, &zome_input).await?;

        // Never split lifecycle and anchor writes: a delayed HTTP response
        // must not overwrite a newer signal/reconciliation observation.
        let output = rmp_serde::from_slice::<shefa_types::ReaCommitmentOutput>(&output_bytes)
            .map_err(|e| {
                StorageError::Internal(format!(
                    "conductor returned success for update_rea_commitment_state but \
                     output could not be decoded as ReaCommitmentOutput: {e}"
                ))
            })?;
        // The returned signed record is the only projection source. Never
        // overwrite metadata locally after this authority read: a delayed HTTP
        // response must not roll current terms back over a newer signal.
        let commitment = Self::project_conductor_observation(pool, ctx, hc, &output).await?;
        if action == PROJECT_EPR_ACTION {
            if let Some(requested) = update.metadata_json.as_deref() {
                let observed = commitment.metadata_json.as_deref().ok_or_else(|| {
                    StorageError::InvalidInput(
                        "conductor returned project-epr without current terms".into(),
                    )
                })?;
                require_project_epr_terms_applied(requested, observed)?;
            }
        }

        if let Some(bus) = events {
            if commitment.action == PROJECT_EPR_ACTION && commitment.state == "cancelled" {
                bus.emit(StorageEvent::ProjectionRevoked {
                    commitment_id: commitment.id.clone(),
                });
            }
        }
        Ok(commitment_view(commitment))
    }
}

/// Where a create through the conductor failed.
#[derive(Debug)]
enum CreateFailure {
    /// Before the conductor took the commitment: nothing was notarized.
    Refused(StorageError),
    /// The commitment is, or may be, notarized; this peer did not finish its
    /// own record of it.
    Unfinished(StorageError),
}

impl From<StorageError> for CreateFailure {
    fn from(error: StorageError) -> Self {
        Self::Refused(error)
    }
}

impl CreateFailure {
    /// A call that timed out may still have been committed. One shed by
    /// admission was never sent.
    fn of_call(error: StorageError) -> Self {
        let unknown = matches!(error, StorageError::Timeout(_))
            && !crate::conductor_admission::is_admission_shed(&error);
        if unknown {
            Self::Unfinished(error)
        } else {
            Self::Refused(error)
        }
    }

    /// The error the caller gets. An id this peer chose is known to nobody
    /// else, and a repeat without it would notarize a second commitment, so the
    /// error names it. A caller that chose the id keeps the original error.
    fn for_caller(self, id: &str, id_chosen_here: bool) -> StorageError {
        match self {
            Self::Refused(error) => error,
            Self::Unfinished(error) => {
                tracing::error!(
                    commitment = %id,
                    error = %error,
                    "commitment notarized but not fully recorded here; a repeat with its id completes it"
                );
                if id_chosen_here {
                    StorageError::Internal(format!(
                        "commitment {id} may already be notarized, but this peer did not \
                         finish recording it; repeat the request with id {id}"
                    ))
                } else {
                    error
                }
            }
        }
    }
}

/// Bridge the storage-layer input shape (Option<String> id, single-string
/// scope fields, includes medium_of_exchange_id) to the DNA wire shape
/// (required id, Vec<String> scope fields, no medium_of_exchange_id).
///
/// For project-epr action specifically, the dropped fields
/// (medium_of_exchange_id, resource_conforms_to) are not used — verified
/// by reading the seed-projections.ts canonical payload shape.
fn to_shefa_input(
    id: &str,
    storage: &CreateReaCommitmentInput,
) -> shefa_types::CreateReaCommitmentInput {
    shefa_types::CreateReaCommitmentInput {
        id: id.to_string(),
        action: storage.action.clone(),
        provider: storage.provider.clone(),
        receiver: storage.receiver.clone(),
        resource_classified_as: storage
            .resource_classified_as
            .clone()
            .map(|s| vec![s])
            .unwrap_or_default(),
        resource_quantity_value: storage.resource_quantity_value.map(|v| v as f64),
        resource_quantity_unit: storage.resource_quantity_unit.clone(),
        effort_quantity_value: storage.effort_quantity_value.map(|v| v as f64),
        effort_quantity_unit: storage.effort_quantity_unit.clone(),
        has_beginning: storage.has_beginning.clone(),
        has_end: storage.has_end.clone(),
        due: storage.due.clone(),
        clause_of: storage.clause_of.clone(),
        in_scope_of: storage
            .in_scope_of
            .clone()
            .map(|s| vec![s])
            .unwrap_or_default(),
        note: storage.note.clone(),
        metadata_json: storage.metadata_json.clone(),
    }
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::test_pool;
    use diesel::Connection;
    use diesel_migrations::{embed_migrations, EmbeddedMigrations, MigrationHarness};

    const MIGRATIONS: EmbeddedMigrations = embed_migrations!("migrations");

    // -------------------------------------------------------------------
    // is_stale_self_custody_pledge — pure predicate, no conductor needed
    // -------------------------------------------------------------------

    const SELF_AGENT: &str = "uhCAk-self";
    const OTHER_AGENT: &str = "uhCAk-other";
    const CONTENT_ID: &str = "content-abc123";
    const CURRENT_ID: &str = "custody-blob-current";
    const ROW_ID: &str = "custody-blob-older";

    fn metadata_for(content_id: &str) -> String {
        serde_json::json!({ "contentId": content_id }).to_string()
    }

    #[test]
    fn exact_content_match_is_stale() {
        let meta = metadata_for(CONTENT_ID);
        assert!(is_stale_self_custody_pledge(
            CustodyPledge {
                action: "custody-blob",
                provider: SELF_AGENT,
                receiver: SELF_AGENT,
                state: "active",
                metadata_json: Some(&meta),
                id: ROW_ID
            },
            SELF_AGENT,
            CONTENT_ID,
            CURRENT_ID
        ));
    }

    #[test]
    fn replacing_content_preserves_the_server_sibling_and_unknown_roles() {
        for (role, stale) in [("content", true), ("ssr-server", false), ("unknown", false)] {
            let meta = serde_json::json!({
                "contentId": CONTENT_ID,
                "artifactRole": role,
            })
            .to_string();
            assert_eq!(
                is_stale_self_custody_pledge(
                    CustodyPledge {
                        action: "custody-blob",
                        provider: SELF_AGENT,
                        receiver: SELF_AGENT,
                        state: "active",
                        metadata_json: Some(&meta),
                        id: ROW_ID,
                    },
                    SELF_AGENT,
                    CONTENT_ID,
                    CURRENT_ID,
                ),
                stale
            );
        }
    }

    #[test]
    fn different_content_id_is_not_stale() {
        let meta = metadata_for("content-other");
        assert!(!is_stale_self_custody_pledge(
            CustodyPledge {
                action: "custody-blob",
                provider: SELF_AGENT,
                receiver: SELF_AGENT,
                state: "active",
                metadata_json: Some(&meta),
                id: ROW_ID
            },
            SELF_AGENT,
            CONTENT_ID,
            CURRENT_ID
        ));
    }

    #[test]
    fn missing_metadata_fails_closed() {
        assert!(!is_stale_self_custody_pledge(
            CustodyPledge {
                action: "custody-blob",
                provider: SELF_AGENT,
                receiver: SELF_AGENT,
                state: "active",
                metadata_json: None,
                id: ROW_ID
            },
            SELF_AGENT,
            CONTENT_ID,
            CURRENT_ID
        ));
    }

    #[test]
    fn unparseable_metadata_fails_closed() {
        assert!(!is_stale_self_custody_pledge(
            CustodyPledge {
                action: "custody-blob",
                provider: SELF_AGENT,
                receiver: SELF_AGENT,
                state: "active",
                metadata_json: Some("not-json{"),
                id: ROW_ID
            },
            SELF_AGENT,
            CONTENT_ID,
            CURRENT_ID
        ));
    }

    #[test]
    fn current_id_is_never_stale() {
        let meta = metadata_for(CONTENT_ID);
        assert!(!is_stale_self_custody_pledge(
            CustodyPledge {
                action: "custody-blob",
                provider: SELF_AGENT,
                receiver: SELF_AGENT,
                state: "active",
                metadata_json: Some(&meta),
                id: CURRENT_ID
            },
            SELF_AGENT,
            CONTENT_ID,
            CURRENT_ID
        ));
    }

    #[test]
    fn already_cancelled_is_not_stale() {
        let meta = metadata_for(CONTENT_ID);
        assert!(!is_stale_self_custody_pledge(
            CustodyPledge {
                action: "custody-blob",
                provider: SELF_AGENT,
                receiver: SELF_AGENT,
                state: "cancelled",
                metadata_json: Some(&meta),
                id: ROW_ID
            },
            SELF_AGENT,
            CONTENT_ID,
            CURRENT_ID
        ));
    }

    #[test]
    fn already_superseded_is_not_stale() {
        let meta = metadata_for(CONTENT_ID);
        assert!(!is_stale_self_custody_pledge(
            CustodyPledge {
                action: "custody-blob",
                provider: SELF_AGENT,
                receiver: SELF_AGENT,
                state: "superseded",
                metadata_json: Some(&meta),
                id: ROW_ID
            },
            SELF_AGENT,
            CONTENT_ID,
            CURRENT_ID
        ));
    }

    #[test]
    fn different_provider_is_not_stale() {
        let meta = metadata_for(CONTENT_ID);
        assert!(!is_stale_self_custody_pledge(
            CustodyPledge {
                action: "custody-blob",
                provider: OTHER_AGENT,
                receiver: SELF_AGENT,
                state: "active",
                metadata_json: Some(&meta),
                id: ROW_ID
            },
            SELF_AGENT,
            CONTENT_ID,
            CURRENT_ID
        ));
    }

    #[test]
    fn different_receiver_is_not_stale() {
        let meta = metadata_for(CONTENT_ID);
        assert!(!is_stale_self_custody_pledge(
            CustodyPledge {
                action: "custody-blob",
                provider: SELF_AGENT,
                receiver: OTHER_AGENT,
                state: "active",
                metadata_json: Some(&meta),
                id: ROW_ID
            },
            SELF_AGENT,
            CONTENT_ID,
            CURRENT_ID
        ));
    }

    #[test]
    fn non_custody_blob_action_is_not_stale() {
        let meta = metadata_for(CONTENT_ID);
        assert!(!is_stale_self_custody_pledge(
            CustodyPledge {
                action: "replicates-commons",
                provider: SELF_AGENT,
                receiver: SELF_AGENT,
                state: "active",
                metadata_json: Some(&meta),
                id: ROW_ID
            },
            SELF_AGENT,
            CONTENT_ID,
            CURRENT_ID
        ));
    }

    fn setup_conn() -> diesel::SqliteConnection {
        let mut conn = diesel::SqliteConnection::establish(":memory:").expect("in-memory SQLite");
        conn.run_pending_migrations(MIGRATIONS).expect("migrations");
        conn
    }

    #[test]
    fn commitment_view_preserves_bare_and_json_list_classifications() {
        let mut conn = setup_conn();
        let ctx = crate::db::context::AppContext::default_lamad();
        let cases = [
            ("bare", "class-a", vec!["class-a".to_string()]),
            (
                "json-list",
                r#"["class-a","class-b"]"#,
                vec!["class-a".to_string(), "class-b".to_string()],
            ),
        ];

        for (id, stored, expected) in cases {
            let commitment = rea_commitments::create_commitment(
                &mut conn,
                &ctx,
                CreateReaCommitmentInput {
                    id: Some(id.to_string()),
                    action: "provide".to_string(),
                    provider: "agent:provider".to_string(),
                    receiver: "agent:receiver".to_string(),
                    resource_classified_as: Some(stored.to_string()),
                    ..Default::default()
                },
            )
            .expect("commitment row");

            assert_eq!(
                commitment_view(commitment).resource_classified_as,
                Some(expected),
                "stored form {id} should retain its classifications in the view"
            );
        }
    }

    /// Soft gate regression guard: custody-blob without a conductor must succeed
    /// diesel-direct, preserving pre-gate behavior in local-dev / degraded
    /// environments. This is the primary invariant for the soft-gate extension
    /// (household formation spec §5.3).
    ///
    /// Asserts:
    /// - `create` returns `Ok` with the expected action
    /// - the persisted row has `dht_anchor_hash IS NULL` (diesel path, unanchored)
    #[tokio::test]
    async fn custody_blob_routes_diesel_when_no_conductor() {
        let pool = test_pool();
        let ctx = crate::db::context::AppContext::default_lamad();

        let input = CreateReaCommitmentInput {
            id: Some("custody-blob-test01".to_string()),
            action: "custody-blob".to_string(),
            provider: "12D3KooWAAAA".to_string(),
            receiver: "12D3KooWBBBB".to_string(),
            ..Default::default()
        };

        // hc_lamad = None → soft gate must fall through to diesel-direct
        let result = ReaCommitmentService::create(&pool, &ctx, input, None, None).await;
        assert!(result.is_ok(), "expected Ok, got: {:?}", result.err());

        let view = result.unwrap();
        assert_eq!(view.action, "custody-blob");

        // Confirm the row is diesel-direct (no DHT anchor)
        let row =
            rea_commitments::get_commitment(&mut pool.get().unwrap(), &ctx, "custody-blob-test01")
                .expect("db query")
                .expect("row present");
        assert!(
            row.dht_anchor_hash.is_none(),
            "diesel path must leave dht_anchor_hash unset, got: {:?}",
            row.dht_anchor_hash
        );
    }

    /// Regression guard: `update_state` for an unanchored custody-blob row must
    /// stay diesel-authoritative — even if a conductor were present, the zome
    /// has no DHT entry for it and would error "no commitment found".
    ///
    /// Asserts:
    /// - `update_state` returns `Ok` with the updated state
    /// - `dht_anchor_hash` remains `None` (row stays unanchored / diesel path)
    #[tokio::test]
    async fn custody_blob_update_state_stays_diesel_for_unanchored_rows() {
        let pool = test_pool();
        let ctx = crate::db::context::AppContext::default_lamad();

        // Create a custody-blob commitment via the service with hc=None (diesel, unanchored).
        let input = CreateReaCommitmentInput {
            id: Some("custody-blob-test02".to_string()),
            action: "custody-blob".to_string(),
            provider: "12D3KooWAAAA".to_string(),
            receiver: "12D3KooWBBBB".to_string(),
            ..Default::default()
        };
        let create_result = ReaCommitmentService::create(&pool, &ctx, input, None, None).await;
        assert!(
            create_result.is_ok(),
            "create expected Ok, got: {:?}",
            create_result.err()
        );

        // Call update_state with hc=None (the hc=Some + unanchored case cannot be
        // constructed without a live conductor; the anchor-condition is covered by
        // code review + this diesel-path regression guard).
        let update = UpdateReaCommitmentState {
            state: "active".to_string(),
            finished: None,
            metadata_json: None,
        };
        let update_result = ReaCommitmentService::update_state(
            &pool,
            &ctx,
            "custody-blob-test02",
            &update,
            None,
            None, // hc_lamad = None
        )
        .await;
        assert!(
            update_result.is_ok(),
            "update_state expected Ok, got: {:?}",
            update_result.err()
        );
        let view = update_result.unwrap();
        assert_eq!(view.state, "active", "state should be updated");

        // Confirm the row remains unanchored (diesel path, no DHT entry).
        let row =
            rea_commitments::get_commitment(&mut pool.get().unwrap(), &ctx, "custody-blob-test02")
                .expect("db query")
                .expect("row present");
        assert!(
            row.dht_anchor_hash.is_none(),
            "unanchored row must stay unanchored after update_state, got: {:?}",
            row.dht_anchor_hash
        );
    }

    /// Build the seeder-shaped project-epr body for a service supersession test.
    fn project_epr_input(
        id: &str,
        with_grant: bool,
        supersedes: Option<&str>,
    ) -> CreateReaCommitmentInput {
        let route_claims = if with_grant {
            serde_json::json!({
                "schemaVersion": 1, "claimsManifestCid": null,
                "claims": [{ "contentType": "path", "template": "path/{id}",
                             "fragments": { "step": "path/{id}/step/{n}" } }]
            })
        } else {
            serde_json::Value::Null
        };
        let metadata = serde_json::json!({
            "urlPath": "/lamad", "mode": "cached", "reach": "commons",
            "baseHref": "/lamad/", "entryFile": "index.html",
            "redirectsFrom": [], "previewEprRef": null, "gateHints": [],
            "deadEnd": false, "stewardDirectEndpoint": null,
            "routeClaims": route_claims, "redirectTemplates": [],
            "supersedes": supersedes,
        });
        CreateReaCommitmentInput {
            id: Some(id.to_string()),
            action: PROJECT_EPR_ACTION.to_string(),
            provider: "12D3KooWSteward".to_string(),
            receiver: "12D3KooWSteward".to_string(),
            in_scope_of: Some("doorway:alpha-elohim-host|epr:lamad-spa".to_string()),
            note: Some("Project lamad-spa at /lamad".to_string()),
            metadata_json: Some(metadata.to_string()),
            supersedes: supersedes.map(String::from),
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn unanchored_project_epr_terms_change_refuses_without_mutating_the_row() {
        let pool = test_pool();
        let ctx = crate::db::context::AppContext::default_lamad();
        let input = project_epr_input("unanchored-terms", false, None);
        rea_commitments::create_commitment(&mut pool.get().unwrap(), &ctx, input).unwrap();
        let before =
            rea_commitments::get_commitment(&mut pool.get().unwrap(), &ctx, "unanchored-terms")
                .unwrap()
                .unwrap();
        let mut metadata: serde_json::Value =
            serde_json::from_str(before.metadata_json.as_deref().unwrap()).unwrap();
        metadata["reach"] = serde_json::json!("local");
        metadata["gateHints"] = serde_json::json!([
            {"eprRef":"collective:dowell", "relation":"membershipPrerequisite"}
        ]);
        let update = UpdateReaCommitmentState {
            state: before.state.clone(),
            finished: None,
            metadata_json: Some(metadata.to_string()),
        };
        assert!(ReaCommitmentService::update_state(
            &pool,
            &ctx,
            "unanchored-terms",
            &update,
            None,
            None,
        )
        .await
        .is_err());
        let after =
            rea_commitments::get_commitment(&mut pool.get().unwrap(), &ctx, "unanchored-terms")
                .unwrap()
                .unwrap();
        assert_eq!(after.metadata_json, before.metadata_json);
        assert_eq!(after.dht_anchor_hash, None);
    }

    /// Service re-grant path (no conductor): a project-epr create carrying
    /// `supersedes` routes through the diesel-direct supersession path, marks
    /// the grant-less predecessor superseded, and the active set returns only
    /// the grant-bearing successor. Mirrors the live-alpha re-grant gap fix at
    /// the service boundary the HTTP handler invokes.
    #[tokio::test]
    async fn service_regrant_supersedes_via_diesel_when_no_conductor() {
        let pool = test_pool();
        let ctx = crate::db::context::AppContext::default_lamad();

        // Seed the grant-less predecessor at the DB layer — this reproduces the
        // live-alpha shape (the row was seeded earlier; a plain project-epr
        // create requires a conductor, but the supersession path does not).
        let pred = project_epr_input("svc-pred", false, None);
        rea_commitments::create_commitment(&mut pool.get().unwrap(), &ctx, pred)
            .expect("predecessor seed");

        // Re-grant: supersede with a grant-bearing successor.
        let succ = project_epr_input("svc-succ", true, Some("svc-pred"));
        let view = ReaCommitmentService::create(&pool, &ctx, succ, None, None)
            .await
            .expect("supersession create");
        assert_eq!(view.id, "svc-succ");

        // Predecessor is superseded; only the successor is active and carries the grant.
        let pred_row = rea_commitments::get_commitment(&mut pool.get().unwrap(), &ctx, "svc-pred")
            .unwrap()
            .unwrap();
        assert_eq!(pred_row.state, rea_commitments::SUPERSEDED_STATE);

        let active = rea_commitments::find_active_projections(
            &mut pool.get().unwrap(),
            &ctx,
            "alpha-elohim-host",
        )
        .unwrap();
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].commitment_id, "svc-succ");
        assert!(active[0].route_claims.is_some(), "successor carries grant");
    }

    /// Service double-supersede is rejected (first-write-wins) with a 409-mapped
    /// AlreadyExists error.
    #[tokio::test]
    async fn service_double_supersede_rejected() {
        let pool = test_pool();
        let ctx = crate::db::context::AppContext::default_lamad();

        rea_commitments::create_commitment(
            &mut pool.get().unwrap(),
            &ctx,
            project_epr_input("svc2-pred", false, None),
        )
        .expect("predecessor seed");
        ReaCommitmentService::create(
            &pool,
            &ctx,
            project_epr_input("svc2-s1", true, Some("svc2-pred")),
            None,
            None,
        )
        .await
        .unwrap();

        let err = ReaCommitmentService::create(
            &pool,
            &ctx,
            project_epr_input("svc2-s2", true, Some("svc2-pred")),
            None,
            None,
        )
        .await
        .expect_err("second supersede must reject");
        assert!(
            matches!(err, StorageError::AlreadyExists(_)),
            "expected AlreadyExists (409), got {err:?}"
        );
    }

    /// Stands in for the conductor: one entry per id, as the zome keeps it, and
    /// its projected row.
    fn notarize_once(
        pool: &DbPool,
        ctx: &AppContext,
        input: CreateReaCommitmentInput,
    ) -> ReaCommitmentView {
        let mut conn = pool.get().unwrap();
        let id = input.id.clone().expect("the id is fixed before the call");
        let row = match rea_commitments::get_commitment(&mut conn, ctx, &id).unwrap() {
            Some(row) => row,
            None => rea_commitments::create_commitment(&mut conn, ctx, input).unwrap(),
        };
        commitment_view(row)
    }

    /// A re-grant that lost its connection after the successor was notarized is
    /// completed by a repeat with the id its error names.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_repeat_with_the_named_id_completes_a_regrant() {
        use diesel::r2d2::{ConnectionManager, Pool};
        let pool: DbPool = Pool::builder()
            .max_size(1)
            .connection_timeout(std::time::Duration::from_secs(2))
            .build(ConnectionManager::new(":memory:"))
            .unwrap();
        crate::db::run_migrations(&pool).unwrap();
        let ctx = crate::db::context::AppContext::default_lamad();
        rea_commitments::create_commitment(
            &mut pool.get().unwrap(),
            &ctx,
            project_epr_input("again-pred", false, None),
        )
        .unwrap();
        let regrant = project_epr_input("again-succ", true, Some("again-pred"));

        // The only connection is taken while the successor is notarized.
        let mut taken = None;
        let failure =
            ReaCommitmentService::regrant(&pool, &ctx, regrant.clone(), "again-pred", |input| {
                let view = notarize_once(&pool, &ctx, input);
                taken = Some(pool.get().unwrap());
                async { Ok(view) }
            })
            .await
            .expect_err("the predecessor cannot be marked");
        drop(taken);
        let named = failure.for_caller("again-succ", true).to_string();
        assert!(named.contains("again-succ"), "{named}");

        ReaCommitmentService::regrant(&pool, &ctx, regrant, "again-pred", |input| {
            let view = notarize_once(&pool, &ctx, input);
            async { Ok(view) }
        })
        .await
        .expect("the repeat completes the re-grant");
        let mut conn = pool.get().unwrap();
        let predecessor = rea_commitments::get_commitment(&mut conn, &ctx, "again-pred")
            .unwrap()
            .unwrap();
        assert_eq!(predecessor.state, rea_commitments::SUPERSEDED_STATE);
        let active =
            rea_commitments::find_active_projections(&mut conn, &ctx, "alpha-elohim-host").unwrap();
        let active: Vec<_> = active.iter().map(|p| p.commitment_id.as_str()).collect();
        assert_eq!(active, ["again-succ"]);
    }

    /// Only a failure after the conductor may have the commitment names an id,
    /// and only an id the caller does not know.
    #[test]
    fn a_create_failure_names_the_id_only_when_a_repeat_needs_it() {
        let lost = || StorageError::Connection("no database connection".into());
        let named = CreateFailure::Unfinished(lost()).for_caller("c-1", true);
        assert!(named.to_string().contains("id c-1"), "{named}");
        assert!(matches!(
            CreateFailure::Unfinished(lost()).for_caller("c-1", false),
            StorageError::Connection(_)
        ));
        assert!(matches!(
            CreateFailure::Refused(lost()).for_caller("c-1", true),
            StorageError::Connection(_)
        ));
        assert!(matches!(
            CreateFailure::of_call(StorageError::Timeout("zome call timed out".into())),
            CreateFailure::Unfinished(_)
        ));
        assert!(matches!(
            CreateFailure::of_call(StorageError::Conductor("refused".into())),
            CreateFailure::Refused(_)
        ));
    }

    /// Validates that `shefa_types::Commitment` (the entry field inside
    /// `ReaCommitmentOutput`) round-trips through MessagePack encoding+decoding.
    ///
    /// This exercises the field shapes the eager-projection decode path depends
    /// on: `create_via_conductor` and `update_state_via_conductor` decode the
    /// full `ReaCommitmentOutput` then access `.commitment` fields. If a field
    /// name drifted between the zome entry type and this types crate, the decode
    /// would return empty/default values silently. This test catches that at
    /// compile+test time.
    ///
    /// Note: `ReaCommitmentOutput` itself contains `ActionHash` (a holo_hash
    /// type with validated prefix bytes); we test the inner `Commitment` entry
    /// separately since `ActionHash` construction requires correct prefix bytes
    /// that vary by hash type. The conductor msgpack integration that exercises
    /// the full `Output` type lives in the sweettest suite.
    #[test]
    fn rea_commitment_entry_msgpack_roundtrip() {
        let original = shefa_types::Commitment {
            id: "doorway:alpha|epr:lamad-spa".to_string(),
            action: "project-epr".to_string(),
            provider: "doorway:alpha-elohim-host".to_string(),
            receiver: "epr:lamad-spa".to_string(),
            resource_conforms_to: None,
            resource_inventoried_as: None,
            resource_classified_as_json: "[]".to_string(),
            resource_quantity_value: None,
            resource_quantity_unit: None,
            effort_quantity_value: None,
            effort_quantity_unit: None,
            has_point_in_time: None,
            has_beginning: None,
            has_end: None,
            due: None,
            clause_of: None,
            agreed_in: None,
            input_of: None,
            output_of: None,
            satisfies: None,
            in_scope_of_json: "[\"doorway:alpha-elohim-host|epr:lamad-spa\"]".to_string(),
            finished: false,
            state: "proposed".to_string(),
            note: None,
            metadata_json: "{}".to_string(),
            created_at: "2026-05-29T00:00:00Z".to_string(),
            updated_at: "2026-05-29T00:00:00Z".to_string(),
        };

        let bytes = rmp_serde::to_vec_named(&original).expect("encode Commitment");
        let decoded: shefa_types::Commitment =
            rmp_serde::from_slice(&bytes).expect("decode Commitment");

        assert_eq!(decoded.id, original.id);
        assert_eq!(decoded.action, original.action);
        assert_eq!(decoded.state, original.state);
        assert_eq!(decoded.in_scope_of_json, original.in_scope_of_json);
        assert_eq!(decoded.metadata_json, original.metadata_json);
    }

    /// Validates that `lamad_types::Content` (the entry field inside
    /// `ContentOutput`) round-trips through MessagePack.
    ///
    /// Same rationale as `rea_commitment_entry_msgpack_roundtrip` — tests the
    /// inner entry struct that the eager projection path maps into
    /// `ContentProjectionPatch`, without needing to construct `ActionHash`.
    #[test]
    fn content_entry_msgpack_roundtrip() {
        let original = lamad_types::Content {
            id: "elohim-host-landing".to_string(),
            content_type: "html5-app".to_string(),
            title: "Elohim Host Landing".to_string(),
            description: "SPA bundle".to_string(),
            summary: None,
            content: "".to_string(),
            content_format: "html5-app".to_string(),
            tags: vec!["landing".to_string()],
            source_path: None,
            related_node_ids: vec![],
            author_id: None,
            reach: "commons".to_string(),
            trust_score: 1.0,
            estimated_minutes: None,
            thumbnail_url: None,
            metadata_json: "{}".to_string(),
            created_at: "2026-05-29T00:00:00Z".to_string(),
            updated_at: "2026-05-29T00:00:00Z".to_string(),
            schema_version: 1,
            validation_status: "Valid".to_string(),
            blob_cid: Some(
                "bafkr4igzdylhmq4rythogpcv6upov3znvbufxh6dbjd3rh5cb6iyqvli4u".to_string(),
            ),
            content_size_bytes: Some(4096),
        };

        let bytes = rmp_serde::to_vec_named(&original).expect("encode Content");
        let decoded: lamad_types::Content = rmp_serde::from_slice(&bytes).expect("decode Content");

        assert_eq!(decoded.id, original.id);
        assert_eq!(decoded.blob_cid, original.blob_cid);
        assert_eq!(decoded.content_size_bytes, original.content_size_bytes);
        assert_eq!(decoded.metadata_json, original.metadata_json);
        assert_eq!(decoded.tags, original.tags);
    }

    /// Validates the field mapping from `shefa_types::Commitment` (output entry)
    /// to `db::rea_commitments::CreateReaCommitmentInput` (projection input)
    /// matches the signal handler's mapping in rea_projection.rs exactly:
    /// parse_json_strings + first_or_none for multi-value fields, f64→f32 cast.
    #[test]
    fn commitment_output_to_projection_input_field_mapping() {
        let c = shefa_types::Commitment {
            id: "test-commit-001".to_string(),
            action: "project-epr".to_string(),
            provider: "doorway:test".to_string(),
            receiver: "epr:test-app".to_string(),
            resource_conforms_to: None,
            resource_inventoried_as: None,
            resource_classified_as_json: "[\"class-a\"]".to_string(),
            resource_quantity_value: Some(1.5),
            resource_quantity_unit: Some("hours".to_string()),
            effort_quantity_value: None,
            effort_quantity_unit: None,
            has_point_in_time: None,
            has_beginning: Some("2026-05-29T00:00:00Z".to_string()),
            has_end: None,
            due: None,
            clause_of: None,
            agreed_in: None,
            input_of: None,
            output_of: None,
            satisfies: None,
            in_scope_of_json: "[\"doorway:test|epr:test-app\",\"extra\"]".to_string(),
            finished: false,
            state: "proposed".to_string(),
            note: Some("test note".to_string()),
            metadata_json: "{\"key\":\"val\"}".to_string(),
            created_at: "2026-05-29T00:00:00Z".to_string(),
            updated_at: "2026-05-29T00:00:00Z".to_string(),
        };

        // Mirror the mapping from create_via_conductor
        let classified = first_or_none(parse_json_strings(Some(&c.resource_classified_as_json)));
        let in_scope_of = first_or_none(parse_json_strings(Some(&c.in_scope_of_json)));
        let input = CreateReaCommitmentInput {
            id: Some(c.id.clone()),
            action: c.action.clone(),
            provider: c.provider.clone(),
            receiver: c.receiver.clone(),
            resource_conforms_to: c.resource_conforms_to.clone(),
            resource_classified_as: classified,
            resource_quantity_value: c.resource_quantity_value.map(|v| v as f32),
            resource_quantity_unit: c.resource_quantity_unit.clone(),
            effort_quantity_value: c.effort_quantity_value.map(|v| v as f32),
            effort_quantity_unit: c.effort_quantity_unit.clone(),
            has_beginning: c.has_beginning.clone(),
            has_end: c.has_end.clone(),
            due: c.due.clone(),
            clause_of: c.clause_of.clone(),
            in_scope_of,
            medium_of_exchange_id: None,
            note: c.note.clone(),
            metadata_json: Some(c.metadata_json.clone()),
            supersedes: None,
            // The committed entry's own standing (2026-09-12): no projection
            // path may hardcode a birth state when the record carries one.
            state: Some(c.state.clone()),
        };

        assert_eq!(input.id.as_deref(), Some("test-commit-001"));
        assert_eq!(input.action, "project-epr");
        // first_or_none picks the first non-empty from the JSON array
        assert_eq!(input.resource_classified_as.as_deref(), Some("class-a"));
        assert_eq!(
            input.in_scope_of.as_deref(),
            Some("doorway:test|epr:test-app")
        );
        // f64 → f32 cast
        assert!((input.resource_quantity_value.unwrap() - 1.5_f32).abs() < 1e-5);
        assert_eq!(input.note.as_deref(), Some("test note"));
        assert_eq!(input.medium_of_exchange_id, None);
    }

    // -------------------------------------------------------------------------
    // Idempotent state-transition detection — a PATCH to the state the row
    // already holds must NOT re-enter the conductor notarization write path
    // (which churns a fresh ActionHash for no gain and, under projector
    // back-pressure, sheds as 503 catching-up — the genesis custody-seed
    // Unstable). `state_transition_changes` is the guard that routes no-op
    // updates to the cheap diesel-direct path instead.
    // -------------------------------------------------------------------------

    fn upd(state: &str, finished: Option<bool>) -> UpdateReaCommitmentState {
        UpdateReaCommitmentState {
            state: state.to_string(),
            finished,
            metadata_json: None,
        }
    }

    #[test]
    fn same_state_no_finished_change_is_a_noop() {
        assert!(!ReaCommitmentService::state_transition_changes(
            "active",
            false,
            &upd("active", None)
        ));
    }

    #[test]
    fn different_state_is_a_real_change() {
        assert!(ReaCommitmentService::state_transition_changes(
            "proposed",
            false,
            &upd("active", None)
        ));
    }

    #[test]
    fn same_state_with_finished_flip_is_a_real_change() {
        assert!(ReaCommitmentService::state_transition_changes(
            "active",
            false,
            &upd("active", Some(true))
        ));
    }

    #[test]
    fn same_state_and_same_finished_is_a_noop() {
        assert!(!ReaCommitmentService::state_transition_changes(
            "active",
            false,
            &upd("active", Some(false))
        ));
    }

    #[test]
    fn same_state_project_epr_current_terms_change_requires_notarization() {
        let old = serde_json::json!({
            "urlPath": "/garden", "mode": "cached", "reach": "commons", "gateHints": []
        })
        .to_string();
        let update = UpdateReaCommitmentState {
            state: "active".into(),
            finished: None,
            metadata_json: Some(
                serde_json::json!({
                    "urlPath": "/garden", "mode": "cached", "reach": "local",
                    "gateHints": [{"eprRef":"collective:dowell", "relation":"membershipPrerequisite"}]
                })
                .to_string(),
            ),
        };
        assert!(ReaCommitmentService::project_epr_requires_conductor(
            "active",
            false,
            Some(&old),
            true,
            &update
        )
        .unwrap());
        assert!(ReaCommitmentService::project_epr_requires_conductor(
            "active",
            false,
            Some(&old),
            false,
            &update
        )
        .is_err());
    }

    #[test]
    fn project_epr_current_terms_cannot_change_the_undertaking() {
        let old = r#"{"urlPath":"/garden","mode":"cached","reach":"commons"}"#;
        let update = UpdateReaCommitmentState {
            state: "active".into(),
            finished: None,
            metadata_json: Some(
                r#"{"urlPath":"/other","mode":"cached","reach":"local","gateHints":[{"eprRef":"collective:dowell","relation":"membershipPrerequisite"}]}"#.into(),
            ),
        };
        assert!(ReaCommitmentService::project_epr_terms_change(Some(old), &update).is_err());
    }

    #[test]
    fn project_epr_update_refuses_a_coordinator_that_ignored_current_terms() {
        let requested = r#"{"reach":"local","gateHints":[{"relation":"membershipPrerequisite","eprRef":"collective:dowell"}]}"#;
        let same_semantics = r#"{"gateHints":[{"eprRef":"collective:dowell","relation":"membershipPrerequisite"}],"reach":"local"}"#;
        assert!(require_project_epr_terms_applied(requested, same_semantics).is_ok());
        assert!(require_project_epr_terms_applied(
            requested,
            r#"{"reach":"commons","gateHints":[]}"#
        )
        .is_err());
    }

    #[test]
    fn runtime_custody_input_uses_exact_manifest_address_and_shared_id() {
        let input = build_custody_blob_input(
            &elohim_epr::address::ByteCid::parse(
                "bafkr4id7yr5s7was2aibyohjvzbhpwzoaruk7yiuex2dy5hshpjaf2vmo4",
            )
            .unwrap(),
            4096,
            "uhCAk-self",
            "uhCAk-self",
            Some("elohim-host-landing"),
            "runtime-self-stewardship",
        );
        assert_eq!(
            input.id.as_deref(),
            Some(deterministic_custody_id(
                "uhCAk-self",
                "uhCAk-self",
                "bafkr4id7yr5s7was2aibyohjvzbhpwzoaruk7yiuex2dy5hshpjaf2vmo4"
            ))
            .as_deref()
        );
        assert_eq!(
            input.resource_classified_as.as_deref(),
            Some("bafkr4id7yr5s7was2aibyohjvzbhpwzoaruk7yiuex2dy5hshpjaf2vmo4")
        );
        assert_eq!(input.resource_quantity_value, Some(4096.0));
        assert_eq!(input.resource_quantity_unit.as_deref(), Some("B"));
        let metadata: serde_json::Value =
            serde_json::from_str(input.metadata_json.as_deref().unwrap()).unwrap();
        assert_eq!(metadata["contentId"], "elohim-host-landing");
        assert_eq!(metadata["artifactRole"], "content");
        assert_eq!(metadata["consentBasis"], "node-self-stewardship-placement");
    }

    #[test]
    fn runtime_custody_id_changes_with_the_exact_artifact_address() {
        let browser = deterministic_custody_id(
            "uhCAk-self",
            "uhCAk-self",
            "bafkr4ibmdgpenv3fqaejon6uhzwxkret72mezrxhn356k7eogjqjzaaimi",
        );
        let server = deterministic_custody_id(
            "uhCAk-self",
            "uhCAk-self",
            "bafkr4iefvth2jsdt7a22dqadp4ygyw2qhs65dirv6k775is65geyeaaf4m",
        );
        assert_ne!(browser, server);
    }
}
