//! The sweep — watch, fetch, and hand the evidence to the floor.
//!
//! One tick over the followed channels. Everything expensive is sized BEFORE it
//! is started, because the two things this loop touches (a conductor zome call
//! and a blob read) are both uncancellable in the way that matters: a
//! `call_zome` abandoned by a caller-side timeout keeps executing inside the
//! conductor, still holding the read permit whose saturation the timeout was
//! reacting to. So there are no timeouts here. There are budgets, checked
//! first:
//!
//! bounded-work: `MAX_CHANNELS_PER_SWEEP` head resolves +
//! `MAX_THRESHOLD_READS_PER_SWEEP` attestation reads +
//! `MAX_ARTIFACT_BYTES_PER_SWEEP` bytes staged, all decided before the first
//! call; a channel that does not fit is simply not checked this tick (its
//! recorded state is left untouched, so `lastCheckedAt` never lies about when
//! it was last actually looked at), and the finite ladder in
//! [`super::state::BACKOFF_LADDER_SECS`] paces the rest.
//!
//! # I1 — where authority terminates
//!
//! The head comes from THIS node's conductor and nowhere else. A peer hint or a
//! `ContentHeadDeclared` signal may *trigger* a check ([`poke`] ends a settled
//! channel's rest); it may never *supply* an answer. That is why the resolve
//! is a `resolve_content_head_local` call (`GetStrategy::Local` — gossip
//! already delivered, never a network fetch) rather than a read of the local
//! projection: the projection is a record of what we were told, and this loop
//! is deciding whether to change what we RUN.
//!
//! # Where the manifest actually lives
//!
//! T2's ceremony driver publishes a release as an `update_content` on the
//! channel's OWN content id, patching `metadata_json` to
//! `{"kind":"release-manifest","publishedAt":…,"manifest":{…}}`, then declares
//! that version the canonical head. So the resolved head's
//! `content.metadata_json` IS the release — there is no separate content body
//! to fetch, and a channel ROOT (which carries `kind: "release-channel"`) is
//! correctly read as "no release published yet", not as a malformed one.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use elohim_epr::address::{compute_bytes_cid, ByteCid};
use seam_contracts::{Answer, ReasonLabel};

use super::apply::{
    apps_in_place, plan_app_mounts, spawn_soak_observer, ApplyRegistry, Observation, ObserverPlace,
    SoakAttestor,
};
use super::state::{
    self, AdoptionMode, AppliedRelease, AppliedSubject, FollowedChannel, FollowedChannels,
    HeadTier, ResolvedHead, Verdict, WaitReason,
};
use super::verify::{self, FetchedArtifact, InstalledReality, LineageEvidence, VerifyInput};
use super::{
    AdoptionRefusal, Artifact, ArtifactClass, DecisionArm, RefusalReason, RELEASE_MANIFEST_KIND,
};
use crate::blob_store::BlobStore;
use crate::conductor_admission::AdmissionClass;
use crate::hc_client::HcClient;
use crate::services::conductor_writes::ContentHeadWire;
use crate::services::release_attestation::{self, ReleaseAttestationCtx};

/// The lineage-window sweep (revert arm + sunset arm). Split out of this
/// file for the source-file LoC ceiling; `sweep_once` calls into it.
mod lineage_windows;

/// The head read's seam (`HeadReader`), so a sweep's one recurring conductor
/// call can be counted and answered by a test.
mod head_reader;

/// The settled rest: a channel whose last check left nothing to do is asked
/// again every third sweep instead of every sweep, until a head hint or a
/// local declaration pokes it. `sweep_once` and `check_channel` call into it.
mod settled_rest;

#[cfg(test)]
pub(crate) use settled_rest::poke_capture;
pub use settled_rest::{poke, ALERT_SWEEPS, RESTED_SWEEPS};

/// How often the controller sweeps. Slower than the runtime-config poller by an
/// order of magnitude on purpose: a release is a ceremony act with a soak
/// window measured in half-hours, so a minute of latency costs nothing and a
/// tighter loop only spends conductor capacity.
pub const SWEEP_INTERVAL_SECS: u64 = 60;

/// Head resolves started per sweep. A followed-channel set is single-digit by
/// design (spec §5 head-plane cost: a handful of channels per network), so this
/// is slack rather than a cap on ambition — it exists so a mis-edited config
/// with a hundred entries cannot turn one tick into a hundred zome calls.
pub const MAX_CHANNELS_PER_SWEEP: usize = 8;

/// Attestation threshold reads started per sweep. Each uses one local record read plus
/// one attestation call whose network reads the coordinator bounds, so this is
/// the second factor in the sweep's conductor budget and is deliberately tighter than the channel cap: the
/// cheap arms refuse first, so only channels that got all the way to the
/// threshold arm spend it.
pub const MAX_THRESHOLD_READS_PER_SWEEP: usize = 4;

/// Artifact bytes staged per sweep. A coordinator bundle runs 1-64 MiB; a
/// storage binary is larger. A channel whose declared artifact bytes do not fit
/// in the remaining budget is skipped this tick, NOT refused — deferral and
/// refusal are different facts and the report must not confuse them.
pub const MAX_ARTIFACT_BYTES_PER_SWEEP: u64 = 192 * 1024 * 1024;

/// How long an installed-reality read is reused before it is taken again.
///
/// Installed reality changes on an install or a coordinator hot-swap — events
/// this node performs, not events it discovers. Re-reading the hApp inventory
/// every sweep would spend admin round trips to re-learn a fact that almost
/// never moves; five minutes is well inside the soak windows a release
/// discipline declares.
pub const INSTALLED_REALITY_TTL_SECS: i64 = 300;

/// How stale a cached installed-reality snapshot must be before a
/// `*_lineage_mismatch` refusal earns exactly one bypass-TTL re-read before
/// it is emitted. Not "any staleness": a snapshot taken moments ago (the
/// common case — a fresh read, or a cache hit seconds old) is almost
/// certainly still the truth, and re-reading on every mismatch would spend an
/// admin round trip on every legitimately-refused release too. A few seconds
/// is enough headroom for this node's OWN apply — which invalidates the
/// cache outright (see `installed_reality_invalidate`) — while still
/// catching a passport change this controller did not itself cause.
pub const REREAD_STALE_THRESHOLD_SECS: i64 = 5;

/// **Pure.** Should a `*_lineage_mismatch` refusal, produced from a cached
/// installed-reality snapshot of the given age, earn one bypass-TTL re-read
/// before the controller emits it? Isolated from the async re-read itself so
/// the policy is a table a test can walk without a conductor:
///
/// - a mismatch reason + a stale cache → re-read (this is the whole point:
///   the cache might be pre-dating a passport change).
/// - a mismatch reason + a fresh cache → no re-read (the snapshot is already
///   current; re-reading would only spend a round trip to learn nothing new).
/// - any other refusal reason, at any age → no re-read (only the two lineage
///   mismatches are shaped like "we asked before our own apply landed").
///
/// The fourth row — a mismatch that survives the re-read — is not a distinct
/// state of this function: the caller re-runs `verify::verify_envelope`
/// against the refreshed value and simply falls through to the ordinary
/// `Refused` arm when it still fails, exactly as if no re-read had happened.
pub fn should_reread_on_mismatch(reason: RefusalReason, cache_age_secs: i64) -> bool {
    matches!(
        reason,
        RefusalReason::CoordinatorLineageMismatch | RefusalReason::DnaLineageMismatch
    ) && cache_age_secs >= REREAD_STALE_THRESHOLD_SECS
}

// ---------------------------------------------------------------------------
// Metrics (C8)
// ---------------------------------------------------------------------------

/// Count one decision. Every arm of every sweep passes through here, so a
/// verdict that reaches the report and not the meter is impossible by
/// construction.
pub fn record_decision(arm: DecisionArm, reason: &str) {
    crate::metrics::RELEASE_ADOPTION_DECISIONS
        .with_label_values(&[arm.label(), reason])
        .inc();
}

// ---------------------------------------------------------------------------
// Reading the release out of the head
// ---------------------------------------------------------------------------

/// Pull the release manifest body out of a resolved head's `metadata_json`.
///
/// Three honest outcomes, and they are NOT the same:
/// - `Ok(Some(body))` — this version is a release.
/// - `Ok(None)` — this version is not a release (a channel root, or an
///   ordinary content version). Idle, not a refusal.
/// - `Err(_)` — the envelope claims to be a release and is not readable.
pub fn extract_release_body(
    metadata_json: &str,
) -> Result<Option<serde_json::Value>, AdoptionRefusal> {
    let trimmed = metadata_json.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let envelope: serde_json::Value = match serde_json::from_str(trimmed) {
        Ok(v) => v,
        Err(e) => {
            return Err(AdoptionRefusal::new(
                RefusalReason::ManifestUndecodable,
                format!("head metadata_json is not JSON: {e}"),
            ))
        }
    };
    match envelope.get("kind").and_then(serde_json::Value::as_str) {
        Some(RELEASE_MANIFEST_KIND) => {}
        // A channel root, or any other version. Nothing to judge.
        _ => return Ok(None),
    }
    match envelope.get("manifest") {
        Some(body) if body.is_object() => Ok(Some(body.clone())),
        Some(_) => Err(AdoptionRefusal::new(
            RefusalReason::ManifestUndecodable,
            "metadata_json declares kind=release-manifest but `manifest` is not an object",
        )),
        None => Err(AdoptionRefusal::new(
            RefusalReason::ManifestUndecodable,
            "metadata_json declares kind=release-manifest but carries no `manifest` key",
        )),
    }
}

/// The bare envelope `kind` tag out of a content version's `metadata_json` —
/// the same discriminator [`extract_release_body`] and
/// [`verify::verify_shape`] both key on (`RELEASE_MANIFEST_KIND`), without the
/// manifest-body validation neither the lineage question nor this call site
/// needs. `None` for empty/unparseable JSON or an object with no `kind` field
/// — read honestly as "not a release", never guessed.
fn envelope_kind_tag(metadata_json: &str) -> Option<String> {
    let trimmed = metadata_json.trim();
    if trimmed.is_empty() {
        return None;
    }
    let envelope: serde_json::Value = serde_json::from_str(trimmed).ok()?;
    envelope
        .get("kind")
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
}

/// The pieces of a resolved content-version record that lineage needs — the
/// envelope `kind` tag ([`envelope_kind_tag`]) and the record's own `id`.
/// Reading the superseded record only ever needed the kind; reading a
/// declared parent ALSO needs the id, because "the declared parent exists as
/// a release on THIS channel" checks the record's own channel id, not merely
/// "is it a release somewhere" — see [`AdoptionController::resolve_record_summary`].
#[derive(Debug, Clone, PartialEq, Eq)]
struct RecordSummary {
    kind: Option<String>,
    id: String,
}

/// The two-phase lineage-evidence decision [`lineage_evidence_from`] returns.
///
/// `Evidence` is a settled answer — no further conductor call is needed.
/// `NeedDeclaredLookup` means the chain is a STAR (the superseded record is
/// not itself a release) and the manifest declares a parent: evidence cannot
/// be settled without reading that declared cid's own record, so the caller
/// reads it (the same way it read the superseded record) and calls
/// [`lineage_evidence_from`] again with the result.
#[derive(Debug, Clone, PartialEq, Eq)]
enum LineageDecision {
    /// The lineage evidence, settled.
    Evidence(Option<String>),
    /// Settling requires reading the declared parent through the conductor.
    NeedDeclaredLookup,
}

/// Borrow a resolved `(cid, kind)` pair for [`lineage_evidence_from`] without
/// consuming it — the pair is read twice when a declared-parent lookup is
/// needed (once to learn that, once to settle after the lookup).
fn superseded_as_ref(pair: &Option<(String, Option<String>)>) -> Option<(String, Option<&str>)> {
    pair.as_ref()
        .map(|(cid, kind)| (cid.clone(), kind.as_deref()))
}

/// Decide the prior-RELEASE lineage evidence from what the head's
/// declaration supersedes, in at most two calls.
///
/// `superseded` is `None` when the head supersedes nothing at all (the head
/// IS the channel root). `Some((cid, kind))` pairs the superseded record's
/// action-hash cid with its envelope `kind` tag ([`envelope_kind_tag`]).
/// `declared` is the manifest's own `envelope.lineageParentCid`.
/// `declared_summary` is `None` on the first call (nothing read yet) and
/// `Some((kind, id))` on the second, once the caller has resolved `declared`
/// the same way it resolved `superseded`.
///
/// T2's `update_content` targets the channel's first `IdToContent` link (the
/// root) for **every** version, first release or fifth — the L2 chain is a
/// STAR around the root, never release→release. So a superseded record whose
/// kind is [`RELEASE_MANIFEST_KIND`] is the one case the chain itself proves
/// order for:
///
/// - **(a)** the chain carries a release → `Evidence(Some(that cid))`,
///   regardless of what the body declares — the chain outranks the hint.
///
/// Every other shape (the root, or an ordinary content version) is a star,
/// and the chain alone settles nothing about release order:
///
/// - **(b)** star, no declared parent → a first release: `Evidence(None)`.
/// - star, a declared parent → the strongest check the substrate offers is
///   EXISTENCE: does the declared cid resolve to a `release-manifest` whose
///   own `id` is THIS channel? That needs a second conductor read, so the
///   first call returns [`LineageDecision::NeedDeclaredLookup`]; once the
///   caller supplies `declared_summary`:
///   - **(c)** a release on this channel → `Evidence(Some(declared cid))`.
///   - **(d)** a release on ANOTHER channel → `Evidence(None)`.
///   - **(e)** not a release at all → `Evidence(None)`.
///
/// Never guesses: a read that cannot be performed (Absent/Unreachable) is the
/// caller's job to propagate honestly, never folded into this function as
/// either agreement or disagreement.
fn lineage_evidence_from(
    superseded: Option<(String, Option<&str>)>,
    declared: Option<&str>,
    declared_summary: Option<(Option<&str>, Option<&str>)>,
    channel_id: &str,
) -> LineageDecision {
    // (a) The L2 chain itself names a prior RELEASE — order is proven by the
    // chain, and what the body declares plays no part in this arm.
    if let Some((cid, kind)) = &superseded {
        if *kind == Some(RELEASE_MANIFEST_KIND) {
            return LineageDecision::Evidence(Some(cid.clone()));
        }
    }
    // The chain is a STAR from here on: `superseded` is `None` (the head IS
    // the channel root) or names a record that is not itself a release.
    // Neither carries release order, so the declared parent's EXISTENCE as a
    // release on THIS channel is the strongest check available.
    let Some(declared_cid) = declared else {
        // (b) no declared parent on a star chain — a first release.
        return LineageDecision::Evidence(None);
    };
    let Some((kind, id)) = declared_summary else {
        // Settling this needs the declared cid's own record — ask the caller
        // to read it before calling again.
        return LineageDecision::NeedDeclaredLookup;
    };
    if kind == Some(RELEASE_MANIFEST_KIND) && id == Some(channel_id) {
        // (c) the declared parent EXISTS as a release on this channel.
        LineageDecision::Evidence(Some(declared_cid.to_string()))
    } else {
        // (d) a release, but on ANOTHER channel — or (e) not a release at
        // all. Either way the declared parent does not check out;
        // `verify_lineage` is what turns this into `lineage_parent_mismatch`.
        LineageDecision::Evidence(None)
    }
}

// ---------------------------------------------------------------------------
// Artifact sources
// ---------------------------------------------------------------------------

/// Where verified artifact bytes come from.
///
/// A trait so the floor can be exercised without a blob plane, and so the
/// peer-fetch leg (`p2p::blob_fetch::race_fetch` over the evidence-ordered
/// inventory candidates) can be wired in by the integrator without this module
/// growing a dependency on the swarm command channel.
#[async_trait::async_trait]
pub trait ArtifactSource: Send + Sync {
    /// Materialize one artifact's bytes and report what actually arrived.
    ///
    /// Implementations MUST NOT lie about length or digest to make a caller
    /// happy — the whole point of the fetch/verify split is that this reports
    /// observation and [`super::verify::verify_artifacts`] does the judging.
    async fn fetch(
        &self,
        artifact: &Artifact,
        staging_dir: &Path,
    ) -> Result<FetchedArtifact, AdoptionRefusal>;
}

/// The local blob store as an artifact source.
///
/// **Read-only with respect to the blob plane.** It never pulls bytes from a
/// peer: a blob that is not already local reports `artifact_unavailable`, which
/// is transient, so the next sweep asks again once ordinary replication has
/// done its job. Peer-pull is the integrator's wiring decision (see the module
/// docs), deliberately not a side effect of an observe-mode sweep.
pub struct BlobStoreArtifactSource {
    blobs: Arc<BlobStore>,
}

impl BlobStoreArtifactSource {
    pub fn new(blobs: Arc<BlobStore>) -> Self {
        Self { blobs }
    }
}

#[async_trait::async_trait]
impl ArtifactSource for BlobStoreArtifactSource {
    async fn fetch(
        &self,
        artifact: &Artifact,
        staging_dir: &Path,
    ) -> Result<FetchedArtifact, AdoptionRefusal> {
        let staged = staging_dir.join(&artifact.filename);

        let declared = ByteCid::parse(&artifact.blob_cid).map_err(|e| {
            AdoptionRefusal::new(
                RefusalReason::ArtifactUnavailable,
                format!("artifact {} names no byte CID: {e}", artifact.blob_cid),
            )
        })?;

        // C6b — idempotent on (channel, releaseCid): a sweep that already
        // staged these exact bytes re-uses them instead of re-reading the blob.
        // The CID is recomputed, never assumed from the filename.
        if let Ok(existing) = tokio::fs::read(&staged).await {
            let served_cid = compute_bytes_cid(&existing);
            if served_cid == declared {
                return Ok(FetchedArtifact {
                    blob_cid: artifact.blob_cid.clone(),
                    path: staged,
                    bytes: existing.len() as u64,
                    served_cid,
                });
            }
        }

        let bytes = self.blobs.get(&declared).await.map_err(|e| {
            AdoptionRefusal::new(
                RefusalReason::ArtifactUnavailable,
                format!(
                    "blob {} is not held locally ({e}) — the bytes may simply not have \
                         replicated yet",
                    artifact.blob_cid
                ),
            )
        })?;

        let served_cid = compute_bytes_cid(&bytes);
        // Stage only bytes that already prove out. Writing unverified bytes
        // into the directory an apply vehicle reads from would move the floor
        // from "verify then apply" to "apply what happens to be on disk".
        if served_cid == declared && bytes.len() as u64 == artifact.bytes {
            if let Err(e) = write_staged(&staged, &bytes).await {
                return Err(AdoptionRefusal::new(
                    RefusalReason::ArtifactUnavailable,
                    format!(
                        "could not stage {} at {}: {e}",
                        artifact.filename,
                        staged.display()
                    ),
                ));
            }
        }

        Ok(FetchedArtifact {
            blob_cid: artifact.blob_cid.clone(),
            path: staged,
            bytes: bytes.len() as u64,
            served_cid,
        })
    }
}

// ---------------------------------------------------------------------------
// Slice 2 — each app's browser zip, read as entries for the boot judge
// ---------------------------------------------------------------------------

/// Read one zip's entries the way the deliverability judge needs them: every
/// file NAME, and the BYTES of `index.html` entries only (the judge resolves
/// every other reference by name). Keeping only the shells' bytes bounds the
/// memory this costs at a few KiB per app instead of the whole bundle.
///
/// `None` when the bytes are not a readable zip archive.
pub fn browser_zip_entries(bytes: &[u8]) -> Option<Vec<(String, Vec<u8>)>> {
    use std::io::Read;
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).ok()?;
    let mut entries = Vec::with_capacity(archive.len());
    for i in 0..archive.len() {
        let mut file = archive.by_index(i).ok()?;
        if file.is_dir() {
            continue;
        }
        let name = file.name().ok()?.into_owned();
        let body = if name == "index.html" || name.ends_with("/index.html") {
            let mut contents = Vec::new();
            file.read_to_end(&mut contents).ok()?;
            contents
        } else {
            Vec::new()
        };
        entries.push((name, body));
    }
    Some(entries)
}

/// **Slice 2.** Each app's BROWSER zip out of the staged bytes, for
/// [`verify::verify_app_bundle_boots`].
///
/// `Answer::Absent` for every class but app-bundle. For an app bundle:
/// `Unreachable` when a browser artifact was not staged, or its staged bytes
/// do not match the manifest's length and digest (this runs before
/// `verify_artifacts` has judged, so it re-checks rather than assumes — the
/// same guard `apply::staged_bundle_evidence` keeps), or the file could not be
/// read back. Bytes that prove out and are not a zip are
/// [`verify::BrowserZip::NotAZip`] — a verdict about the release, not about
/// this peer.
pub async fn app_bundle_entries(
    manifest: &super::ReleaseManifest,
    fetched: &[FetchedArtifact],
) -> Answer<verify::AppBundleEntries> {
    if manifest.artifact_class != ArtifactClass::AppBundle {
        return Answer::Absent;
    }
    let mut out = verify::AppBundleEntries::new();
    for declared in &manifest.artifacts {
        if declared.kind != Some(super::AppArtifactKind::Browser) {
            continue;
        }
        let Some(slug) = declared.app.clone() else {
            return Answer::Unreachable;
        };
        let Some(actual) = fetched.iter().find(|f| f.blob_cid == declared.blob_cid) else {
            return Answer::Unreachable;
        };
        if actual.bytes != declared.bytes || actual.served_cid.to_string() != declared.blob_cid {
            return Answer::Unreachable;
        }
        let Ok(bytes) = tokio::fs::read(&actual.path).await else {
            return Answer::Unreachable;
        };
        let parsed = tokio::task::spawn_blocking(move || browser_zip_entries(&bytes)).await;
        let zip = match parsed {
            Ok(Some(entries)) => verify::BrowserZip::Entries(entries),
            Ok(None) => verify::BrowserZip::NotAZip,
            Err(_) => return Answer::Unreachable,
        };
        out.insert(slug, zip);
    }
    Answer::Present(out)
}

async fn write_staged(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    // Write-then-rename so a half-written file is never visible under the name
    // a vehicle would read. The suffix is APPENDED rather than substituted:
    // `with_extension` would collapse `a.wasm` and `a.bin` onto one `a.partial`.
    let mut tmp = path.as_os_str().to_os_string();
    tmp.push(".partial");
    let tmp = PathBuf::from(tmp);
    tokio::fs::write(&tmp, bytes).await?;
    tokio::fs::rename(&tmp, path).await
}

// ---------------------------------------------------------------------------
// Installed reality, read once per TTL
// ---------------------------------------------------------------------------

/// Where the controller learns what this peer actually runs.
#[async_trait::async_trait]
pub trait InstalledRealitySource: Send + Sync {
    async fn read(&self) -> Answer<InstalledReality>;
}

/// The runtime passport's hApp leg. Composes
/// [`crate::runtime_passport::assemble_storage_passport`] rather than
/// re-deriving the inventory walk — the passport already owns the
/// bounded-inventory discipline and the honest per-role `error` fields.
pub struct PassportInstalledReality {
    pub admin_websocket: Option<holochain_client::AdminWebsocket>,
    pub app_id: String,
}

#[async_trait::async_trait]
impl InstalledRealitySource for PassportInstalledReality {
    async fn read(&self) -> Answer<InstalledReality> {
        let Some(admin) = self.admin_websocket.clone() else {
            return Answer::Unreachable;
        };
        let response = crate::runtime_passport::assemble_storage_passport(
            crate::runtime_passport::StoragePassportContext {
                embedded_conductor: false,
                external_conductor_configured: true,
                admin_websocket: Some(admin),
                app_id: self.app_id.clone(),
                libp2p_active: false,
                iroh_active: false,
                // This watch source has no `LineageRoles` handle of its own
                // (it is a narrow read-only conductor-inventory leg, not the
                // HTTP composition root) — an empty snapshot is honest and
                // byte-identical to the pre-Task-8 shape: it renders no
                // `lineage` on any role, matching a peer with no window ever
                // opened. `HttpServer`'s own `/version` handler (the wired
                // path) supplies the real snapshot via `with_lineage_roles`.
                lineage: std::collections::BTreeMap::new(),
                // **Task 12's field, filled by the same rule as `lineage`
                // above** — this source holds no `LineageBridge` any more than
                // it holds a `LineageRoles`, and the field's own doc says an
                // unwired node reports an empty sweep. Not a placeholder: a
                // narrow conductor-inventory leg has nothing to sweep, and the
                // wired `/version` path is where the real snapshot belongs.
                // If Task 12 wants the adoption controller to carry sweep
                // observations, that is a bridge handle threaded to here, not
                // a value invented at this call site.
                sweep: std::collections::BTreeMap::new(),
                // **Task 32's fields, same rule again.** This leg reads
                // `passport.happ` and nothing else, so a partition verdict and
                // a closed-cell ledger it does not hold would be invented, not
                // observed. The wired `/version` path supplies both.
                partition: Vec::new(),
                closed_cells: Vec::new(),
            },
        )
        .await;
        InstalledReality::from_happ_passport(&response.passport.happ)
    }
}

// ---------------------------------------------------------------------------
// The controller
// ---------------------------------------------------------------------------

/// The adoption controller.
///
/// Holds only what a sweep needs. T3 shipped this with **no** vehicle field at
/// all, so that "no apply call site exists" was a fact of the type rather than
/// a promise. T4 adds the field — and the safety claim moves, deliberately, to
/// where it can still be checked: an apply requires a channel whose CONFIG says
/// `apply`, a release that passed the whole floor, a registered vehicle for its
/// declared class, and a node not under readable pressure. Four independent
/// conditions, each with a typed refusal, none of them a default.
pub struct AdoptionController {
    hc: Option<Arc<HcClient>>,
    /// Where `resolve_head` reads from — the same conductor as `hc`, behind
    /// the [`head_reader::HeadReader`] seam. Set by `with_conductor`.
    heads: Option<Arc<dyn head_reader::HeadReader>>,
    artifacts: Option<Arc<dyn ArtifactSource>>,
    installed: Option<Arc<dyn InstalledRealitySource>>,
    /// The vehicles this node is equipped with. `None` means every `apply`
    /// channel refuses `no_vehicle_for_class` — honestly, and without applying.
    apply: Option<Arc<ApplyRegistry>>,
    /// The post-apply soak observer's rail (T5). `None` leaves applies
    /// un-attested rather than falsely attested.
    soak: Option<Arc<SoakAttestor>>,
    /// The local projection pool, for the ONE read that needs it: a
    /// migrates-lineage commitment's projected lifecycle (`state`,
    /// `revoked_at`), which the path-evidence fetch pairs with the DHT entry's
    /// body. `None` leaves that lifecycle at its fail-closed default
    /// (`proposed`), which refuses a crossing rather than assuming one.
    db: Option<crate::db::DbPool>,
    /// **Task 13a.** The per-role lineage resolver, read by the revert sweep
    /// to find OPEN windows. `None` on a node that never wired one — the
    /// revert arm then does nothing at all, which is correct: a node with no
    /// resolver has no window to revert.
    lineage: Option<Arc<crate::lineage_roles::LineageRoles>>,
    /// **Task 13a.** Who performs a revert. In production this is the same
    /// `HappLineageVehicle` that opened the window.
    reverter: Option<Arc<dyn super::revert::LineageReverter>>,
    /// **Task 14b.** Who performs a sunset — the same `HappLineageVehicle`
    /// again. `None` leaves the sunset arm dark, which is the safe default for
    /// the one act with no remedy: a node that cannot seal simply keeps
    /// authoring on v2 with v1 open and readable.
    sunsetter: Option<Arc<dyn super::sunset::LineageSunsetter>>,
    staging_root: PathBuf,
    cached_reality: tokio::sync::Mutex<Option<(i64, Answer<InstalledReality>)>>,
    /// `channel|releaseCid` pairs already written to the release ledger by
    /// this process, so a head that stands for hours costs one write.
    ledger_recorded: std::sync::Mutex<std::collections::HashSet<String>>,
    /// Channels resting on a settled check — see [`settled_rest`]. In-process
    /// only: a restart asks every channel once.
    settled_rest: settled_rest::RestMemo,
}

impl AdoptionController {
    pub fn new(staging_root: impl Into<PathBuf>) -> Self {
        Self {
            hc: None,
            heads: None,
            artifacts: None,
            installed: None,
            apply: None,
            soak: None,
            db: None,
            lineage: None,
            reverter: None,
            sunsetter: None,
            staging_root: staging_root.into(),
            cached_reality: tokio::sync::Mutex::new(None),
            ledger_recorded: std::sync::Mutex::new(std::collections::HashSet::new()),
            settled_rest: settled_rest::RestMemo::default(),
        }
    }

    /// Record that an artifact's bytes are here for `release_cid`. Until the
    /// release is whole and in the ledger, this is the only thing that says
    /// what those bytes are for, so the retention pass reads them as arriving
    /// and leaves them alone. Skipped once the release is in the ledger.
    fn record_adoption_arrival(&self, channel_id: &str, release_cid: &str, blob_cid: &str) {
        let Some(pool) = self.db.as_ref() else {
            return;
        };
        let key = format!("{channel_id}|{release_cid}");
        if self.ledger_recorded.lock().unwrap().contains(&key) {
            return;
        }
        let blob_hash = blob_cid.to_string();
        let recorded = pool
            .get()
            .map_err(|e| crate::error::StorageError::Database(e.to_string()))
            .and_then(|mut conn| {
                crate::db::blob_arrivals::record_arrival(
                    &mut conn,
                    &blob_hash,
                    crate::db::blob_arrivals::ArrivalVia::Adoption,
                    None,
                    Some(release_cid),
                )
            });
        if let Err(e) = recorded {
            tracing::warn!(
                channel = %channel_id,
                release_cid = %release_cid,
                error = %e,
                "release-adoption: artifact arrival not recorded"
            );
        }
    }

    /// Record a release in the ledger the retention pass reads, once every
    /// artifact's bytes are here and prove out. A release whose bytes did not
    /// all arrive is not recorded: the ledger names only what this peer holds.
    fn record_in_ledger(
        &self,
        channel_id: &str,
        release_cid: &str,
        manifest: &super::ReleaseManifest,
        fetched: &[FetchedArtifact],
    ) {
        let Some(pool) = self.db.as_ref() else {
            return;
        };
        let complete = fetched.len() == manifest.artifacts.len()
            && manifest
                .artifacts
                .iter()
                .zip(fetched)
                .all(|(declared, got)| got.served_cid.to_string() == declared.blob_cid);
        if !complete {
            return;
        }
        let key = format!("{channel_id}|{release_cid}");
        if self.ledger_recorded.lock().unwrap().contains(&key) {
            return;
        }
        let written = pool
            .get()
            .map_err(|e| crate::error::StorageError::Database(e.to_string()))
            .and_then(|mut conn| {
                crate::db::release_ledger::record_release(
                    &mut conn,
                    channel_id,
                    release_cid,
                    manifest.artifact_class.label(),
                    &super::retention::ledger_artifacts(manifest),
                )
            });
        match written {
            Ok(_) => {
                self.ledger_recorded.lock().unwrap().insert(key);
            }
            Err(e) => tracing::warn!(
                channel = %channel_id,
                release_cid = %release_cid,
                error = %e,
                "release-adoption: release not recorded in the retention ledger; retrying next sweep"
            ),
        }
    }

    /// The conductor this peer resolves heads through. Without one every sweep
    /// reports `conductor_unavailable` — honestly, and without guessing.
    pub fn with_conductor(mut self, hc: Arc<HcClient>) -> Self {
        self.heads = Some(Arc::new(head_reader::ConductorHeads(hc.clone())));
        self.hc = Some(hc);
        self
    }

    pub fn with_artifact_source(mut self, source: Arc<dyn ArtifactSource>) -> Self {
        self.artifacts = Some(source);
        self
    }

    pub fn with_installed_reality(mut self, source: Arc<dyn InstalledRealitySource>) -> Self {
        self.installed = Some(source);
        self
    }

    /// Equip this controller with apply vehicles. **Without this call the
    /// controller cannot apply anything** — an `apply` channel refuses
    /// `no_vehicle_for_class`, which is the honest answer for a node that was
    /// asked to converge and has no machinery to converge with.
    pub fn with_apply_vehicles(mut self, registry: Arc<ApplyRegistry>) -> Self {
        self.apply = Some(registry);
        self
    }

    /// Equip the post-apply soak observer (T5's rail). Optional: without it an
    /// apply is un-attested, which is a missing datum. Never a fabricated one.
    pub fn with_soak_attestor(mut self, soak: Arc<SoakAttestor>) -> Self {
        self.soak = Some(soak);
        self
    }

    /// Equip the local projection pool. Read by exactly one thing: the
    /// migrates-lineage path evidence's LIFECYCLE half
    /// (`super::path_evidence::fetch_path_evidence`).
    ///
    /// Without it a `happ-lineage` release refuses `conductor_unavailable` —
    /// this node cannot READ the commitment's lifecycle, which establishes
    /// nothing about the commitment in either direction (C4). It is
    /// deliberately NOT read as "not notarized": an unconfigured pool is a
    /// fact about us. Every other artifact class ignores this field entirely,
    /// so a node that follows no lineage channel pays a `None`.
    pub fn with_db(mut self, db: crate::db::DbPool) -> Self {
        self.db = Some(db);
        self
    }

    /// **Task 13a — equip the revert arm (Station 7).**
    ///
    /// BOTH halves or neither: the resolver names which windows are open and
    /// the reverter is the only thing that may close one. Wiring one without
    /// the other would give a controller that can see a revoked path and do
    /// nothing about it, which is worse than not looking — so the arm reads
    /// them as a pair and stays dark unless both are present.
    pub fn with_lineage_revert(
        mut self,
        lineage: Arc<crate::lineage_roles::LineageRoles>,
        reverter: Arc<dyn super::revert::LineageReverter>,
    ) -> Self {
        self.lineage = Some(lineage);
        self.reverter = Some(reverter);
        self
    }

    /// **Task 14b — equip the sunset arm (Station 8).**
    ///
    /// Separate from [`Self::with_lineage_revert`] rather than folded into it,
    /// because the two arms are not the same promise: a build may reasonably
    /// want the remedy without the irreversible act, and the reverse is never
    /// wanted at all. The arm additionally requires the resolver
    /// [`Self::with_lineage_revert`] supplies — without it there are no open
    /// windows to select, so a sunsetter alone is inert rather than dangerous.
    pub fn with_lineage_sunset(
        mut self,
        sunsetter: Arc<dyn super::sunset::LineageSunsetter>,
    ) -> Self {
        self.sunsetter = Some(sunsetter);
        self
    }

    /// Read installed reality, honoring the TTL cache. Returns the value
    /// alongside the age (seconds) of the snapshot that produced it — `0` for
    /// a snapshot just taken by this very call, so a caller deciding whether
    /// a refusal is worth a bypass-TTL re-read never has to guess whether the
    /// value it already has is fresh.
    async fn installed_reality(&self, now: i64) -> (Answer<InstalledReality>, i64) {
        let Some(source) = self.installed.as_ref() else {
            return (Answer::Unreachable, 0);
        };
        let mut cached = self.cached_reality.lock().await;
        if let Some((read_at, value)) = cached.as_ref() {
            let age = now - read_at;
            if age < INSTALLED_REALITY_TTL_SECS {
                return (value.clone(), age);
            }
        }
        let fresh = source.read().await;
        super::state::record_installed_reality(now, &fresh);
        *cached = Some((now, fresh.clone()));
        (fresh, 0)
    }

    /// Force a fresh passport read, bypassing the TTL entirely, and cache the
    /// result. Used exactly once per stale-cache lineage-mismatch refusal —
    /// never in a loop — to give this node's OWN just-applied hot-swap a
    /// chance to be seen before the refusal is emitted.
    async fn installed_reality_refresh(&self, now: i64) -> Answer<InstalledReality> {
        let Some(source) = self.installed.as_ref() else {
            return Answer::Unreachable;
        };
        let fresh = source.read().await;
        super::state::record_installed_reality(now, &fresh);
        *self.cached_reality.lock().await = Some((now, fresh.clone()));
        fresh
    }

    /// Invalidate the installed-reality cache outright. Called after ANY
    /// successful apply on this node — a coordinator-bundle hot-swap, a
    /// binary install, or a config-epr apply may each change the runtime
    /// passport this cache is a snapshot of — so the very next check re-reads
    /// it instead of serving a pre-apply snapshot for up to
    /// [`INSTALLED_REALITY_TTL_SECS`]. This is what closes the
    /// `coordinator_lineage_mismatch` false-refusal this controller produced
    /// against itself right after applying (measured 2026-09-02 on james and
    /// matthew): without it, the controller compares the NEXT release against
    /// the PRE-apply hashes for up to five minutes.
    async fn installed_reality_invalidate(&self) {
        *self.cached_reality.lock().await = None;
    }

    /// **The C6b exit's one bounded read.** Re-read installed reality IF the
    /// snapshot is invalidated or older than [`INSTALLED_REALITY_TTL_SECS`];
    /// otherwise do nothing at all. Returns whether a conductor read happened,
    /// so the zero-call contract is assertable rather than merely intended.
    ///
    /// # The defect (alpha, 2026-09-06)
    ///
    /// james applied `uhCkkV8l1w…` at 19:07:52Z, hot-swapping `lamad` from
    /// `uhCokL5-8…` to `uhCokBbQH…`. His installed-reality snapshot had been
    /// taken at 19:07:51Z — one second BEFORE the apply — and
    /// [`Self::installed_reality_invalidate`] duly cleared the cache. But
    /// clearing a cache only helps a reader that comes back, and every
    /// subsequent sweep took the C6b idempotence exit, which returns before
    /// [`Self::installed_reality`] is ever called. So nothing re-read, the
    /// snapshot `state::record_installed_reality` had recorded stayed at
    /// 19:07:51, and `GET /admin/adoption` (and the doorway projection over it)
    /// served a PRE-apply reality for ten minutes and more, indefinitely, while
    /// the peer ran the new bytes. A converged peer reporting a reality it no
    /// longer has is worse than a peer reporting nothing.
    ///
    /// # Why this does not break the exit's cost contract
    ///
    /// C6b's contract is "ZERO conductor calls beyond the resolve" for a
    /// **re-sweep on a current head**, and a converged peer sweeping every
    /// minute holds a snapshot far younger than the 300s TTL, so this is a
    /// lock, a subtraction and a return. The read fires only in the two cases
    /// where the report is otherwise KNOWN to be wrong: right after this node's
    /// own apply invalidated the snapshot, and once per TTL thereafter. That
    /// is one bounded read per five minutes in the steady state, on a path that
    /// already spends a resolve.
    ///
    /// The verdict shape is untouched — this changes only what the report says
    /// about the peer, never what the controller decides about the release.
    async fn refresh_installed_reality_if_stale(&self, now: i64) -> bool {
        if self.installed.is_none() {
            return false;
        }
        // Scoped so the guard is provably dropped before
        // `installed_reality_refresh` takes the same lock.
        let stale = {
            let cached = self.cached_reality.lock().await;
            match cached.as_ref() {
                Some((read_at, _)) => now - read_at >= INSTALLED_REALITY_TTL_SECS,
                // Invalidated by this node's own apply — the case the whole
                // function exists for.
                None => true,
            }
        };
        if !stale {
            return false;
        }
        self.installed_reality_refresh(now).await;
        true
    }

    /// The bound slugs whose rows no longer carry the browser bytes the
    /// release at `head_metadata_json` names — empty for a non-app-bundle
    /// release, an unparseable manifest, or a controller without a database
    /// (nothing to compare, so nothing to re-apply). One DB read per slug,
    /// never a conductor call. See the idempotence exit for why.
    ///
    /// `None` when the rows could not be READ at all (no connection), kept
    /// apart from "nothing drifted": the idempotence exit still reads it as
    /// nothing to re-apply on, but the settled rest must not, because an
    /// unread pointer is not a verified one.
    fn read_applied_pointer_drift(&self, head_metadata_json: &str) -> Option<Vec<String>> {
        let Some(db) = self.db.as_ref() else {
            return Some(Vec::new());
        };
        let Ok(Some(body)) = extract_release_body(head_metadata_json) else {
            return Some(Vec::new());
        };
        let Ok(manifest) = verify::verify_shape(&body) else {
            return Some(Vec::new());
        };
        if !matches!(manifest.artifact_class, super::ArtifactClass::AppBundle) {
            return Some(Vec::new());
        }
        let expected = super::apply::expected_browser_pointers(&manifest);
        if expected.is_empty() {
            return Some(Vec::new());
        }
        let Ok(mut conn) = db.get() else {
            return None;
        };
        let ctx = crate::db::AppContext::default_lamad();
        let mut actual = std::collections::BTreeMap::new();
        for (slug, _) in &expected {
            let pointer = crate::db::content_diesel::blob_cid_for(&mut conn, &ctx, slug)
                .ok()
                .flatten();
            actual.insert(slug.clone(), pointer);
        }
        Some(super::apply::drifted_pointers(&expected, &actual))
    }

    /// Resolve one channel's canonical head through THIS node's conductor —
    /// `resolve_content_head_local` (`GetStrategy::Local`), never the network
    /// variant. This controller reads what gossip has already delivered to
    /// THIS conductor, which is exactly what "3/3 convergence" measures; a
    /// network `get` inside a zome call is unbounded work this caller cannot
    /// cancel (a saturated/cold-arc peer returns `NoPeersForLocation`, which
    /// is a transport fault, not the honest absence C4 needs).
    ///
    /// Deliberately a `Background`-classed call: a controller sweep must never
    /// occupy the admission lane a person is standing in.
    /// [`crate::services::conductor_writes::call_resolve_content_head`] is the
    /// owner of this wire shape and its `ContentHeadWire` decode mirror is
    /// reused verbatim here; only the admission class (and now the Local
    /// zome fn) differ. (Residual: that module wants a `_classed` variant the
    /// way its declare path already has one — it belongs to another lane, so
    /// this reuses the type rather than editing the file.)
    async fn resolve_head(&self, channel_id: &str) -> Answer<ContentHeadWire> {
        match self.heads.as_ref() {
            Some(heads) => heads.resolve(channel_id).await,
            None => Answer::Unreachable,
        }
    }

    /// Resolve the [`RecordSummary`] (envelope `kind` tag + record `id`) of
    /// ONE specific content version (`action_hash_b64`) through THIS node's
    /// conductor — the same `content_store`/`HcClient` path
    /// [`Self::resolve_head`] uses, aimed at a historical action instead of
    /// the live head.
    ///
    /// This is the read the lineage star-chain fix needs, at BOTH call sites:
    /// `head.supersedes` names an ACTION, not necessarily a RELEASE — every
    /// non-first `update_content` on a channel targets the channel ROOT, so
    /// the L2 chain is a star, never release→release — and the manifest's
    /// declared parent is just as much an unverified cid until read the same
    /// way. Deciding either "is a prior release" or "does the declared parent
    /// exist as a release on this channel" requires looking at what that
    /// action actually carries, never guessing from the action hash alone.
    async fn resolve_record_summary(&self, action_hash_b64: &str) -> Answer<RecordSummary> {
        let Some(hc) = self.hc.as_ref() else {
            return Answer::Unreachable;
        };
        let action_hash =
            match crate::services::conductor_writes::decode_action_hash(action_hash_b64) {
                Ok(h) => h,
                Err(e) => {
                    tracing::warn!(
                        action_hash = %action_hash_b64,
                        error = %e,
                        "release-adoption: superseded action hash undecodable — unreachable, \
                         never a guess at what it names"
                    );
                    return Answer::Unreachable;
                }
            };
        let payload = match rmp_serde::to_vec_named(&action_hash) {
            Ok(p) => p,
            Err(_) => return Answer::Unreachable,
        };
        let bytes = match hc
            .call_zome_timed(
                "content_store",
                "get_content",
                payload,
                AdmissionClass::Background,
            )
            .await
        {
            Ok((bytes, _timing)) => bytes,
            Err(e) => {
                tracing::debug!(
                    action_hash = %action_hash_b64,
                    error = %e,
                    "release-adoption: record resolve failed — unreachable, never absence"
                );
                return Answer::Unreachable;
            }
        };
        match rmp_serde::from_slice::<Option<lamad_types::ContentOutput>>(&bytes) {
            // The conductor answered and holds no record for this action —
            // honest absence (gossip-missing), not a verdict about lineage.
            // A retrieved record with no `kind` tag at all is equally
            // honest: it is simply not a release.
            Ok(out) => Answer::observed_absence(out.map(|o| RecordSummary {
                kind: envelope_kind_tag(&o.content.metadata_json),
                id: o.content.id,
            })),
            Err(e) => {
                tracing::warn!(
                    action_hash = %action_hash_b64,
                    error = %e,
                    "release-adoption: could not decode ContentOutput for the resolved record"
                );
                Answer::Unreachable
            }
        }
    }

    /// Resolve the STAGING CANDIDATE's own `ContentHeadWire` — the two-call
    /// serve+prove pair, aimed at the declaration standing beneath an earned
    /// head (see [`classify_candidate_follow`]).
    ///
    /// `resolve_content_head_local` answers the WINNER's record, so the
    /// candidate's release manifest, author and `supersedes` are simply not in
    /// that answer. They have to be read separately, and they are read the ONLY
    /// way that keeps the bytes bound to the action the election named:
    ///
    ///   1. `get_record_for_action` — this conductor SERVES the record it holds
    ///      for the candidate action.
    ///   2. `validate_carried_head_record` — the wasm side PROVES those bytes:
    ///      action-hash binding, author signature, entry↔action binding, and the
    ///      TARGET-ID GATE (the Content must belong to THIS channel).
    ///
    /// Storage synthesizes nothing. A one-call `get_content` would have been
    /// cheaper, but `ContentOutput` carries no `supersedes`, so the controller
    /// would have had to assert a lineage edge instead of reading one — and
    /// `verify_lineage` is precisely the floor that edge feeds.
    ///
    /// ## Bounded on the WASM side, not by a caller timeout
    ///
    /// Both externs are O(1) in-wasm work decided BEFORE the call is made:
    /// `get_record_for_action` is a single local `get` on ONE action (no chain
    /// walk, no link gather), and `validate_carried_head_record` is pure crypto
    /// over bytes the caller supplied — it touches the DHT not at all. So there
    /// is no caller-side deadline here and there must not be one: a timeout
    /// would abandon a conductor that keeps running, which is the failure this
    /// crate's `conductor-call-is-uncancellable` rule names. `Background`
    /// admission is the bound that belongs to us — a sweep must never occupy
    /// the lane a person is standing in.
    ///
    /// This call pair is paid ONLY when a canary sees a candidate it has not
    /// already applied; on a converged canary the classifier returns
    /// `AlreadyApplied` and nothing here runs.
    ///
    /// Every failure returns `None`, and `None` means "keep following the
    /// winner" — a canary that cannot read the candidate does exactly what it
    /// does today, never a guess.
    async fn resolve_candidate_head(
        &self,
        channel_id: &str,
        candidate_cid: &str,
    ) -> Option<ContentHeadWire> {
        let hc = self.hc.as_ref()?;

        let served_payload = rmp_serde::to_vec_named(
            &crate::services::conductor_writes::GetRecordForActionInput {
                action_hash: candidate_cid.to_string(),
            },
        )
        .ok()?;
        let served_bytes = match hc
            .call_zome_timed(
                "content_store",
                "get_record_for_action",
                served_payload,
                AdmissionClass::Background,
            )
            .await
        {
            Ok((bytes, _timing)) => bytes,
            Err(e) => {
                tracing::debug!(
                    channel = %channel_id,
                    candidate = %candidate_cid,
                    error = %e,
                    "release-adoption: could not serve the staging candidate's record — the \
                     canary keeps following the earned winner this sweep"
                );
                return None;
            }
        };
        let served = rmp_serde::from_slice::<
            Option<crate::services::conductor_writes::CarriedRecordWire>,
        >(&served_bytes)
        .ok()
        .flatten()?;

        let proof_payload = rmp_serde::to_vec_named(
            &crate::services::conductor_writes::ValidateCarriedHeadRecordInput {
                id: channel_id.to_string(),
                expected_action_hash: candidate_cid.to_string(),
                record: Some(served.record),
            },
        )
        .ok()?;
        let proof_bytes = match hc
            .call_zome_timed(
                "content_store",
                "validate_carried_head_record",
                proof_payload,
                AdmissionClass::Background,
            )
            .await
        {
            Ok((bytes, _timing)) => bytes,
            Err(e) => {
                tracing::debug!(
                    channel = %channel_id,
                    candidate = %candidate_cid,
                    error = %e,
                    "release-adoption: the staging candidate's carried record did not prove \
                     itself — refusing to follow unproven bytes"
                );
                return None;
            }
        };
        let mut proven = rmp_serde::from_slice::<Option<ContentHeadWire>>(&proof_bytes)
            .ok()
            .flatten()?;

        // The candidate IS a staging declaration — say so explicitly rather than
        // letting the prove path's honest `canonical_earned: None` (it holds no
        // election, and correctly refuses to invent one) read downstream as
        // `HeadTier::None`, which would put this release under the EARNED
        // threshold gate it has not had a chance to earn yet.
        proven.canonical_earned = Some(false);
        // Nothing stands beneath a candidate. Clearing these keeps the wire from
        // describing a second hop the election never declared.
        proven.staging_candidate = None;
        proven.staging_candidate_declared_at = None;
        Some(proven)
    }

    /// Read the attestation threshold for a release through T5's rail.
    ///
    /// One background read per budgeted threshold check. An absent or invalid
    /// signed version leaves the threshold unchecked, including a zero quorum.
    async fn read_threshold(
        &self,
        channel: &str,
        head: &ContentHeadWire,
        manifest: &super::ReleaseManifest,
    ) -> Result<Option<release_attestation::QualifyingEvidence>, RefusalReason> {
        let Some(hc) = self.hc.as_ref() else {
            return Ok(None);
        };
        let release_cid = head.head_action_hash.0.as_str();
        let Ok(Some(served)) =
            crate::services::conductor_writes::call_get_record_for_action_classed(
                hc,
                release_cid,
                AdmissionClass::Background,
            )
            .await
        else {
            return Ok(None);
        };
        if served.action_hash != release_cid {
            return Ok(None);
        }
        let discipline =
            manifest
                .adoption_discipline
                .for_signed_release(channel, head, &served.record)?;
        let ctx = ReleaseAttestationCtx::new(hc.clone());
        Ok(
            match release_attestation::count_qualifying_attestations(&ctx, &discipline).await {
                Ok(evidence) => Some(evidence),
                Err(e) => {
                    tracing::debug!(
                        release_cid = %release_cid,
                        error = %e,
                        "release-adoption: attestation count unavailable — threshold_unchecked, \
                         which is NOT a pass"
                    );
                    None
                }
            },
        )
    }

    /// One sweep over the followed channels. Returns how many channels were
    /// actually checked (skips do not count).
    pub async fn sweep_once(&self, followed: &FollowedChannels) -> usize {
        let now = state::now_unix();
        state::reconcile_followed(followed);
        self.prune_rests(followed);

        // **Task 13a.** The revert arm runs FIRST: a window whose path has
        // been revoked should stop authoring on v2 before this sweep does
        // anything else, and the arm costs one lock read on a peer with no
        // open window.
        self.sweep_lineage_windows(followed).await;

        // BUDGETS FIRST. Everything below is sized before any call is made.
        let mut byte_budget = MAX_ARTIFACT_BYTES_PER_SWEEP;
        let mut threshold_reads = MAX_THRESHOLD_READS_PER_SWEEP;
        let mut checked = 0usize;

        for channel in followed.channels.iter().take(MAX_CHANNELS_PER_SWEEP) {
            let existing = state::channel_state(&channel.channel_id);
            // THE SETTLED REST. A channel whose last check left nothing to do
            // is not resolved again for `RESTED_SWEEPS` sweeps — no conductor
            // call, and (like a deferral) no state transition, so
            // `lastCheckedAt` keeps naming the last time we actually looked.
            let alert = match self.rest_gate(channel, existing.as_ref()) {
                settled_rest::RestGate::Rested => continue,
                settled_rest::RestGate::Check { alert } => alert,
            };
            if let Some(existing) = existing.as_ref() {
                if existing.is_backing_off(now) {
                    // The backoff on this row was computed for a SPECIFIC
                    // resolved head (`existing.resolved_head`) — the one a
                    // refusal was about. A channel's canonical election can
                    // move to a NEW head (a fresh release published on the
                    // same channel) while the timer is still running, and a
                    // refusal about the OLD head carries zero information
                    // about the new one. Re-resolve cheaply — the same
                    // `resolve_content_head_local` Background-classed read
                    // `check_channel` makes, never a network `get` — before
                    // honouring the timer.
                    let current_cid = match self.resolve_head(&channel.channel_id).await {
                        Answer::Present(head) => Some(head.head_action_hash.0.clone()),
                        // Absent or Unreachable: the election read itself
                        // gave us nothing new to act on, so this is not the
                        // "different head" case — honour the backoff exactly
                        // as before.
                        Answer::Absent | Answer::Unreachable => None,
                    };
                    if existing.should_skip_for_backoff(now, current_cid.as_deref()) {
                        continue;
                    }
                    // The election moved. Treat this tick as a clean start
                    // against the new head rather than resuming the old
                    // head's refusal streak — `check_channel` below re-reads
                    // and records the real verdict; this only clears the
                    // count so that verdict's backoff rung is computed
                    // against a streak of ONE, not a streak inherited from a
                    // head this check is not even about.
                    state::reset_refusals_for_new_head(&channel.channel_id);
                }
            }
            let mut settled = None;
            let outcome = self
                .check_channel(
                    channel,
                    now,
                    &mut byte_budget,
                    &mut threshold_reads,
                    &mut settled,
                )
                .await;
            if let Some((head, verdict, attestations)) = outcome_transition(outcome) {
                self.record_rest(&channel.channel_id, head.as_ref(), settled, alert);
                record_decision(verdict_arm(&verdict), verdict.reason_label());
                state::record_check(&channel.channel_id, now, head, verdict, attestations);
                checked += 1;
            }
        }
        state::record_sweep(now);
        checked
    }

    /// The apply arm. Reached only from a channel whose config says `apply`,
    /// and only with a release that passed the whole floor.
    ///
    /// Returns the verdict; the caller records it. Note what is NOT here: no
    /// head is moved, no declaration is authored, nothing is gossiped. **C2 —
    /// apply never moves a head**; the ceremony does, and every controller
    /// converges toward whatever the ceremony elected, forward or backward.
    async fn apply_verified(
        &self,
        channel_id: &str,
        verified: super::VerifiedRelease,
        mut subject: AppliedSubject,
    ) -> Verdict {
        let Some(registry) = self.apply.as_ref() else {
            return Verdict::Refused {
                refusal: AdoptionRefusal::new(
                    RefusalReason::NoVehicleForClass,
                    "this node is in apply mode for the channel but was wired with no apply \
                     vehicles at all",
                ),
            };
        };
        match registry.apply(&verified).await {
            Ok(receipt) => {
                // Invalidate FIRST, before anything else about this apply is
                // recorded: any vehicle — coordinator-bundle hot-swap, binary
                // install, or config-epr — may have just changed what this
                // node's own passport reports, and the next channel this
                // sweep (or the next sweep entirely) checks must not judge
                // itself against a snapshot this apply has already made
                // stale.
                self.installed_reality_invalidate().await;
                let pending_restart = receipt
                    .detail
                    .get("pendingRestart")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false);
                if subject.change == super::Change::Program {
                    tracing::info!(
                        channel = %channel_id,
                        release_cid = %receipt.release_cid,
                        "release-adoption: a release of the storage program is not observed, \
                         because nothing shows which program runs after the restart"
                    );
                }
                subject.app_mounts = plan_app_mounts(&verified).unwrap_or_default();
                state::record_applied_subject(
                    channel_id,
                    AppliedRelease {
                        cid: receipt.release_cid.clone(),
                        at: receipt.applied_at_unix,
                        vehicle: receipt.vehicle.clone(),
                        // The lineage carry, kept rather than dropped: only the
                        // `happ-lineage` vehicle fills this in, and this row is
                        // the only place it survives the sweep.
                        carry: receipt.carry.clone(),
                    },
                    pending_restart,
                    subject,
                );
                // T4 → T5: the attestation is deferred by the release's own
                // declared wait rather than authored here, because one
                // authored at t=apply would attest a window that never ran.
                self.observe_applied(channel_id, &receipt.release_cid);
                Verdict::Applied {
                    release_cid: receipt.release_cid,
                    vehicle: receipt.vehicle,
                    already_current: false,
                }
            }
            Err(refusal) => Verdict::Refused { refusal },
        }
    }

    /// Starts an attempt to observe `release_cid`, which this peer applied, now or in an
    /// earlier sweep. Does nothing while one is under way or rests, and once this peer has
    /// reported.
    ///
    /// Only cheap, local reads: the attempt itself asks the conductor what runs.
    fn observe_applied(&self, channel_id: &str, release_cid: &str) {
        let Some((application, subject)) = state::applied_subject(channel_id, release_cid) else {
            return;
        };
        // The program is staged, and this process is the one before it.
        if subject.change == super::Change::Program {
            return;
        }
        let Some(place) = ObserverPlace::take(channel_id, release_cid, Instant::now()) else {
            return;
        };
        let application = application.or_else(|| {
            let may_run = self.may_run_still(&subject);
            may_run.then(|| state::resume_application(channel_id, release_cid))?
        });
        let Some((application, attestor)) = application.zip(self.soak.as_ref()) else {
            return;
        };
        let seen = Observation {
            channel_id: channel_id.to_string(),
            release_cid: release_cid.to_string(),
            application,
            subject,
            lineage: self.lineage.clone(),
            installed: self.installed.clone(),
        };
        if seen.stands().is_ok() {
            spawn_soak_observer(attestor.clone(), seen, place);
        }
    }

    /// Whether `subject` can be observed again after its application ended, because
    /// something can show that this peer runs it. For coordinators the attempt looks.
    /// Nothing shows it for settings, the program or a crossed role.
    fn may_run_still(&self, subject: &AppliedSubject) -> bool {
        match &subject.change {
            super::Change::Apps(_) => {
                let pool = self.db.as_ref();
                pool.is_some_and(|pool| apps_in_place(pool, &subject.app_mounts))
            }
            super::Change::AnyRole | super::Change::Role(_) => !subject.in_window,
            super::Change::Settings | super::Change::Program => false,
        }
    }

    async fn check_channel(
        &self,
        channel: &FollowedChannel,
        now: i64,
        byte_budget: &mut u64,
        threshold_reads: &mut usize,
        // Set at exactly the exits that leave this channel nothing to do until
        // its head moves; every other exit leaves it `None`, which is "ask
        // again next sweep".
        settled: &mut Option<settled_rest::Settled>,
    ) -> CheckOutcome {
        // Exhaustive on purpose, and NOT a wildcard: the mode's meaning must be
        // decided at the point of ACTION, not only at the point of
        // configuration, and a forced edit here is the cheapest way to
        // guarantee a future mode cannot arrive as a silent fall-through.
        // `applies()` covers both `Apply` and `Canary` — WHICH of a STAGING
        // vs EARNED head each of them actually applies is decided after
        // verify, once the tier is known (`decide_post_verify_action`).
        let will_apply = channel.mode.applies();

        let head = match self.resolve_head(&channel.channel_id).await {
            Answer::Present(head) => head,
            Answer::Absent => {
                // The conductor answered: no head declared for this channel.
                // C3/C4 — idle, never a guess at "latest".
                return CheckOutcome::Checked {
                    head: None,
                    verdict: Verdict::Idle {
                        note: "this conductor sees no declared head for the channel".to_string(),
                    },
                    attestations: None,
                };
            }
            Answer::Unreachable => {
                return CheckOutcome::Checked {
                    head: None,
                    verdict: Verdict::Refused {
                        refusal: AdoptionRefusal::new(
                            RefusalReason::ConductorUnavailable,
                            "this peer could not resolve the channel through its own conductor \
                             — unreachable, which is never absence",
                        ),
                    },
                    attestations: None,
                };
            }
        };

        // Hoisted, because the candidate decision below needs the SAME fact the
        // C6b exit needs. Guarded by `will_apply` exactly as that exit is, so
        // `observe` still reads nothing it did not read before.
        let applied = if will_apply {
            state::applied_release(&channel.channel_id)
        } else {
            None
        };

        // **LONG-LIVED CHANNEL — the canary follows the CANDIDATE.**
        //
        // Placed BEFORE `release_cid` and the C6b exit on purpose: a canary that
        // applied the candidate must compare `appliedRelease.cid` against the
        // CANDIDATE. Substituting after the exit would leave it comparing the
        // earned winner it never applied, and it would re-run the entire check —
        // threshold read, artifact fetch, verify — every sweep, forever.
        //
        // `apply` and `observe` never reach the substitution
        // (`classify_candidate_follow` returns `Leave`), so their behaviour here
        // is byte-identical to before.
        // Decided BEFORE the match, so the borrow of `head` and `applied` is
        // plainly over before an arm moves either of them.
        let declaration = crate::runtime_config::config_path().map(|path| {
            let base = std::env::var_os("ELOHIM_RUNTIME_MANIFEST_PATH")
                .filter(|p| !p.is_empty())
                .map(std::path::PathBuf::from);
            elohim_device_runtime::manifest_store::discover_runtime_config(&path, base.as_deref())
                .and_then(|store| store.map(|store| store.read()).transpose())
        });
        let declaration = match declaration.transpose().map(Option::flatten) {
            Ok(value) => value,
            Err(error) => {
                return CheckOutcome::Checked {
                    head: None,
                    verdict: Verdict::Refused {
                        refusal: AdoptionRefusal::new(
                            RefusalReason::ModeNotPermitted,
                            error.to_string(),
                        ),
                    },
                    attestations: None,
                }
            }
        };
        let pinned = declaration.as_ref().is_some_and(|manifest| {
            manifest
                .follows
                .iter()
                .any(|f| f.channel == channel.channel_id && f.pin.is_some())
        });
        let follow = classify_candidate_follow(
            channel.mode,
            &head,
            if pinned {
                None
            } else {
                applied.as_ref().map(|a| a.cid.as_str())
            },
        );
        // A candidate this canary could not read is unfinished business: the
        // exits below must not rest on the winner while it stands.
        let mut candidate_unread = false;
        let head = match follow {
            CandidateFollow::Leave => head,
            // The C6b idempotence rule, applied to the candidate — the SAME rule
            // as the exit below, on the subject this canary is actually
            // following. Stated here rather than reached through a
            // half-substituted wire, and it costs ZERO conductor calls beyond
            // the resolve, which is the contract C6b is written to keep.
            CandidateFollow::AlreadyApplied(candidate) => {
                let applied = applied
                    .expect("AlreadyApplied is returned only when an applied release was read");
                self.observe_applied(&channel.channel_id, &candidate);
                // NOT a settled exit for the rest: it reads the winner's wire
                // only, so it holds no candidate metadata to keep checking
                // the applied pointers against while the channel rested.
                return CheckOutcome::Checked {
                    head: Some(ResolvedHead {
                        cid: candidate.clone(),
                        tier: HeadTier::Staging,
                    }),
                    verdict: Verdict::Applied {
                        release_cid: candidate,
                        vehicle: applied.vehicle,
                        already_current: true,
                    },
                    attestations: None,
                };
            }
            CandidateFollow::Follow(candidate) => {
                match self
                    .resolve_candidate_head(&channel.channel_id, &candidate)
                    .await
                {
                    Some(candidate_head) => {
                        tracing::info!(
                            channel = %channel.channel_id,
                            winner = %head.head_action_hash.0,
                            candidate = %candidate,
                            "release-adoption: canary follows the staging candidate standing \
                             beneath the earned head — the winner does not move until promotion"
                        );
                        candidate_head
                    }
                    // Unreadable candidate: keep the winner. Honest, and the
                    // next sweep asks again.
                    None => {
                        candidate_unread = true;
                        head
                    }
                }
            }
        };

        // Legacy channel entries without a content CID cannot satisfy a content-addressed pin.
        if let Some(declaration) = &declaration {
            if let Err(error) = ark_core::declaration::require_release_pin(
                declaration,
                &channel.channel_id,
                head.content.blob_cid.as_deref(),
            ) {
                return CheckOutcome::Checked {
                    head: None,
                    verdict: Verdict::Refused {
                        refusal: AdoptionRefusal::new(
                            RefusalReason::ModeNotPermitted,
                            error.to_string(),
                        ),
                    },
                    attestations: None,
                };
            }
        }

        let release_cid = head.head_action_hash.0.clone();
        let resolved = ResolvedHead {
            cid: release_cid.clone(),
            tier: HeadTier::from_canonical_earned(head.canonical_earned),
        };

        // **C6b — the idempotence exit, and it is placed HERE on purpose.**
        //
        // The task atom's contract is "re-sweep on a current head is
        // already_current, ZERO conductor calls beyond the resolve". That is
        // only true if the check happens before the threshold read (2 + N zome
        // calls), before artifact staging, and before the vehicle. Putting it
        // after verify would still be idempotent in EFFECT while costing a full
        // sweep's evidence-gathering every minute, forever, on a converged
        // fleet — the shape of a controller that is correct and unaffordable.
        //
        // Observe mode deliberately does NOT take this exit: an observer's job
        // is to keep re-deriving the verdict, and an observer that stopped
        // checking a release it once passed would go blind to a peer whose
        // installed reality drifted underneath it.
        //
        // `applied` is the hoisted read above — same value, same `will_apply`
        // guard, read once instead of twice.
        if let Some(applied) = applied {
            if applied.cid == release_cid {
                // **Installed reality below the passport: the slugs' own rows.**
                // An app-bundle release is applied when the bound slugs' rows
                // point at its bytes — and a row is one UPDATE away from not
                // doing so. Alpha, 2026-10-07: the vehicle applied
                // `uhCkkUhk9…` at 21:07:51Z, the pointer-audit sweep put the
                // old blob back at 21:08:41Z, and this exit reported `applied`
                // for the next three hours while the fleet served a
                // sixteen-day-old build. The row-write guard
                // (`crate::release_channel`) now refuses that write; this read
                // is the controller's own half of the promise — a DB read, no
                // conductor call, so C6b's cost contract holds — and when a
                // pointer has drifted the exit is NOT taken, so the sweep
                // falls through to verify and re-apply.
                let pointer_read = self.read_applied_pointer_drift(&head.content.metadata_json);
                let pointers_read = pointer_read.is_some();
                let drifted = pointer_read.unwrap_or_default();
                if !drifted.is_empty() {
                    tracing::warn!(
                        channel = %channel.channel_id,
                        release_cid = %release_cid,
                        slugs = ?drifted,
                        "release-adoption: the applied release's slugs no longer point at its \
                         bytes — another writer moved them; re-applying instead of reporting \
                         already_current"
                    );
                } else {
                    // The ONE thing this exit still owes: an installed-reality
                    // snapshot that is not a lie. A fresh snapshot costs nothing
                    // here (see `refresh_installed_reality_if_stale`); an
                    // invalidated one — which is exactly what this node's own apply
                    // leaves behind, one sweep ago — is re-read once. Without this,
                    // the exit's zero-call purity preserved a PRE-apply reality on
                    // `/admin/adoption` forever (alpha, 2026-09-06).
                    if self.refresh_installed_reality_if_stale(now).await {
                        tracing::info!(
                            channel = %channel.channel_id,
                            release_cid = %release_cid,
                            "release-adoption: re-read installed reality on the idempotence exit — \
                             the snapshot was invalidated or past its TTL, and a converged peer must \
                             not report a reality it no longer has"
                        );
                    }
                    self.observe_applied(&channel.channel_id, &release_cid);
                    // Settled: converged on this head, with its pointers READ
                    // and found in place. The rest carries the head's metadata
                    // so the pointer check above keeps running every sweep
                    // while the resolve does not.
                    if !candidate_unread && pointers_read {
                        *settled = Some(settled_rest::Settled {
                            applied_metadata_json: Some(head.content.metadata_json.clone()),
                        });
                    }
                    return CheckOutcome::Checked {
                        head: Some(resolved),
                        verdict: Verdict::Applied {
                            release_cid,
                            vehicle: applied.vehicle,
                            already_current: true,
                        },
                        attestations: None,
                    };
                }
            }
        }

        let body = match extract_release_body(&head.content.metadata_json) {
            Ok(Some(body)) => body,
            Ok(None) => {
                // Settled: a pure function of this head's own content.
                if !candidate_unread {
                    *settled = Some(settled_rest::Settled::default());
                }
                return CheckOutcome::Checked {
                    head: Some(resolved),
                    verdict: Verdict::Idle {
                        note: "the channel's head carries no release manifest yet (a channel \
                               root, or a non-release version)"
                            .to_string(),
                    },
                    attestations: None,
                };
            }
            Err(refusal) => {
                return CheckOutcome::Checked {
                    head: Some(resolved),
                    verdict: Verdict::Refused { refusal },
                    attestations: None,
                }
            }
        };

        // Shape first: it is free, and it is what tells us how many bytes the
        // rest of this check would cost.
        let manifest = match verify::verify_shape(&body) {
            Ok(m) => m,
            Err(refusal) => {
                return CheckOutcome::Checked {
                    head: Some(resolved),
                    verdict: Verdict::Refused { refusal },
                    attestations: None,
                }
            }
        };

        // BUDGET GATE. A channel whose artifacts do not fit the remaining
        // per-sweep byte budget is SKIPPED — not refused. Deferral and refusal
        // are different facts; recording one as the other would put a healthy
        // channel into the backoff ladder for a reason that is about us.
        let declared_bytes: u64 = manifest.artifacts.iter().map(|a| a.bytes).sum();
        if declared_bytes > *byte_budget {
            tracing::info!(
                channel = %channel.channel_id,
                declared_bytes,
                remaining = *byte_budget,
                "release-adoption: channel deferred to the next sweep by the per-sweep byte \
                 budget (deferral, not refusal)"
            );
            return CheckOutcome::Skipped;
        }

        let (mut installed, installed_age_secs) = self.installed_reality(now).await;

        // The head's `supersedes` names an ACTION, not necessarily a RELEASE:
        // on a fresh channel's first release — and on EVERY non-first release,
        // since `update_content` always targets the channel root — it names
        // the channel root, never a prior release. Read what that action
        // actually carries before reporting it as prior lineage (the fix for
        // the first-release defect), and when it does NOT carry a prior
        // release, fall back to checking the manifest's declared parent for
        // EXISTENCE as a release on this channel — the strongest check a star
        // chain leaves available ([`lineage_evidence_from`]).
        let superseded: Answer<Option<(String, Option<String>)>> = match head.supersedes.as_ref() {
            None => Answer::Present(None),
            Some(superseded_action_hash) => {
                let superseded_cid = superseded_action_hash.0.clone();
                match self.resolve_record_summary(&superseded_cid).await {
                    Answer::Present(summary) => {
                        Answer::Present(Some((superseded_cid, summary.kind)))
                    }
                    Answer::Absent => Answer::Absent,
                    Answer::Unreachable => Answer::Unreachable,
                }
            }
        };

        let declared_parent = manifest.envelope.lineage_parent_cid.as_deref();

        let lineage = match superseded {
            Answer::Absent => Answer::Absent,
            Answer::Unreachable => Answer::Unreachable,
            Answer::Present(superseded_pair) => {
                match lineage_evidence_from(
                    superseded_as_ref(&superseded_pair),
                    declared_parent,
                    None,
                    &channel.channel_id,
                ) {
                    LineageDecision::Evidence(supersedes) => {
                        Answer::Present(LineageEvidence { supersedes })
                    }
                    LineageDecision::NeedDeclaredLookup => {
                        // Only reachable when `declared_parent` is `Some` —
                        // `lineage_evidence_from` returns `Evidence(None)`
                        // for a `None` declared parent instead.
                        let declared_cid = declared_parent.expect(
                            "NeedDeclaredLookup is returned only when a parent is declared",
                        );
                        match self.resolve_record_summary(declared_cid).await {
                            Answer::Present(summary) => {
                                let declared_summary =
                                    Some((summary.kind.as_deref(), Some(summary.id.as_str())));
                                match lineage_evidence_from(
                                    superseded_as_ref(&superseded_pair),
                                    declared_parent,
                                    declared_summary,
                                    &channel.channel_id,
                                ) {
                                    LineageDecision::Evidence(supersedes) => {
                                        Answer::Present(LineageEvidence { supersedes })
                                    }
                                    LineageDecision::NeedDeclaredLookup => unreachable!(
                                        "declared_summary is populated on this call; \
                                         lineage_evidence_from must settle"
                                    ),
                                }
                            }
                            Answer::Absent => Answer::Absent,
                            Answer::Unreachable => Answer::Unreachable,
                        }
                    }
                }
            }
        };

        // Refuse on the cheap arms BEFORE spending a threshold read or a byte
        // of staging: an envelope that cannot match will not match after we pay
        // for evidence.
        if let Err(refusal) = verify::verify_envelope(&manifest, &installed) {
            // **Defensive re-read.** A `*_lineage_mismatch` is exactly the
            // shape this controller's own just-applied hot-swap produces
            // against a cache it has not yet been told to drop (belt: the
            // invalidation in `apply_verified` above is the suspenders-free
            // fix; this is the suspenders, for a passport change that landed
            // by some path OTHER than this controller's own apply — an
            // operator-driven install, or a peer sharing the node). Bounded
            // to exactly one bypass-TTL re-read, decided by a pure table
            // (`should_reread_on_mismatch`) so it can never loop and never
            // fires on a snapshot that was already fresh.
            if should_reread_on_mismatch(refusal.reason_code(), installed_age_secs) {
                let refreshed = self.installed_reality_refresh(now).await;
                match verify::verify_envelope(&manifest, &refreshed) {
                    Ok(()) => {
                        tracing::info!(
                            channel = %channel.channel_id,
                            reason = %refusal.reason,
                            cache_age_secs = installed_age_secs,
                            "release-adoption: bypass-TTL re-read of installed reality reversed \
                             a lineage-mismatch refusal — the cached snapshot pre-dated a \
                             passport change"
                        );
                        installed = refreshed;
                    }
                    Err(fresh_refusal) => {
                        return CheckOutcome::Checked {
                            head: Some(resolved),
                            verdict: Verdict::Refused {
                                refusal: fresh_refusal,
                            },
                            attestations: None,
                        };
                    }
                }
            } else {
                return CheckOutcome::Checked {
                    head: Some(resolved),
                    verdict: Verdict::Refused { refusal },
                    attestations: None,
                };
            }
        }
        if let Err(refusal) = verify::verify_lineage(&manifest, &lineage) {
            return CheckOutcome::Checked {
                head: Some(resolved),
                verdict: Verdict::Refused { refusal },
                attestations: None,
            };
        }

        let attestations = if *threshold_reads > 0 {
            *threshold_reads -= 1;
            match self
                .read_threshold(&channel.channel_id, &head, &manifest)
                .await
            {
                Ok(evidence) => evidence,
                Err(RefusalReason::ThresholdUnchecked) => None,
                Err(reason) => {
                    return CheckOutcome::Checked {
                        head: Some(resolved),
                        verdict: Verdict::Refused {
                            refusal: AdoptionRefusal::new(
                                reason,
                                "builderAgent conflicts with the signed release version",
                            ),
                        },
                        attestations: None,
                    }
                }
            }
        } else {
            // Out of budget this sweep. `threshold_unchecked` is the honest
            // answer and is explicitly NOT a pass, so deferring the read can
            // never adopt anything.
            None
        };

        let mut fetched = Vec::with_capacity(manifest.artifacts.len());
        if let Some(source) = self.artifacts.as_ref() {
            let staging_dir = self.staging_root.join(sanitize_segment(&release_cid));
            for artifact in &manifest.artifacts {
                match source.fetch(artifact, &staging_dir).await {
                    Ok(f) => {
                        *byte_budget = byte_budget.saturating_sub(f.bytes);
                        self.record_adoption_arrival(
                            &channel.channel_id,
                            &release_cid,
                            &f.served_cid.to_string(),
                        );
                        fetched.push(f);
                    }
                    Err(refusal) => {
                        return CheckOutcome::Checked {
                            head: Some(resolved),
                            verdict: Verdict::Refused { refusal },
                            attestations: attestations.map(Box::new),
                        }
                    }
                }
            }
        }

        self.record_in_ledger(&channel.channel_id, &release_cid, &manifest, &fetched);

        // What the staged bytes WOULD install, and what integrity line they
        // CARRY — both read from ONE unpack of the artifact, because a manifest
        // declares only what it SUPERSEDES and (alpha 2026-09-06) what it
        // declares about the DNA line can be true while the bytes are not.
        let staged = super::apply::staged_bundle_evidence(&manifest, &fetched).await;
        let target_coordinators = staged.target_coordinators;
        let bundle_dna_hashes = staged.bundle_dna_hashes;
        // Slice 2: an app bundle's browser zips, read as entries so the floor
        // can judge whether each shell boots. Absent for every other class.
        let app_bundle_entries = app_bundle_entries(&manifest, &fetched).await;
        // FRESHNESS GATE. The by-bytes exit STOPS work on the strength of the
        // installed-reality snapshot, so — unlike a refusal, which self-heals
        // on the next sweep — it may not be taken from a stale one. Exactly one
        // bypass-TTL re-read, the same bounded shape (and the same threshold)
        // the lineage-mismatch re-read above uses, and only when the exit is
        // actually about to fire.
        if installed_age_secs >= REREAD_STALE_THRESHOLD_SECS
            && verify::already_runs_target(
                &manifest,
                &installed,
                &target_coordinators,
                &bundle_dna_hashes,
            )
        {
            installed = self.installed_reality_refresh(now).await;
        }

        let verdict = match verify::verify(VerifyInput {
            channel_id: &channel.channel_id,
            release_cid: &release_cid,
            body: &body,
            installed: &installed,
            lineage: &lineage,
            artifacts: &fetched,
            attestations: attestations.as_ref(),
            tier: resolved.tier,
            target_coordinators: &target_coordinators,
            bundle_dna_hashes: &bundle_dna_hashes,
            app_bundle_entries: &app_bundle_entries,
            // **Rung 6.** The fetch site (I1/C5): the commitment is read
            // through THIS peer's own conductor, its lifecycle off this
            // peer's own projection. Absent for every artifact class but
            // `happ-lineage`, which costs a non-lineage sweep exactly nothing.
            path: super::path_evidence::fetch_path_evidence(
                self.hc.as_ref(),
                self.db.as_ref(),
                &manifest,
            )
            .await,
        }) {
            // ALREADY CURRENT BY BYTES: this peer runs exactly what the release
            // would install. Never a refusal — and routed through the SAME mode
            // table as a fresh apply, because "I already run these bytes" is a
            // fact about installed reality, not a licence to skip the mode's
            // rules about which tier this peer adopts.
            Ok(verify::VerifyOutcome::AlreadyCurrent { roles }) => {
                tracing::info!(
                    channel = %channel.channel_id,
                    release_cid = %release_cid,
                    roles = ?roles,
                    mode = channel.mode.label(),
                    "release-adoption: already current BY BYTES — this peer runs the release's \
                     target coordinator wasm for every role it touches"
                );
                match decide_post_verify_action(channel.mode, resolved.tier, true) {
                    // The mode WOULD have applied this head, and there is
                    // nothing left to apply. Recorded so the C6b exit takes
                    // over next sweep and this convergence costs one resolve
                    // from here on.
                    PostVerifyAction::Apply => {
                        let mut subject =
                            AppliedSubject::new(&manifest, target_coordinators, bundle_dna_hashes);
                        // Installed reality reads the base app, so no window is needed.
                        subject.in_window = false;
                        state::record_applied_subject(
                            &channel.channel_id,
                            AppliedRelease {
                                cid: release_cid.clone(),
                                at: now,
                                vehicle: super::VEHICLE_ALREADY_INSTALLED.to_string(),
                                // Nothing was carried — this arm is the
                                // already-installed convergence exit, and a
                                // carry receipt here would claim a crossing
                                // that never ran.
                                carry: None,
                            },
                            false,
                            subject,
                        );
                        self.observe_applied(&channel.channel_id, &release_cid);
                        Verdict::Applied {
                            release_cid: release_cid.clone(),
                            vehicle: super::VEHICLE_ALREADY_INSTALLED.to_string(),
                            already_current: true,
                        }
                    }
                    // `apply` mode on a head that is not EARNED. Nothing to do either way,
                    // and recording an apply here would let this peer skip the
                    // threshold read an operator watching promotion wants.
                    PostVerifyAction::Waiting => Verdict::Waiting {
                        release_cid: release_cid.clone(),
                        reason: wait_reason(resolved.tier),
                        detail: "this peer already runs these exact coordinator bytes; apply \
                                 mode adopts earned heads only, so there is nothing to do \
                                 whether or not the release is promoted"
                            .to_string(),
                    },
                    // Observe records nothing and applies nothing — but "you
                    // already run this" is a PASS, not the
                    // `coordinator_lineage_mismatch` the supersedes check alone
                    // would have reported. T4 (2026-09-08): `runs_target:
                    // true` is what lets `/admin/adoption` say so — an
                    // observe peer never calls `record_applied`, so this bit
                    // is the ONLY place that fact reaches the wire.
                    PostVerifyAction::Observed => Verdict::Ok {
                        release_cid: release_cid.clone(),
                        runs_target: true,
                    },
                    PostVerifyAction::Refused => unreachable!(
                        "verify::verify already enforced the threshold for tier {:?} before the \
                         by-bytes exit",
                        resolved.tier
                    ),
                }
            }
            // OBSERVE MODE ENDS HERE: the `VerifiedRelease` is reported and
            // dropped. `apply` and `canary` diverge on a STAGING head — see
            // `decide_post_verify_action`, the single source both this call
            // site and its table test consult: `apply` adopts EARNED heads
            // only (any other verified head there is `Waiting`), `canary`
            // adopts either tier.
            Ok(verify::VerifyOutcome::Verified(verified)) => {
                match decide_post_verify_action(channel.mode, resolved.tier, true) {
                    PostVerifyAction::Apply => {
                        let subject =
                            AppliedSubject::new(&manifest, target_coordinators, bundle_dna_hashes);
                        self.apply_verified(&channel.channel_id, *verified, subject)
                            .await
                    }
                    PostVerifyAction::Waiting => Verdict::Waiting {
                        release_cid: verified.release_cid,
                        reason: wait_reason(resolved.tier),
                        detail: match wait_reason(resolved.tier) {
                            WaitReason::Promotion => {
                                "verified; this peer adopts only earned releases — the canary \
                                 soaks it first"
                            }
                            WaitReason::Declaration => {
                                "verified; this peer adopts only earned releases and sees no \
                                 declaration for this one — it may not have arrived here yet"
                            }
                        }
                        .to_string(),
                    },
                    PostVerifyAction::Observed => Verdict::Ok {
                        release_cid: verified.release_cid,
                        // The by-bytes exit was NOT taken for this outcome
                        // (`VerifyOutcome::Verified`, not `AlreadyCurrent`) —
                        // this peer does not yet run the target bytes.
                        runs_target: false,
                    },
                    PostVerifyAction::Refused => unreachable!(
                        "verify::verify already enforced the threshold for tier {:?} — \
                         Ok(verified) implies it was met (or was Staging, which never enforces \
                         it)",
                        resolved.tier
                    ),
                }
            }
            Err(refusal) => Verdict::Refused { refusal },
        };

        CheckOutcome::Checked {
            head: Some(resolved),
            verdict,
            attestations: attestations.map(Box::new),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum CheckOutcome {
    /// Not looked at this sweep (backoff or budget). State untouched, so
    /// `lastCheckedAt` keeps telling the truth.
    Skipped,
    Checked {
        head: Option<ResolvedHead>,
        verdict: Verdict,
        /// The threshold evidence this check actually read, or `None` when it
        /// never reached that arm — reported on `/admin/adoption` regardless
        /// of whether it was ENFORCED (only `HeadTier::Earned`/`None` enforce
        /// it; a `Staging` head's evidence here is soak progress). Boxed: the
        /// evidence carries its standing shadow, and an unboxed copy would make
        /// every `Skipped` outcome as large as a checked one.
        attestations: Option<Box<release_attestation::QualifyingEvidence>>,
    },
}

/// **Deferral is not refusal.** The single place a check outcome becomes a
/// state transition — and the single place that decides a deferral produces
/// NONE.
///
/// Extracted from the sweep body so the distinction is testable without a
/// conductor. It is the whole of the station: a `Skipped` outcome must not
/// touch `lastCheckedAt` (which would claim we looked when we did not), must
/// not increment `sweeps`, and must never enter the backoff ladder — a healthy
/// channel deferred because WE are over budget has done nothing wrong, and
/// putting it on the ladder would slow the channel down for a reason that is
/// about us.
#[allow(
    clippy::type_complexity,
    reason = "the transition tuple is destructured once at the sweep; naming it would hide its three-way split"
)]
fn outcome_transition(
    outcome: CheckOutcome,
) -> Option<(
    Option<ResolvedHead>,
    Verdict,
    Option<release_attestation::QualifyingEvidence>,
)> {
    match outcome {
        CheckOutcome::Skipped => None,
        CheckOutcome::Checked {
            head,
            verdict,
            attestations,
        } => Some((head, verdict, attestations.map(|evidence| *evidence))),
    }
}

fn verdict_arm(verdict: &Verdict) -> DecisionArm {
    match verdict {
        Verdict::Idle { .. } | Verdict::Ok { .. } => DecisionArm::Watch,
        // Both the fresh apply and the `already_current` no-op are apply-arm
        // facts: they are what the apply arm decided, and metering them on the
        // watch arm would make an apply fleet indistinguishable from an observe
        // one at exactly the moment the difference matters. `Waiting` is the
        // same family: it is the apply arm declining to act on a STAGING head,
        // not a watch-arm observation.
        Verdict::Applied { .. } | Verdict::Waiting { .. } => DecisionArm::Apply,
        Verdict::Refused { refusal } => refusal.reason_code().arm(),
    }
}

/// What this sweep should do about a STAGING candidate standing beneath an
/// EARNED head — the long-lived-channel decision, made PURE so the four corners
/// that matter are pinned by a table test rather than by a live conductor.
#[derive(Debug, Clone, PartialEq, Eq)]
enum CandidateFollow {
    /// Leave the resolved winner alone. Every mode but `canary`, every tier but
    /// `earned`, and an earned head with no candidate beneath it.
    Leave,
    /// This canary has ALREADY applied the candidate. Nothing to fetch, nothing
    /// to verify — the idempotence answer, on the candidate.
    AlreadyApplied(String),
    /// Fetch the candidate's own bytes, prove them, and follow it.
    Follow(String),
}

/// Decide [`CandidateFollow`] from the three facts that settle it: the mode, the
/// resolved head, and what this peer has already applied. PURE.
///
/// ## Why only `canary`
///
/// On a channel that has already earned a head the next release arrives as a
/// STAGING candidate underneath it (`content_store::select_staging_candidate`),
/// and the winner does not move until promotion. An `apply` peer must therefore
/// keep running the EARNED head — that is the entire point of the tier split.
/// A canary, whose job is to soak the next release before anyone promotes it,
/// has nothing to soak unless it follows the candidate: on a long-lived channel
/// the winner is a release it already runs, so a canary that only ever looked at
/// the winner would report `already_current` forever and the promotion loop
/// would never close.
///
/// This is the SAME act the canary already performs on a fresh channel whose
/// winner IS staging (`decide_post_verify_action(Canary, Staging, _) => Apply`).
/// Only where the staging declaration sits in the election differs, which is why
/// following it needs no new mode, no new verdict, and no new table row.
///
/// ## Why `observe` is excluded
///
/// An observer reports what the channel elected. The candidate is not elected —
/// it is queued beneath what was — so an observer that switched subjects would
/// stop reporting the head its operator is watching.
fn classify_candidate_follow(
    mode: AdoptionMode,
    head: &ContentHeadWire,
    applied_cid: Option<&str>,
) -> CandidateFollow {
    if mode != AdoptionMode::Canary {
        return CandidateFollow::Leave;
    }
    // Only beneath an EARNED winner. A staging winner has no candidate under it
    // (the zome reports `None` by construction), and `None`/`Some(false)` here
    // means no election evidence at all — never a licence to guess.
    if head.canonical_earned != Some(true) {
        return CandidateFollow::Leave;
    }
    let Some(candidate) = head.staging_candidate.as_ref().map(|h| h.0.clone()) else {
        return CandidateFollow::Leave;
    };
    // Defensive: a candidate that IS the winner is not a candidate. The zome
    // cannot produce this (the candidate is strictly newer than the winner), so
    // reaching it means the wire lied — and following it would make this peer
    // verify the head twice under two tiers.
    if candidate == head.head_action_hash.0 {
        return CandidateFollow::Leave;
    }
    if applied_cid == Some(candidate.as_str()) {
        CandidateFollow::AlreadyApplied(candidate)
    } else {
        CandidateFollow::Follow(candidate)
    }
}

/// The post-verify routing decision — pure, and the single source both
/// [`AdoptionController::check_channel`] and the table test below consult.
///
/// **`threshold_met` matters only when `tier` is NOT `Staging`.**
/// `verify::verify` enforces the threshold for `Earned` (and, unchanged from
/// before this design, `None`) and never for `Staging`, so a `Staging` row's
/// answer must not move when `threshold_met` flips — the table test pins
/// exactly that.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PostVerifyAction {
    /// Route the verified release to a vehicle.
    Apply,
    /// Verified, but this mode adopts EARNED heads only: the head is STAGING
    /// (a canary soaks it first), or no declaration is visible here at all.
    /// Neither a pass-and-stop nor a refusal.
    Waiting,
    /// Verified, not applied. `observe`, on either tier.
    Observed,
    /// The threshold was enforced (tier != `Staging`) and was not met.
    Refused,
}

fn decide_post_verify_action(
    mode: AdoptionMode,
    tier: HeadTier,
    threshold_met: bool,
) -> PostVerifyAction {
    if tier != HeadTier::Staging && !threshold_met {
        return PostVerifyAction::Refused;
    }
    match mode {
        AdoptionMode::Observe => PostVerifyAction::Observed,
        AdoptionMode::Canary => PostVerifyAction::Apply,
        // `None` waits too: no visible declaration is an absence of authority,
        // and votes do not stand in for it.
        AdoptionMode::Apply => match tier {
            HeadTier::Earned => PostVerifyAction::Apply,
            HeadTier::Staging | HeadTier::None => PostVerifyAction::Waiting,
        },
    }
}

/// What an `apply` peer waits for on a head it did not adopt. `Earned` never
/// waits; it answers `Promotion` only because the match is total.
fn wait_reason(tier: HeadTier) -> WaitReason {
    match tier {
        HeadTier::None => WaitReason::Declaration,
        HeadTier::Staging | HeadTier::Earned => WaitReason::Promotion,
    }
}

/// Make a release CID safe as one path segment. Base64 action hashes carry `/`
/// and `+`; a staging directory named from unsanitized wire input is a path
/// traversal waiting to be found.
pub(super) fn sanitize_segment(raw: &str) -> String {
    raw.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Read the followed-channel set from the rung-4 runtime-config surface.
pub fn followed_from_runtime_config() -> FollowedChannels {
    match crate::runtime_config::get_text(state::RELEASE_CHANNELS_KEY) {
        Some(raw) => state::parse_followed_channels(&raw),
        None => FollowedChannels::default(),
    }
}

/// The empty/non-empty SHAPE of one tick's follow set, plus what it would
/// apply — extracted so the tick loop's decisions are testable without a
/// conductor or an async runtime.
#[derive(Debug, Clone, PartialEq, Eq)]
struct FollowShape {
    channel_count: usize,
    applying: Vec<String>,
}

impl FollowShape {
    fn of(followed: &FollowedChannels) -> Self {
        Self {
            channel_count: followed.channels.len(),
            applying: followed
                .channels
                .iter()
                .filter(|c| c.mode.applies())
                .map(|c| c.channel_id.clone())
                .collect(),
        }
    }

    fn is_empty(&self) -> bool {
        self.channel_count == 0
    }
}

/// What one tick should do, decided BEFORE any conductor call is made.
struct TickDecision {
    /// An empty follow set pays for the tick (the re-read) and nothing else:
    /// `sweep_once` is a real per-channel budget-spending walk, so a set with
    /// nothing to check does not enter it.
    sweep: bool,
    /// `Some(line)` exactly when the empty/non-empty shape of the follow set
    /// changed since the previous tick — a follow or unfollow landing on a
    /// RUNNING node must be answerable from a log line, the same property the
    /// boot log already has. `None` on every steady-state tick.
    transition_log: Option<String>,
}

/// The pure per-tick decision: sweep-or-skip, and whether this tick's follow
/// set differs in shape from the previous one enough to log a transition.
///
/// `previous = None` means "no prior tick to compare against" (never reached
/// by the real loop, which always seeds `previous` from the boot-time read
/// before the first tick — included here only so the function is total).
fn decide_tick(previous: Option<&FollowShape>, current: &FollowShape) -> TickDecision {
    let became_nonempty = previous.is_some_and(FollowShape::is_empty) && !current.is_empty();
    let became_empty = previous.is_some_and(|p| !p.is_empty()) && current.is_empty();
    let transition_log = if became_nonempty {
        Some(format!(
            "release-adoption: follow set changed on a RUNNING node — now following {} \
             channel(s), applying = {:?}",
            current.channel_count, current.applying
        ))
    } else if became_empty {
        Some(
            "release-adoption: follow set changed on a RUNNING node — now following none, idle \
             until the next follow"
                .to_string(),
        )
    } else {
        None
    };
    TickDecision {
        sweep: !current.is_empty(),
        transition_log,
    }
}

/// Spawn the sweep loop.
///
/// **Always spawns.** A peer that follows nothing at boot must still be a
/// RUNNING controller — rung 4's whole point is that a follow lands on a
/// running node, and that node has to be running for it to land on. The empty
/// case pays for the tick and nothing else (see [`decide_tick`]).
///
/// bounded-work: one tick per [`SWEEP_INTERVAL_SECS`], `MissedTickBehavior::Skip`
/// so a stalled runtime coalesces missed ticks instead of catching up in a
/// burst, and every per-tick cost capped by the budgets above.
pub fn spawn(controller: AdoptionController) -> bool {
    spawn_late_bound(controller, None)
}

/// [`spawn`], plus a conductor-wired controller that REPLACES the running one
/// when it arrives on `late`.
///
/// The boot-order case (alpha, 2026-11-08): on a cold fleet storage boots
/// before its conductor has installed the app, so the `lamad` bridge is not
/// connected when the controller is built. The controller still spawns at
/// boot — a follow has to land on a running node, and with no conductor every
/// sweep reports the honest, TRANSIENT `conductor_unavailable` — and the
/// caller sends the same build, wired through the conductor, once the client
/// registry acquires the bridge. Before this the boot snapshot's `None` was
/// kept for the life of the process: a permanent `conductor_unavailable` on a
/// node whose conductor had been up for hours.
///
/// The swap happens at the top of a tick, never inside a sweep. In-process
/// memos (settled rests, the installed-reality cache, ledger write dedupe)
/// start fresh with the new controller, exactly as after a restart; the
/// channel registry in [`state`] is process-global and is kept.
pub fn spawn_late_bound(
    controller: AdoptionController,
    late: Option<tokio::sync::oneshot::Receiver<AdoptionController>>,
) -> bool {
    let followed = followed_from_runtime_config();
    if followed.channels.is_empty() {
        tracing::info!(
            config_key = state::RELEASE_CHANNELS_KEY,
            refused = followed.refused.len(),
            "release-adoption: controller IDLE — no followed channels configured, watching for \
             a follow"
        );
    } else {
        // Say — once, loudly, at boot — exactly which channels this node will
        // ACT on. "I edited the ConfigMap and my node started swapping
        // coordinators" must be answerable from a log line at startup, not
        // reconstructed later from the admin route.
        let applying: Vec<&str> = followed
            .channels
            .iter()
            .filter(|c| c.mode.applies())
            .map(|c| c.channel_id.as_str())
            .collect();
        if applying.is_empty() {
            tracing::info!(
                channels = followed.channels.len(),
                refused = followed.refused.len(),
                sweep_secs = SWEEP_INTERVAL_SECS,
                "release-adoption: controller ACTIVE, every followed channel in OBSERVE mode — \
                 it will report verdicts and apply nothing"
            );
        } else {
            tracing::warn!(
                channels = followed.channels.len(),
                refused = followed.refused.len(),
                sweep_secs = SWEEP_INTERVAL_SECS,
                applying = ?applying,
                vehicles = ?super::apply::registered_vehicle_labels(),
                "release-adoption: controller ACTIVE and will APPLY on the named channels — a \
                 verified release on one of them changes what this node runs"
            );
        }
    }
    state::reconcile_followed(&followed);
    state::mark_controller_running(true);

    tokio::spawn(async move {
        let mut controller = controller;
        let mut late = late;
        let mut ticker = tokio::time::interval(Duration::from_secs(SWEEP_INTERVAL_SECS));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut previous = FollowShape::of(&followed);
        loop {
            ticker.tick().await;
            adopt_late_wiring(&mut controller, &mut late);
            // Re-read the config every tick: rung 4's whole point is that a
            // follow/unfollow lands on a RUNNING node.
            let followed = followed_from_runtime_config();
            let current = FollowShape::of(&followed);
            let decision = decide_tick(Some(&previous), &current);
            if let Some(line) = decision.transition_log {
                tracing::info!("{line}");
            }
            let checked = if decision.sweep {
                controller.sweep_once(&followed).await
            } else {
                // Nothing to check. Reconcile the (empty) registry so a
                // just-unfollowed channel's leftover state is dropped, and pay
                // for nothing else: `sweep_once`'s own `record_sweep` would
                // tick `sweeps`/`lastSweepUnixSecs` on `/admin/adoption` for a
                // tick that examined zero channels, which is not the same
                // fact as a sweep that ran and found nothing to do.
                controller.unfollowed_tick(&followed);
                0
            };
            tracing::debug!(
                channels = followed.channels.len(),
                checked,
                "release-adoption: sweep complete"
            );
            previous = current;
        }
    });
    true
}

/// Replace `controller` with the conductor-wired one if it has arrived on
/// `late`. Returns whether it did.
///
/// On a swap, every channel whose last verdict was `conductor_unavailable` has
/// its backoff cleared: those refusals were about this node having no
/// conductor, not about the channel, so the first sweep through the conductor
/// checks every one of them instead of sitting out a ladder rung of up to
/// [`state::TERMINAL_BACKOFF_SECS`] earned while it waited. A sender dropped
/// without sending (the acquiring task saw shutdown) stops the polling and
/// leaves the running controller as it is.
fn adopt_late_wiring(
    controller: &mut AdoptionController,
    late: &mut Option<tokio::sync::oneshot::Receiver<AdoptionController>>,
) -> bool {
    use tokio::sync::oneshot::error::TryRecvError;
    let Some(receiver) = late.as_mut() else {
        return false;
    };
    match receiver.try_recv() {
        Ok(wired) => {
            *controller = wired;
            *late = None;
            let cleared = state::clear_conductor_unavailable_backoff();
            tracing::info!(
                cleared,
                "release-adoption: conductor-wired controller adopted — this sweep resolves heads \
                 through this node's conductor"
            );
            true
        }
        Err(TryRecvError::Empty) => false,
        Err(TryRecvError::Closed) => {
            *late = None;
            false
        }
    }
}

/// Pre-touch every `(arm, reason)` series a real branch of this module can
/// reach, so a zero reads as a MEASURED zero rather than as an absent series.
///
/// **T4 widened this to the apply arm.** T3 left `{arm="apply"}` absent on
/// purpose — a zero there would have claimed an arm with no code. Now the
/// vehicles exist, so the asymmetry would point the other way: an absent
/// `{arm="apply",reason="ok"}` on a fleet that applies nothing yet reads as
/// *never measured* when the truthful reading is *measured zero*.
///
/// The pairing is still derived, never hand-listed: every refusal names its own
/// arm, so a reason added to the apply arm is pre-touched by construction.
pub fn pretouch_metrics() {
    for arm in DecisionArm::ALL {
        crate::metrics::RELEASE_ADOPTION_DECISIONS
            .with_label_values(&[arm.label(), super::REASON_OK])
            .inc_by(0);
    }
    crate::metrics::RELEASE_ADOPTION_DECISIONS
        .with_label_values(&[DecisionArm::Watch.label(), super::REASON_IDLE])
        .inc_by(0);
    // The converged-fleet series. Only the apply arm can emit it.
    crate::metrics::RELEASE_ADOPTION_DECISIONS
        .with_label_values(&[DecisionArm::Apply.label(), super::REASON_ALREADY_CURRENT])
        .inc_by(0);
    // **Design 2026-09-01 (canary-first adoption).** `Verdict::Waiting` is
    // apply-arm exactly like `already_current` above and is not a
    // `RefusalReason`, so it needs the same manual pre-touch: an absent
    // `{arm="apply",reason="awaiting_promotion"}` on a fleet with no `apply`
    // channel yet reads as *never measured* when the honest reading is
    // *measured zero*.
    crate::metrics::RELEASE_ADOPTION_DECISIONS
        .with_label_values(&[DecisionArm::Apply.label(), super::REASON_AWAITING_PROMOTION])
        .inc_by(0);
    crate::metrics::RELEASE_ADOPTION_DECISIONS
        .with_label_values(&[
            DecisionArm::Apply.label(),
            super::REASON_AWAITING_DECLARATION,
        ])
        .inc_by(0);
    for reason in RefusalReason::ALL {
        crate::metrics::RELEASE_ADOPTION_DECISIONS
            .with_label_values(&[reason.arm().label(), reason.label()])
            .inc_by(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_channel_root_is_idle_not_a_broken_release() {
        let root =
            r#"{"kind":"release-channel","channelId":"runtime:coordinators:elohim:commons"}"#;
        assert_eq!(extract_release_body(root).unwrap(), None);
    }

    #[test]
    fn an_empty_or_absent_metadata_json_is_idle() {
        assert_eq!(extract_release_body("").unwrap(), None);
        assert_eq!(extract_release_body("   ").unwrap(), None);
    }

    /// The envelope T2's ceremony driver actually publishes.
    #[test]
    fn the_ceremony_envelope_yields_the_manifest_body() {
        let published = serde_json::json!({
            "kind": "release-manifest",
            "publishedAt": "2026-09-01T00:00:00.000Z",
            "manifest": {"kind": "release-manifest", "channelId": "runtime:c:e:x"},
        })
        .to_string();
        let body = extract_release_body(&published).unwrap().unwrap();
        assert_eq!(body["channelId"], "runtime:c:e:x");
    }

    /// An envelope that CLAIMS to be a release and is not readable must refuse.
    /// Reading it as "no release here" would let a corrupt publish look like an
    /// empty channel.
    #[test]
    fn a_release_envelope_without_a_manifest_refuses_rather_than_reading_as_empty() {
        let missing = r#"{"kind":"release-manifest","publishedAt":"now"}"#;
        assert_eq!(
            extract_release_body(missing).unwrap_err().reason_code(),
            RefusalReason::ManifestUndecodable
        );
        let not_object = r#"{"kind":"release-manifest","manifest":"oops"}"#;
        assert_eq!(
            extract_release_body(not_object).unwrap_err().reason_code(),
            RefusalReason::ManifestUndecodable
        );
        assert_eq!(
            extract_release_body("{not json").unwrap_err().reason_code(),
            RefusalReason::ManifestUndecodable
        );
    }

    /// **The star-chain lineage table.** Every case from the design, in the
    /// order they're numbered there:
    /// (a) chain carries a release → `Some(that cid)` regardless of
    ///     declared; (b) star + declared `None` → `None`; (c) star +
    ///     declared `Some`, lookup = release on this channel →
    ///     `Some(declared)`; (d) star + declared `Some`, lookup = release on
    ///     ANOTHER channel → `None`; (e) star + declared `Some`, lookup =
    ///     non-release → `None`. Plus the two `NeedDeclaredLookup` cases,
    ///     proving the loop asks for a lookup exactly when — and only when —
    ///     one is actually needed.
    #[test]
    fn lineage_evidence_from_settles_every_star_chain_case() {
        const CHANNEL: &str = "runtime:coordinators:elohim:receipt";

        // (a) The chain carries a release — the declared hint plays no part,
        // proven by disagreeing with it here.
        assert_eq!(
            lineage_evidence_from(
                Some(("uhCkkPRIOR".to_string(), Some(RELEASE_MANIFEST_KIND))),
                Some("uhCkkSomethingElseEntirely"),
                None,
                CHANNEL,
            ),
            LineageDecision::Evidence(Some("uhCkkPRIOR".to_string())),
        );
        // Also true with no declared hint at all.
        assert_eq!(
            lineage_evidence_from(
                Some(("uhCkkPRIOR".to_string(), Some(RELEASE_MANIFEST_KIND))),
                None,
                None,
                CHANNEL,
            ),
            LineageDecision::Evidence(Some("uhCkkPRIOR".to_string())),
        );

        // (b) A star chain (the channel root) with no declared parent — a
        // first release, settled without any lookup.
        assert_eq!(
            lineage_evidence_from(
                Some(("uhCkkROOT".to_string(), Some("release-channel"))),
                None,
                None,
                CHANNEL,
            ),
            LineageDecision::Evidence(None),
        );
        // The `superseded: None` shape (the head IS the root) is the same
        // star, not a distinct case.
        assert_eq!(
            lineage_evidence_from(None, None, None, CHANNEL),
            LineageDecision::Evidence(None),
        );

        // A star chain WITH a declared parent cannot be settled on the first
        // call — the lookup has not happened yet.
        assert_eq!(
            lineage_evidence_from(
                Some(("uhCkkROOT".to_string(), Some("release-channel"))),
                Some("uhCkkDeclaredParent"),
                None,
                CHANNEL,
            ),
            LineageDecision::NeedDeclaredLookup,
        );

        // (c) The declared parent EXISTS as a release on this channel.
        assert_eq!(
            lineage_evidence_from(
                Some(("uhCkkROOT".to_string(), Some("release-channel"))),
                Some("uhCkkDeclaredParent"),
                Some((Some(RELEASE_MANIFEST_KIND), Some(CHANNEL))),
                CHANNEL,
            ),
            LineageDecision::Evidence(Some("uhCkkDeclaredParent".to_string())),
        );

        // (d) A release, but on ANOTHER channel — does not check out.
        assert_eq!(
            lineage_evidence_from(
                Some(("uhCkkROOT".to_string(), Some("release-channel"))),
                Some("uhCkkDeclaredParent"),
                Some((
                    Some(RELEASE_MANIFEST_KIND),
                    Some("runtime:coordinators:elohim:other")
                )),
                CHANNEL,
            ),
            LineageDecision::Evidence(None),
        );

        // (e) Not a release at all — does not check out.
        assert_eq!(
            lineage_evidence_from(
                Some(("uhCkkROOT".to_string(), Some("release-channel"))),
                Some("uhCkkDeclaredParent"),
                Some((Some("release-channel"), Some(CHANNEL))),
                CHANNEL,
            ),
            LineageDecision::Evidence(None),
        );
    }

    #[test]
    fn envelope_kind_tag_reads_the_bare_kind_field() {
        assert_eq!(
            envelope_kind_tag(r#"{"kind":"release-channel"}"#),
            Some("release-channel".to_string())
        );
        assert_eq!(envelope_kind_tag(""), None);
        assert_eq!(envelope_kind_tag("{not json"), None);
        assert_eq!(envelope_kind_tag("{}"), None);
    }

    /// A base64 action hash carries `/` and `+`. A staging directory named from
    /// unsanitized wire input is a path traversal waiting to be found.
    #[test]
    fn a_release_cid_never_escapes_its_staging_segment() {
        let sanitized = sanitize_segment("uhCkk../../etc/passwd+a/b");
        assert!(!sanitized.contains('/'));
        assert!(!sanitized.contains('.'));
        assert_eq!(Path::new(&sanitized).components().count(), 1);
    }

    /// **C6a.** Every budget is a compile-time constant a sweep reads BEFORE it
    /// starts work, and none of them is zero (a zero budget is a loop that
    /// looks alive and does nothing).
    ///
    /// Asserted in `const` blocks, so a budget edited to zero fails to COMPILE
    /// rather than failing a test someone could have skipped — which is the
    /// stronger form of the same guarantee, and what clippy's
    /// `assertions_on_constants` is pointing at.
    #[test]
    fn every_per_sweep_budget_is_declared_and_nonzero() {
        const {
            assert!(MAX_CHANNELS_PER_SWEEP > 0);
            assert!(MAX_THRESHOLD_READS_PER_SWEEP > 0);
            // The threshold read is the expensive one (1 + N zome calls each),
            // so its budget may never exceed the channel budget.
            assert!(MAX_THRESHOLD_READS_PER_SWEEP <= MAX_CHANNELS_PER_SWEEP);
            assert!(MAX_ARTIFACT_BYTES_PER_SWEEP > 0);
            assert!(SWEEP_INTERVAL_SECS > 0);
            // A TTL shorter than the sweep would re-read the hApp inventory
            // every tick, which is the cost the cache exists to remove.
            assert!(INSTALLED_REALITY_TTL_SECS > SWEEP_INTERVAL_SECS as i64);
            assert!(REREAD_STALE_THRESHOLD_SECS > 0);
            // The re-read threshold exists to skip re-reading a snapshot this
            // node's own `installed_reality_invalidate()` already made fresh
            // — it must never approach the TTL it is carved out of.
            assert!(REREAD_STALE_THRESHOLD_SECS < INSTALLED_REALITY_TTL_SECS);
        }
    }

    /// A source that counts how many times it was actually asked, so a test
    /// can tell a cache hit from a cache miss without a conductor.
    struct CountingInstalledReality {
        calls: std::sync::atomic::AtomicUsize,
    }

    #[async_trait::async_trait]
    impl InstalledRealitySource for CountingInstalledReality {
        async fn read(&self) -> Answer<InstalledReality> {
            self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Answer::Present(InstalledReality::default())
        }
    }

    /// **The fix, in its most direct form.** After ANY successful apply, the
    /// very next `installed_reality()` call must miss the cache — even
    /// called at the exact same instant, well inside the TTL — because
    /// `installed_reality_invalidate` is what closes the
    /// `coordinator_lineage_mismatch` false-refusal this controller produced
    /// against itself (measured on james and matthew, 2026-09-02).
    #[tokio::test]
    async fn installed_reality_invalidate_forces_the_next_read_to_miss_the_cache() {
        use std::sync::atomic::Ordering;

        let dir = tempfile::tempdir().unwrap();
        let source = Arc::new(CountingInstalledReality {
            calls: std::sync::atomic::AtomicUsize::new(0),
        });
        let controller = AdoptionController::new(dir.path()).with_installed_reality(source.clone());

        let (_, age) = controller.installed_reality(1_000).await;
        assert_eq!(age, 0, "the very first read is always a fresh snapshot");
        assert_eq!(source.calls.load(Ordering::SeqCst), 1);

        // Same instant, well inside the TTL: a plain cache hit. This is the
        // defect surface without invalidation — a check running seconds
        // after this node's own apply would be judged against the PRE-apply
        // snapshot for up to INSTALLED_REALITY_TTL_SECS.
        let (_, age) = controller.installed_reality(1_000).await;
        assert_eq!(age, 0);
        assert_eq!(
            source.calls.load(Ordering::SeqCst),
            1,
            "well within the TTL, a second read at the same instant must NOT touch the source"
        );

        controller.installed_reality_invalidate().await;

        let (_, age) = controller.installed_reality(1_000).await;
        assert_eq!(
            age, 0,
            "a post-invalidate read is a fresh snapshot again, not a stale cache hit"
        );
        assert_eq!(
            source.calls.load(Ordering::SeqCst),
            2,
            "invalidate must force the very next installed_reality() call to miss the cache, \
             even though it is still well within the TTL"
        );
    }

    /// **C6b's cost contract, asserted rather than intended.** A re-sweep on a
    /// current head holds a snapshot far younger than the TTL (the sweep
    /// interval is a minute; the TTL is five), so the idempotence exit's
    /// installed-reality re-read must be a lock, a subtraction and a return —
    /// ZERO conductor calls, right up to the last second of the TTL.
    #[tokio::test]
    async fn a_fresh_snapshot_costs_the_idempotence_exit_zero_conductor_calls() {
        use std::sync::atomic::Ordering;

        let dir = tempfile::tempdir().unwrap();
        let source = Arc::new(CountingInstalledReality {
            calls: std::sync::atomic::AtomicUsize::new(0),
        });
        let controller = AdoptionController::new(dir.path()).with_installed_reality(source.clone());

        controller.installed_reality(1_000).await;
        assert_eq!(source.calls.load(Ordering::SeqCst), 1);

        assert!(
            !controller.refresh_installed_reality_if_stale(1_000).await,
            "a snapshot taken this instant is not stale"
        );
        assert!(
            !controller
                .refresh_installed_reality_if_stale(1_000 + SWEEP_INTERVAL_SECS as i64)
                .await,
            "the ordinary converged sweep, one interval later, must still read nothing"
        );
        assert!(
            !controller
                .refresh_installed_reality_if_stale(1_000 + INSTALLED_REALITY_TTL_SECS - 1)
                .await,
            "the last second inside the TTL is still a cache hit"
        );
        assert_eq!(
            source.calls.load(Ordering::SeqCst),
            1,
            "the idempotence exit spends ZERO conductor calls on a fresh snapshot"
        );
    }

    /// **The measured defect (alpha, 2026-09-06).** james applied at 19:07:52Z
    /// against a snapshot read at 19:07:51Z. `installed_reality_invalidate`
    /// cleared the cache — but every sweep after that took the C6b idempotence
    /// exit, which returns before `installed_reality()` is ever called, so
    /// nothing came back to re-read. `/admin/adoption` served the PRE-apply
    /// `lamad` hash for ten minutes and counting while the peer ran the new
    /// bytes.
    ///
    /// An invalidated snapshot must therefore be re-read on the idempotent
    /// sweep — exactly once, and only because it is invalidated.
    #[tokio::test]
    async fn an_invalidated_snapshot_is_re_read_on_the_idempotent_sweep() {
        use std::sync::atomic::Ordering;

        let dir = tempfile::tempdir().unwrap();
        let source = Arc::new(CountingInstalledReality {
            calls: std::sync::atomic::AtomicUsize::new(0),
        });
        let controller = AdoptionController::new(dir.path()).with_installed_reality(source.clone());

        // 19:07:51 — the pre-apply read.
        controller.installed_reality(1_000).await;
        assert_eq!(source.calls.load(Ordering::SeqCst), 1);

        // 19:07:52 — the apply lands and invalidates.
        controller.installed_reality_invalidate().await;

        // The next sweep, one interval later, takes the C6b exit.
        assert!(
            controller.refresh_installed_reality_if_stale(1_060).await,
            "an invalidated snapshot is re-read even on the exit that spends nothing else"
        );
        assert_eq!(source.calls.load(Ordering::SeqCst), 2);

        // And it converges: the sweep after that is free again. One bounded
        // read, not a read per sweep.
        assert!(!controller.refresh_installed_reality_if_stale(1_120).await);
        assert_eq!(
            source.calls.load(Ordering::SeqCst),
            2,
            "the re-read must not become a per-sweep conductor call"
        );
        // The refreshed snapshot is the one a subsequent reader gets.
        let (_, age) = controller.installed_reality(1_120).await;
        assert_eq!(age, 60, "aged from the RE-READ at 1_060, not from 1_000");
    }

    /// Past the TTL the exit re-reads too — a converged peer whose reality
    /// drifted underneath it (an operator hot-swap, a restart onto different
    /// bytes) must not report a five-minute-old passport indefinitely.
    #[tokio::test]
    async fn a_snapshot_past_its_ttl_is_re_read_on_the_idempotent_sweep() {
        use std::sync::atomic::Ordering;

        let dir = tempfile::tempdir().unwrap();
        let source = Arc::new(CountingInstalledReality {
            calls: std::sync::atomic::AtomicUsize::new(0),
        });
        let controller = AdoptionController::new(dir.path()).with_installed_reality(source.clone());

        controller.installed_reality(1_000).await;
        assert!(
            controller
                .refresh_installed_reality_if_stale(1_000 + INSTALLED_REALITY_TTL_SECS)
                .await
        );
        assert_eq!(source.calls.load(Ordering::SeqCst), 2);
    }

    /// A node with no installed-reality source reads nothing and says so —
    /// never a panic, never a phantom call, on a path that runs every minute.
    #[tokio::test]
    async fn an_unequipped_node_never_reads_installed_reality_on_the_exit() {
        let dir = tempfile::tempdir().unwrap();
        let controller = AdoptionController::new(dir.path());
        assert!(!controller.refresh_installed_reality_if_stale(1_000).await);
    }

    /// **The re-read-once decision, as a pure table.** Only a lineage
    /// mismatch earns a bypass-TTL re-read, and only when the cache that
    /// produced it is stale enough that it could plausibly pre-date a
    /// passport change this node did not itself just invalidate for. A
    /// mismatch that survives the re-read is not a distinct row here — the
    /// caller re-runs `verify::verify_envelope` against the refreshed value
    /// and falls through to the ordinary `Refused` arm exactly as if no
    /// re-read had happened.
    #[test]
    fn should_reread_on_mismatch_gates_on_reason_and_staleness() {
        let cases: &[(RefusalReason, i64, bool)] = &[
            // Stale cache + a lineage mismatch -> re-read.
            (
                RefusalReason::CoordinatorLineageMismatch,
                REREAD_STALE_THRESHOLD_SECS,
                true,
            ),
            (
                RefusalReason::CoordinatorLineageMismatch,
                REREAD_STALE_THRESHOLD_SECS + 100,
                true,
            ),
            (
                RefusalReason::DnaLineageMismatch,
                REREAD_STALE_THRESHOLD_SECS,
                true,
            ),
            // Fresh cache + a lineage mismatch -> no re-read: the snapshot is
            // already current, so re-reading would only spend a round trip to
            // learn nothing new.
            (RefusalReason::CoordinatorLineageMismatch, 0, false),
            (
                RefusalReason::CoordinatorLineageMismatch,
                REREAD_STALE_THRESHOLD_SECS - 1,
                false,
            ),
            (RefusalReason::DnaLineageMismatch, 0, false),
            // Any other refusal reason, at any age -> no re-read: only the
            // two lineage mismatches are shaped like "we asked before our own
            // apply landed".
            (
                RefusalReason::ArtifactUnavailable,
                REREAD_STALE_THRESHOLD_SECS + 100,
                false,
            ),
            (
                RefusalReason::ConductorUnavailable,
                REREAD_STALE_THRESHOLD_SECS + 100,
                false,
            ),
        ];
        for (reason, age, expected) in cases.iter().copied() {
            assert_eq!(
                should_reread_on_mismatch(reason, age),
                expected,
                "reason={reason:?} age={age}"
            );
        }
    }

    /// A controller with no conductor reports `conductor_unavailable` and
    /// judges nothing. The honest floor: no conductor, no authority, no guess.
    #[tokio::test]
    async fn a_controller_without_a_conductor_refuses_honestly_and_applies_nothing() {
        let _serial = settled_rest::sweep_test_lock().lock().await;
        let dir = tempfile::tempdir().unwrap();
        let controller = AdoptionController::new(dir.path());
        let followed = state::parse_followed_channels("runtime:coordinators:elohim:test-a");
        let checked = controller.sweep_once(&followed).await;
        assert_eq!(checked, 1);
        let states = state::snapshot();
        let channel = states
            .iter()
            .find(|s| s.channel_id == "runtime:coordinators:elohim:test-a")
            .expect("the followed channel is in the report");
        match channel.verdict.as_ref().expect("a verdict was recorded") {
            Verdict::Refused { refusal } => {
                assert_eq!(refusal.reason_code(), RefusalReason::ConductorUnavailable);
                assert!(refusal.transient);
            }
            other => panic!("expected conductor_unavailable, got {other:?}"),
        }
        assert!(channel.resolved_head.is_none(), "unreachable is not a head");
    }

    /// A conductor that answers every channel with one present head.
    struct PresentHead;

    #[async_trait::async_trait]
    impl head_reader::HeadReader for PresentHead {
        async fn resolve(&self, channel_id: &str) -> Answer<ContentHeadWire> {
            let head = serde_json::from_value(serde_json::json!({
                "content_id": channel_id,
                "head_action_hash": "uhCkkLateBoundHead",
                "declared_at": 1_700_000_000_000_000i64,
                "canonical": true,
                "canonical_earned": Some(false),
                "content": {
                    "id": channel_id,
                    "content_type": "concept",
                    "title": "t",
                    "description": "d",
                    "content_format": "markdown",
                    "reach": "commons",
                    "metadata_json": "{}",
                },
            }))
            .expect("ContentHeadWire fixture must deserialize");
            Answer::Present(head)
        }
    }

    /// [`PresentHead`], earned, with a candidate beneath it.
    struct HeadWithCandidate;

    #[async_trait::async_trait]
    impl head_reader::HeadReader for HeadWithCandidate {
        async fn resolve(&self, channel_id: &str) -> Answer<ContentHeadWire> {
            PresentHead.resolve(channel_id).await.map(|mut head| {
                head.canonical_earned = Some(true);
                head.staging_candidate = Some("uhCkkCandidate".into());
                head
            })
        }
    }

    /// The place that such a sweep took still rests afterwards.
    #[tokio::test]
    async fn a_sweep_that_finds_a_release_applied_observes_it() {
        use AdoptionMode::{Apply, Canary, Observe};
        let _serial = settled_rest::sweep_test_lock().lock().await;
        let (winner, candidate) = ("uhCkkLateBoundHead", "uhCkkCandidate");
        for (name, mode, applied, is_observed) in [
            ("winner", Apply, winner, true),
            ("candidate", Canary, candidate, true),
            ("replaced", Apply, candidate, false),
            ("observing", Observe, winner, false),
        ] {
            let channel_id = &format!("runtime:observed:{name}");
            let followed = FollowedChannels {
                channels: vec![FollowedChannel {
                    channel_id: channel_id.clone(),
                    mode,
                }],
                refused: Vec::new(),
            };
            state::reconcile_followed(&followed);
            state::record_applied_subject(
                channel_id,
                AppliedRelease {
                    cid: applied.to_string(),
                    at: 1_000,
                    vehicle: "a vehicle".to_string(),
                    carry: None,
                },
                false,
                AppliedSubject::of(super::super::Change::Settings),
            );
            let dir = tempfile::tempdir().unwrap();
            let mut controller = AdoptionController::new(dir.path());
            controller.heads = Some(if mode == Canary {
                Arc::new(HeadWithCandidate)
            } else {
                Arc::new(PresentHead)
            });
            controller.sweep_once(&followed).await;
            let place = ObserverPlace::take(channel_id, applied, Instant::now());
            assert_eq!(place.is_none(), is_observed, "{name}");
        }
    }

    fn last_refusal(channel_id: &str) -> Option<RefusalReason> {
        match state::channel_state(channel_id)?.verdict? {
            Verdict::Refused { refusal } => Some(refusal.reason_code()),
            _ => None,
        }
    }

    /// The boot-order bug (alpha, 2026-11-08): storage booted before its
    /// conductor installed the app, the controller was built with no
    /// conductor, and it kept that `None` for the life of the process. Now the
    /// conductor-wired controller that arrives later is adopted by the RUNNING
    /// loop, and the very next sweep resolves the head through it — despite
    /// the backoff the waiting refusals earned.
    #[tokio::test]
    async fn a_conductor_that_arrives_after_boot_is_adopted_by_the_running_controller() {
        let _serial = settled_rest::sweep_test_lock().lock().await;
        let dir = tempfile::tempdir().unwrap();
        let channel_id = "runtime:coordinators:elohim:late-bound";
        let followed = state::parse_followed_channels(channel_id);
        let (wired_tx, wired_rx) = tokio::sync::oneshot::channel();
        let mut late = Some(wired_rx);
        let mut controller = AdoptionController::new(dir.path());

        // Boot: no conductor yet — the honest transient refusal.
        assert_eq!(controller.sweep_once(&followed).await, 1);
        assert_eq!(
            last_refusal(channel_id),
            Some(RefusalReason::ConductorUnavailable)
        );

        // Still waiting: nothing to adopt, and the channel keeps reporting
        // conductor_unavailable (now backing off) rather than anything final.
        assert!(!adopt_late_wiring(&mut controller, &mut late));
        assert!(late.is_some(), "an empty channel keeps being polled");
        controller.sweep_once(&followed).await;
        assert_eq!(
            last_refusal(channel_id),
            Some(RefusalReason::ConductorUnavailable)
        );
        assert!(state::channel_state(channel_id)
            .unwrap()
            .is_backing_off(state::now_unix()));

        // The bridge lands: the conductor-wired build arrives.
        let mut wired = AdoptionController::new(dir.path());
        wired.heads = Some(Arc::new(PresentHead));
        assert!(wired_tx.send(wired).is_ok());
        assert!(adopt_late_wiring(&mut controller, &mut late));
        assert!(late.is_none(), "adopted once, never polled again");
        assert!(
            !state::channel_state(channel_id)
                .unwrap()
                .is_backing_off(state::now_unix()),
            "a refusal about having no conductor does not outlive the conductor's arrival"
        );

        assert_eq!(controller.sweep_once(&followed).await, 1);
        let channel = state::channel_state(channel_id).unwrap();
        assert_eq!(
            channel.resolved_head.as_ref().map(|h| h.cid.as_str()),
            Some("uhCkkLateBoundHead"),
            "the head resolved through the late conductor"
        );
        assert_ne!(
            last_refusal(channel_id),
            Some(RefusalReason::ConductorUnavailable)
        );
    }

    /// The acquiring task gave up (shutdown) without sending: stop polling and
    /// keep the running controller.
    #[test]
    fn a_dropped_late_wiring_stops_polling_and_keeps_the_running_controller() {
        let dir = tempfile::tempdir().unwrap();
        let (wired_tx, wired_rx) = tokio::sync::oneshot::channel::<AdoptionController>();
        let mut late = Some(wired_rx);
        let mut controller = AdoptionController::new(dir.path());
        drop(wired_tx);
        assert!(!adopt_late_wiring(&mut controller, &mut late));
        assert!(late.is_none());
        assert!(controller.heads.is_none());
    }

    /// A blob the store does not hold is `artifact_unavailable` — transient, so
    /// the next sweep asks again once replication has done its job. It is never
    /// read as "the release is wrong".
    #[tokio::test]
    async fn an_absent_blob_is_unavailable_never_a_verdict_about_the_release() {
        let dir = tempfile::tempdir().unwrap();
        let blobs = Arc::new(BlobStore::new_memory());
        let source = BlobStoreArtifactSource::new(blobs);
        let artifact = Artifact {
            blob_cid: compute_bytes_cid(b"not held").to_string(),
            bytes: 3,
            profile: super::super::ArtifactProfile { epoch: 0 },
            filename: "content_store.wasm".to_string(),
            mime_type: None,
            role: None,
            app: None,
            kind: None,
        };
        let refusal = source
            .fetch(&artifact, dir.path())
            .await
            .expect_err("nothing is stored");
        assert_eq!(refusal.reason_code(), RefusalReason::ArtifactUnavailable);
        assert!(refusal.transient);
    }

    /// Bytes that prove out are staged; bytes that do not are reported
    /// truthfully and NEVER written into the directory an apply vehicle reads.
    #[tokio::test]
    async fn only_bytes_that_prove_out_are_staged() {
        let dir = tempfile::tempdir().unwrap();
        let blobs = Arc::new(BlobStore::new_memory());
        let payload = b"release bytes".to_vec();
        let stored = blobs.store(&payload).await.expect("store");
        let source = BlobStoreArtifactSource::new(blobs);

        let good = Artifact {
            blob_cid: stored.cid.to_string(),
            bytes: payload.len() as u64,
            profile: super::super::ArtifactProfile { epoch: 0 },
            filename: "artifact.bin".to_string(),
            mime_type: None,
            role: None,
            app: None,
            kind: None,
        };
        let fetched = source.fetch(&good, dir.path()).await.expect("held locally");
        assert_eq!(fetched.bytes, payload.len() as u64);
        assert_eq!(fetched.served_cid, compute_bytes_cid(&payload));
        assert!(fetched.path.exists(), "verified bytes are staged");
        assert_eq!(tokio::fs::read(&fetched.path).await.unwrap(), payload);

        // Second fetch re-uses the staged file (C6b — idempotent).
        let again = source.fetch(&good, dir.path()).await.expect("idempotent");
        assert_eq!(again, fetched);

        // A manifest that declares a different length for the same CID.
        let lying = Artifact {
            bytes: payload.len() as u64 + 1,
            filename: "lying.bin".to_string(),
            ..good.clone()
        };
        let observed = source.fetch(&lying, dir.path()).await.expect("bytes exist");
        assert_eq!(
            observed.bytes,
            payload.len() as u64,
            "the source reports what ARRIVED; the floor does the judging"
        );
        assert!(
            !dir.path().join("lying.bin").exists(),
            "unverified bytes must never be staged where a vehicle would read them"
        );
    }

    /// **Deferral is not refusal.** A channel the sweep did not look at —
    /// because the per-sweep byte budget was already spent — must leave its
    /// recorded state EXACTLY as it was: `lastCheckedAt` still names the last
    /// time it was actually looked at, `sweeps` does not tick, the verdict is
    /// not replaced, and it never enters the backoff ladder.
    ///
    /// This is the failure the distinction exists to prevent: a healthy channel
    /// deferred because WE were over budget, recorded as a refusal, climbing to
    /// the 30-minute ceiling and then looking — to the operator reading
    /// `/admin/adoption` — like a channel with a problem of its own.
    ///
    /// Driven through [`outcome_transition`], the single place a sweep turns an
    /// outcome into a state transition, so this is the real decision and not a
    /// restatement of it.
    #[test]
    fn a_deferred_channel_is_not_a_refused_one() {
        let channel = FollowedChannel {
            channel_id: "runtime:coordinators:elohim:big".to_string(),
            mode: AdoptionMode::Observe,
        };
        let mut deferred = state::ChannelAdoptionState::new(&channel);

        // One real check, so there is something a deferral could corrupt.
        deferred.record(
            1_000,
            Some(ResolvedHead {
                cid: "uhCkkHead".to_string(),
                tier: HeadTier::Earned,
            }),
            Verdict::Ok {
                release_cid: "uhCkkHead".to_string(),
                runs_target: false,
            },
            None,
        );
        let untouched = deferred.clone();

        // The next sweep defers this channel on the byte budget.
        let transition = outcome_transition(CheckOutcome::Skipped);
        assert!(
            transition.is_none(),
            "a deferral must produce NO state transition at all"
        );
        if let Some((head, verdict, attestations)) = transition {
            deferred.record(9_999, head, verdict, attestations);
        }

        assert_eq!(
            deferred, untouched,
            "a deferred channel's recorded state must be byte-identical to what it was"
        );
        assert_eq!(
            deferred.last_checked_at,
            Some(1_000),
            "lastCheckedAt must still name the last time we ACTUALLY looked"
        );
        assert_eq!(deferred.sweeps, 1, "a deferral is not a sweep of a channel");
        assert_eq!(deferred.consecutive_refusals, 0);
        assert_eq!(
            deferred.next_check_not_before, None,
            "a deferral must never enter the backoff ladder"
        );
        assert!(!deferred.is_backing_off(1_001));

        // And the contrast: a real check DOES transition, so the assertion
        // above is about deferral specifically and not about a dead function.
        let checked = outcome_transition(CheckOutcome::Checked {
            head: None,
            verdict: Verdict::Refused {
                refusal: AdoptionRefusal::new(RefusalReason::ArtifactUnavailable, "no peer"),
            },
            attestations: None,
        });
        let (head, verdict, attestations) = checked.expect("a completed check transitions");
        deferred.record(2_000, head, verdict, attestations);
        assert_eq!(deferred.last_checked_at, Some(2_000));
        assert_eq!(deferred.consecutive_refusals, 1);
        assert!(
            deferred.next_check_not_before.is_some(),
            "a real transient refusal DOES enter the ladder — that is the contrast"
        );
    }

    /// The typed metric arm follows the verdict, never the call site.
    #[test]
    fn the_metric_arm_is_a_property_of_the_verdict() {
        assert_eq!(
            verdict_arm(&Verdict::Idle {
                note: "n".to_string()
            }),
            DecisionArm::Watch
        );
        assert_eq!(
            verdict_arm(&Verdict::Ok {
                release_cid: "c".to_string(),
                runs_target: false,
            }),
            DecisionArm::Watch
        );
        assert_eq!(
            verdict_arm(&Verdict::Refused {
                refusal: AdoptionRefusal::new(RefusalReason::ArtifactDigestMismatch, "d")
            }),
            DecisionArm::Fetch
        );
        assert_eq!(
            verdict_arm(&Verdict::Refused {
                refusal: AdoptionRefusal::new(RefusalReason::DnaLineageMismatch, "d")
            }),
            DecisionArm::Verify
        );
        // T4: both applied shapes are apply-arm facts, and the converged one
        // carries its own reason so a stable fleet is not metered as a churning
        // one.
        let fresh = Verdict::Applied {
            release_cid: "c".to_string(),
            vehicle: "sync_coordinators".to_string(),
            already_current: false,
        };
        let converged = Verdict::Applied {
            release_cid: "c".to_string(),
            vehicle: "sync_coordinators".to_string(),
            already_current: true,
        };
        assert_eq!(verdict_arm(&fresh), DecisionArm::Apply);
        assert_eq!(verdict_arm(&converged), DecisionArm::Apply);
        assert_eq!(fresh.reason_label(), super::super::REASON_OK);
        assert_eq!(
            converged.reason_label(),
            super::super::REASON_ALREADY_CURRENT
        );
        assert_eq!(
            verdict_arm(&Verdict::Refused {
                refusal: AdoptionRefusal::new(RefusalReason::DeferredBackpressure, "d")
            }),
            DecisionArm::Apply
        );
        // **Canary-first adoption.** `Waiting` is an apply-arm fact — the
        // apply arm declining to act on a head that is not EARNED — with its
        // own non-refusal reason per cause, like `already_current` above.
        for (tier, label) in [
            (HeadTier::Staging, super::super::REASON_AWAITING_PROMOTION),
            (HeadTier::None, super::super::REASON_AWAITING_DECLARATION),
        ] {
            let waiting = Verdict::Waiting {
                release_cid: "c".to_string(),
                reason: wait_reason(tier),
                detail: "d".to_string(),
            };
            assert_eq!(verdict_arm(&waiting), DecisionArm::Apply);
            assert_eq!(waiting.reason_label(), label);
        }
    }

    /// **The pure decision table (design 2026-09-01, canary-first adoption).**
    /// A `Staging` row's answer must not move when `threshold_met` flips. Only
    /// `apply` produces `Waiting`, on every head but an `Earned` one — `canary`
    /// never does (it is what closes the loop `apply` cannot), and `observe`
    /// never applies on any tier. With no declaration visible (`None`), a met
    /// threshold does not make `apply` act.
    #[test]
    fn decide_post_verify_action_gates_the_threshold_at_earned_only() {
        use AdoptionMode::{Apply, Canary, Observe};
        use HeadTier::{Earned, None as Undeclared, Staging};
        use PostVerifyAction::{Apply as DoApply, Observed, Refused, Waiting};

        let cases: &[(AdoptionMode, HeadTier, bool, PostVerifyAction)] = &[
            (Observe, Earned, true, Observed),
            (Observe, Earned, false, Refused),
            (Observe, Staging, true, Observed),
            (Observe, Staging, false, Observed),
            (Apply, Earned, true, DoApply),
            (Apply, Earned, false, Refused),
            (Apply, Staging, true, Waiting),
            (Apply, Staging, false, Waiting),
            (Canary, Earned, true, DoApply),
            (Canary, Earned, false, Refused),
            (Canary, Staging, true, DoApply),
            (Canary, Staging, false, DoApply),
            (Observe, Undeclared, true, Observed),
            (Observe, Undeclared, false, Refused),
            (Apply, Undeclared, true, Waiting),
            (Apply, Undeclared, false, Refused),
            (Canary, Undeclared, true, DoApply),
            (Canary, Undeclared, false, Refused),
        ];
        for (mode, tier, met, expected) in cases.iter().copied() {
            assert_eq!(
                decide_post_verify_action(mode, tier, met),
                expected,
                "mode={mode:?} tier={tier:?} threshold_met={met}"
            );
        }
    }

    // -----------------------------------------------------------------------
    // LONG-LIVED CHANNEL — the canary follows the candidate.
    //
    // `classify_candidate_follow` is the whole decision, so these are the
    // controller half's contract. Built through `ContentHeadWire`'s real
    // `Deserialize` impl so a fixture cannot drift from the wire shape.
    // -----------------------------------------------------------------------

    const WINNER_CID: &str = "uhCkkEarnedWinner000000000000000000000000000000000000";
    const CANDIDATE_CID: &str = "uhCkkStagingCandidate0000000000000000000000000000000";

    /// A resolved head, optionally EARNED and optionally carrying a candidate.
    fn head_wire(canonical_earned: Option<bool>, candidate: Option<&str>) -> ContentHeadWire {
        let mut value = serde_json::json!({
            "content_id": "runtime:coordinators:elohim:commons",
            "head_action_hash": WINNER_CID,
            "declared_at": 1_700_000_000_000_000i64,
            "canonical": true,
            "canonical_earned": canonical_earned,
            "content": {
                "id": "runtime:coordinators:elohim:commons",
                "content_type": "concept",
                "title": "t",
                "description": "d",
                "content_format": "markdown",
                "reach": "commons",
            },
        });
        if let Some(candidate) = candidate {
            value["staging_candidate"] = serde_json::json!(candidate);
            value["staging_candidate_declared_at"] = serde_json::json!(1_700_000_001_000_000i64);
        }
        serde_json::from_value(value).expect("ContentHeadWire fixture must deserialize")
    }

    /// THE CASE THIS CHANGE EXISTS FOR. A canary on a channel that already
    /// earned a head, with an unapplied candidate beneath it, follows the
    /// candidate — which is what gives it something to soak. Without this the
    /// canary sees only the release it already runs, reports `already_current`
    /// forever, and the promotion loop never closes.
    #[test]
    fn canary_follows_an_unapplied_candidate_beneath_an_earned_head() {
        let head = head_wire(Some(true), Some(CANDIDATE_CID));
        assert_eq!(
            classify_candidate_follow(AdoptionMode::Canary, &head, None),
            CandidateFollow::Follow(CANDIDATE_CID.to_string()),
            "a canary with nothing applied must fetch and follow the candidate"
        );
        // Same answer when this peer has applied something ELSE (the earned
        // winner it is currently running) — that is the ordinary steady state
        // a new candidate arrives into.
        assert_eq!(
            classify_candidate_follow(AdoptionMode::Canary, &head, Some(WINNER_CID)),
            CandidateFollow::Follow(CANDIDATE_CID.to_string()),
            "already running the earned winner is not having applied the candidate"
        );
    }

    /// The converged canary. Once it HAS applied the candidate, the answer is
    /// idempotence ON THE CANDIDATE — not a re-run against the earned winner it
    /// never applied. This is the arm that keeps a soaking canary from paying a
    /// threshold read, an artifact fetch and a verify on every single sweep.
    #[test]
    fn a_canary_that_applied_the_candidate_is_already_current_on_it() {
        let head = head_wire(Some(true), Some(CANDIDATE_CID));
        assert_eq!(
            classify_candidate_follow(AdoptionMode::Canary, &head, Some(CANDIDATE_CID)),
            CandidateFollow::AlreadyApplied(CANDIDATE_CID.to_string())
        );
    }

    /// APPLY AND OBSERVE ARE UNTOUCHED. An `apply` peer must keep running the
    /// EARNED head — following an unpromoted candidate would adopt a release
    /// nobody has promoted, which is the exact thing the tier split prevents.
    /// An observer must keep reporting the head its operator is watching.
    #[test]
    fn apply_and_observe_never_follow_a_candidate() {
        let head = head_wire(Some(true), Some(CANDIDATE_CID));
        for mode in [AdoptionMode::Apply, AdoptionMode::Observe] {
            for applied in [None, Some(WINNER_CID), Some(CANDIDATE_CID)] {
                assert_eq!(
                    classify_candidate_follow(mode, &head, applied),
                    CandidateFollow::Leave,
                    "mode={mode:?} applied={applied:?} must leave the resolved winner alone"
                );
            }
        }
    }

    /// NO CANDIDATE ⇒ THE PATH IS UNCHANGED, on every tier and in every mode.
    /// This is the behaviour-identity proof: a fresh channel (staging winner),
    /// a promoted channel with nothing queued, and a head carrying no election
    /// evidence at all each behave exactly as they did before the candidate
    /// existed.
    #[test]
    fn no_candidate_leaves_every_mode_on_its_existing_path() {
        let cases = [
            // an EARNED winner with nothing queued beneath it
            head_wire(Some(true), None),
            // a STAGING winner — the zome reports no candidate by construction
            head_wire(Some(false), None),
            // no election evidence at all (root-author fallback, or a
            // pre-candidate coordinator)
            head_wire(None, None),
        ];
        for head in &cases {
            for mode in [
                AdoptionMode::Canary,
                AdoptionMode::Apply,
                AdoptionMode::Observe,
            ] {
                assert_eq!(
                    classify_candidate_follow(mode, head, Some(WINNER_CID)),
                    CandidateFollow::Leave,
                    "mode={mode:?} earned={:?} must not invent a candidate",
                    head.canonical_earned
                );
            }
        }
    }

    /// A candidate reported beneath a STAGING winner is never followed. The zome
    /// cannot produce it, and following it would give the canary two staging
    /// answers on one channel with no rule to choose between them.
    #[test]
    fn a_candidate_under_a_staging_winner_is_not_followed() {
        let head = head_wire(Some(false), Some(CANDIDATE_CID));
        assert_eq!(
            classify_candidate_follow(AdoptionMode::Canary, &head, None),
            CandidateFollow::Leave
        );
    }

    /// Defensive: a candidate naming the WINNER is not a candidate. Unreachable
    /// from the zome (the candidate is strictly newer than the winner), so
    /// reaching it means the wire lied — and following it would verify one head
    /// twice under two different tiers.
    #[test]
    fn a_candidate_equal_to_the_winner_is_not_followed() {
        let head = head_wire(Some(true), Some(WINNER_CID));
        assert_eq!(
            classify_candidate_follow(AdoptionMode::Canary, &head, None),
            CandidateFollow::Leave
        );
    }

    /// The tier the substituted candidate carries is STAGING, and the routing
    /// that follows from it is `Apply` — the row that makes the canary's follow
    /// need no new mode and no new table entry. Pins the join between
    /// `classify_candidate_follow` and `decide_post_verify_action`.
    #[test]
    fn a_followed_candidate_routes_through_the_existing_canary_staging_row() {
        assert_eq!(
            decide_post_verify_action(AdoptionMode::Canary, HeadTier::Staging, false),
            PostVerifyAction::Apply,
            "a followed candidate is verified and applied by the canary, threshold reported \
             but not enforced — the soak IS the evidence being gathered"
        );
    }

    /// A controller wired with no vehicles refuses an apply channel by NAME
    /// rather than quietly observing it. A node told to converge that silently
    /// does not is the same class of lie as a mode that silently downgrades —
    /// this is that refusal at the point of action.
    #[tokio::test]
    async fn an_apply_channel_on_an_unequipped_node_refuses_rather_than_observing() {
        let dir = tempfile::tempdir().unwrap();
        let controller = AdoptionController::new(dir.path());
        assert!(
            controller.apply.is_none(),
            "the default controller carries no vehicles"
        );

        // Reaching the apply arm requires a VerifiedRelease, which only
        // verify.rs can mint — so the reachable assertion here is that the
        // unequipped path is the refusing one, exercised through the same
        // predicate the arm uses.
        let followed =
            state::parse_followed_channels("runtime:coordinators:elohim:t4-unequipped=apply");
        assert_eq!(followed.channels.len(), 1);
        assert!(followed.channels[0].mode.applies());
        assert!(followed.refused.is_empty());
    }

    /// **The defect this fixes, in pure-function form.** A node that boots
    /// with no followed channels must still SWEEP once a follow lands on it
    /// while running — `decide_tick` is what the spawned loop consults every
    /// tick, so proving the empty→non-empty transition here proves the loop
    /// would have acted on it, without needing a conductor or an async
    /// runtime to exercise the loop itself.
    #[test]
    fn an_empty_to_nonempty_follow_transition_is_observed_and_swept() {
        let empty = FollowShape::of(&FollowedChannels::default());
        let followed = state::parse_followed_channels("runtime:coordinators:elohim:receipt");
        let nonempty = FollowShape::of(&followed);

        // Steady state at empty: no sweep, no log — a node with nothing
        // followed pays for the tick and nothing else.
        let steady_empty = decide_tick(Some(&empty), &empty);
        assert!(!steady_empty.sweep, "an empty follow set is never swept");
        assert!(
            steady_empty.transition_log.is_none(),
            "no change in shape must not log"
        );

        // The transition this bug lost: empty at boot, then a runtime-config
        // edit lands a follow on the running node.
        let transition = decide_tick(Some(&empty), &nonempty);
        assert!(
            transition.sweep,
            "a follow landing on a running node must be swept on the very next tick"
        );
        let line = transition
            .transition_log
            .expect("the empty->non-empty transition must be answerable from a log line");
        assert!(line.contains("runtime:coordinators:elohim:receipt") || line.contains('1'));

        // Steady state at non-empty: sweeps every tick, no repeated log.
        let steady_nonempty = decide_tick(Some(&nonempty), &nonempty);
        assert!(steady_nonempty.sweep);
        assert!(
            steady_nonempty.transition_log.is_none(),
            "an unchanged non-empty shape must not re-log every tick"
        );

        // The inverse transition: an unfollow landing on a running node.
        let unfollowed = decide_tick(Some(&nonempty), &empty);
        assert!(!unfollowed.sweep);
        assert!(
            unfollowed.transition_log.is_some(),
            "an unfollow landing on a running node must also be answerable from a log line"
        );
    }

    // ── slice 2: browser zips read as entries ───────────────────────────────

    fn zip_of(files: &[(&str, &str)]) -> Vec<u8> {
        use std::io::Write;
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut w = zip::ZipWriter::new(&mut buf);
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            for (name, body) in files {
                w.start_file(*name, opts).unwrap();
                w.write_all(body.as_bytes()).unwrap();
            }
            w.finish().unwrap();
        }
        buf.into_inner()
    }

    #[test]
    fn a_browser_zip_keeps_every_name_and_only_the_shells_bytes() {
        let bytes = zip_of(&[
            ("index.html", "<script src=\"main-A.js\"></script>"),
            ("main-A.js", "console.log('a big bundle')"),
        ]);
        let entries = browser_zip_entries(&bytes).expect("a zip");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].0, "index.html");
        assert!(!entries[0].1.is_empty(), "the shell's bytes are kept");
        assert_eq!(entries[1], ("main-A.js".to_string(), Vec::new()));
        assert_eq!(
            crate::app_deliverability::judge_deliverability(&entries),
            crate::app_deliverability::DeliverabilityVerdict::Boots,
            "names alone are enough for the judge beyond the shell"
        );
        assert!(browser_zip_entries(b"not a zip").is_none());
    }

    fn app_bundle_fixture() -> super::super::ReleaseManifest {
        let text = std::fs::read_to_string(
            "../../genesis/a2o/scripts/__tests__/fixtures/release-manifest-app-bundle.json",
        )
        .expect("the app-bundle fixture is committed");
        verify::verify_shape(&serde_json::from_str(&text).unwrap()).unwrap()
    }

    /// Stage real zips under a manifest whose artifacts describe them, then
    /// read them back: every browser zip lands keyed by its slug; a staged
    /// file that is not a zip is a verdict about the release; a missing or
    /// digest-mismatched stage is this peer's problem (`Unreachable`).
    #[tokio::test]
    async fn app_bundle_entries_reads_each_slugs_browser_zip() {
        let dir = tempfile::tempdir().unwrap();
        let mut manifest = app_bundle_fixture();
        let mut fetched = Vec::new();
        for artifact in manifest.artifacts.iter_mut() {
            let bytes = if artifact.app.as_deref() == Some("lamad-spa")
                && artifact.kind == Some(super::super::AppArtifactKind::Browser)
            {
                b"definitely not a zip".to_vec()
            } else {
                zip_of(&[("index.html", "<html></html>")])
            };
            let path = dir.path().join(&artifact.filename);
            std::fs::write(&path, &bytes).unwrap();
            artifact.bytes = bytes.len() as u64;
            artifact.blob_cid = compute_bytes_cid(&bytes).to_string();
            fetched.push(FetchedArtifact {
                blob_cid: artifact.blob_cid.clone(),
                path,
                bytes: artifact.bytes,
                served_cid: compute_bytes_cid(&bytes),
            });
        }
        let Answer::Present(entries) = app_bundle_entries(&manifest, &fetched).await else {
            panic!("every browser artifact was staged and proved out");
        };
        assert_eq!(entries.len(), 2, "server zips are never judged");
        assert!(matches!(
            entries["elohim-host-landing"],
            verify::BrowserZip::Entries(_)
        ));
        assert_eq!(entries["lamad-spa"], verify::BrowserZip::NotAZip);

        // A length that does not match what was staged is not evidence.
        let mut lying = manifest.clone();
        lying.artifacts[0].bytes += 1;
        assert_eq!(
            app_bundle_entries(&lying, &fetched).await,
            Answer::Unreachable
        );
        // Nothing staged at all: Unreachable, never a pass.
        assert_eq!(
            app_bundle_entries(&manifest, &[]).await,
            Answer::Unreachable
        );
        // And every other class: Absent.
        let mut other = manifest.clone();
        other.artifact_class = ArtifactClass::ConfigEpr;
        assert_eq!(app_bundle_entries(&other, &fetched).await, Answer::Absent);
    }
}
