//! Apply vehicles — turning a [`VerifiedRelease`] into a running change.
//!
//! Rung 5's second half (T4, `task-release-apply-vehicles`; design
//! `genesis/docs/superpowers/specs/2026-09-01-runtime-artifacts-elected-content-design.md`
//! §6 step 4 and §9). T3 landed the half that SEES and JUDGES; this is the half
//! that ACTS.
//!
//! # This module invents nothing
//!
//! Every vehicle here already existed and was already proven before the
//! controller did:
//!
//! | class | vehicle | the machinery it routes to |
//! |---|---|---|
//! | `coordinator-bundle` | [`CoordinatorBundleVehicle`] | `happ_manager::sync_coordinators_report` — the exact in-process fn behind `POST /admin/coordinators/sync` (rung 1) |
//! | `config-epr` | [`ConfigEprVehicle`] | the rung-4 watched runtime-config file + [`crate::runtime_config::reload_now`] |
//! | `storage-binary` | [`StorageBinaryVehicle`] | the mesh exe-slot — **staged, never executed** |
//! | `happ-bundle` | [`HappBundleVehicle`] | the same coordinator hot-swap, gated on being joined |
//! | `app-bundle` | [`AppBundleVehicle`] | the same `ContentProjectionPatch` per-field write every row projection uses, for every bound slug in one transaction |
//!
//! That is the whole design claim, and it is load-bearing: a rung that invented
//! its own apply mechanics would need its own soak, its own failure modes and
//! its own revert story. Composing the proven ones means **revert is free** —
//! the ceremony declares a prior head canonical and every controller converges
//! backward through the identical loop.
//!
//! # The four refusals that are the point
//!
//! 1. **`apply_not_permitted`** — the conductor-touching vehicles honour
//!    `ALLOW_COORDINATOR_UPDATE` (inheriting `ALLOW_DNA_REINSTALL`), the SAME
//!    gate the boot path and the HTTP vehicle read, via the same
//!    `happ_manager::coordinator_update_allowed()`. Three call sites, one
//!    predicate — they cannot drift.
//! 2. **`binary_stakes_not_simulacra`** — spec §9 keeps FLEET binaries out of
//!    this rung entirely. A `storage-binary` release applies only where the
//!    peer's DECLARED network stakes are [`NetworkStage::Simulacra`] (the
//!    developer/mesh trust context). The declaration is fail-closed —
//!    `Bootstrap` is what a node that declares nothing resolves to — so the
//!    refusal is the default and permission is the exception.
//! 3. **`bootstrap_out_of_band`** — spec §6.4. A fresh joiner structurally
//!    cannot perform the verified local resolve for the very channel that
//!    supplies its DNA. Its first bundle is seeded out of band; only after
//!    joining does the controller converge it.
//! 4. **`config_knob_boot_only`** — a config release naming a knob this process
//!    captured once at boot is refused rather than written. Writing it would
//!    report `applied` and change nothing, which is the precise lie
//!    [`crate::runtime_config::BOOT_ONLY`] exists to make impossible.
//!
//! # And the one thing this module will not do
//!
//! **It never execs.** The `storage-binary` vehicle stages verified bytes into
//! a well-known slot, marks the channel `pending-restart`, and stops. A process
//! that replaces its own binary and restarts itself is a different safety
//! argument than "adopt a coordinator hot-swap", and it is not the one rung 5
//! is making. The restart is an operator/harness act
//! (`just mesh storage-restart <peer>`), which is also what keeps the exe
//! record, the environment capture and the loud-failure path in one place.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use holochain_client::CellId;

use super::state::{self, AppliedSubject};
use super::watch::InstalledRealitySource;
use super::{
    AdoptionRefusal, AppliedReceipt, ApplyVehicle, ArtifactClass, Change, RefusalReason,
    VerifiedRelease,
};
use crate::lineage_roles::LineageRoles;
use crate::services::cell_membership::{
    membership, MembershipCache, ObservedAt, MEMBERSHIP_REFRESH_INTERVAL,
};
use crate::services::release_attestation::{
    author_soak_attestation, has_own_report, ProbeResult, ReleaseAttestationCtx, SoakOutcome,
};
use crate::trust::{NetworkStage, StakesResolver};

// ---------------------------------------------------------------------------
// The staged-binary slot — NORMATIVE (task atom §Interface contract, T6 reads it)
// ---------------------------------------------------------------------------

/// Directory, under the staging root, that holds artifacts a restart consumes.
///
/// Full slot path: `<staging_root>/<SLOT_DIR>/<SLOT_BINARY_NAME>`. On the local
/// mesh the staging root is `$MESH_DIR/release-adoption/<peer>`, so the slot
/// lands at `$MESH_DIR/release-adoption/<peer>/slot/elohim-storage.next` —
/// **this string is normative**: T6's mesh receipt and any harness arm that
/// consumes the slot read exactly it.
pub const SLOT_DIR: &str = "slot";

/// The staged storage binary's file name. `.next` is deliberate: it names a
/// binary that is NOT running and is waiting for a restart, so nothing about
/// the file can be mistaken for the live one.
pub const SLOT_BINARY_NAME: &str = "elohim-storage.next";

/// Sidecar written beside the slot, so the slot's provenance is readable
/// without the admin route (a harness arm has a filesystem, not always an HTTP
/// client).
pub const SLOT_RECEIPT_NAME: &str = "elohim-storage.next.json";

/// The full slot path under a staging root.
pub fn slot_path(staging_root: &Path) -> PathBuf {
    staging_root.join(SLOT_DIR).join(SLOT_BINARY_NAME)
}

// ---------------------------------------------------------------------------
// C11 — the backpressure signal, read cheaply or not at all
// ---------------------------------------------------------------------------

/// Whether this node is under a pressure signal it can read **without new
/// plumbing**, and therefore should defer an apply to a later sweep.
///
/// Today that is exactly one signal: the conductor admission lane is saturated
/// (`in_flight >= capacity`). It is process-local, lock-free and free to read,
/// and it is the pressure that actually matters for an apply — every
/// conductor-touching vehicle would otherwise queue behind whatever is already
/// saturating the lane, and an apply is never the thing a person is standing in
/// line for.
///
/// **What is deliberately NOT read here:** ram-guard and PVC watermarks live in
/// the pre-push/hook layer and quiesce state in the p2p plane; neither is
/// reachable from this process without new plumbing, and inventing a reader for
/// them inside an apply vehicle would be exactly the "grow an instrument with no
/// reader" failure. C11 is therefore recorded as **partial** in
/// `seam-registry.yaml`, with the admission leg wired and the other two named.
///
/// Deferral is a REFUSAL here rather than a skip (unlike the sweep's byte
/// budget) because it happens after the floor has already been paid for: the
/// verdict is real, it is about us, and it is transient — so it climbs the
/// ladder from rung 1 and cures itself the moment the lane drains.
pub fn backpressure_signal() -> Option<String> {
    let admission = crate::conductor_admission::admission();
    let capacity = admission.capacity();
    let in_flight = admission.in_flight();
    if capacity > 0 && in_flight >= capacity {
        return Some(format!(
            "conductor admission lane saturated ({in_flight}/{capacity} in flight) — deferring \
             the apply to a later sweep (lag-within-window, not churn)"
        ));
    }
    None
}

// ---------------------------------------------------------------------------
// The registry — routing by artifact class
// ---------------------------------------------------------------------------

/// What this PROCESS is equipped to apply, reported on `/admin/adoption`.
///
/// Process-global for the same reason the adoption state is: it is a fact about
/// this running binary, and the admin route must be able to answer "why did my
/// apply channel not apply?" with "this node has no vehicle for that class"
/// rather than leaving the reader to infer it.
static REGISTERED_VEHICLES: LazyLock<Mutex<Vec<&'static str>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));

/// The artifact-class labels this process has a vehicle for, in a stable order.
pub fn registered_vehicle_labels() -> Vec<&'static str> {
    REGISTERED_VEHICLES.lock().unwrap().clone()
}

/// Routes a verified release to the vehicle its artifact class names.
///
/// A class with no vehicle is `no_vehicle_for_class` — never a fallback to
/// "some other vehicle that looked close". Routing by anything but the
/// manifest's declared class would let a release be applied by machinery it was
/// never verified against.
#[derive(Default)]
pub struct ApplyRegistry {
    vehicles: Vec<Arc<dyn ApplyVehicle>>,
}

impl ApplyRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register one vehicle. A vehicle that declares no classes
    /// ([`ApplyVehicle::handles`]'s default) is inert — it is stored, and
    /// nothing ever routes to it.
    pub fn with(mut self, vehicle: Arc<dyn ApplyVehicle>) -> Self {
        {
            let mut registered = REGISTERED_VEHICLES.lock().unwrap();
            for class in vehicle.handles() {
                let label = class.label();
                if !registered.contains(&label) {
                    registered.push(label);
                }
            }
        }
        self.vehicles.push(vehicle);
        self
    }

    pub fn is_empty(&self) -> bool {
        self.vehicles.is_empty()
    }

    /// The vehicle for `class`, or `None`.
    pub fn for_class(&self, class: ArtifactClass) -> Option<&Arc<dyn ApplyVehicle>> {
        self.vehicles.iter().find(|v| v.handles().contains(&class))
    }

    /// Route and apply. The single call site for every vehicle.
    ///
    /// **C11 first**, before the class lookup: a node under pressure defers
    /// regardless of which vehicle it would have reached, because the deferral
    /// is a statement about the node.
    pub async fn apply(
        &self,
        verified: &VerifiedRelease,
    ) -> Result<AppliedReceipt, AdoptionRefusal> {
        if let Some(detail) = backpressure_signal() {
            return Err(AdoptionRefusal::new(
                RefusalReason::DeferredBackpressure,
                detail,
            ));
        }
        let class = verified.manifest.artifact_class;
        let Some(vehicle) = self.for_class(class) else {
            return Err(AdoptionRefusal::new(
                RefusalReason::NoVehicleForClass,
                format!(
                    "no apply vehicle is wired on this node for artifact class '{}' (wired: {:?})",
                    class.label(),
                    registered_vehicle_labels()
                ),
            ));
        };
        // After the refusals above, which leave this peer as it was.
        super::state::begin_application(&verified.channel_id, &verified.manifest.change());
        vehicle.apply(verified).await
    }
}

// ---------------------------------------------------------------------------
// Shared helpers
// ---------------------------------------------------------------------------

fn now_unix() -> i64 {
    super::state::now_unix()
}

/// The one verified artifact a single-artifact vehicle acts on.
///
/// `artifact_paths` is one-per-manifest-artifact IN ORDER, so the pairing with
/// `manifest.artifacts` is positional and checked here rather than assumed. A
/// release with no artifacts, or with fewer staged paths than declared
/// artifacts, is `apply_payload_unusable`: the bytes verified, so more sweeps
/// will not make them different.
fn sole_artifact<'a>(
    verified: &'a VerifiedRelease,
    vehicle: &str,
) -> Result<(&'a super::Artifact, &'a Path), AdoptionRefusal> {
    let declared = verified.manifest.artifacts.len();
    if declared == 0 {
        return Err(AdoptionRefusal::new(
            RefusalReason::ApplyPayloadUnusable,
            format!("{vehicle}: the release declares no artifacts"),
        ));
    }
    if verified.artifact_paths.len() != declared {
        return Err(AdoptionRefusal::new(
            RefusalReason::ApplyPayloadUnusable,
            format!(
                "{vehicle}: {} verified paths for {declared} declared artifacts — the positional \
                 pairing the vehicle relies on does not hold",
                verified.artifact_paths.len()
            ),
        ));
    }
    if declared > 1 {
        return Err(AdoptionRefusal::new(
            RefusalReason::ApplyPayloadUnusable,
            format!(
                "{vehicle}: this vehicle applies exactly one artifact, the release declares \
                 {declared} — a multi-artifact release of this class needs a vehicle that \
                 declares its own ordering, not a guess at which one is 'the' artifact"
            ),
        ));
    }
    Ok((
        &verified.manifest.artifacts[0],
        verified.artifact_paths[0].as_path(),
    ))
}

/// Write bytes so a half-written file is never visible under the name a
/// consumer would read. The suffix is APPENDED rather than substituted (the
/// same reason `watch::write_staged` does it that way).
fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut tmp = path.as_os_str().to_os_string();
    tmp.push(".partial");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

// ---------------------------------------------------------------------------
// What the staged bytes WOULD install — the by-bytes evidence (2026-09-04)
// ---------------------------------------------------------------------------

/// Both facts the verify floor needs about a release's STAGED bytes.
///
/// - `target_coordinators` — what applying WOULD install
///   ([`super::verify::already_runs_target`]).
/// - `bundle_dna_hashes` — what integrity line the bytes CARRY
///   ([`super::verify::verify_artifact_dna_line`]).
///
/// They travel together, from ONE unpack, because reading them separately would
/// let them describe two different artifacts. The manifest's `appliesTo`
/// dnaHash is a THIRD, independent claim — the one the envelope checks — and on
/// alpha 2026-09-06 it agreed with the fleet while the bytes did not.
pub struct StagedBundleEvidence {
    pub target_coordinators: seam_contracts::Answer<super::verify::TargetCoordinators>,
    pub bundle_dna_hashes: seam_contracts::Answer<super::verify::BundleDnaHashes>,
}

impl StagedBundleEvidence {
    /// No bundle to read — an artifact class that carries none. Never an exit,
    /// never a refusal.
    fn absent() -> Self {
        Self {
            target_coordinators: seam_contracts::Answer::Absent,
            bundle_dna_hashes: seam_contracts::Answer::Absent,
        }
    }

    /// A bundle we could not read as evidence. Same non-answer in both fields,
    /// so neither check can be talked into a verdict by half a fact.
    fn unreachable() -> Self {
        Self {
            target_coordinators: seam_contracts::Answer::Unreachable,
            bundle_dna_hashes: seam_contracts::Answer::Unreachable,
        }
    }
}

/// Read what a release's STAGED artifact would install, and what integrity line
/// it carries, out of the artifact bytes themselves.
///
/// Lives here rather than in `verify` because it is I/O — `verify` is pure by
/// contract, and the caller assembles evidence. Lives here rather than in
/// `watch` because reading a coordinator bundle is this module's knowledge: it
/// is the same `happ_manager` resolution the hot-swap vehicle above routes to,
/// so the hashes compared are exactly the hashes a hot-swap would splice in.
///
/// Honest absence, three ways — and none of them ever takes an exit or forces a
/// refusal:
///
/// - `Absent` — this artifact class carries no bundle (`config-epr`,
///   `storage-binary`), so there is nothing to be already-current *by* and no
///   integrity line to compare.
/// - `Unreachable` — the bytes are not usable evidence: the positional pairing
///   between `manifest.artifacts` and the staged paths does not hold, the
///   fetched bytes do not match the manifest's declared length/digest, or the
///   bundle could not be unpacked. **The digest guard is load-bearing**: this
///   runs before `verify_artifacts` has judged, so it re-checks rather than
///   assumes — hashes read out of unverified bytes could otherwise talk a peer
///   into "already current" from a substituted artifact.
/// - `Present` — role → (zome → wasm hash) and role → DNA hash, for every role
///   the bundle resolves.
pub async fn staged_bundle_evidence(
    manifest: &super::ReleaseManifest,
    fetched: &[super::verify::FetchedArtifact],
) -> StagedBundleEvidence {
    use seam_contracts::Answer;

    match manifest.artifact_class {
        // **Rung 6.** A `happ-lineage` binding carries `coordinatorWasmHashes`
        // in exactly the same shape as `coordinator-bundle`/`happ-bundle` —
        // it is a coordinator crossing, so "already runs the target bytes"
        // is answerable for it the same way. No apply vehicle routes this
        // class yet (a separate, later concern); this only decides whether
        // the by-bytes convergence exit CAN fire, never whether anything
        // applies.
        ArtifactClass::CoordinatorBundle
        | ArtifactClass::HappBundle
        | ArtifactClass::HappLineage => {}
        // A config, binary or app release installs no coordinator wasm;
        // "already current by coordinator bytes" is not a question it can
        // answer. (An app bundle's convergence exit is its vehicle's
        // idempotent receipt — the rows already point at these bytes.)
        ArtifactClass::ConfigEpr | ArtifactClass::StorageBinary | ArtifactClass::AppBundle => {
            return StagedBundleEvidence::absent()
        }
    }

    let [declared] = manifest.artifacts.as_slice() else {
        return StagedBundleEvidence::unreachable();
    };
    let Some(actual) = fetched.iter().find(|f| f.blob_cid == declared.blob_cid) else {
        return StagedBundleEvidence::unreachable();
    };
    if actual.bytes != declared.bytes || actual.served_cid.to_string() != declared.blob_cid {
        return StagedBundleEvidence::unreachable();
    }

    match crate::happ_manager::bundle_role_dna_and_coordinators(&actual.path).await {
        Ok(by_role) => {
            let mut target = super::verify::TargetCoordinators::new();
            let mut dnas = super::verify::BundleDnaHashes::new();
            for (role, (dna_hash, coordinators)) in by_role {
                dnas.insert(role.clone(), dna_hash);
                target.insert(role, coordinators);
            }
            StagedBundleEvidence {
                target_coordinators: Answer::Present(target),
                bundle_dna_hashes: Answer::Present(dnas),
            }
        }
        Err(e) => {
            tracing::debug!(
                path = %actual.path.display(),
                error = %e,
                "release-adoption: staged bundle could not be read for its target coordinator \
                 hashes — the by-bytes exit is simply not available for this release"
            );
            StagedBundleEvidence::unreachable()
        }
    }
}

/// **A partial hot-swap is not an apply.** Pure over the report, so the whole
/// decision is testable without a conductor.
///
/// # The defect (alpha, 2026-09-06)
///
/// The old predicate was `drifted_count > 0 && applied_count == 0`: refuse only
/// when NOTHING was healed. james drifted five roles, healed one, and the
/// verdict was `applied` — leaving a peer running `lamad` at the release target
/// and four roles at baseline. That state is a trap, not a way-point:
/// [`super::verify::already_runs_target`] can never exit it (the four roles do
/// not equal the target) and [`super::verify::verify_coordinator_lineage`]
/// refuses it forever (the one healed role no longer runs what the release
/// supersedes). A mixture recorded as a success is worse than a refusal,
/// because a refusal is a thing the next sweep re-examines.
///
/// So: ANY role the sweep did not bring to the target makes the whole apply a
/// refusal. That covers a lineage refusal, a failed coordinator-bundle build,
/// and an `update_coordinators` error — and also a role whose evaluation
/// errored without a drift verdict, because "we could not tell" is not
/// "healed".
///
/// # What is NOT rolled back
///
/// Roles that DID swap stay swapped. There is no un-swap: `update_coordinators`
/// is a live splice, and attempting to reverse it would be a second unreviewed
/// write on top of a state we already do not understand. The refusal detail
/// says so explicitly, and it is the honest outcome — the next sweep's
/// `already_runs_target` sees those roles as current, which is exactly what
/// they are.
///
/// # The retry axis
///
/// `apply_failed` is transient by default, which is right for a conductor that
/// may answer next sweep. When EVERY unhealed role was refused for DNA lineage,
/// nothing about the next sweep is different — only a new release is — so the
/// refusal is forced terminal ([`AdoptionRefusal::non_transient`]).
pub(crate) fn partial_apply_refusal(
    report: &crate::happ_manager::CoordinatorSyncReport,
) -> Option<AdoptionRefusal> {
    let unhealed: Vec<&crate::happ_manager::CoordinatorRoleReport> = report
        .roles
        .iter()
        .filter(|r| (r.drifted || r.error.is_some()) && !r.applied)
        .collect();
    if unhealed.is_empty() {
        return None;
    }

    let lineage_only = unhealed.iter().all(|r| {
        r.error
            .as_deref()
            .is_some_and(|e| e.starts_with("dnaHashMismatch:"))
    });
    let per_role = unhealed
        .iter()
        .map(|r| {
            format!(
                "{} (drifted={}, {})",
                r.role,
                r.drifted,
                r.error
                    .as_deref()
                    .unwrap_or("no error reported — the swap simply did not run")
            )
        })
        .collect::<Vec<_>>()
        .join("; ");
    let swapped: Vec<&str> = report
        .roles
        .iter()
        .filter(|r| r.applied)
        .map(|r| r.role.as_str())
        .collect();

    let refusal = AdoptionRefusal::new(
        RefusalReason::ApplyFailed,
        format!(
            "PARTIAL APPLY — {} of {} role(s) were not brought to the release target: {per_role}. \
             The {} role(s) that DID swap stay swapped ({swapped:?}); no rollback is attempted, \
             because un-splicing a live cell is a second unreviewed write. This peer is running a \
             MIXTURE, which no later sweep can converge on its own",
            unhealed.len(),
            report.roles.len(),
            swapped.len()
        ),
    );
    Some(if lineage_only {
        refusal.non_transient()
    } else {
        refusal
    })
}

fn receipt(verified: &VerifiedRelease, vehicle: &str, detail: serde_json::Value) -> AppliedReceipt {
    AppliedReceipt {
        channel_id: verified.channel_id.clone(),
        release_cid: verified.release_cid.clone(),
        vehicle: vehicle.to_string(),
        applied_at_unix: now_unix(),
        detail,
        // Only [`HappLineageVehicle`] ever carries, and it fills this in
        // itself. Every other vehicle's receipt is byte-identical to what it
        // was before rung 6 (the field is `skip_serializing_if = None`).
        carry: None,
    }
}

// ---------------------------------------------------------------------------
// coordinator-bundle → happ_manager::sync_coordinators_report
// ---------------------------------------------------------------------------

/// The `sync_coordinators` hot-swap: coordinator wasm is spliced into the LIVE
/// cell, so the agent key, the cells and all DHT state survive. No re-key, no
/// re-install, no restart — the ~2-minute vehicle rung 1 already proved on the
/// mesh three times.
///
/// The DNA line is not re-checked here, and it is now checked in THREE places
/// before this vehicle runs: `verify_envelope` refuses a release whose
/// MANIFEST binds a different per-role lineage, `verify_artifact_dna_line`
/// refuses one whose staged BYTES carry a different lineage (the claim nothing
/// checked until alpha 2026-09-06 proved the two can disagree), and
/// `sync_coordinators_for_app_info` holds the same guard per role a fourth
/// time. Independent refusals for the one corruption vector that matters are
/// deliberate, not redundant — and [`partial_apply_refusal`] is what makes the
/// last of them count, because a per-role refusal the vehicle reports as
/// `applied` protects nothing.
pub struct CoordinatorBundleVehicle {
    admin: holochain_client::AdminWebsocket,
    app_id: String,
}

impl CoordinatorBundleVehicle {
    pub fn new(admin: holochain_client::AdminWebsocket, app_id: impl Into<String>) -> Self {
        Self {
            admin,
            app_id: app_id.into(),
        }
    }

    /// The shared body, so the hApp-bundle vehicle routes to exactly this and
    /// the two can never grow apart.
    async fn hot_swap(
        &self,
        verified: &VerifiedRelease,
        vehicle: &'static str,
        bundle: &Path,
    ) -> Result<AppliedReceipt, AdoptionRefusal> {
        if !crate::happ_manager::coordinator_update_allowed() {
            return Err(AdoptionRefusal::new(
                RefusalReason::ApplyNotPermitted,
                "coordinator hot-swap is not permitted on this node — set \
                 ALLOW_COORDINATOR_UPDATE=true (or ALLOW_DNA_REINSTALL=true). The same gate the \
                 boot path and POST /admin/coordinators/sync honour",
            ));
        }

        let report =
            crate::happ_manager::sync_coordinators_report(&self.admin, &self.app_id, bundle, true)
                .await
                .map_err(|e| {
                    AdoptionRefusal::new(
                        RefusalReason::ApplyFailed,
                        format!("sync_coordinators_report failed: {e}"),
                    )
                })?;

        // Per-role errors NEVER abort the sweep (happ_manager's contract), so
        // they arrive on the report rather than as an Err. Surface them: a
        // release that drifted three roles and healed two is a partial apply,
        // and the receipt has to say so — "never partially apply without saying
        // so in the receipt" is the trait's own rule.
        let failed_roles: Vec<&str> = report
            .roles
            .iter()
            .filter(|r| r.error.is_some())
            .map(|r| r.role.as_str())
            .collect();
        let detail = serde_json::json!({
            "appId": report.app_id,
            "driftedCount": report.drifted_count,
            "appliedCount": report.applied_count,
            "roles": report.roles.iter().map(|r| serde_json::json!({
                "role": r.role,
                "drifted": r.drifted,
                "applied": r.applied,
                "error": r.error,
                "installedCoordinators": r.installed_coordinators,
                "bundledCoordinators": r.bundled_coordinators,
            })).collect::<Vec<_>>(),
            "failedRoles": failed_roles,
            "bundle": bundle.display().to_string(),
        });

        // Drift that the swap did not heal is a FAILED apply, not a quiet
        // success with a note — and that is true of ONE unhealed role, not
        // only of all of them. Zero drift is a success: the peer already runs
        // these coordinators, which is convergence, not a no-op to hide.
        if let Some(refusal) = partial_apply_refusal(&report) {
            tracing::error!(
                channel = %verified.channel_id,
                release_cid = %verified.release_cid,
                drifted = report.drifted_count,
                applied = report.applied_count,
                failed_roles = ?failed_roles,
                vehicle,
                detail = %refusal.detail,
                "release-adoption: PARTIAL APPLY refused — this peer runs a mixture"
            );
            return Err(refusal);
        }

        // The node's own app now runs the release. Every other app on this
        // conductor that is on the same DNA lineage — one per hosted person —
        // takes the same coordinators, or a hosted person keeps the ones their
        // app was provisioned with. A cell on another lineage is reported and
        // left alone; a same-lineage role left behind is a mixture.
        // The node's own app proved the release above (a partial apply was
        // refused): record it as the conductor's last applied bundle BEFORE the
        // hosted-app sweep, so a person provisioned from here on is measured
        // against it. The own app's sweep is folded into the standing reading
        // after the conductor-wide sweep, which re-bases the reading on this
        // bundle.
        crate::coordinator_standing::record_applied_bundle(bundle).await;
        let others = crate::happ_manager::sync_coordinators_all_apps(
            &self.admin,
            bundle,
            true,
            Some(&self.app_id),
            None,
            None,
        )
        .await
        .map_err(|e| {
            AdoptionRefusal::new(
                RefusalReason::ApplyFailed,
                format!("sync_coordinators_all_apps failed after the node's own app swapped: {e}"),
            )
        })?;
        crate::coordinator_standing::fold_app_report(&report);
        let left_behind = others.unhealed_on_lineage();
        if !left_behind.is_empty() {
            tracing::error!(
                channel = %verified.channel_id,
                release_cid = %verified.release_cid,
                left_behind = ?left_behind,
                vehicle,
                "release-adoption: PARTIAL APPLY refused — other apps on this conductor were not brought to the release"
            );
            return Err(AdoptionRefusal::new(
                RefusalReason::ApplyFailed,
                format!(
                    "PARTIAL APPLY — the node's own app '{}' runs the release, but {} (app/role) \
                     on the same DNA lineage did not: {left_behind:?}. No rollback is attempted",
                    self.app_id,
                    left_behind.len()
                ),
            ));
        }
        let mut detail = detail;
        detail["otherApps"] = serde_json::to_value(&others).unwrap_or(serde_json::Value::Null);

        tracing::info!(
            channel = %verified.channel_id,
            release_cid = %verified.release_cid,
            drifted = report.drifted_count,
            applied = report.applied_count,
            other_apps_swept = others.apps.len(),
            other_apps_applied = others.applied_count,
            vehicle,
            "release-adoption: coordinator hot-swap applied (no re-key, no DHT churn)"
        );
        Ok(receipt(verified, vehicle, detail))
    }
}

#[async_trait::async_trait]
impl ApplyVehicle for CoordinatorBundleVehicle {
    async fn apply(&self, verified: &VerifiedRelease) -> Result<AppliedReceipt, AdoptionRefusal> {
        let (_, path) = sole_artifact(verified, "sync_coordinators")?;
        self.hot_swap(verified, "sync_coordinators", path).await
    }

    fn handles(&self) -> &'static [ArtifactClass] {
        &[ArtifactClass::CoordinatorBundle]
    }

    fn name(&self) -> &'static str {
        "sync_coordinators"
    }
}

// ---------------------------------------------------------------------------
// happ-bundle → the same hot-swap, for JOINED peers only
// ---------------------------------------------------------------------------

/// The hApp-bundle vehicle (spec §6.4).
///
/// # Why this is the coordinator hot-swap and not a re-install
///
/// The verify floor has already refused any release whose per-role `dnaHash`
/// differs from the installed cell's (`dna_lineage_mismatch` — crossing that
/// line is rung 6's migration ceremony). So a `happ-bundle` release that
/// reaches this vehicle binds the SAME integrity lineage this peer runs, and
/// the only thing that can legally differ inside it is coordinator wasm.
/// Applying it therefore IS the hot-swap — and routing it through
/// `ensure_happ_installed` instead would risk the stale-install branch, which
/// mints a NEW agent key. A rung whose failure mode is "your peer silently got
/// a new identity" is not a rung that ships.
///
/// The one thing this vehicle adds over [`CoordinatorBundleVehicle`] is the
/// bootstrap refusal: a peer with no installed app is a FRESH JOINER, and its
/// first bundle comes out of band (`join-peer`'s pinned, content-addressed
/// bundle + channel-id trust anchor), because it structurally cannot resolve
/// through a DNA it does not yet run.
pub struct HappBundleVehicle {
    inner: CoordinatorBundleVehicle,
    admin: holochain_client::AdminWebsocket,
    app_id: String,
}

impl HappBundleVehicle {
    pub fn new(admin: holochain_client::AdminWebsocket, app_id: impl Into<String>) -> Self {
        let app_id = app_id.into();
        Self {
            inner: CoordinatorBundleVehicle::new(admin.clone(), app_id.clone()),
            admin,
            app_id,
        }
    }

    /// Whether this peer is JOINED — i.e. the app is installed on its own
    /// conductor. `Err` is deliberately not "not joined": a conductor we cannot
    /// ask is unreachable, and reading unreachable as absence here would refuse
    /// a joined peer with the bootstrap reason, sending the operator to
    /// `join-peer` for a peer that has already joined.
    async fn joined(&self) -> Result<bool, AdoptionRefusal> {
        let apps = self.admin.list_apps(None).await.map_err(|e| {
            AdoptionRefusal::new(
                RefusalReason::ApplyFailed,
                format!(
                    "could not read this conductor's installed apps ({e}) — unreachable, which is \
                     never 'not joined'"
                ),
            )
        })?;
        Ok(apps.iter().any(|a| a.installed_app_id == self.app_id))
    }
}

#[async_trait::async_trait]
impl ApplyVehicle for HappBundleVehicle {
    async fn apply(&self, verified: &VerifiedRelease) -> Result<AppliedReceipt, AdoptionRefusal> {
        let (_, path) = sole_artifact(verified, "happ_bundle")?;
        if !self.joined().await? {
            return Err(AdoptionRefusal::new(
                RefusalReason::BootstrapOutOfBand,
                format!(
                    "app '{}' is not installed on this conductor — a fresh joiner's first bundle \
                     is seeded out of band (a pinned, content-addressed bundle + channel-id trust \
                     anchor); the controller converges it only AFTER it has joined",
                    self.app_id
                ),
            ));
        }
        self.inner.hot_swap(verified, "happ_bundle", path).await
    }

    fn handles(&self) -> &'static [ArtifactClass] {
        &[ArtifactClass::HappBundle]
    }

    fn name(&self) -> &'static str {
        "happ_bundle"
    }
}

// ---------------------------------------------------------------------------
// happ-lineage → install beside, carry, attest (rung 6)
// ---------------------------------------------------------------------------

// The `carry_from` wire contract and its cursor fold live in
// [`super::carry`] — Task 12 added a SECOND driver (the trailing bridge sweep,
// `crate::services::lineage_bridge`) that shares the contract and not the loop.
// Re-exported here so every pre-Task-12 name (`apply::CarryInput`,
// `apply::CarryReceipt`, `apply::CARRY_PAGE_LIMIT`) still resolves unchanged.
use super::carry::fold_carry;
pub use super::carry::{
    call_carry_from, CarryInput, CarryReceipt, CarrySource, CARRY_FN, CARRY_PAGE_LIMIT, CARRY_ZOME,
};

/// This vehicle's stable receipt name.
const LINEAGE_VEHICLE: &str = "happ-lineage";

/// **Rung 6.** The migration vehicle: install v2 BESIDE v1 under the same key,
/// carry every v1 record with a witness, then flip the role to authoring on v2.
///
/// # Why "beside" and not "instead"
///
/// Every other vehicle in this module preserves the cell. This one cannot —
/// crossing the DNA line means a NEW cell by definition. What it preserves
/// instead is the **agent key**: `happ_manager::install_lineage` installs the
/// side app with `agent_key: Some(<the base app's key>)`, so both apps' source
/// chains are authored by one identity, and the network seed is inherited from
/// the base role so the new cell joins the same DHT family rather than forking
/// onto its own. No uninstall, no re-key, no data loss — v1 stays live and
/// readable (C14: the closed v1 chain is kept, never deleted).
///
/// # The order is the safety argument
///
/// install → connect → carry → **then** open the window. Authoring moves to v2
/// only after every v1 record is in it. Which means the failure shape is fixed
/// and boring:
///
/// **Any failure leaves the side app INSTALLED and the window CLOSED.**
///
/// Never an uninstall (that would delete a cell whose bytes may be the only
/// copy of a partial carry), and never a half-open window (a role authoring
/// into a cell that is missing history is exactly the corruption this rung
/// exists to avoid). A refused apply is retried by the next sweep, and
/// `install_lineage` is idempotent on an already-installed app id, so the
/// retry resumes rather than duplicating.
pub struct HappLineageVehicle {
    admin: holochain_client::AdminWebsocket,
    base_app_id: String,
    lineage: Arc<crate::lineage_roles::LineageRoles>,
    registry: Arc<crate::hc_client_registry::HcClientRegistry>,
    /// **Task 13a.** The side-app disable seam the revert path uses. Held as a
    /// `dyn` so the revert is testable without a conductor — and, more to the
    /// point, so the revert path CANNOT reach `uninstall_app`: the trait
    /// declares `disable_app` and nothing else.
    side_admin: Arc<dyn super::revert::SideAppAdmin>,
    /// **Task 13a.** The trailing sweep whose cursors a reverted role's window
    /// leaves dangling. `None` on a node with no bridge wired — the revert
    /// still runs and says so on the receipt.
    bridge: Option<Arc<dyn super::revert::RoleSweepState>>,
}

/// `disable_app` and NOTHING else, over the real conductor. The whole
/// never-uninstall guarantee of the revert path rests on this impl having no
/// second method to call.
#[async_trait::async_trait]
impl super::revert::SideAppAdmin for holochain_client::AdminWebsocket {
    async fn disable_app(&self, app_id: &str) -> Result<(), String> {
        holochain_client::AdminWebsocket::disable_app(self, app_id.to_string())
            .await
            .map_err(|e| e.to_string())
    }
}

impl HappLineageVehicle {
    /// The classes this vehicle handles, as a const so the trait impl and the
    /// test read ONE source rather than two lists that can disagree.
    pub const HANDLES: &'static [ArtifactClass] = &[ArtifactClass::HappLineage];

    pub fn new(
        admin: holochain_client::AdminWebsocket,
        base_app_id: impl Into<String>,
        lineage: Arc<crate::lineage_roles::LineageRoles>,
        registry: Arc<crate::hc_client_registry::HcClientRegistry>,
    ) -> Self {
        let side_admin: Arc<dyn super::revert::SideAppAdmin> = Arc::new(admin.clone());
        Self {
            admin,
            base_app_id: base_app_id.into(),
            lineage,
            registry,
            side_admin,
            bridge: None,
        }
    }

    /// **Task 13a.** Wire the trailing sweep so a revert can drop the reverted
    /// role's cursors. Builder-shaped because the bridge is constructed later
    /// in the boot sequence than the vehicle's other collaborators.
    pub fn with_bridge(mut self, bridge: Arc<dyn super::revert::RoleSweepState>) -> Self {
        self.bridge = Some(bridge);
        self
    }

    /// The roles this release actually crosses on — those declaring
    /// `migrateFrom`. Pure, so the refusal is testable without a conductor.
    ///
    /// A `happ-lineage` release where no role declares a crossing is a
    /// contradiction: the class exists to name a DNA line being crossed, and a
    /// manifest that names none would have this vehicle install a side app for
    /// nothing and carry nothing into it.
    fn crossings(
        manifest: &super::ReleaseManifest,
    ) -> Result<Vec<(&String, &super::RoleBinding)>, AdoptionRefusal> {
        let crossings: Vec<_> = manifest
            .applies_to
            .roles
            .iter()
            .filter(|(_, binding)| binding.migrate_from.is_some())
            .collect();
        if crossings.is_empty() {
            return Err(AdoptionRefusal::new(
                RefusalReason::ApplyFailed,
                format!(
                    "no role declares migrateFrom on this happ-lineage release (roles: {:?}) — \
                     the class names a DNA line being crossed, and this manifest crosses none",
                    manifest.applies_to.roles.keys().collect::<Vec<_>>()
                ),
            ));
        }
        Ok(crossings)
    }

    /// The ONE crossing this vehicle applies. Pure, so both refusals are
    /// testable without a conductor.
    ///
    /// # Why more than one crossing is refused rather than looped
    ///
    /// The vehicle's whole safety claim is "**any failure leaves the side app
    /// installed and the window CLOSED**". Across two roles that claim stops
    /// being true: role A installs, carries and opens its window; role B then
    /// fails its install, and the apply returns a refusal with role A's window
    /// ALREADY OPEN. The receipt says refused, the node is authoring on v2 for
    /// A, and nothing walks it back.
    ///
    /// The honest fixes are a transaction across two conductors' worth of
    /// state (there isn't one) or a revert-on-failure path (which is rung 6's
    /// ceremony, not a vehicle's improvisation). So the MVP refuses the shape
    /// it cannot hold, BEFORE any install, and the single-crossing invariant
    /// makes the bolded claim a fact of control flow: `open_window` is reached
    /// only after the one install, connect and carry have all succeeded.
    ///
    /// `ApplyPayloadUnusable` and not `ApplyFailed`: nothing was attempted and
    /// nothing about this node is wrong — the payload is a shape this vehicle
    /// does not apply, and more sweeps will not make it a different shape.
    fn sole_crossing(
        manifest: &super::ReleaseManifest,
    ) -> Result<(&String, &super::RoleBinding), AdoptionRefusal> {
        let crossings = Self::crossings(manifest)?;
        if crossings.len() > 1 {
            return Err(AdoptionRefusal::new(
                RefusalReason::ApplyPayloadUnusable,
                format!(
                    "this release declares {} crossings ({:?}) — one crossing per release at MVP: \
                     a multi-role migration cannot keep the guarantee that a failed apply leaves \
                     every window CLOSED, because an earlier role's window would already be open \
                     when a later role fails",
                    crossings.len(),
                    crossings.iter().map(|(role, _)| role).collect::<Vec<_>>()
                ),
            ));
        }
        Ok(crossings[0])
    }

    /// The DNA lineage a role's side app is installed with. Pure.
    ///
    /// `install_lineage` writes these into the new cell's DNA properties, and
    /// the integrity zome validates crossings against them — so an EMPTY
    /// lineage is not a permissive default, it is a cell that accepts crossing
    /// from nothing. Refuse rather than install one.
    fn lineage_hashes(
        role: &str,
        binding: &super::RoleBinding,
    ) -> Result<Vec<holochain_types::prelude::DnaHash>, AdoptionRefusal> {
        let declared = binding.lineage.as_ref().ok_or_else(|| {
            AdoptionRefusal::new(
                RefusalReason::ApplyFailed,
                format!(
                    "role '{role}' declares migrateFrom but no lineage — installing with an empty \
                     lineage property would mint a cell that accepts crossing from nothing"
                ),
            )
        })?;
        declared
            .iter()
            .map(|h| {
                holochain_types::prelude::DnaHash::try_from(h.as_str()).map_err(|e| {
                    AdoptionRefusal::new(
                        RefusalReason::ApplyFailed,
                        format!("role '{role}' lineage member '{h}' is not a DNA hash: {e}"),
                    )
                })
            })
            .collect()
    }

    /// **Task 33.** The app this role's crossing treats as its PREDECESSOR —
    /// the role's v1 binding, or the base app when it has none (which is every
    /// household peer).
    fn v1_app_id(&self, role: &str) -> String {
        self.lineage.v1_app_id_for(role)
    }

    /// **Task 33, fix round 1.** Refuse BY NAME when this role's v1 binding
    /// was cleared by a baseline reset and nobody has declared a predecessor
    /// since.
    ///
    /// `reset_all` clears a binding (a baseline is the household's own chain,
    /// and the reset's `uninstall` arm removes the very app a preserved
    /// binding would point at). But "cleared by a reset" and "never bound" are
    /// not the same fact: the second is a real peer, the first is a run that
    /// staged a disposable chain and then let the fixture's `Before` hook —
    /// `POST /admin/lineage/reset {"uninstall": true, "forceClosed": true}` —
    /// wipe it. Crossing or SEALING in that state closes the household's own
    /// chain, permanently, and until this check existed nothing anywhere said
    /// so.
    ///
    /// Both call sites are guarded: the APPLY (early, and a refused apply is
    /// retried by the next sweep, so re-binding fixes it) and the SEAL (the
    /// irreversible act). Any `bind_v1` discharges the latch, including an
    /// explicit `None` — after a reset, naming the household's own chain is an
    /// act, never a default.
    ///
    /// A role that was never bound answers `None` here, so every real peer
    /// takes exactly the pre-Task-33 path.
    fn cleared_binding_refusal(&self, role: &str) -> Option<String> {
        self.lineage.v1_binding_cleared_from(role).map(|prior| {
            format!(
                "role '{role}' was bound to v1 app '{prior}' and a baseline reset CLEARED that \
                 binding. Crossing or sealing now would carry out of, and close, the base app's \
                 own chain — irreversibly, and every neighbour permanently blocks the cell that \
                 writes after a close. Declare the predecessor again first: POST \
                 /admin/lineage/v1-binding {{\"role\":\"{role}\",\"v1AppId\":\"…\"}}. Naming \
                 the base app there is allowed and discharges this refusal — after a reset the \
                 household's own chain has to be chosen out loud, not fallen back to."
            )
        })
    }

    /// This conductor's record of the role's V1 app — the agent key the side
    /// app inherits, the network seed it joins on, and the cell the carry
    /// reads from.
    ///
    /// The agent key comes from the PREDECESSOR rather than from the base app
    /// on purpose: `carry_from` is a SELF-carry, so v2 must be authored by the
    /// same agent that authored v1. On an unbound role the two apps are the
    /// same app and the key is identical; on a bound one the fixture installs
    /// the run-scoped predecessor under the peer's own key, so it still is.
    /// Reading it here means the two can never disagree.
    async fn v1_app_info(
        &self,
        v1_app_id: &str,
    ) -> Result<holochain_client::AppInfo, AdoptionRefusal> {
        let apps = self.admin.list_apps(None).await.map_err(|e| {
            AdoptionRefusal::new(
                RefusalReason::ApplyFailed,
                format!("could not read this conductor's installed apps ({e})"),
            )
        })?;
        apps.into_iter()
            .find(|a| a.installed_app_id == v1_app_id)
            .ok_or_else(|| {
                AdoptionRefusal::new(
                    RefusalReason::BootstrapOutOfBand,
                    format!(
                        "app '{v1_app_id}' is not installed on this conductor — there is no v1 \
                         to install beside and no key to inherit; a fresh joiner's first bundle \
                         is seeded out of band, and a run-scoped predecessor is staged by \
                         whoever bound it"
                    ),
                )
            })
    }

    /// The PREDECESSOR app's provisioned cell for `role` — the carry's v1
    /// source. `v1_app` is whatever [`Self::v1_app_info`] resolved: the base
    /// app on every real peer, a run-scoped side app on a bound crossing.
    fn v1_cell(
        v1_app: &holochain_client::AppInfo,
        role: &str,
    ) -> Result<holochain_client::CellId, AdoptionRefusal> {
        Self::role_cell(v1_app, role).ok_or_else(|| {
            AdoptionRefusal::new(
                RefusalReason::ApplyFailed,
                format!(
                    "v1 app '{}' has no provisioned cell for role '{role}' — nothing to \
                     carry FROM",
                    v1_app.installed_app_id
                ),
            )
        })
    }

    /// Any app's provisioned cell for `role`. Shared by the carry's v1 source
    /// and by the two lineage ceremonies that have to name a cell on the OTHER
    /// side (Task 13c's readopt, which names the v2 cell to a v1 call, and
    /// Task 14b's seal, which names the v1 cell to a v2 call) — one derivation,
    /// so the three can never disagree about which cell a role lives in.
    fn role_cell(app: &holochain_client::AppInfo, role: &str) -> Option<holochain_client::CellId> {
        app.cell_info.get(role).and_then(|cells| {
            cells.iter().find_map(|c| match c {
                holochain_client::CellInfo::Provisioned(p) => Some(p.cell_id.clone()),
                _ => None,
            })
        })
    }

    /// This conductor's record of an app by id.
    async fn app_info(&self, app_id: &str) -> Result<holochain_client::AppInfo, String> {
        let apps = self
            .admin
            .list_apps(None)
            .await
            .map_err(|e| format!("could not read this conductor's installed apps ({e})"))?;
        apps.into_iter()
            .find(|a| a.installed_app_id == app_id)
            .ok_or_else(|| format!("app '{app_id}' is not installed on this conductor"))
    }
}

#[async_trait::async_trait]
impl ApplyVehicle for HappLineageVehicle {
    async fn apply(&self, verified: &VerifiedRelease) -> Result<AppliedReceipt, AdoptionRefusal> {
        let (_, happ_path) = sole_artifact(verified, LINEAGE_VEHICLE)?;
        // Both crossing refusals land HERE — before `list_apps`, before any
        // install, before anything on this conductor changes.
        let (role, binding) = Self::sole_crossing(&verified.manifest)?;
        // **Task 33, fix round 1.** BEFORE `list_apps`, before any install:
        // a role whose binding a baseline reset cleared does not silently fall
        // back to the household's own chain.
        if let Some(refusal) = self.cleared_binding_refusal(role) {
            return Err(AdoptionRefusal::new(RefusalReason::ApplyFailed, refusal));
        }
        // **Task 33.** The PREDECESSOR is declared, not derived: an unbound
        // role answers the base app (every household peer), a bound one
        // answers the run-scoped side app a fixture staged, and everything
        // downstream — key, seed, carry source, and eventually the seal —
        // follows this ONE resolution.
        let v1_app_id = self.v1_app_id(role);
        let v1_app = self.v1_app_info(&v1_app_id).await?;
        let agent_key = v1_app.agent_pub_key.clone();

        // The side app id stays derived from the BASE app id, not from the
        // predecessor: `install_lineage`'s `"<base>@…"` convention is what
        // `/admin/lineage/reset` and the passport's `lineageApps` scan for, and
        // a run-scoped crossing's side app must be swept by the same broom.
        let lineage_app_id =
            crate::happ_manager::lineage_app_id(&self.base_app_id, &binding.dna_hash);
        let lineage = Self::lineage_hashes(role, binding)?;
        let v1_cell = Self::v1_cell(&v1_app, role)?;

        // (1) INSTALL BESIDE — same key, inherited network seed, idempotent on
        // an app id that is already there (so a retried sweep resumes, and the
        // early return reconciles the enable half rather than short-circuiting
        // an installed-but-disabled app).
        crate::happ_manager::install_lineage(
            &self.admin,
            happ_path,
            &lineage_app_id,
            agent_key,
            &lineage,
            role,
            // **Task 33.** The network seed is inherited from the
            // PREDECESSOR, not from the base app. On an unbound role those are
            // the same app and nothing moves; on a bound one it is what makes
            // the successor run-scoped too — both peers of a disposable
            // crossing land on the run's own network rather than half of it
            // joining the household's.
            &v1_app_id,
            // **Task 17b.** The constitution this crossing is notarized under,
            // written into the v2 cell's own modifiers so the cell this apply
            // MINTS declares the root its successor will be checked against.
            // `None` writes no key — a release that declares no root installs a
            // rootless cell, exactly as every cell before the property existed.
            binding.constitution_root.as_deref(),
        )
        .await
        .map_err(|e| {
            AdoptionRefusal::new(
                RefusalReason::ApplyFailed,
                format!("install_lineage('{lineage_app_id}') for role '{role}': {e}"),
            )
        })?;

        // (2) A FRESH client for the side app, owned for exactly this apply.
        // Never cached on the vehicle: a handle held across applies outlives
        // the window it belongs to, and a reverted or sunset window would still
        // have a live authoring path into v2.
        let client = self
            .registry
            .connect_app(&lineage_app_id, role)
            .await
            .map_err(|e| {
                AdoptionRefusal::new(
                    RefusalReason::ApplyFailed,
                    format!(
                        "installed '{lineage_app_id}' but could not connect to it ({e}) — the \
                         side app stays installed and the window stays CLOSED"
                    ),
                )
            })?;

        // (3) CARRY to the cursor's end.
        let client_ref = &client;
        let cell_ref = &v1_cell;
        let carry = fold_carry(role, move |cursor, resume| async move {
            call_carry_from(
                client_ref,
                CarryInput {
                    v1_cell: cell_ref.clone(),
                    cursor,
                    limit: CARRY_PAGE_LIMIT,
                    // The apply path is always a SELF-carry: this vehicle
                    // crosses its own agent's chain. A neighbour's records
                    // reach v2 through the trailing bridge sweep
                    // (`crate::services::lineage_bridge`), never here.
                    source: CarrySource::Own,
                    // The previous page's pin, handed back verbatim so the
                    // predecessor walks this page's window instead of its whole
                    // chain (Task 24/28, G8). `None` on the first page, and
                    // `None` again after a `chain moved` restart — the fold owns
                    // both, this closure only carries what it is given.
                    resume,
                },
            )
            .await
        })
        .await?;

        // (4) AND ONLY NOW does authoring move. Every refusal above returned
        // before this line, which is what makes "failure leaves the window
        // closed" a property of the control flow rather than a promise in a
        // comment — and what `sole_crossing` keeps true.
        // **Task 13a.** The window records what authorised it — the channel,
        // the release, and the `migrates-lineage` commitment — because after
        // this apply nothing else survives to name them, and the revert sweep
        // has to re-read exactly this path every sweep while the window is
        // open. A manifest with no path never reaches here (`verify_path`
        // refuses `manifest_schema_invalid` on a `happ-lineage` release that
        // omits one), so the `map` is a type obligation, not a real branch.
        let origin = verified
            .manifest
            .adoption_discipline
            .path
            .as_ref()
            .map(|p| crate::lineage_roles::WindowOrigin {
                channel_id: verified.channel_id.clone(),
                release_cid: verified.release_cid.clone(),
                path_commitment_cid: p.commitment_cid.clone(),
            });
        self.lineage.open_window(role, &lineage_app_id, origin);
        tracing::info!(
            channel = %verified.channel_id,
            release_cid = %verified.release_cid,
            role,
            lineage_app_id = %lineage_app_id,
            carried = carry.carried,
            v1_count = ?carry.v1_count,
            "release-adoption: lineage window OPEN — the role authors on v2, v1 stays live"
        );

        let detail = serde_json::json!({
            "baseAppId": self.base_app_id,
            "happ": happ_path.display().to_string(),
            // Plural and an array although the MVP crosses exactly one role:
            // the wire shape does not have to change the day a multi-role
            // ceremony earns its revert path.
            "crossings": [{
                "role": carry.role,
                "lineageAppId": lineage_app_id,
                "carried": carry.carried,
                "v1Count": carry.v1_count,
                "digest": carry.digest,
                "v1Digest": carry.v1_digest,
                "witnessHashes": carry.witness_hashes,
            }],
        });
        let mut out = receipt(verified, LINEAGE_VEHICLE, detail);
        out.carry = Some(carry);
        Ok(out)
    }

    fn handles(&self) -> &'static [ArtifactClass] {
        Self::HANDLES
    }

    fn name(&self) -> &'static str {
        LINEAGE_VEHICLE
    }
}

/// **Task 13a — the same object that opens a window closes it.**
///
/// Deliberately implemented on the vehicle rather than as a standalone
/// service: the revert has to name the side app id the crossing installed, and
/// the only way for the two halves to disagree about that is for two different
/// objects to derive it. Here they read the same [`crate::lineage_roles`]
/// entry the apply wrote.
#[async_trait::async_trait]
impl super::revert::LineageReverter for HappLineageVehicle {
    async fn revert_window(
        &self,
        role: &str,
        trigger: super::revert::RevertTrigger,
    ) -> Result<super::revert::RevertReceipt, AdoptionRefusal> {
        super::revert::perform_revert(
            self.lineage.as_ref(),
            self.side_admin.as_ref(),
            self.bridge.as_deref(),
            Some(self),
            role,
            trigger,
            super::state::now_unix(),
        )
        .await
    }
}

/// **Task 13c — the window-time v2 facts come home.**
///
/// On the vehicle for the same reason the revert is: the readopt has to name
/// BOTH cells of the crossing (v1 to run on, v2 to read from), and the only
/// object that knows which app ids those are is the one that installed them.
///
/// # Why the client is the PREDECESSOR's
///
/// `readopt_from` is a V1 extern. It runs on the predecessor chain — that is
/// what makes the re-authored records land there, under the same key, with the
/// same entry hashes — and reaches ACROSS to `v2_cell` for one bounded page of
/// the successor's own export. So this connects to the role's v1 app (Task 33:
/// its binding, or the base app), which by the time `perform_revert` calls us
/// is once again the role's authoring app.
///
/// Every failure here is a [`super::revert::ReadoptStatus`], never a `Result`:
/// the revert has already succeeded by the time this runs, and a readopt that
/// could not connect must be REPORTED, not allowed to fail a remedy.
#[async_trait::async_trait]
impl super::revert::Readopter for HappLineageVehicle {
    async fn readopt(&self, role: &str, side_app_id: &str) -> super::revert::ReadoptStatus {
        use super::readopt::{call_readopt_from, fold_readopt, ReadoptInput, READOPT_PAGE_LIMIT};

        let not_attempted = |reason: String| super::revert::ReadoptStatus::NotAttempted {
            reason: format!(
                "role '{role}': {reason} — the window-time v2 records were NOT re-authored on v1 \
                 by this revert. They are intact and readable in the side app, which stays \
                 installed; pending re-authoring, never lost."
            ),
        };

        let side = match self.app_info(side_app_id).await {
            Ok(app) => app,
            Err(e) => return not_attempted(e),
        };
        let Some(v2_cell) = Self::role_cell(&side, role) else {
            return not_attempted(format!(
                "side app '{side_app_id}' has no provisioned cell for this role"
            ));
        };
        // **Task 33.** `readopt_from` re-authors on the PREDECESSOR — the cell
        // `perform_revert` has just returned authoring to — which is the
        // role's v1 binding, or the base app when it has none.
        let v1_app_id = self.v1_app_id(role);
        let v1_app = match self.app_info(&v1_app_id).await {
            Ok(app) => app,
            Err(e) => return not_attempted(e),
        };
        if Self::role_cell(&v1_app, role).is_none() {
            return not_attempted(format!(
                "v1 app '{v1_app_id}' has no provisioned cell for this role — nothing to \
                 re-author ONTO"
            ));
        }
        let client = match self.registry.connect_app(&v1_app_id, role).await {
            Ok(client) => client,
            Err(e) => {
                return not_attempted(format!("could not connect to v1 app '{v1_app_id}' ({e})"))
            }
        };

        let client_ref = &client;
        let cell_ref = &v2_cell;
        match fold_readopt(role, move |cursor| async move {
            call_readopt_from(
                client_ref,
                ReadoptInput {
                    v2_cell: cell_ref.clone(),
                    cursor,
                    limit: READOPT_PAGE_LIMIT,
                },
            )
            .await
        })
        .await
        {
            Ok(summary) => super::revert::ReadoptStatus::Readopted(summary),
            Err((reason, partial)) => super::revert::ReadoptStatus::Failed { reason, partial },
        }
    }
}

/// **Task 14b — the seal, on the same object that opened the window.**
///
/// # Why the client is the SIDE app's
///
/// `seal_close` is a V2 extern, and it must be: only the successor can author
/// the `OpenChain` that names the predecessor's close, and only the successor's
/// witness log can carry the close into the DHT where the integrity zome's
/// after-close rule can see it. So this connects to the side app and hands it
/// the BASE app's cell for the role — the exact inverse of the readopt above,
/// which is why both derive their cells through one [`HappLineageVehicle::role_cell`].
#[async_trait::async_trait]
impl super::sunset::ChainSealer for HappLineageVehicle {
    async fn seal_close(
        &self,
        role: &str,
        side_app_id: &str,
    ) -> Result<super::sunset::SealReceipt, String> {
        // **Task 33 — the seal aims at the role's DECLARED predecessor.**
        //
        // This was `role_cell(&base_app_info, role)`, so a sunset could only
        // ever close the household's OWN chain — and a close is irreversible
        // and earns its author a permanent block from every neighbour that
        // sees a write after it. Resolving v1 through the binding is what lets
        // a rehearsal seal a chain made for the purpose. An unbound role
        // answers the base app, so a real peer's sunset is unchanged.
        // **Task 33, fix round 1.** The seal is the irreversible act, so the
        // cleared-binding latch is checked here too and not only at the apply:
        // a window opened before a reset would otherwise reach this line with
        // the binding already gone.
        if let Some(refusal) = self.cleared_binding_refusal(role) {
            return Err(refusal);
        }
        let v1_app_id = self.v1_app_id(role);
        let v1_app = self.app_info(&v1_app_id).await?;
        let v1_cell = Self::role_cell(&v1_app, role).ok_or_else(|| {
            format!(
                "v1 app '{v1_app_id}' has no provisioned cell for role '{role}' — there is no \
                 chain to close"
            )
        })?;
        let client = self
            .registry
            .connect_app(side_app_id, role)
            .await
            .map_err(|e| format!("could not connect to side app '{side_app_id}' ({e})"))?;
        let receipt = super::sunset::call_seal_close(&client, &v1_cell).await?;

        // **Task 32 — the close is recorded DURABLY, here, because this is the
        // only place that holds the sealed `CellId`.**
        //
        // `LineageRoles::sunset` (which `perform_sunset` calls next) sets a flag
        // in process memory, and every boot rebuilds that map at base. So on
        // the one code path that matters — the restart — the in-memory answer to
        // "is this role's reading cell closed?" is `false`, `connect_role`
        // dials the base app, and `authorize_signing_credentials` authors a
        // `CapGrant` on a sealed chain. That is the exact action Task 30 found
        // blocking three household conductors permanently.
        //
        // The fence's ledger is the durable projection of that flag, keyed by
        // the cell rather than the role because a `CellId` is what the conductor
        // writes to and it outlives the role map. Recorded on `already_sealed`
        // and `resumed` too: those mean the chain IS closed, which is the fact
        // the fence needs, regardless of who closed it.
        if let Some(fence) = crate::closed_chain_fence::fence() {
            fence.record_closed(
                &v1_cell,
                Some(role),
                Some(&v1_app_id),
                &format!(
                    "sealed by seal_close toward '{side_app_id}' (close {}, open {})",
                    receipt.close_hash, receipt.open_hash
                ),
                super::state::now_unix(),
            );
        }

        Ok(receipt)
    }
}

#[async_trait::async_trait]
impl super::sunset::LineageSunsetter for HappLineageVehicle {
    async fn sunset_window(
        &self,
        role: &str,
        sunset_commitment_cid: &str,
    ) -> Result<super::sunset::SunsetReceipt, AdoptionRefusal> {
        super::sunset::perform_sunset(
            self.lineage.as_ref(),
            self,
            role,
            sunset_commitment_cid,
            super::state::now_unix(),
        )
        .await
    }
}

// ---------------------------------------------------------------------------
// app-bundle → the app-mount pointers (slice 2 of the elected-content spec)
// ---------------------------------------------------------------------------

/// The serving pointers ONE app slug should carry after this release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppMountPlan {
    pub slug: String,
    /// `(byte CID, bytes)` of the browser zip — `None` when the release
    /// carries no browser half for this app (its pointer is left alone).
    pub browser: Option<(String, u64)>,
    /// Byte CID of the server zip. `None` REMOVES a previously carried
    /// server bundle: the release is the whole truth for the app.
    pub server: Option<String>,
    pub mount: Option<String>,
}

/// The row pointer for an artifact: its byte CID, the one spelling the row,
/// `routes/apps`, SSR and `verify-served-shell.sh` read.
pub(crate) fn row_blob_hash(blob_cid: &str) -> String {
    blob_cid.to_string()
}

/// **Pure.** The browser pointer every bound slug's row must carry once
/// `manifest` is applied: `(slug, byte CID)`, for the slugs whose binding
/// names a browser half. The installed-reality check the adoption controller
/// runs on its idempotence exit compares these against the rows, so a pointer
/// another writer moved underneath an applied release is re-applied instead
/// of being reported `applied` forever (alpha, 2026-10-07).
pub fn expected_browser_pointers(manifest: &super::ReleaseManifest) -> Vec<(String, String)> {
    use super::AppArtifactKind;
    let mut out = Vec::new();
    for (slug, binding) in &manifest.applies_to.apps {
        if !binding.kinds.contains(&AppArtifactKind::Browser) {
            continue;
        }
        if let Some(artifact) = manifest.artifacts.iter().find(|a| {
            a.app.as_deref() == Some(slug.as_str()) && a.kind == Some(AppArtifactKind::Browser)
        }) {
            out.push((slug.clone(), row_blob_hash(&artifact.blob_cid)));
        }
    }
    out
}

/// **Pure.** The slugs whose row pointer (`actual`, `None` = no row or no
/// pointer) does not carry the browser bytes the applied release names.
pub fn drifted_pointers(
    expected: &[(String, String)],
    actual: &std::collections::BTreeMap<String, Option<String>>,
) -> Vec<String> {
    expected
        .iter()
        .filter(|(slug, hash)| actual.get(slug).and_then(|v| v.as_deref()) != Some(hash.as_str()))
        .map(|(slug, _)| slug.clone())
        .collect()
}

/// **Pure.** What every bound slug's row should point at after `verified`.
///
/// The positional pairing between `manifest.artifacts` and the staged paths is
/// checked here as every vehicle checks it; the shape floor has already proven
/// one artifact per declared (app, kind), so a lookup miss below is a payload
/// the vehicle cannot use, never a guess.
pub fn plan_app_mounts(verified: &VerifiedRelease) -> Result<Vec<AppMountPlan>, AdoptionRefusal> {
    use super::AppArtifactKind;

    const VEHICLE: &str = "app_mount_pointers";
    let manifest = &verified.manifest;
    if verified.artifact_paths.len() != manifest.artifacts.len() {
        return Err(AdoptionRefusal::new(
            RefusalReason::ApplyPayloadUnusable,
            format!(
                "{VEHICLE}: {} verified paths for {} declared artifacts — the positional pairing \
                 the vehicle relies on does not hold",
                verified.artifact_paths.len(),
                manifest.artifacts.len()
            ),
        ));
    }
    if manifest.applies_to.apps.is_empty() {
        return Err(AdoptionRefusal::new(
            RefusalReason::ApplyPayloadUnusable,
            format!("{VEHICLE}: the release binds no app slug"),
        ));
    }
    let artifact_for = |slug: &str, kind: AppArtifactKind| {
        manifest
            .artifacts
            .iter()
            .find(|a| a.app.as_deref() == Some(slug) && a.kind == Some(kind))
    };
    let mut plans = Vec::with_capacity(manifest.applies_to.apps.len());
    for (slug, binding) in &manifest.applies_to.apps {
        let mut plan = AppMountPlan {
            slug: slug.clone(),
            browser: None,
            server: None,
            mount: binding.mount.clone(),
        };
        for kind in &binding.kinds {
            let Some(artifact) = artifact_for(slug, *kind) else {
                return Err(AdoptionRefusal::new(
                    RefusalReason::ApplyPayloadUnusable,
                    format!(
                        "{VEHICLE}: '{slug}' declares kind '{}' and the release carries no \
                         artifact for it",
                        kind.label()
                    ),
                ));
            };
            match kind {
                AppArtifactKind::Browser => {
                    plan.browser = Some((row_blob_hash(&artifact.blob_cid), artifact.bytes))
                }
                AppArtifactKind::Server => plan.server = Some(row_blob_hash(&artifact.blob_cid)),
            }
        }
        plans.push(plan);
    }
    Ok(plans)
}

/// **Pure.** The row's metadata with `serverBlobCid` set to the plan's
/// server bundle — or removed when the release carries none. Every other key
/// (the slug's `releaseChannel` binding above all) is carried unchanged. A
/// metadata value that is not a JSON object is replaced by one: a row whose
/// metadata cannot be read cannot keep an executable identity either.
pub fn metadata_with_server_bundle(existing: Option<&str>, server: Option<&str>) -> String {
    let mut map = existing
        .and_then(|m| serde_json::from_str::<serde_json::Value>(m).ok())
        .and_then(|v| match v {
            serde_json::Value::Object(map) => Some(map),
            _ => None,
        })
        .unwrap_or_default();
    match server {
        Some(hash) => {
            map.insert(
                "serverBlobCid".to_string(),
                serde_json::Value::String(hash.to_string()),
            );
        }
        None => {
            map.remove("serverBlobCid");
        }
    }
    serde_json::Value::Object(map).to_string()
}

/// One slug's row as the vehicle reads it before deciding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppRowState {
    pub blob_cid: Option<String>,
    pub content_size_bytes: Option<i32>,
    pub server_blob_cid: Option<String>,
    pub metadata_json: Option<String>,
}

impl From<&crate::db::models::Content> for AppRowState {
    fn from(row: &crate::db::models::Content) -> Self {
        Self {
            blob_cid: row.blob_cid.clone(),
            content_size_bytes: row.content_size_bytes,
            server_blob_cid: row.server_blob_cid.clone(),
            metadata_json: row.metadata_json.clone(),
        }
    }
}

/// Whether the row of every slug in `plans` was read and points at exactly its bytes, the
/// server's too. `false` when there is no plan.
pub(crate) fn apps_in_place(pool: &crate::db::DbPool, plans: &[AppMountPlan]) -> bool {
    use crate::db::content_diesel::{get_content, MinTrust};
    let Ok(mut conn) = pool.get() else {
        return false;
    };
    let ctx = crate::db::AppContext::default_lamad();
    let is_in_place = |plan: &AppMountPlan| {
        let row = get_content(&mut conn, &ctx, &plan.slug, MinTrust::Invisible);
        matches!(&row, Ok(Some(row)) if app_mount_patch(plan, &row.into()).is_none())
    };
    !plans.is_empty() && plans.iter().all(is_in_place)
}

/// **Pure.** The patch that brings `row` to `plan`, or `None` when the row
/// already points at exactly these bytes (the idempotent no-op — a revert to
/// the release a peer already serves, or a re-sweep).
pub fn app_mount_patch(
    plan: &AppMountPlan,
    row: &AppRowState,
) -> Option<crate::db::content_diesel::ContentProjectionPatch> {
    let browser_current = match &plan.browser {
        None => true,
        Some((hash, bytes)) => {
            row.blob_cid.as_deref() == Some(hash.as_str())
                && row.content_size_bytes == Some(i32::try_from(*bytes).unwrap_or(i32::MAX))
        }
    };
    let server_current = row.server_blob_cid.as_deref() == plan.server.as_deref();
    if browser_current && server_current {
        return None;
    }
    Some(crate::db::content_diesel::ContentProjectionPatch {
        blob_cid: plan.browser.as_ref().map(|(hash, _)| hash.clone()),
        content_size_bytes: plan
            .browser
            .as_ref()
            .map(|(_, bytes)| i32::try_from(*bytes).unwrap_or(i32::MAX)),
        metadata_json: Some(metadata_with_server_bundle(
            row.metadata_json.as_deref(),
            plan.server.as_deref(),
        )),
        ..Default::default()
    })
}

/// **Slice 2's vehicle.** Point every slug an `app-bundle` release binds at
/// the release's browser (and server) bytes — all of them in ONE diesel
/// transaction, or none.
///
/// # What it checks before it writes anything
///
/// For every slug, first: the row exists (`app_slug_row_absent`, transient —
/// the row may not have projected here yet), and the row's OWN metadata names
/// this release's channel (`app_slug_not_bound_to_channel`, terminal — the
/// mutual binding check: a release can never capture a slug that did not
/// choose to be elected this way). A refusal on any slug writes no slug.
///
/// # What it writes
///
/// The same per-field `ContentProjectionPatch` write every row projection uses
/// (`blob_cid` + `content_size_bytes`, and `metadata_json` whose
/// `serverBlobCid` projects `server_blob_cid`) — never an anchor, never a
/// head stamp. The slug's head is untouched; its channel elects its bytes, and
/// `head_adoption::held_by_release_channel` keeps the heal from undoing it.
///
/// # Idempotent, and revert is free
///
/// A slug already pointing at these bytes is left alone; a release every slug
/// already serves writes nothing and still returns a receipt (the C6b shape).
/// Revert is this same apply on the prior manifest. After a commit that moved
/// anything, `ContentUpdated{id: slug}` is emitted per moved slug, so the
/// doorway's `bundle_heads` re-projects without waiting for its tick.
pub struct AppBundleVehicle {
    pool: crate::db::DbPool,
    ctx: crate::db::AppContext,
    events: Option<Arc<crate::services::events::EventBus>>,
}

impl AppBundleVehicle {
    pub fn new(
        pool: crate::db::DbPool,
        ctx: crate::db::AppContext,
        events: Option<Arc<crate::services::events::EventBus>>,
    ) -> Self {
        Self { pool, ctx, events }
    }

    /// Read, check and write every bound slug in one transaction. Returns the
    /// slugs whose rows moved.
    fn write_all(
        &self,
        channel_id: &str,
        plans: &[AppMountPlan],
    ) -> Result<Vec<String>, AdoptionRefusal> {
        use crate::db::content_diesel;
        use diesel::Connection;

        /// Diesel's transaction wants an error it can build from its own; the
        /// refusal rides beside it so a rollback never loses the reason.
        enum TxError {
            Refused(AdoptionRefusal),
            Db(diesel::result::Error),
        }
        impl From<diesel::result::Error> for TxError {
            fn from(e: diesel::result::Error) -> Self {
                TxError::Db(e)
            }
        }
        impl From<AdoptionRefusal> for TxError {
            fn from(r: AdoptionRefusal) -> Self {
                TxError::Refused(r)
            }
        }

        let mut conn = self.pool.get().map_err(|e| {
            AdoptionRefusal::new(
                RefusalReason::ApplyFailed,
                format!("app_mount_pointers: no database connection ({e})"),
            )
        })?;
        let outcome = conn.transaction::<Vec<String>, TxError, _>(|conn| {
            // Every check before any write: a refusal on the last slug must
            // leave the first one untouched, whatever the rollback does.
            let mut patches = Vec::with_capacity(plans.len());
            for plan in plans {
                let row = content_diesel::get_content(
                    conn,
                    &self.ctx,
                    &plan.slug,
                    content_diesel::MinTrust::Invisible,
                )
                .map_err(|e| {
                    AdoptionRefusal::new(
                        RefusalReason::ApplyFailed,
                        format!("app_mount_pointers: could not read '{}' ({e})", plan.slug),
                    )
                })?
                .ok_or_else(|| {
                    AdoptionRefusal::new(
                        RefusalReason::AppSlugRowAbsent,
                        format!(
                            "'{}' has no content row on this peer yet — it may simply not have \
                             projected here",
                            plan.slug
                        ),
                    )
                })?;
                let bound = crate::services::head_adoption::bound_release_channel(
                    row.metadata_json.as_deref(),
                );
                if bound.as_deref() != Some(channel_id) {
                    return Err(AdoptionRefusal::new(
                        RefusalReason::AppSlugNotBoundToChannel,
                        format!(
                            "'{}' names release channel {bound:?} in its own metadata, not \
                             '{channel_id}' — a slug is elected by exactly one mechanism, chosen \
                             in its own metadata (`release-ceremony.ts channel bind`)",
                            plan.slug
                        ),
                    )
                    .into());
                }
                if let Some(patch) = app_mount_patch(plan, &AppRowState::from(&row)) {
                    patches.push((plan.slug.clone(), patch));
                }
            }
            for (slug, patch) in &patches {
                content_diesel::apply_content_patch_fields(conn, &self.ctx, slug, patch).map_err(
                    |e| {
                        AdoptionRefusal::new(
                            RefusalReason::ApplyFailed,
                            format!(
                                "app_mount_pointers: writing '{slug}' failed ({e}) — the \
                                 transaction rolled back, no slug moved"
                            ),
                        )
                    },
                )?;
            }
            Ok(patches.into_iter().map(|(slug, _)| slug).collect())
        });
        match outcome {
            Ok(moved) => Ok(moved),
            Err(TxError::Refused(refusal)) => Err(refusal),
            Err(TxError::Db(e)) => Err(AdoptionRefusal::new(
                RefusalReason::ApplyFailed,
                format!("app_mount_pointers: the transaction failed ({e}) — no slug moved"),
            )),
        }
    }
}

#[async_trait::async_trait]
impl ApplyVehicle for AppBundleVehicle {
    async fn apply(&self, verified: &VerifiedRelease) -> Result<AppliedReceipt, AdoptionRefusal> {
        let plans = plan_app_mounts(verified)?;
        let moved = self.write_all(&verified.channel_id, &plans)?;

        if let Some(events) = self.events.as_ref() {
            for slug in &moved {
                events.emit(crate::services::events::StorageEvent::ContentUpdated {
                    id: slug.clone(),
                });
            }
        }

        let apps: serde_json::Map<String, serde_json::Value> = plans
            .iter()
            .map(|plan| {
                (
                    plan.slug.clone(),
                    serde_json::json!({
                        "browser": plan.browser.as_ref().map(|(hash, _)| hash.clone()),
                        "server": plan.server.clone(),
                        "mount": plan.mount.clone(),
                        "moved": moved.contains(&plan.slug),
                    }),
                )
            })
            .collect();
        tracing::info!(
            channel = %verified.channel_id,
            release_cid = %verified.release_cid,
            moved = ?moved,
            slugs = plans.len(),
            "release-adoption: app-bundle applied — bound slugs point at the release's bytes"
        );
        Ok(receipt(
            verified,
            "app_mount_pointers",
            serde_json::json!({
                "apps": apps,
                "moved": moved.len(),
                "alreadyCurrent": moved.is_empty(),
            }),
        ))
    }

    fn handles(&self) -> &'static [ArtifactClass] {
        &[ArtifactClass::AppBundle]
    }

    fn name(&self) -> &'static str {
        "app_mount_pointers"
    }
}

// ---------------------------------------------------------------------------
// config-epr → the rung-4 watched runtime-config file
// ---------------------------------------------------------------------------

/// The config vehicle: write the release's payload to the watched
/// runtime-config path and reload NOW.
///
/// Rung 4 already owns the hard part — the file is polled, the registry applies
/// the parsed map, an absent key restores the boot value, and provenance stays
/// visible on `/admin/runtime-config`. This vehicle's whole job is to put the
/// right bytes there and to refuse the two ways that would be a lie.
pub struct ConfigEprVehicle;

impl ConfigEprVehicle {
    pub fn new() -> Self {
        Self
    }

    /// Keys in `parsed` that this process captured once at boot.
    ///
    /// [`crate::runtime_config::BOOT_ONLY`] holds two shapes: a bare NAME, and
    /// a `NAME=VALUE` entry whose *disabled case* alone is boot-only
    /// (`PROJECTION_RECONCILE_SECS=0` — the nonzero cadence IS hot). Both are
    /// honoured, so a release setting a hot cadence is not refused for sharing
    /// a name with a cold one.
    fn boot_only_keys(parsed: &BTreeMap<String, String>) -> Vec<String> {
        let mut refused = Vec::new();
        for flag in crate::runtime_config::BOOT_ONLY.iter() {
            let (name, only_value) = match flag.name.split_once('=') {
                Some((n, v)) => (n, Some(v)),
                None => (flag.name, None),
            };
            let Some(declared) = parsed.get(name) else {
                continue;
            };
            let bites = match only_value {
                None => true,
                Some(v) => declared.trim() == v,
            };
            if bites {
                refused.push(format!("{name} ({})", flag.reason));
            }
        }
        refused
    }
}

impl Default for ConfigEprVehicle {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait::async_trait]
impl ApplyVehicle for ConfigEprVehicle {
    async fn apply(&self, verified: &VerifiedRelease) -> Result<AppliedReceipt, AdoptionRefusal> {
        let (_, path) = sole_artifact(verified, "runtime_config_reload")?;

        let Some(config_path) = crate::runtime_config::config_path() else {
            return Err(AdoptionRefusal::new(
                RefusalReason::RuntimeConfigUnwatched,
                format!(
                    "no watched runtime-config path on this node ({} is unset) — writing a config \
                     file nothing reads would report 'applied' and change nothing",
                    crate::runtime_config::PATH_ENV
                ),
            ));
        };

        let payload = tokio::fs::read_to_string(path).await.map_err(|e| {
            AdoptionRefusal::new(
                RefusalReason::ApplyPayloadUnusable,
                format!(
                    "the verified config artifact at {} is not readable UTF-8 text ({e})",
                    path.display()
                ),
            )
        })?;
        let parsed = crate::runtime_config::parse(&payload);
        if parsed.is_empty() {
            return Err(AdoptionRefusal::new(
                RefusalReason::ApplyPayloadUnusable,
                "the config artifact names no keys — a release that changes nothing is a \
                 publishing mistake, not a config",
            ));
        }

        let boot_only = ConfigEprVehicle::boot_only_keys(&parsed);
        if !boot_only.is_empty() {
            return Err(AdoptionRefusal::new(
                RefusalReason::ConfigKnobBootOnly,
                format!(
                    "the release names knob(s) this process captured once at boot: {} — writing \
                     them would report 'applied' and change nothing",
                    boot_only.join("; ")
                ),
            ));
        }

        // Keys the registry does not know are CARRIED, not refused. A peer one
        // build behind must still be able to take a release that ADDED a key
        // within the lineage window — that is the additive-wire floor the
        // envelope asserted, applied to config. They are reported so the
        // silence is legible.
        let known: Vec<&str> = crate::runtime_config::SPECS
            .iter()
            .map(|s| s.name)
            .chain(crate::runtime_config::TEXT_SPECS.iter().map(|s| s.name))
            .collect();
        let ignored: Vec<&String> = parsed
            .keys()
            .filter(|k| !known.contains(&k.as_str()))
            .collect();

        elohim_device_runtime::manifest_store::for_runtime_config(&config_path)
            .and_then(|store| store.config_release(&payload))
            .map_err(|e| AdoptionRefusal::new(RefusalReason::ApplyFailed, e.to_string()))?;

        // Same PID, immediately — rather than waiting up to POLL_INTERVAL_SECS
        // for the watcher. The watcher stays the backstop; this is what makes
        // the receipt's "seconds" claim true.
        let outcome = crate::runtime_config::reload_now();

        tracing::info!(
            channel = %verified.channel_id,
            release_cid = %verified.release_cid,
            path = %config_path.display(),
            keys = parsed.len(),
            changed = outcome.changed,
            "release-adoption: config release applied and reloaded in-process"
        );

        Ok(receipt(
            verified,
            "runtime_config_reload",
            serde_json::json!({
                "path": config_path.display().to_string(),
                "keysDeclared": parsed.len(),
                "settingsChanged": outcome.changed,
                "ignoredKeys": ignored,
                "reloadError": outcome.error,
            }),
        ))
    }

    fn handles(&self) -> &'static [ArtifactClass] {
        &[ArtifactClass::ConfigEpr]
    }

    fn name(&self) -> &'static str {
        "runtime_config_reload"
    }
}

// ---------------------------------------------------------------------------
// storage-binary → the exe slot. STAGED, never executed.
// ---------------------------------------------------------------------------

/// Stage a verified storage binary into the well-known slot and stop.
///
/// # The stakes gate (spec §9)
///
/// Fleet binaries are OUT of this rung by design: a fleet binary replacing
/// itself is a bigger safety bite, and fleet binaries stay on the now-cheap
/// staggered, conductor-preserving k8s roll. The line is drawn at the peer's
/// DECLARED network stakes, not at a hostname or an env sniff, because the
/// declaration is the thing the trust plane already resolves and already
/// fails closed on: [`crate::trust::StakesResolver`] answers `Bootstrap` when
/// nothing is declared, and only an explicit `Simulacra` declaration —
/// the developer/test-fixture trust context — opens the gate.
///
/// # And it never execs
///
/// The slot is written, the channel is marked `pending-restart`, and that is
/// the whole vehicle. Consuming the slot is an operator/harness act. See the
/// module docs.
pub struct StorageBinaryVehicle {
    staging_root: PathBuf,
    stakes: Arc<dyn StakesResolver + Send + Sync>,
    /// What the stakes resolver is keyed by on this node (the installed app id
    /// today — the same scope `main` resolves the reconcile gradient with).
    stakes_scope: String,
}

impl StorageBinaryVehicle {
    pub fn new(
        staging_root: impl Into<PathBuf>,
        stakes: Arc<dyn StakesResolver + Send + Sync>,
        stakes_scope: impl Into<String>,
    ) -> Self {
        Self {
            staging_root: staging_root.into(),
            stakes,
            stakes_scope: stakes_scope.into(),
        }
    }

    /// The slot this vehicle writes. Normative — T6 reads it.
    pub fn slot(&self) -> PathBuf {
        slot_path(&self.staging_root)
    }
}

#[async_trait::async_trait]
impl ApplyVehicle for StorageBinaryVehicle {
    async fn apply(&self, verified: &VerifiedRelease) -> Result<AppliedReceipt, AdoptionRefusal> {
        let (artifact, path) = sole_artifact(verified, "exe_slot_stage")?;

        let (stage, provenance) = self.stakes.stage_for(&self.stakes_scope);
        if stage != NetworkStage::Simulacra {
            return Err(AdoptionRefusal::new(
                RefusalReason::BinaryStakesNotSimulacra,
                format!(
                    "declared network stakes for scope '{}' are {stage:?} (provenance \
                     {provenance:?}); the storage-binary rung is LOCAL and MESH only (spec §9) — \
                     fleet binaries stay on the staggered, conductor-preserving roll",
                    self.stakes_scope
                ),
            ));
        }

        let slot = self.slot();
        let bytes = tokio::fs::read(path).await.map_err(|e| {
            AdoptionRefusal::new(
                RefusalReason::ApplyFailed,
                format!(
                    "could not read the verified binary at {}: {e}",
                    path.display()
                ),
            )
        })?;
        write_atomic(&slot, &bytes).map_err(|e| {
            AdoptionRefusal::new(
                RefusalReason::ApplyFailed,
                format!("could not stage the binary at {}: {e}", slot.display()),
            )
        })?;

        // A staged binary that is not executable is a slot the restart arm will
        // silently decline (its `-x` checks), which reads to an operator as
        // "the release never landed".
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&slot, std::fs::Permissions::from_mode(0o755)).map_err(
                |e| {
                    AdoptionRefusal::new(
                        RefusalReason::ApplyFailed,
                        format!("could not mark {} executable: {e}", slot.display()),
                    )
                },
            )?;
        }

        let staged_at = now_unix();
        let sidecar = serde_json::json!({
            "channelId": verified.channel_id,
            "releaseCid": verified.release_cid,
            "filename": artifact.filename,
            "bytes": artifact.bytes,
            "blobCid": artifact.blob_cid,
            "stagedAtUnix": staged_at,
            "pendingRestart": true,
            "note": "STAGED, NOT RUNNING. This process never execs a staged binary; a restart \
                     arm consumes the slot.",
        });
        let sidecar_path = self.staging_root.join(SLOT_DIR).join(SLOT_RECEIPT_NAME);
        if let Err(e) = write_atomic(
            &sidecar_path,
            serde_json::to_vec_pretty(&sidecar)
                .unwrap_or_default()
                .as_slice(),
        ) {
            // The slot is what matters; the sidecar is a convenience for a
            // reader with a filesystem and no HTTP client. Losing it degrades
            // legibility, never correctness — so it warns and does not refuse
            // an apply that actually happened.
            tracing::warn!(
                path = %sidecar_path.display(),
                error = %e,
                "release-adoption: staged the binary but could not write its sidecar receipt"
            );
        }

        tracing::warn!(
            channel = %verified.channel_id,
            release_cid = %verified.release_cid,
            slot = %slot.display(),
            bytes = artifact.bytes,
            "release-adoption: storage binary STAGED and pending restart — this process will NOT \
             exec it; run the harness restart arm to consume the slot"
        );

        Ok(receipt(
            verified,
            "exe_slot_stage",
            serde_json::json!({
                "slot": slot.display().to_string(),
                "sidecar": sidecar_path.display().to_string(),
                "bytes": artifact.bytes,
                "blobCid": artifact.blob_cid,
                "pendingRestart": true,
                "stakes": format!("{stage:?}"),
            }),
        ))
    }

    fn handles(&self) -> &'static [ArtifactClass] {
        &[ArtifactClass::StorageBinary]
    }

    fn name(&self) -> &'static str {
        "exe_slot_stage"
    }
}

// ---------------------------------------------------------------------------
// The T4 → T5 seam: attesting what the apply actually did
// ---------------------------------------------------------------------------

/// Upper bound on how long a post-apply soak observer sleeps before authoring.
///
/// A channel discipline may declare any `soakSecs`; this process will not hold
/// a task open for more than a day waiting to attest, because a soak longer
/// than the peer's own uptime is not evidence about this apply — it is evidence
/// about whatever process happens to be running when the timer fires.
pub const MAX_SOAK_WAIT_SECS: u64 = 24 * 60 * 60;

/// How long the observer will actually wait, given a discipline's declared
/// `soakSecs`. A function rather than an inline `.min()` so the bound is a named
/// thing a test can exercise across the range, including the pathological one.
pub fn bounded_soak_wait(declared_secs: u64) -> u64 {
    declared_secs.min(MAX_SOAK_WAIT_SECS)
}

/// Authors this peer's soak attestation for a release it applied, through T5's
/// rail (`release_attestation::author_soak_attestation`).
///
/// # Why the attestation is not authored at apply time
///
/// The rail takes a `SoakContext` carrying a real `windowStart`/`windowEnd` and
/// a `SoakOutcome` carrying real probe results. Authoring at t=apply would mint
/// an attestation for a window that never ran — evidence that a *different*
/// peer's threshold arm would then count toward promotion. C1 excludes the
/// builder's own attestation precisely so that a release cannot earn itself;
/// an instantaneous soak would reopen the same hole one step further down. So
/// the observer waits the declared window and attests what it actually saw.
pub struct SoakAttestor {
    hc: Arc<crate::hc_client::HcClient>,
    device_id: String,
    device_archetype: String,
    capability_level: i32,
    region: Option<String>,
    household_id: Option<String>,
    node_role: Option<String>,
    build_info: crate::services::release_attestation::BuildInfoRef,
}

impl SoakAttestor {
    /// Populate from the same runtime sources boot registration reads.
    pub fn from_runtime(
        hc: Arc<crate::hc_client::HcClient>,
        config: &crate::config::Config,
        device_id: impl Into<String>,
        capability_level: i32,
        build: &elohim_compute::BuildInfo,
    ) -> Self {
        Self {
            hc,
            device_id: device_id.into(),
            device_archetype: config
                .device_archetype
                .clone()
                .unwrap_or_else(|| "unknown".to_string()),
            capability_level,
            region: config.region.clone(),
            household_id: config.household_id.clone(),
            node_role: config.node_role.clone(),
            build_info: crate::services::release_attestation::BuildInfoRef::from(build),
        }
    }

    fn context(
        &self,
        channel_id: &str,
        window_start_unix: i64,
        window_end_unix: i64,
    ) -> crate::services::release_attestation::SoakContext {
        crate::services::release_attestation::SoakContext {
            channel_id: channel_id.to_string(),
            device_id: self.device_id.clone(),
            device_archetype: self.device_archetype.clone(),
            capability_level: self.capability_level,
            region: self.region.clone(),
            household_id: self.household_id.clone(),
            node_role: self.node_role.clone(),
            build_info: self.build_info.clone(),
            window_start: rfc3339(window_start_unix),
            window_end: rfc3339(window_end_unix),
        }
    }
}

fn rfc3339(unix: i64) -> String {
    chrono::DateTime::from_timestamp(unix, 0)
        .unwrap_or_else(chrono::Utc::now)
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// How often a wait asks whether the application still stands.
const LOOK_EVERY: Duration = Duration::from_secs(5);

/// How often an attempt asks for a new reading of the running cells before it gives up.
/// More than once, because the read of another caller can be under way.
const READING_TRIES: u32 = 4;

/// The time between the two looks that must both miss a cell.
const SECOND_LOOK_AFTER: Duration = Duration::from_secs(60);

/// How long a release rests after an attempt that ended without a report. An attempt asks
/// the conductor, so not every sweep may start one.
const AGAIN_AFTER: Duration = Duration::from_secs(5 * 60);

/// How long the conductor may take to list its apps.
const LIST_APPS_LIMIT: Duration = Duration::from_secs(30);

/// Reads the run of each cell that runs. `None` when that is not known, and for a reading
/// with a number up to `after`.
///
/// All answers come from one reading. A cell of an older one could otherwise be taken as
/// proof that the conductor did not restart.
fn read_runs(
    cache: &MembershipCache,
    cells: &BTreeMap<String, CellId>,
    after: u64,
    at: ObservedAt,
) -> Option<BTreeMap<String, u64>> {
    let first = cells.values().next()?;
    let before = cache.cell_running_observed_at(first, at);
    if before.running.is_none() || before.seq <= after {
        return None;
    }
    let runs = cells
        .iter()
        .filter_map(|(role, cell)| Some((role.clone(), cache.presence_run_at(cell, at)?)))
        .collect();
    (cache.cell_running_observed_at(first, at) == before).then_some(runs)
}

/// One look at the app that a release changed.
#[derive(Debug, Clone)]
struct Look {
    app_id: String,
    /// Every provisioned cell of the app, by role.
    cells: BTreeMap<String, CellId>,
    /// The roles the release touches.
    required: BTreeSet<String>,
    /// The run of each cell that runs.
    runs: BTreeMap<String, u64>,
}

/// Decides at the end of the wait. `Ok(None)` is a pass, `Ok(Some(role))` a cell that does
/// not run, and an error says why nothing can be told.
///
/// An absent cell is a failure only when another one still has its first run, because then
/// the conductor did not restart. `is_served` says that the app still serves a role: one
/// that was closed or moved to another app may stop.
fn judge_end(
    begun: &Look,
    now: &Look,
    is_served: impl Fn(&str) -> bool,
) -> Result<Option<String>, &'static str> {
    if now.cells != begun.cells {
        return Err("the app was installed again during the wait");
    }
    let has_first_run = |role: &String| {
        let first = begun.runs.get(role);
        first.is_some() && first == now.runs.get(role)
    };
    if begun.required.iter().all(has_first_run) {
        return Ok(None);
    }
    let is_gone = |role: &&String| !now.runs.contains_key(*role) && is_served(role);
    match begun.required.iter().find(is_gone) {
        Some(role) if begun.runs.keys().any(has_first_run) => Ok(Some(role.clone())),
        _ => Err("its cells did not run through the whole wait"),
    }
}

/// Whether `release_cid` still authors in the app that its lineage window opened. A
/// reset or a revert ends that. A sunset does not: the role stays on that app for good.
fn crossing_stands(lineage: Option<&LineageRoles>, change: &Change, release_cid: &str) -> bool {
    let (Some(lineage), Change::Role(role)) = (lineage, change) else {
        return false;
    };
    let windows = lineage.snapshot();
    windows.get(role).is_some_and(|window| {
        let origin = window.origin.as_ref();
        window.authoring_app_id != window.v1_app_id_or(lineage.base_app_id())
            && origin.is_some_and(|origin| origin.release_cid == release_cid)
    })
}

/// When the next attempt to observe a release on a channel may start, or `None` while one is
/// under way and once this peer has reported. One entry for each release applied here.
static NEXT_ATTEMPT: Mutex<BTreeMap<(String, String), Option<Instant>>> =
    Mutex::new(BTreeMap::new());

/// The place of the one attempt to observe a release on a channel. When dropped it is free
/// after [`AGAIN_AFTER`], or never once this peer has reported.
pub(crate) struct ObserverPlace {
    key: (String, String),
    is_reported: bool,
}

impl ObserverPlace {
    pub(crate) fn take(channel_id: &str, release_cid: &str, now: Instant) -> Option<Self> {
        let key = (channel_id.to_string(), release_cid.to_string());
        let mut next = NEXT_ATTEMPT.lock().unwrap_or_else(|e| e.into_inner());
        let is_free = next
            .get(&key)
            .is_none_or(|at| at.is_some_and(|at| at <= now));
        // Built only when the place is free, because dropping one frees it.
        is_free.then(|| {
            next.insert(key.clone(), None);
            let is_reported = false;
            Self { key, is_reported }
        })
    }
}

impl Drop for ObserverPlace {
    fn drop(&mut self) {
        if !self.is_reported {
            let mut next = NEXT_ATTEMPT.lock().unwrap_or_else(|e| e.into_inner());
            next.insert(self.key.clone(), Some(Instant::now() + AGAIN_AFTER));
        }
    }
}

/// One application to observe.
pub(crate) struct Observation {
    pub(crate) channel_id: String,
    pub(crate) release_cid: String,
    pub(crate) application: u64,
    pub(crate) subject: Arc<AppliedSubject>,
    pub(crate) lineage: Option<Arc<LineageRoles>>,
    pub(crate) installed: Option<Arc<dyn InstalledRealitySource>>,
}

impl Observation {
    /// An error says why there is nothing left to observe.
    pub(crate) fn stands(&self) -> Result<(), &'static str> {
        let followed = super::watch::followed_from_runtime_config();
        match state::standing_application(&followed, &self.channel_id, self.application) {
            None => return Err("this peer no longer runs what it applied"),
            // The wait would observe what ran before.
            Some(true) => return Err("it waits for a restart"),
            Some(false) => {}
        }
        let lineage = self.lineage.as_deref();
        if self.subject.in_window
            && !crossing_stands(lineage, &self.subject.change, &self.release_cid)
        {
            return Err("its lineage window is gone");
        }
        Ok(())
    }

    /// Waits for `time`, or until the application no longer stands.
    async fn wait(&self, time: Duration) -> Result<(), &'static str> {
        let since = Instant::now();
        loop {
            self.stands()?;
            let left = time.saturating_sub(since.elapsed());
            if left.is_zero() {
                return Ok(());
            }
            tokio::time::sleep(left.min(LOOK_EVERY)).await;
        }
    }

    /// The app whose cells must run, or `None` when the release changes no cell.
    fn app_id(&self, own_app_id: &str) -> Option<String> {
        let lineage = self.lineage.as_deref();
        let base = || lineage.map_or(own_app_id, LineageRoles::base_app_id);
        match (&self.subject.change, lineage) {
            (Change::Settings | Change::Program | Change::Apps(_), _) => None,
            (Change::Role(role), Some(lineage)) if self.subject.in_window => {
                Some(lineage.app_id_for(role))
            }
            (Change::Role(_) | Change::AnyRole, _) => Some(base().to_string()),
        }
    }

    /// Whether this peer runs the coordinators of the release for all of `required`.
    async fn runs_target(&self, required: &BTreeSet<String>) -> bool {
        // Installed reality reads the base app. A crossed role runs in another one, where
        // its window tells.
        if self.subject.in_window {
            return true;
        }
        match self.installed.as_ref() {
            Some(source) => self.subject.runs_on(&source.read().await, required),
            None => false,
        }
    }

    /// Whether the looked at app serves `role`: it is neither closed nor in another app.
    fn is_served(&self, look: &Look, role: &str) -> bool {
        let lineage = self.lineage.as_deref();
        let is_routed_here = lineage.is_none_or(|roles| roles.app_id_for(role) == look.app_id);
        let is_closed = crate::closed_chain_fence::fence()
            .zip(look.cells.get(role))
            .is_some_and(|(fence, cell)| fence.closed_record(cell).is_some());
        is_routed_here && !is_closed
    }
}

/// Every provisioned cell of `app_id`, by role. `None` when that could not be read.
async fn provisioned_cells(
    hc: &crate::hc_client::HcClient,
    app_id: &str,
) -> Option<BTreeMap<String, CellId>> {
    let admin = hc.admin_websocket();
    let apps = tokio::time::timeout(LIST_APPS_LIMIT, admin.list_apps(None)).await;
    let apps = apps.ok()?.ok()?;
    let app = apps.iter().find(|app| app.installed_app_id == app_id)?;
    let mut provisioned = BTreeMap::new();
    for (role, cells) in &app.cell_info {
        for cell in cells {
            if let holochain_client::CellInfo::Provisioned(cell) = cell {
                provisioned.insert(role.clone(), cell.cell_id.clone());
            }
        }
    }
    Some(provisioned)
}

/// Starts one attempt to observe an application, beside the sweep. It checks that every
/// cell the release touches runs, waits as long as the release asks for, and authors what
/// it saw.
///
/// When anything is unclear the attempt ends, says why and publishes nothing. A later sweep
/// that finds the release applied starts the next one. **A FAILING soak is authored too**
/// (spec §6 step 5), but only for something seen, because it feeds a revert.
///
/// The wait is held in memory. A restart of this process begins it again.
///
/// bounded-work: one task per followed channel and release, which waits at most
/// [`MAX_SOAK_WAIT_SECS`] and writes at most once for each rung of the backoff ladder.
pub(crate) fn spawn_soak_observer(
    attestor: Arc<SoakAttestor>,
    seen: Observation,
    mut place: ObserverPlace,
) {
    tokio::spawn(async move {
        match attestor.observe(&seen).await {
            Ok(()) => place.is_reported = true,
            Err(why) => tracing::info!(
                channel = %seen.channel_id,
                release_cid = %seen.release_cid,
                "release-adoption: this attempt gives no soak attestation, because {why}"
            ),
        }
        drop(place);
    });
}

impl SoakAttestor {
    /// `Ok` when a report of this peer stands, from this attempt or an earlier one.
    async fn observe(&self, seen: &Observation) -> Result<(), String> {
        let ctx = ReleaseAttestationCtx::new(self.hc.clone());
        if has_own_report(&ctx, &seen.release_cid, seen.subject.soak_secs).await? {
            tracing::info!(
                channel = %seen.channel_id,
                release_cid = %seen.release_cid,
                "release-adoption: this peer already reported about the release it runs"
            );
            return Ok(());
        }
        let wait = Duration::from_secs(bounded_soak_wait(seen.subject.soak_secs));
        // A release that asks for no wait is not held up by a question about cells.
        let app_id = seen.app_id(self.hc.app_id()).filter(|_| !wait.is_zero());
        let begun = match app_id {
            Some(app_id) => Some(self.look(seen, app_id).await?),
            None => None,
        };
        if let Some(look) = &begun {
            let mut required = look.required.iter();
            if let Some(role) = required.find(|role| !look.runs.contains_key(*role)) {
                return Err(format!("the cell of role '{role}' does not run yet"));
            }
        }

        let start_unix = now_unix();
        // The wall clock can be set during the wait, so it gives the start only.
        let since = Instant::now();
        tracing::info!(
            channel = %seen.channel_id,
            release_cid = %seen.release_cid,
            "release-adoption: running since {}, needs {} s more",
            rfc3339(start_unix),
            wait.as_secs()
        );
        seen.wait(wait).await?;
        let waited = i64::try_from(since.elapsed().as_secs()).unwrap_or(i64::MAX);
        let end_unix = start_unix.saturating_add(waited);
        let outcome = match &begun {
            Some(begun) => self.judge_cells(seen, begun).await?,
            None => SoakOutcome::pass(probes(false, None)),
        };
        let soak = self.context(&seen.channel_id, start_unix, end_unix);
        self.author(&ctx, seen, soak, outcome).await
    }

    /// Reads which cells the app has and which of them run now. It is an error when this
    /// peer does not run the coordinators of the release.
    async fn look(&self, seen: &Observation, app_id: String) -> Result<Look, String> {
        let cells = provisioned_cells(&self.hc, &app_id).await;
        let cells = cells.ok_or("the conductor did not show the cells of the app")?;
        let required = seen.subject.required_roles(|role| cells.contains_key(role));
        if required.is_empty() || !required.iter().all(|role| cells.contains_key(role)) {
            return Err("the app does not have every cell of the release".to_string());
        }
        if !seen.runs_target(&required).await {
            return Err("this peer was not seen to run its coordinators".to_string());
        }
        let after = crate::conductor_bridge_health::next_obs_seq();
        for _ in 0..READING_TRIES {
            seen.wait(MEMBERSHIP_REFRESH_INTERVAL).await?;
            let admin = self.hc.admin_websocket();
            membership().refresh_if_stale(&admin).await;
            if let Some(runs) = read_runs(membership(), &cells, after, ObservedAt::now()) {
                return Ok(Look {
                    app_id,
                    cells,
                    required,
                    runs,
                });
            }
        }
        Err("the conductor did not say which cells run".to_string())
    }

    /// What the wait showed. A cell counts as failed when two looks miss it.
    async fn judge_cells(&self, seen: &Observation, begun: &Look) -> Result<SoakOutcome, String> {
        let is_served = |role: &str| seen.is_served(begun, role);
        let now = self.look(seen, begun.app_id.clone()).await?;
        let Some(role) = judge_end(begun, &now, is_served)? else {
            return Ok(SoakOutcome::pass(probes(true, None)));
        };
        seen.wait(SECOND_LOOK_AFTER).await?;
        let now = self.look(seen, begun.app_id.clone()).await?;
        if judge_end(begun, &now, is_served)?.as_ref() != Some(&role) {
            return Err(format!("the cell of role '{role}' was absent only briefly"));
        }
        let detail = format!("the cell of role '{role}' does not run");
        let note = format!("at the end of the wait {detail}");
        Ok(SoakOutcome::fail(probes(true, Some(detail)), note))
    }

    /// Writes the report, and tries again on the ladder of the sweeps when that fails. An
    /// error can hide a report that was written, and withdrawn since, so each try asks first.
    async fn author(
        &self,
        ctx: &ReleaseAttestationCtx,
        seen: &Observation,
        soak: crate::services::release_attestation::SoakContext,
        outcome: SoakOutcome,
    ) -> Result<(), String> {
        let (channel, release_cid) = (&seen.channel_id, &seen.release_cid);
        for pause in state::BACKOFF_LADDER_SECS {
            seen.wait(Duration::from_secs(pause)).await?;
            match has_own_report(ctx, release_cid, seen.subject.soak_secs).await {
                Ok(true) => return Ok(()),
                Ok(false) => {}
                Err(why) => {
                    tracing::info!(
                        %channel, %release_cid,
                        "release-adoption: the soak attestation is not written yet, because {why}"
                    );
                    continue;
                }
            }
            // The write then waits for its turn at the conductor. An application that ends
            // in that time is still reported.
            seen.stands()?;
            match author_soak_attestation(ctx, release_cid, soak.clone(), outcome.clone()).await {
                Ok(attestation) => {
                    tracing::info!(
                        %channel, %release_cid,
                        attestation = %attestation.cid,
                        soak_secs = seen.subject.soak_secs,
                        "release-adoption: soak attestation authored for an applied release"
                    );
                    return Ok(());
                }
                Err(error) => tracing::warn!(
                    %channel, %release_cid, %error,
                    "release-adoption: could not author the soak attestation for an applied \
                     release"
                ),
            }
        }
        Err("it could not be written".to_string())
    }
}

/// The probes. Deliberately few and deliberately about THIS release: a soak attestation is
/// evidence that the peer kept running the thing it adopted, not a general health report
/// (the runtime passport and the device-health kind already carry that).
///
/// `process-survived-window` is green because this line runs: the task lives in the process
/// that waited. A peer whose apply wedged it never gets here, and its silence is the evidence.
/// `no-restart-pending` is green because [`Observation::stands`] ends an attempt otherwise.
fn probes(has_cells: bool, cell_failure: Option<String>) -> Vec<ProbeResult> {
    const CELLS: &str = "cells-kept-running";
    let mut probes = vec![
        ProbeResult::green("process-survived-window"),
        ProbeResult::green("no-restart-pending"),
    ];
    match cell_failure {
        Some(detail) => probes.push(ProbeResult::red(CELLS, detail)),
        None if has_cells => probes.push(ProbeResult::green(CELLS)),
        None => {}
    }
    probes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(seed: u8) -> CellId {
        use holochain_types::prelude::{AgentPubKey, DnaHash};
        CellId::new(
            DnaHash::from_raw_32(vec![seed; 32]),
            AgentPubKey::from_raw_32(vec![seed; 32]),
        )
    }

    /// A look for a release that touches `a` and `b`, at an app that also has `c`.
    fn look(runs: &[(&str, u64)]) -> Look {
        let runs = runs.iter().map(|(role, run)| (role.to_string(), *run));
        let cells = [("a", 1), ("b", 2), ("c", 3)];
        Look {
            app_id: "elohim".to_string(),
            cells: cells
                .map(|(role, seed)| (role.to_string(), cell(seed)))
                .into(),
            required: ["a", "b"].map(str::to_string).into(),
            runs: runs.collect(),
        }
    }

    #[test]
    fn a_wait_passes_fails_or_tells_nothing() {
        type Case<'a> = (&'a str, &'a [(&'a str, u64)], Option<Option<&'a str>>);
        let cases: [Case<'_>; 9] = [
            ("all kept", &[("a", 4), ("b", 4), ("c", 4)], Some(None)),
            ("c is not its cell", &[("a", 4), ("b", 4)], Some(None)),
            ("b stopped", &[("a", 4)], Some(Some("b"))),
            (
                "b stopped, a came back",
                &[("a", 9), ("c", 4)],
                Some(Some("b")),
            ),
            ("only c kept its run", &[("c", 4)], Some(Some("a"))),
            ("no witness", &[], None),
            ("a conductor that starts", &[("a", 9)], None),
            ("another run", &[("a", 9), ("b", 9), ("c", 9)], None),
            ("b came back", &[("a", 4), ("b", 9), ("c", 4)], None),
        ];
        let begun = look(&[("a", 4), ("b", 4), ("c", 4)]);
        for (name, runs, expected) in cases {
            let found = judge_end(&begun, &look(runs), |_| true).ok();
            let expected = expected.map(|role| role.map(str::to_string));
            assert_eq!(found, expected, "{name}");
        }

        let b_stopped = look(&[("a", 4), ("c", 4)]);
        let without_b = judge_end(&begun, &b_stopped, |role| role != "b");
        assert!(without_b.is_err(), "b was closed or moved");

        let without_c = look(&[("a", 4), ("b", 4)]);
        let only_c = judge_end(&without_c, &look(&[("c", 4)]), |_| true);
        assert!(only_c.is_err(), "c did not run at the beginning");

        for now in [&begun, &b_stopped] {
            let mut reinstalled = now.clone();
            reinstalled.cells.insert("b".to_string(), cell(9));
            assert!(judge_end(&begun, &reinstalled, |_| true).is_err());
        }
    }

    #[tokio::test]
    async fn only_a_reading_that_is_new_enough_tells_which_cells_run() {
        use crate::services::cell_membership::fake::FakeAdmin;
        let cells = look(&[]).cells;
        let cache = MembershipCache::new();
        let now = ObservedAt::now();
        assert_eq!(read_runs(&cache, &cells, 0, now), None, "never read");

        let before = crate::conductor_bridge_health::next_obs_seq();
        let admin = FakeAdmin::new(Ok(vec![cell(1)]));
        cache.refresh_if_stale_at(&admin, now).await;
        let after = crate::conductor_bridge_health::next_obs_seq();
        let runs = read_runs(&cache, &cells, before, now).expect("a new reading");
        assert!(runs["a"] > before && runs["a"] < after);
        assert_eq!(runs.len(), 1, "the others are absent");
        assert_eq!(read_runs(&cache, &cells, after, now), None, "too old");
        cache.invalidate("test");
        assert_eq!(read_runs(&cache, &cells, 0, now), None, "revoked");
    }

    #[test]
    fn a_crossing_stands_until_its_window_is_reset_or_reverted() {
        let role = Change::Role("lamad".to_string());
        let stands =
            |lineage: &LineageRoles, release: &str| crossing_stands(Some(lineage), &role, release);
        let crossed = || {
            let lineage = LineageRoles::new("elohim", &["lamad"]);
            let origin = crate::lineage_roles::WindowOrigin {
                channel_id: "runtime:lineage:elohim:mesh".to_string(),
                release_cid: "A".to_string(),
                path_commitment_cid: "path".to_string(),
            };
            lineage.open_window("lamad", "elohim@v2", Some(origin));
            lineage
        };
        let open = crossed();
        assert!(stands(&open, "A"));
        assert!(!stands(&open, "B"), "another release opened it");
        assert!(!crossing_stands(None, &role, "A"));
        assert!(!crossing_stands(Some(&open), &Change::AnyRole, "A"));
        open.sunset("lamad");
        assert!(stands(&open, "A"), "the role stays on v2");

        let reverted = crossed();
        reverted.revert("lamad");
        assert!(!stands(&reverted, "A"));
        let reset = crossed();
        reset.reset_all(false);
        assert!(!stands(&reset, "A"));
    }

    #[test]
    fn a_release_on_a_channel_has_one_attempt_at_a_time() {
        let now = Instant::now();
        let later = now + AGAIN_AFTER * 2;
        let take = |release: &str, at| ObserverPlace::take("runtime:observer:place", release, at);
        let first = take("A", now).expect("free");
        assert!(take("A", later).is_none(), "taken");
        assert!(take("B", now).is_some(), "another release");
        drop(first);
        assert!(take("A", now).is_none(), "it rests");
        let mut second = take("A", later).expect("free again");
        second.is_reported = true;
        drop(second);
        assert!(take("A", later).is_none(), "reported");
    }

    /// The normative slot path (task atom §Interface contract). T6's mesh
    /// receipt and any harness arm that consumes the slot read exactly this
    /// string, so it is pinned here rather than left to a format! at a call
    /// site.
    /// The pointers an applied app-bundle release expects on its slugs' rows,
    /// and the drift check the controller's idempotence exit runs over them —
    /// read from the same fixture the shape floor is measured against, so the
    /// expectation can never disagree with what the vehicle would write.
    #[test]
    fn an_applied_release_names_its_slugs_browser_pointers_and_drift_is_the_rows_disagreeing() {
        let text = std::fs::read_to_string(
            "../../genesis/a2o/scripts/__tests__/fixtures/release-manifest-app-bundle.json",
        )
        .expect("the app-bundle fixture is readable");
        let body: serde_json::Value = serde_json::from_str(&text).unwrap();
        let manifest = super::super::verify::verify_shape(&body).unwrap();

        let expected = expected_browser_pointers(&manifest);
        assert_eq!(
            expected,
            vec![
                (
                    "elohim-host-landing".to_string(),
                    "bafkr4ibifmjfcql7kfcg7n3ht7tnhrayzyzktw3hwgtcutztwxdlh5yrve".to_string()
                ),
                (
                    "lamad-spa".to_string(),
                    "bafkr4icw2skqgjgoj6z5mamr6u64ohz45blay3ccg24tnprhkdtxkxdkti".to_string()
                ),
            ]
        );

        // Every row in step: nothing drifted, the exit may be taken.
        let in_step: std::collections::BTreeMap<String, Option<String>> = expected
            .iter()
            .map(|(slug, hash)| (slug.clone(), Some(hash.clone())))
            .collect();
        assert!(drifted_pointers(&expected, &in_step).is_empty());

        // Alpha, 2026-10-07: lamad-spa pulled back to the legacy head's blob,
        // the landing untouched — exactly one slug to re-apply.
        let mut pulled_back = in_step.clone();
        pulled_back.insert(
            "lamad-spa".to_string(),
            Some("bafkr4ig7tkqvx7dmwescjrik3jtwyrxgmb3qfc2cabvsvu3bvk3iqxlsiu".to_string()),
        );
        assert_eq!(
            drifted_pointers(&expected, &pulled_back),
            vec!["lamad-spa".to_string()]
        );

        // A row with no pointer, or no row at all, is drift too: the release
        // says the slug serves these bytes and the peer serves nothing.
        let mut missing = in_step.clone();
        missing.insert("elohim-host-landing".to_string(), None);
        assert_eq!(
            drifted_pointers(&expected, &missing),
            vec!["elohim-host-landing".to_string()]
        );
        assert_eq!(
            drifted_pointers(&expected, &std::collections::BTreeMap::new()).len(),
            2
        );
    }

    #[test]
    fn the_staged_binary_slot_path_is_normative() {
        let root = PathBuf::from("/tmp/elohim-local-mesh/release-adoption/matthew");
        assert_eq!(
            slot_path(&root),
            PathBuf::from(
                "/tmp/elohim-local-mesh/release-adoption/matthew/slot/elohim-storage.next"
            )
        );
        assert_eq!(SLOT_DIR, "slot");
        assert_eq!(SLOT_BINARY_NAME, "elohim-storage.next");
        assert_eq!(SLOT_RECEIPT_NAME, "elohim-storage.next.json");
    }

    /// An empty registry routes nowhere and says so with the typed reason —
    /// never a fallback to "the closest vehicle".
    #[tokio::test]
    async fn a_class_with_no_vehicle_is_refused_by_name_never_routed_elsewhere() {
        let registry = ApplyRegistry::new();
        assert!(registry.is_empty());
        assert!(registry.for_class(ArtifactClass::ConfigEpr).is_none());
        assert!(registry.for_class(ArtifactClass::StorageBinary).is_none());
    }

    /// A vehicle only ever handles the class it DECLARES. The default
    /// `handles()` is empty, so a vehicle that forgets to declare is inert
    /// rather than promiscuous — the safe direction.
    #[test]
    fn every_vehicle_declares_exactly_the_class_it_handles() {
        let config = ConfigEprVehicle::new();
        assert_eq!(config.handles(), &[ArtifactClass::ConfigEpr]);
        assert_eq!(config.name(), "runtime_config_reload");

        let binary = StorageBinaryVehicle::new(
            "/tmp/nonexistent",
            Arc::new(crate::trust::FixedStakesResolver::bootstrap_default()),
            "elohim",
        );
        assert_eq!(binary.handles(), &[ArtifactClass::StorageBinary]);
        assert_eq!(binary.name(), "exe_slot_stage");
        assert_eq!(
            binary.slot(),
            PathBuf::from("/tmp/nonexistent/slot/elohim-storage.next")
        );
    }

    /// **Spec §9, the fleet fence.** The stakes resolver fails CLOSED: a node
    /// that declares nothing resolves to `Bootstrap`, and only an explicit
    /// `Simulacra` declaration opens the binary gate. This is the assertion
    /// that keeps fleet binaries out of the rung — asserted on the resolver's
    /// own default rather than on a hostname or an env sniff.
    #[test]
    fn the_binary_gate_is_closed_by_default_and_opens_only_on_a_simulacra_declaration() {
        let (stage, _) = crate::trust::StakesResolver::stage_for(
            &crate::trust::FixedStakesResolver::bootstrap_default(),
            "elohim",
        );
        assert_eq!(stage, NetworkStage::Bootstrap);
        assert_ne!(
            stage,
            NetworkStage::Simulacra,
            "the DEFAULT declaration must never open the storage-binary gate"
        );
        for closed in [
            NetworkStage::Bootstrap,
            NetworkStage::Coordinated,
            NetworkStage::Enforced,
        ] {
            assert_ne!(closed, NetworkStage::Simulacra);
        }
    }

    /// The boot-only refusal honours BOTH shapes in `runtime_config::BOOT_ONLY`
    /// — a bare NAME, and a `NAME=VALUE` entry whose disabled case alone is
    /// cold. A release setting `PROJECTION_RECONCILE_SECS` to a HOT cadence
    /// must not be refused for sharing a name with the cold one.
    #[test]
    fn the_boot_only_refusal_reads_the_value_when_the_entry_names_one() {
        let cold: BTreeMap<String, String> =
            [("PROJECTION_RECONCILE_SECS".to_string(), "0".to_string())]
                .into_iter()
                .collect();
        assert!(
            !ConfigEprVehicle::boot_only_keys(&cold).is_empty(),
            "the DISABLED case is boot-only and must refuse"
        );

        let hot: BTreeMap<String, String> =
            [("PROJECTION_RECONCILE_SECS".to_string(), "120".to_string())]
                .into_iter()
                .collect();
        assert!(
            ConfigEprVehicle::boot_only_keys(&hot).is_empty(),
            "a hot cadence is re-sourced by the running loop and must NOT refuse"
        );

        let bare: BTreeMap<String, String> =
            [("ELOHIM_TRANSPORT_BACKEND".to_string(), "iroh".to_string())]
                .into_iter()
                .collect();
        assert!(
            !ConfigEprVehicle::boot_only_keys(&bare).is_empty(),
            "a bare boot-only NAME refuses at any value"
        );

        let hot_registered: BTreeMap<String, String> = [(
            "ELOHIM_OBEY_CARRIED_ELECTION".to_string(),
            "true".to_string(),
        )]
        .into_iter()
        .collect();
        assert!(ConfigEprVehicle::boot_only_keys(&hot_registered).is_empty());
    }

    /// A half-written file must never be visible under the name a consumer
    /// reads — and the `.partial` suffix is APPENDED, so two artifacts that
    /// differ only in extension cannot collide on one temp name.
    #[test]
    fn a_staged_write_is_atomic_and_its_temp_name_cannot_collide() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("elohim-storage.next");
        write_atomic(&a, b"one").unwrap();
        assert_eq!(std::fs::read(&a).unwrap(), b"one");
        write_atomic(&a, b"two").unwrap();
        assert_eq!(std::fs::read(&a).unwrap(), b"two");
        assert!(
            !dir.path().join("elohim-storage.next.partial").exists(),
            "the temp file is renamed away, never left behind"
        );

        // Distinct names for artifacts differing only in extension.
        let wasm = dir.path().join("nested").join("a.wasm");
        let bin = dir.path().join("nested").join("a.bin");
        write_atomic(&wasm, b"w").unwrap();
        write_atomic(&bin, b"b").unwrap();
        assert_eq!(std::fs::read(&wasm).unwrap(), b"w");
        assert_eq!(std::fs::read(&bin).unwrap(), b"b");
    }

    /// The soak wait is bounded. A discipline may declare any window; this
    /// process will not hold a task open past `MAX_SOAK_WAIT_SECS`, because a
    /// soak longer than the peer's own uptime attests to whatever process
    /// happens to be running when the timer fires, not to this apply.
    #[test]
    fn the_soak_wait_is_bounded_whatever_the_discipline_declares() {
        // A zero ceiling would attest instantly on every apply — evidence about
        // a window that never ran. Asserted in a `const` block so it fails to
        // COMPILE rather than failing a test someone could skip.
        const {
            assert!(MAX_SOAK_WAIT_SECS > 0);
        }
        // A declared window shorter than the ceiling is honoured verbatim: the
        // ceiling is a bound on OUR patience, never a floor on the channel's
        // discipline.
        assert_eq!(bounded_soak_wait(0), 0);
        assert_eq!(bounded_soak_wait(30), 30);
        assert_eq!(
            bounded_soak_wait(MAX_SOAK_WAIT_SECS - 1),
            MAX_SOAK_WAIT_SECS - 1
        );
        // And anything at or beyond it — including a manifest declaring a
        // nonsense window — clamps.
        assert_eq!(bounded_soak_wait(MAX_SOAK_WAIT_SECS), MAX_SOAK_WAIT_SECS);
        assert_eq!(bounded_soak_wait(u64::MAX), MAX_SOAK_WAIT_SECS);
    }

    /// RFC3339 with a `Z` offset and second precision — the shape T5's floor-5
    /// parser accepts. A soak context whose window does not parse is refused by
    /// the rail, so this is the one formatting detail that is load-bearing.
    #[test]
    fn soak_window_timestamps_are_rfc3339_with_an_explicit_offset() {
        let formatted = rfc3339(1_756_684_800);
        assert!(formatted.ends_with('Z'), "got {formatted}");
        assert!(formatted.contains('T'), "got {formatted}");
        assert!(
            chrono::DateTime::parse_from_rfc3339(&formatted).is_ok(),
            "got {formatted}"
        );
    }

    // -----------------------------------------------------------------------
    // happ-lineage (rung 6)
    // -----------------------------------------------------------------------

    /// The lineage vehicle declares EXACTLY its own class — asserted on the
    /// const the trait impl returns, so the two cannot drift.
    #[test]
    fn the_lineage_vehicle_declares_exactly_happ_lineage() {
        assert_eq!(
            HappLineageVehicle::HANDLES,
            &[ArtifactClass::HappLineage],
            "a vehicle that also claimed happ-bundle would route DNA-preserving \
             hot-swaps through a migration"
        );
        assert_eq!(LINEAGE_VEHICLE, "happ-lineage");
    }

    /// A `happ-lineage` release where no role declares `migrateFrom` is
    /// refused BY NAME, before any conductor is touched. The class exists to
    /// name a DNA line being crossed; a manifest crossing none would install a
    /// side app for nothing.
    #[test]
    fn a_lineage_release_with_no_migrate_from_is_refused_by_name() {
        let manifest = super::super::test_support::lineage_manifest_without_migrate_from();
        let refusal = HappLineageVehicle::crossings(&manifest)
            .expect_err("a crossing-less lineage release must refuse");
        assert_eq!(refusal.reason_code(), RefusalReason::ApplyFailed);
        assert!(
            refusal.detail.contains("no role declares migrateFrom"),
            "got {}",
            refusal.detail
        );
    }

    /// …and the same manifest WITH the crossing selects exactly the crossing
    /// role, so the refusal above is about the declaration and not about the
    /// selector being broken.
    #[test]
    fn the_crossing_roles_are_exactly_those_declaring_migrate_from() {
        let manifest = super::super::test_support::lineage_manifest();
        let crossings = HappLineageVehicle::crossings(&manifest).expect("declares a crossing");
        assert_eq!(crossings.len(), 1);
        assert_eq!(crossings[0].0.as_str(), super::super::test_support::ROLE);
        assert_eq!(
            crossings[0].1.migrate_from.as_deref(),
            Some(super::super::test_support::INSTALLED_NR)
        );
    }

    /// **The single-crossing fence.** A manifest declaring two crossings is
    /// refused BEFORE any install — `ApplyPayloadUnusable`, naming the count.
    /// Looping it would break the invariant the whole vehicle is built on: the
    /// first role's window would already be open when the second role failed.
    #[test]
    fn a_two_crossing_release_is_refused_before_anything_is_installed() {
        let manifest = super::super::test_support::lineage_manifest_with_two_crossings();
        // `crossings()` still reports N — the fence is a separate, explicit
        // decision, not a selector that quietly hides roles.
        assert_eq!(HappLineageVehicle::crossings(&manifest).unwrap().len(), 2);

        let refusal = HappLineageVehicle::sole_crossing(&manifest)
            .expect_err("two crossings must refuse at MVP");
        assert_eq!(
            refusal.reason_code(),
            RefusalReason::ApplyPayloadUnusable,
            "nothing was attempted and nothing about this node is wrong — the payload is the \
             shape this vehicle does not apply"
        );
        assert!(refusal.detail.contains('2'), "got {}", refusal.detail);
        assert!(
            refusal.detail.contains("one crossing per release at MVP"),
            "got {}",
            refusal.detail
        );

        // And the single-crossing manifest passes the same fence.
        let single = super::super::test_support::lineage_manifest();
        let (role, _) = HappLineageVehicle::sole_crossing(&single)
            .expect("one crossing is the applicable shape");
        assert_eq!(role.as_str(), super::super::test_support::ROLE);
    }

    /// A crossing with no `lineage` is refused rather than installed with an
    /// EMPTY lineage property — a cell that accepts crossing from nothing.
    #[test]
    fn a_crossing_without_a_declared_lineage_is_refused_never_installed_empty() {
        let mut manifest = super::super::test_support::lineage_manifest();
        let binding = manifest
            .applies_to
            .roles
            .get_mut(super::super::test_support::ROLE)
            .unwrap();
        binding.lineage = None;
        let refusal = HappLineageVehicle::lineage_hashes(super::super::test_support::ROLE, binding)
            .expect_err("no lineage must refuse");
        assert!(
            refusal.detail.contains("accepts crossing from nothing"),
            "got {}",
            refusal.detail
        );

        // A declared lineage parses into real DNA hashes — and the parse is a
        // CHECKSUM validation, not a prefix sniff, which is what makes a
        // typo'd lineage member a refusal rather than a cell that accepts
        // crossing from a hash nothing will ever produce.
        let real = holochain_types::prelude::DnaHash::from_raw_32(vec![0x5A; 32]).to_string();
        binding.lineage = Some(vec![real.clone()]);
        let hashes =
            HappLineageVehicle::lineage_hashes(super::super::test_support::ROLE, binding).unwrap();
        assert_eq!(hashes.len(), 1);
        assert_eq!(hashes[0].to_string(), real);

        // And a member that is not a DNA hash refuses rather than installing a
        // lineage the integrity zome will never match.
        binding.lineage = Some(vec!["not-a-dna-hash".to_string()]);
        assert!(
            HappLineageVehicle::lineage_hashes(super::super::test_support::ROLE, binding).is_err()
        );
    }

    /// **The fold.** Two pages walked to the cursor's end: `carried` sums,
    /// `v1_digest` is the FIRST page's, `digest` is the LAST page's, and every
    /// page's witness is collected in cursor order.
    #[tokio::test]
    async fn the_carry_loop_folds_two_pages_into_one_receipt() {
        let pages = std::sync::Mutex::new(vec![
            CarryReceipt {
                carried: 32,
                next_cursor: Some(32),
                v1_digest: "digest-after-page-one".to_string(),
                witness_hash: "uhCEkWitnessOne".to_string(),
                v1_total: None,
                self_carried: 32,
                v1_observed_head: None,
                already_carried: Some(0),
                resume: None,
                scanned: None,
                view: None,
            },
            CarryReceipt {
                carried: 7,
                next_cursor: None,
                v1_digest: "digest-after-page-two".to_string(),
                witness_hash: "uhCEkWitnessTwo".to_string(),
                // v1 states its own total on the last page; the fold takes it
                // verbatim and NEVER from `carried` — 5 ≠ 39 on purpose, so a
                // fold that derived the count would fail this assertion.
                v1_total: Some(5),
                self_carried: 7,
                v1_observed_head: Some(33),
                already_carried: Some(0),
                resume: None,
                scanned: None,
                view: None,
            },
        ]);
        let seen: std::sync::Mutex<Vec<Option<u32>>> = std::sync::Mutex::new(Vec::new());

        let carry = fold_carry("node_registry", |cursor, _resume| {
            seen.lock().unwrap().push(cursor);
            let page = pages.lock().unwrap().remove(0);
            async move { Ok(page) }
        })
        .await
        .expect("a carry that reaches the cursor's end");

        assert_eq!(carry.role, "node_registry");
        assert_eq!(carry.carried, 39, "32 + 7, summed across pages");
        assert_eq!(
            carry.v1_count,
            Some(5),
            "v1_count is what v1 SAID, never what we counted"
        );
        assert_eq!(carry.v1_digest, "digest-after-page-one");
        assert_eq!(carry.digest, "digest-after-page-two");
        assert_eq!(
            carry.witness_hashes,
            vec!["uhCEkWitnessOne", "uhCEkWitnessTwo"]
        );
        // The cursor was threaded — page two asked from where page one ended.
        assert_eq!(*seen.lock().unwrap(), vec![None, Some(32)]);
    }

    /// A zome that returns a cursor which does not advance is refused rather
    /// than re-carrying the same page until the ceiling — which would report a
    /// `carried` that is a multiple of the truth.
    #[tokio::test]
    async fn a_cursor_that_does_not_advance_is_refused_never_re_carried() {
        let refusal = fold_carry("node_registry", |_cursor, _resume| async move {
            Ok(CarryReceipt {
                carried: 1,
                next_cursor: Some(1),
                v1_digest: "d".to_string(),
                witness_hash: String::new(),
                v1_total: None,
                self_carried: 0,
                v1_observed_head: None,
                already_carried: Some(1),
                resume: None,
                scanned: None,
                view: None,
            })
        })
        .await
        .expect_err("a stuck cursor must refuse");
        assert!(
            refusal.detail.contains("does not advance"),
            "got {}",
            refusal.detail
        );
    }

    /// A failed page names the cursor it died on — "the carry failed" with no
    /// position is not a diagnosis an operator can resume from.
    #[tokio::test]
    async fn a_failed_page_names_the_cursor_it_died_on() {
        let refusal = fold_carry("node_registry", |_cursor, _resume| async move {
            Err("Websocket closed: No connection".to_string())
        })
        .await
        .expect_err("a failed page must refuse");
        assert_eq!(refusal.reason_code(), RefusalReason::ApplyFailed);
        assert!(
            refusal.detail.contains("cursor=None"),
            "got {}",
            refusal.detail
        );
        assert!(
            refusal.detail.contains("Websocket closed"),
            "the zome's own error text survives: {}",
            refusal.detail
        );
    }

    /// The page wire round-trips through the msgpack encoding the zome call
    /// uses, and `witness_hash`/`v1_digest` are STRINGS — a coordinator
    /// returning a native HoloHash there sends a byte array and this decode
    /// fails (the 2026-06-13 signal-decode class).
    #[test]
    fn the_carry_page_wire_round_trips_as_named_msgpack() {
        let page = CarryReceipt {
            carried: 32,
            next_cursor: Some(32),
            v1_digest: "digest".to_string(),
            witness_hash: "uhCEkWitness".to_string(),
            v1_total: Some(39),
            self_carried: 32,
            v1_observed_head: Some(41),
            already_carried: Some(0),
            resume: None,
            scanned: None,
            view: None,
        };
        let bytes = rmp_serde::to_vec_named(&page).unwrap();
        let back: CarryReceipt = rmp_serde::from_slice(&bytes).unwrap();
        assert_eq!(page, back);

        // A byte-array where a string belongs does NOT silently decode.
        let hostile = rmp_serde::to_vec_named(&serde_json::json!({
            "carried": 1,
            "next_cursor": serde_json::Value::Null,
            "v1_digest": [1u8, 2, 3],
            "witness_hash": "uhCEkWitness",
        }))
        .unwrap();
        assert!(rmp_serde::from_slice::<CarryReceipt>(&hostile).is_err());

        // `v1_total` is ADDITIVE: a page from a zome that predates it decodes
        // to `None` rather than failing, which is what lets this mirror ship
        // before Task 9 emits the field.
        let without = rmp_serde::to_vec_named(&serde_json::json!({
            "carried": 1,
            "next_cursor": serde_json::Value::Null,
            "v1_digest": "digest",
            "witness_hash": "uhCEkWitness",
        }))
        .unwrap();
        let decoded: CarryReceipt = rmp_serde::from_slice(&without).expect("additive decode");
        assert_eq!(decoded.v1_total, None);
    }

    /// The batch is bounded BEFORE the call is made, and the page ceiling is
    /// finite — `call_zome` has no cancellation path, so a caller-side timeout
    /// would abandon a conductor that keeps running.
    #[test]
    fn the_carry_is_bounded_by_batch_and_by_page_ceiling() {
        const {
            assert!(CARRY_PAGE_LIMIT > 0);
            // The page ceiling now lives with the fold it bounds
            // (`super::carry`); asserted here because THIS is the caller whose
            // sweep it keeps finite.
            assert!(super::super::carry::MAX_CARRY_PAGES > 0);
        }
        assert_eq!(CARRY_PAGE_LIMIT, 32);
        assert_eq!(CARRY_ZOME, "node_registry_coordinator");
        assert_eq!(CARRY_FN, "carry_from");
    }

    // -----------------------------------------------------------------------
    // A partial hot-swap is not an apply (alpha, 2026-09-06)
    // -----------------------------------------------------------------------

    use crate::happ_manager::{CoordinatorRoleReport, CoordinatorSyncReport};

    fn role(
        role: &str,
        drifted: bool,
        applied: bool,
        error: Option<&str>,
    ) -> CoordinatorRoleReport {
        CoordinatorRoleReport {
            role: role.to_string(),
            drifted,
            applied,
            installed_coordinators: BTreeMap::new(),
            bundled_coordinators: BTreeMap::new(),
            error: error.map(str::to_string),
        }
    }

    fn report(roles: Vec<CoordinatorRoleReport>) -> CoordinatorSyncReport {
        let drifted_count = roles.iter().filter(|r| r.drifted).count();
        let applied_count = roles.iter().filter(|r| r.applied).count();
        CoordinatorSyncReport {
            app_id: "elohim".to_string(),
            apply: true,
            roles,
            drifted_count,
            applied_count,
        }
    }

    const LINEAGE_ERR: &str = "dnaHashMismatch: bundle carries a different DNA lineage \
                               (integrity change) — hot-swap refused";

    /// **THE MEASURED INCIDENT.** james: five roles drifted, `lamad` swapped,
    /// four refused for DNA lineage, verdict `applied`. The old predicate
    /// (`drifted > 0 && applied == 0`) let it through because ONE role healed.
    #[test]
    fn one_swapped_role_out_of_five_is_a_refusal_not_an_apply() {
        let r = report(vec![
            role("lamad", true, true, None),
            role("infrastructure", true, false, Some(LINEAGE_ERR)),
            role("imagodei", true, false, Some(LINEAGE_ERR)),
            role("mishpat", true, false, Some(LINEAGE_ERR)),
            role("node_registry", true, false, Some(LINEAGE_ERR)),
        ]);
        assert_eq!(r.drifted_count, 5);
        assert_eq!(r.applied_count, 1);
        assert!(
            !(r.drifted_count > 0 && r.applied_count == 0),
            "precondition: the OLD predicate passes this report — that is the defect"
        );

        let refusal = partial_apply_refusal(&r).expect("a mixture is never an apply");
        assert_eq!(refusal.reason_code(), RefusalReason::ApplyFailed);
        assert!(
            !refusal.transient,
            "every unhealed role was refused for lineage — no later sweep changes that"
        );

        let d = &refusal.detail;
        for named in ["infrastructure", "imagodei", "mishpat", "node_registry"] {
            assert!(d.contains(named), "per-role outcome missing {named}: {d}");
        }
        assert!(d.contains("4 of 5"), "detail was: {d}");
        assert!(
            d.contains("lamad") && d.contains("stay swapped"),
            "the receipt must say what is NOT rolled back: {d}"
        );
    }

    /// Every drifted role healed → an apply, with no refusal invented.
    #[test]
    fn a_complete_hot_swap_is_an_apply() {
        let r = report(vec![
            role("lamad", true, true, None),
            role("imagodei", true, true, None),
        ]);
        assert!(partial_apply_refusal(&r).is_none());
    }

    /// Zero drift is convergence, not a no-op to hide — and not a refusal.
    #[test]
    fn zero_drift_is_convergence_never_a_partial_apply() {
        let r = report(vec![
            role("lamad", false, false, None),
            role("imagodei", false, false, None),
        ]);
        assert_eq!(r.drifted_count, 0);
        assert!(partial_apply_refusal(&r).is_none());
    }

    /// A conductor-side `update_coordinators` failure may well work next
    /// sweep, so it keeps `apply_failed`'s transient default. Only the
    /// all-lineage case is forced terminal.
    #[test]
    fn a_mechanism_failure_stays_on_the_transient_retry_ladder() {
        let r = report(vec![
            role("lamad", true, true, None),
            role(
                "imagodei",
                true,
                false,
                Some("update_coordinators failed: websocket closed"),
            ),
        ]);
        let refusal = partial_apply_refusal(&r).expect("one role never reached the target");
        assert_eq!(refusal.reason_code(), RefusalReason::ApplyFailed);
        assert!(
            refusal.transient,
            "a conductor that answers next sweep cures this"
        );
        assert!(refusal.detail.contains("imagodei"));
    }

    /// A role whose evaluation ERRORED has no drift verdict at all
    /// (`get_dna_definition` failed, so both hash maps are empty and `drifted`
    /// is false). "We could not tell" is not "healed" — it is exactly the
    /// silence that let a mixture read as a success.
    #[test]
    fn an_unevaluated_role_is_not_a_healed_role() {
        let r = report(vec![
            role("lamad", true, true, None),
            role(
                "mishpat",
                false,
                false,
                Some("get_dna_definition failed: timeout"),
            ),
        ]);
        let refusal = partial_apply_refusal(&r).expect("an unevaluated role is not an apply");
        assert_eq!(refusal.reason_code(), RefusalReason::ApplyFailed);
        assert!(refusal.detail.contains("mishpat"));
        assert!(refusal.transient, "a timeout may not recur next sweep");
    }

    // ── slice 2: the app-mount pointer vehicle ──────────────────────────────

    const APP_CHANNEL: &str = "runtime:app-bundle:alpha:dev";

    fn app_bundle_release() -> VerifiedRelease {
        let text = std::fs::read_to_string(
            "../../genesis/a2o/scripts/__tests__/fixtures/release-manifest-app-bundle.json",
        )
        .expect("the app-bundle fixture is committed");
        let manifest =
            super::super::verify::verify_shape(&serde_json::from_str(&text).unwrap()).unwrap();
        VerifiedRelease {
            channel_id: manifest.channel_id.clone(),
            release_cid: "uhCkkAppRelease".to_string(),
            artifact_paths: manifest
                .artifacts
                .iter()
                .map(|a| PathBuf::from(format!("/staging/{}", a.filename)))
                .collect(),
            manifest,
        }
    }

    fn seed_slug(pool: &crate::db::DbPool, slug: &str, metadata: &str) {
        let mut conn = pool.get().unwrap();
        crate::db::content_diesel::create_content(
            &mut conn,
            &crate::db::AppContext::default_lamad(),
            crate::db::content_diesel::CreateContentInput {
                id: slug.to_string(),
                title: slug.to_string(),
                description: None,
                content_type: "html5-app".to_string(),
                content_format: "html5-app".to_string(),
                blob_cid: Some(
                    "bafkr4iehadtpocpchjk7bdo6lffisiihj3iiftkptc6fyk3ojyf5oharaa".to_string(),
                ),
                content_size_bytes: Some(7),
                metadata_json: Some(metadata.to_string()),
                reach: "commons".to_string(),
                created_by: None,
                tags: Vec::new(),
                content_body: None,
                dht_anchor_hash: None,
            },
        )
        .unwrap();
    }

    fn bound_metadata(server: Option<&str>) -> String {
        let mut m = serde_json::json!({ "releaseChannel": APP_CHANNEL });
        if let Some(server) = server {
            m["serverBlobCid"] = serde_json::json!(server);
        }
        m.to_string()
    }

    fn row(pool: &crate::db::DbPool, slug: &str) -> crate::db::models::Content {
        let mut conn = pool.get().unwrap();
        crate::db::content_diesel::get_content(
            &mut conn,
            &crate::db::AppContext::default_lamad(),
            slug,
            crate::db::content_diesel::MinTrust::Invisible,
        )
        .unwrap()
        .expect("row exists")
    }

    fn vehicle(
        pool: &crate::db::DbPool,
        events: Option<Arc<crate::services::events::EventBus>>,
    ) -> AppBundleVehicle {
        AppBundleVehicle::new(pool.clone(), crate::db::AppContext::default_lamad(), events)
    }

    #[test]
    fn the_app_vehicle_declares_its_class() {
        let v = vehicle(&crate::test_util::test_pool(), None);
        assert_eq!(v.handles(), &[ArtifactClass::AppBundle]);
        assert_eq!(v.name(), "app_mount_pointers");
    }

    #[test]
    fn each_slug_is_planned_from_its_own_pair_of_artifacts() {
        let verified = app_bundle_release();
        let plans = plan_app_mounts(&verified).unwrap();
        assert_eq!(plans.len(), 2);
        for plan in &plans {
            let browser = verified
                .manifest
                .artifacts
                .iter()
                .find(|a| {
                    a.app.as_deref() == Some(plan.slug.as_str())
                        && a.kind == Some(super::super::AppArtifactKind::Browser)
                })
                .unwrap();
            assert_eq!(
                plan.browser,
                Some((browser.blob_cid.clone(), browser.bytes)),
                "{}: the row is written under the artifact's byte CID",
                plan.slug
            );
            assert!(plan
                .server
                .as_deref()
                .is_some_and(|h| elohim_epr::address::ByteCid::parse(h).is_ok()));
        }
        assert_eq!(plans[1].mount.as_deref(), Some("/lamad/"));

        let mut short = app_bundle_release();
        short.artifact_paths.pop();
        assert_eq!(
            plan_app_mounts(&short).unwrap_err().reason_code(),
            RefusalReason::ApplyPayloadUnusable
        );
    }

    #[test]
    fn the_server_bundle_is_the_releases_whole_truth() {
        let bound = bound_metadata(Some(
            "bafkr4ifwojbaqjub4g4haxysqzbxpdbdjzvovtczd4i2k4limegr4pejjy",
        ));
        let set: serde_json::Value = serde_json::from_str(&metadata_with_server_bundle(
            Some(&bound),
            Some("bafkr4ifsbkykaiferu2j4dde2ee4iqpypsn4ipkj7rybyss7n4nrnksogi"),
        ))
        .unwrap();
        assert_eq!(
            set["serverBlobCid"],
            "bafkr4ifsbkykaiferu2j4dde2ee4iqpypsn4ipkj7rybyss7n4nrnksogi"
        );
        assert_eq!(set["releaseChannel"], APP_CHANNEL, "the binding is carried");
        let removed: serde_json::Value =
            serde_json::from_str(&metadata_with_server_bundle(Some(&bound), None)).unwrap();
        assert!(removed.get("serverBlobCid").is_none());
        assert_eq!(removed["releaseChannel"], APP_CHANNEL);
        assert_eq!(metadata_with_server_bundle(Some("not json"), None), "{}");
    }

    #[tokio::test]
    async fn an_app_bundle_is_in_place_when_every_pointer_was_read_and_agrees() {
        let pool = crate::test_util::test_pool();
        let release = app_bundle_release();
        let mut plans = plan_app_mounts(&release).unwrap();
        assert!(!apps_in_place(&pool, &[]), "nothing to compare");
        assert!(!apps_in_place(&pool, &plans), "no row");
        for plan in &plans {
            seed_slug(&pool, &plan.slug, &bound_metadata(None));
        }
        assert!(!apps_in_place(&pool, &plans), "older bytes");
        vehicle(&pool, None).apply(&release).await.unwrap();
        assert!(apps_in_place(&pool, &plans));

        let server = plans[1].server.take();
        assert!(!apps_in_place(&pool, &plans), "another server");
        plans[1].server = server;
        plans[1].browser = Some(("another".to_string(), 7));
        assert!(!apps_in_place(&pool, &plans), "another browser");
    }

    /// The whole vehicle against a real migrated database: both bound slugs
    /// move in one apply, each announced once; a re-apply moves nothing and
    /// announces nothing (the idempotent receipt); the prior release applied
    /// again is the revert.
    #[tokio::test]
    async fn the_vehicle_points_every_bound_slug_at_the_release_in_one_apply() {
        let pool = crate::test_util::test_pool();
        seed_slug(
            &pool,
            "elohim-host-landing",
            &bound_metadata(Some(
                "bafkr4ifwojbaqjub4g4haxysqzbxpdbdjzvovtczd4i2k4limegr4pejjy",
            )),
        );
        seed_slug(&pool, "lamad-spa", &bound_metadata(None));
        let events = Arc::new(crate::services::events::EventBus::new());
        let mut rx = events.subscribe();
        let v = vehicle(&pool, Some(events.clone()));
        let verified = app_bundle_release();
        let plans = plan_app_mounts(&verified).unwrap();

        let receipt = v.apply(&verified).await.expect("both slugs are bound");
        assert_eq!(receipt.vehicle, "app_mount_pointers");
        assert_eq!(receipt.detail["moved"], 2);
        assert_eq!(receipt.detail["alreadyCurrent"], false);
        for plan in &plans {
            let r = row(&pool, &plan.slug);
            let (hash, bytes) = plan.browser.clone().unwrap();
            assert_eq!(r.blob_cid.as_deref(), Some(hash.as_str()));
            assert_eq!(r.content_size_bytes, Some(bytes as i32));
            assert_eq!(r.server_blob_cid, plan.server, "{}", plan.slug);
            assert_eq!(
                crate::services::head_adoption::bound_release_channel(r.metadata_json.as_deref())
                    .as_deref(),
                Some(APP_CHANNEL),
                "the binding survives the write"
            );
        }
        let mut announced = Vec::new();
        while let Ok(event) = rx.try_recv() {
            if let crate::services::events::StorageEvent::ContentUpdated { id } = event {
                announced.push(id);
            }
        }
        announced.sort();
        assert_eq!(announced, ["elohim-host-landing", "lamad-spa"]);

        let again = v.apply(&verified).await.expect("idempotent");
        assert_eq!(again.detail["moved"], 0);
        assert_eq!(again.detail["alreadyCurrent"], true);
        assert!(rx.try_recv().is_err(), "a no-op announces nothing");
    }

    /// A release that no longer carries a server half for an app removes the
    /// row's server bundle — the release is the whole truth for the app.
    #[tokio::test]
    async fn a_release_without_a_server_half_removes_the_server_bundle() {
        let pool = crate::test_util::test_pool();
        seed_slug(
            &pool,
            "elohim-host-landing",
            &bound_metadata(Some(
                "bafkr4ifwojbaqjub4g4haxysqzbxpdbdjzvovtczd4i2k4limegr4pejjy",
            )),
        );
        seed_slug(
            &pool,
            "lamad-spa",
            &bound_metadata(Some(
                "bafkr4ifwojbaqjub4g4haxysqzbxpdbdjzvovtczd4i2k4limegr4pejjy",
            )),
        );
        let mut verified = app_bundle_release();
        let keep: Vec<usize> = verified
            .manifest
            .artifacts
            .iter()
            .enumerate()
            .filter(|(_, a)| {
                !(a.app.as_deref() == Some("lamad-spa")
                    && a.kind == Some(super::super::AppArtifactKind::Server))
            })
            .map(|(i, _)| i)
            .collect();
        verified.manifest.artifacts = keep
            .iter()
            .map(|i| verified.manifest.artifacts[*i].clone())
            .collect();
        verified.artifact_paths = keep
            .iter()
            .map(|i| verified.artifact_paths[*i].clone())
            .collect();
        verified
            .manifest
            .applies_to
            .apps
            .get_mut("lamad-spa")
            .unwrap()
            .kinds = vec![super::super::AppArtifactKind::Browser];

        vehicle(&pool, None).apply(&verified).await.unwrap();
        assert_eq!(row(&pool, "lamad-spa").server_blob_cid, None);
        assert!(row(&pool, "elohim-host-landing").server_blob_cid.is_some());
    }

    /// The mutual binding check, and the all-or-nothing write: one slug that
    /// did not choose this channel refuses the WHOLE release, and the slug
    /// that did choose it is left exactly as it was.
    #[tokio::test]
    async fn an_unbound_slug_refuses_the_release_and_no_slug_moves() {
        let pool = crate::test_util::test_pool();
        seed_slug(&pool, "elohim-host-landing", &bound_metadata(None));
        seed_slug(&pool, "lamad-spa", "{}");
        let r = vehicle(&pool, None)
            .apply(&app_bundle_release())
            .await
            .unwrap_err();
        assert_eq!(r.reason_code(), RefusalReason::AppSlugNotBoundToChannel);
        assert!(!r.transient);
        assert!(r.detail.contains("lamad-spa"), "{}", r.detail);
        assert_eq!(
            row(&pool, "elohim-host-landing").blob_cid.as_deref(),
            Some("bafkr4iehadtpocpchjk7bdo6lffisiihj3iiftkptc6fyk3ojyf5oharaa"),
            "the bound slug did not move either"
        );

        let pool = crate::test_util::test_pool();
        seed_slug(&pool, "elohim-host-landing", &bound_metadata(None));
        let r = vehicle(&pool, None)
            .apply(&app_bundle_release())
            .await
            .unwrap_err();
        assert_eq!(r.reason_code(), RefusalReason::AppSlugRowAbsent);
        assert!(
            r.transient,
            "a row that has not projected here yet heals on its own"
        );
        assert_eq!(
            row(&pool, "elohim-host-landing").blob_cid.as_deref(),
            Some("bafkr4iehadtpocpchjk7bdo6lffisiihj3iiftkptc6fyk3ojyf5oharaa")
        );
    }
}
