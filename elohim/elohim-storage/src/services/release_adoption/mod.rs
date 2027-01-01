//! Release adoption controller — observe **and apply**.
//!
//! Rung 5 of the upgrade-velocity debt snowball (backlog
//! `upgrade-propagation-p2p-design-arc`; design
//! `genesis/docs/superpowers/specs/2026-09-01-runtime-artifacts-elected-content-design.md`
//! §5/§6). The one genuinely new component of that spec, landed in its safe
//! half: this module **sees and judges** releases. It never applies one.
//!
//! # Why a controller, and why observe first
//!
//! "Bytes hash right" is transport; adoption is consent. The spec's P1 posture
//! is a k8s-shaped reconciliation loop — the DHT is the manifest, the peer's
//! own conductor is the only authority it obeys, and the controller eagerly
//! reconciles toward the head that authority elected. Every prior arm of this
//! snowball landed dry-run-first (`POST /admin/coordinators/sync?apply=false`
//! is always allowed because *reporting drift is diagnostics, not mutation*);
//! this one did the same thing at module granularity, landing observe-only.
//!
//! **T4 (`task-release-apply-vehicles`, 2026-09-01) landed the second half.**
//! [`apply`] now implements one [`ApplyVehicle`] per artifact class, and
//! `mode: apply` is a legal declaration in `RuntimeManifest.follows`. What did
//! NOT change is the direction of the safety argument: observe is still the
//! default; a vehicle is still handed a [`VerifiedRelease`] and nothing else;
//! and every vehicle routes to machinery that already existed and was already
//! proven (`happ_manager::sync_coordinators_report`, the rung-4 runtime-config
//! reload, the mesh exe-slot). Apply invents no mechanics — it routes.
//!
//! **The canary-first-adoption fix (2026-09-01) landed the same day.** The
//! attestation threshold gates PROMOTION — an EARNED head — never staging
//! adoption; `mode: apply` had been refusing every STAGING head on
//! `threshold_unmet`, which meant a canary in apply mode could never adopt
//! the very head its own soak was supposed to attest, a deadlock by
//! construction. `mode: canary` is now the third legal declaration: it
//! adopts a verified STAGING head (threshold read and reported, never
//! enforced — the soak IS the evidence) as well as an EARNED one (threshold
//! enforced, same as `apply`). `mode: apply` still adopts EARNED heads only;
//! a verified head that is STAGING, or that no visible declaration covers, is
//! [`state::Verdict::Waiting`] there, not a refusal.
//!
//! # The shape of one sweep
//!
//! ```text
//!   followed channels (the device manifest projection)
//!        │
//!   [watch]   resolve THIS node's conductor for the channel's canonical head
//!        │    (I1 — a peer hint may trigger a resolve, never supply the answer)
//!        │    no earned/staging head → idle, tier: none, NEVER a guess (C4)
//!        │
//!   [fetch]   the release manifest rides the winning version's `metadata_json`
//!        │    as {"kind":"release-manifest","manifest":{…}} (T2's ceremony
//!        │    driver); artifact bytes come by CID off the blob plane
//!        │
//!   [verify]  the floor (§6.3, floor-protected — never stage-priced):
//!        │      · manifest shape against T1's schema
//!        │      · blob CID + byte-length + digest match
//!        │      · compatibility envelope against the runtime passport's
//!        │        INSTALLED reality — the same per-role lineage refusal
//!        │        happ_manager enforces, moved to verify time
//!        │      · lineage parent against the channel's L2 version chain
//!        │        (the body field is a HINT that must match)
//!        │      · attestation threshold per the manifest's adoptionDiscipline —
//!        │        EARNED heads only; a STAGING head's threshold is read and
//!        │        reported, never enforced (the threshold gates PROMOTION, not
//!        │        staging adoption)
//!        │
//!   [apply]   observe → report and stop, on either tier. canary → route a
//!        │    verified release of EITHER tier by artifact class to the EXISTING
//!        │    vehicle (coordinator hot-swap · runtime-config reload · exe-slot
//!        │    staging). apply → route only an EARNED release the same way; a
//!        │    verified STAGING release there is `waiting`, not applied and not
//!        │    refused. Idempotent on (channel, releaseCid), deferred under
//!        │    readable pressure, never self-exec'ing.
//! ```
//!
//! # P2P design gate (spec §5, carried)
//!
//! `AdoptionState` is **Ephemeral (C)**: process-local, reconstructable from
//! one sweep, surfaced on a node-local admin route, never notarized and never
//! gossiped as authority. The controller adds **no entity and no
//! `build_manifest()` route** — `GET /admin/adoption` is node-local exactly as
//! `POST /admin/coordinators/sync` is. The manifest itself adds no DHT entry
//! type: it rides the existing `Content` entry's `metadata_json` discriminator
//! valve, so this whole rung is DNA-hash-NEUTRAL.
//!
//! # Concern-canon disposition (registered in `seam-registry.yaml` at birth)
//!
//! - **C4 honest absence** — [`state::HeadTier::None`] is reported as `none`,
//!   never as "latest". A channel whose head this conductor cannot resolve
//!   reports `resolvedHead: null` with an `unreachable` verdict; *unreachable
//!   is never absence*. The head resolve is typed [`Answer`] for exactly this.
//! - **C6a bounded work** — [`watch::MAX_CHANNELS_PER_SWEEP`],
//!   [`watch::MAX_ARTIFACT_BYTES_PER_SWEEP`] and a **finite** backoff ladder
//!   ([`state::BACKOFF_LADDER_SECS`]). Work is sized BEFORE any conductor call
//!   is made, never abandoned after — a `call_zome` cannot be cancelled, so a
//!   caller-side timeout only abandons a conductor that keeps running while
//!   still holding the read permit.
//! - **C6b idempotent effect** — a sweep is a pure function of
//!   `(channel, releaseCid, installed reality)`; re-running it re-derives the
//!   same verdict and re-uses already-staged artifact bytes rather than
//!   re-fetching them.
//! - **C8 observability-per-decision** — every arm carries a typed
//!   [`RefusalReason`] (a [`ReasonLabel`] implementor, so a typo cannot mint a
//!   silent extra series) and increments
//!   `elohim_release_adoption_decisions_total{arm, reason}`.
//! - **C1 anti-self-election** — never re-derived here: the threshold arm goes
//!   through [`crate::services::release_attestation::count_qualifying_attestations`],
//!   whose `AdoptionDiscipline` can only be constructed by naming the release's
//!   builder, so the builder exclusion is a type obligation rather than a
//!   remembered step.
//! - **C9 identity/lineage continuity** — the per-role DNA-hash guard is the
//!   refusal that makes crossing the DNA line structurally impossible on this
//!   rung; crossing it is rung 6's migration ceremony.
//!
//! # Schema vendoring
//!
//! T1's schema (`elohim/rakia/schemas/v1/release-manifest.schema.json`) is
//! **OPEN by design** — a release manifest crosses the wire between
//! mixed-version peers, so the additive-wire floor says consumers MUST tolerate
//! unknown properties. The Rust mirror below therefore carries **no
//! `deny_unknown_fields`** anywhere, and every optional field is
//! `serde(default)`. The mirror is pinned to the schema by
//! `release_manifest_mirror_accepts_every_committed_fixture` and
//! `release_manifest_mirror_agrees_with_the_rakia_schema`, which load the
//! schema file and T2's fixtures from disk — two independent sources, so the
//! test cannot be measuring its own mirror.

pub mod apply;
pub mod artifact_pull;
/// The `carry_from` wire mirror + cursor fold, shared by the apply vehicle and
/// the trailing bridge sweep (Task 12).
pub mod carry;
pub mod path_evidence;
pub mod publisher_standing;
/// The `readopt_from` wire mirror + cursor fold — the storage side of Station
/// 7's "the window-time v2 facts come home" (Task 13c).
pub mod readopt;
pub mod retention;
pub mod revert;
pub mod state;
/// The seal ceremony and its trigger — Station 8's one irreversible act
/// (Task 14b).
pub mod sunset;
pub mod verify;
pub mod watch;

use std::path::PathBuf;

use elohim_epr::Reach;
use seam_contracts::ReasonLabel;
use serde::{Deserialize, Serialize};

pub use state::{AdoptionMode, FollowedChannel, HeadTier};

// ---------------------------------------------------------------------------
// The manifest — a vendored, deliberately OPEN mirror of T1's schema
// ---------------------------------------------------------------------------

/// `metadata_json.kind` discriminator T2's ceremony driver publishes a release
/// under. A channel ROOT carries `release-channel`; a release VERSION carries
/// this.
pub const RELEASE_MANIFEST_KIND: &str = "release-manifest";

/// What kind of runtime artifact a release carries. Determines which apply
/// vehicle T4 routes it to; this module only reads it for the report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ArtifactClass {
    /// → `sync_coordinators` hot-swap (no re-key, no DHT churn).
    CoordinatorBundle,
    /// → runtime-config reload (seconds).
    ConfigEpr,
    /// → exe-slot swap. LOCAL and MESH rungs only (spec §9).
    StorageBinary,
    /// → the install path for already-joined or re-installing peers.
    HappBundle,
    /// **Rung 6.** Crosses the DNA line under a notarized migrates-lineage
    /// commitment (`adoptionDiscipline.path`) — the one class
    /// [`crate::services::release_adoption::verify::verify_envelope`] does
    /// NOT refuse on `dnaLineageMismatch` for a matching `migrateFrom`, and
    /// the only class [`crate::services::release_adoption::verify::verify_path`]
    /// does anything for.
    HappLineage,
    /// **Slice 2 of the elected-content spec (§12.8).** An app's browser and
    /// server zips, published once as ONE release under
    /// `runtime:app-bundle:<network>:<channel>`. The vehicle is
    /// [`apply::AppBundleVehicle`]: it points every bound slug's content row
    /// at the release's bytes in one transaction. It binds to no conductor
    /// cell, so [`verify::verify_envelope`] skips the installed-reality leg for
    /// it and [`verify::verify_app_bundle_boots`] judges the browser zips
    /// instead.
    AppBundle,
}

impl ArtifactClass {
    pub fn label(self) -> &'static str {
        match self {
            ArtifactClass::CoordinatorBundle => "coordinator-bundle",
            ArtifactClass::ConfigEpr => "config-epr",
            ArtifactClass::StorageBinary => "storage-binary",
            ArtifactClass::HappBundle => "happ-bundle",
            ArtifactClass::HappLineage => "happ-lineage",
            ArtifactClass::AppBundle => "app-bundle",
        }
    }
}

/// Which half of an app an [`ArtifactClass::AppBundle`] artifact is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AppArtifactKind {
    /// The SPA zip the slug row's blob pointer serves (`blob_hash`).
    Browser,
    /// The SSR zip the slug row carries as `metadata_json.serverBlobCid`.
    Server,
}

impl AppArtifactKind {
    pub fn label(self) -> &'static str {
        match self {
            AppArtifactKind::Browser => "browser",
            AppArtifactKind::Server => "server",
        }
    }
}

/// One artifact blob in a release.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Artifact {
    /// The byte CID (raw 0x55 + BLAKE3-256, `bafkr4i…`): the ADDRESS and the
    /// digest at once. Admitted by full decode (`ByteCid::parse`) in `verify_shape`.
    pub blob_cid: String,
    /// Exact byte length. A fetch that yields a different length is a typed
    /// refusal, never a retry.
    pub bytes: u64,
    /// The byte profile the address was minted under.
    pub profile: ArtifactProfile,
    /// Base name the artifact is applied under. Never a path.
    pub filename: String,
    #[serde(default)]
    pub mime_type: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
    /// **app-bundle only.** The content slug of the app this artifact is one
    /// half of — a key of [`AppliesTo::apps`]. `None` (and absent from the
    /// wire) for every other class.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    /// **app-bundle only.** Which half of the app this artifact is. Together
    /// with [`Self::app`] it names exactly one artifact per (app, kind) pair.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<AppArtifactKind>,
    /// Which derivation produced these bytes, `{ "method": <CID>, "input": { "form": "projected" |
    /// "raw", "cid": <CID> } }`; the output is [`Self::blob_cid`]. Held as the JSON it came as:
    /// adoption never reads it, so no shape of it stops an adoption. `epr flow graduate` is its
    /// only strict reader, as `eprfs_core::DerivationKey`. Nothing writes it yet: a release first
    /// has to exist that reads it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub derivation: Option<serde_json::Value>,
}

/// An artifact's byte profile declaration (release-manifest 2.0).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactProfile {
    /// Byte profile epoch (`elohim_epr::profile::BYTE_PROFILE_EPOCH`).
    pub epoch: u16,
}

/// The installed reality one role of a release binds to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleBinding {
    /// Crossing this line is rung 6's migration ceremony — refused at verify,
    /// UNLESS the release is [`ArtifactClass::HappLineage`] and names this
    /// installed hash in both `migrateFrom` and `lineage`.
    pub dna_hash: String,
    /// The role's coordinator wasm hashes, sorted. The NORMATIVE field.
    pub coordinator_wasm_hashes: Vec<String>,
    /// Optional zome name → wasm hash map, the shape the runtime passport
    /// reports. Additive detail over `coordinator_wasm_hashes`; when present it
    /// is cross-checked against it rather than trusted alongside it.
    #[serde(default)]
    pub coordinator_zomes: Option<std::collections::BTreeMap<String, String>>,
    /// **Rung 6.** The DNA hash this role's binding is a MIGRATION from — only
    /// meaningful on a [`ArtifactClass::HappLineage`] release. Must be a member
    /// of `lineage` (enforced at [`verify::verify_shape`]-adjacent time in
    /// [`verify::verify_envelope`], since it is a cross-field agreement the
    /// vendored schema mirror does not itself pin). `None` for every other
    /// class.
    #[serde(default)]
    pub migrate_from: Option<String>,
    /// **Rung 6.** The full chain of DNA hashes this binding accepts crossing
    /// FROM — the notarized path evidence's `fromDnaHash`/`toDnaHash` pair
    /// must land on this chain. `None` for every class but `happ-lineage`.
    #[serde(default)]
    pub lineage: Option<Vec<String>>,
    /// **Task 17b.** The constitution this role's crossing is notarized under
    /// — the same root the path's `migrates-lineage` commitment carries
    /// (epic §4.1). `None` for every class but `happ-lineage`, and for a
    /// lineage release packaged without `--constitution-root`.
    ///
    /// This is the FALLBACK side of [`verify::verify_path`]'s root check. The
    /// adopting peer's INSTALLED v1 root wins whenever its cell declares one,
    /// because that is a fact about this peer rather than a claim by the
    /// release. This declaration is what the path is checked against when the
    /// v1 cell declares nothing — which is every cell installed before the
    /// property existed, and is why a crossing is not left unchecked merely
    /// because the v1 predates the constitution. A release cannot use it to
    /// ESCAPE a root: where an installed root exists, this is ignored.
    ///
    /// [`apply::HappLineageVehicle`] also writes it into the v2 side app's DNA
    /// modifiers, so the cell this crossing mints declares the root its own
    /// successor will be checked against.
    #[serde(default)]
    pub constitution_root: Option<String>,
}

/// What this release binds to: conductor ROLES for every class that touches a
/// cell, app SLUGS for [`ArtifactClass::AppBundle`].
///
/// Both halves are `serde(default)`: which one is REQUIRED is a per-class rule
/// the schema states in its root `allOf` and [`verify::verify_shape`] enforces
/// (a missing required half is `manifest_schema_invalid` either way, exactly
/// as the decode error it replaces was).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppliesTo {
    /// Role name → the installed reality this release binds to.
    #[serde(default)]
    pub roles: std::collections::BTreeMap<String, RoleBinding>,
    /// **app-bundle only.** App slug → what this release carries for it.
    /// Absent from the wire for every other class, so their manifests
    /// serialise byte-for-byte as before.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub apps: std::collections::BTreeMap<String, AppBinding>,
}

/// One app an [`ArtifactClass::AppBundle`] release carries.
///
/// The slug named by the key must ALSO name this release's channel in its own
/// content metadata (`metadata_json.releaseChannel`) — the mutual binding
/// [`apply::AppBundleVehicle`] checks before it moves a pointer, so a release
/// can never capture a slug that did not choose to be elected this way.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppBinding {
    /// The artifact kinds this release carries for the app — exactly one
    /// artifact per listed kind. A binding without `server` REMOVES a
    /// previously carried server bundle: the release is the whole truth for
    /// the app.
    pub kinds: Vec<AppArtifactKind>,
    /// Optional URL mount the app is served under (`/`, `/lamad/`). Reported
    /// on the receipt; never used to address bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mount: Option<String>,
}

/// The compatibility envelope — where unity is enforced (spec §8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Envelope {
    /// Protocol wire-format epochs this release SPEAKS. A release that speaks
    /// more than one epoch is what lets mixed-version peers keep talking.
    pub wire_epochs: Vec<u32>,
    /// The previous release's CID on this channel, or null for a first release.
    /// A HINT: verified against the channel's L2 version chain.
    #[serde(default)]
    pub lineage_parent_cid: Option<String>,
    /// The `serde(default)` additive-wire floor assertion.
    pub additive_only: bool,
}

/// **Rung 6.** Evidence for one notarized migrates-lineage commitment — what a
/// caller fetches off THIS peer's conductor and hands to
/// [`verify::verify_path`] as `Answer<PathEvidence>`. This module does no I/O
/// (module docs): the fetch site is the caller's, not this one's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PathEvidence {
    /// The commitment's own CID — cross-checked against
    /// `adoptionDiscipline.path.commitmentCid`.
    pub commitment_cid: String,
    /// The commitment's mishpat lifecycle state (`"active"` | `"proposed"` |
    /// …). Only `"active"` establishes a path.
    pub state: String,
    /// Set once the commitment is revoked — terminal, independent of `state`.
    #[serde(default)]
    pub revoked_at: Option<String>,
    /// The DNA hash the path migrates FROM — cross-checked against this
    /// peer's installed hash for the role.
    pub from_dna_hash: String,
    /// The DNA hash the path migrates TO — cross-checked against the
    /// release's binding for the role.
    pub to_dna_hash: String,
    /// The constitutional root the path was notarized under — cross-checked
    /// against the installed role's own `constitutionRoot` when the peer
    /// declares one.
    pub constitution_root: String,
    /// Signatures the commitment carries today.
    pub signatures: usize,
    /// Signatures the commitment's discipline requires.
    pub required_signatures: usize,
    /// **Task 16.** The roster the path names (`roster_cid`) — the earned
    /// council roster under [`Self::constitution_root`] whose members are the
    /// only keys whose signature counts. Carried so the refusals can NAME the
    /// roster an operator has to go and look at.
    #[serde(default)]
    pub roster_cid: String,
    /// **Task 16.** The agents the commitment's `signatures` array names, as
    /// rendered in the notarized body. The COUNT lives in
    /// [`Self::signatures`]; this is who they were, which is what the roster
    /// check needs.
    #[serde(default)]
    pub signers: Vec<String>,
    /// **Task 16.** The roster, read through THIS peer's own conductor
    /// (C5 — never from the path commitment's say-so).
    ///
    /// A roster this peer could not READ never reaches here at all — that is
    /// [`seam_contracts::Answer::Unreachable`] on the whole evidence (C4),
    /// which refuses as `conductor_unavailable`. Everything that DOES reach
    /// here is an answer, and [`RosterEvidence`] keeps the three answers apart
    /// because they are three different refusals.
    #[serde(default)]
    pub roster: RosterEvidence,
}

/// What this peer found when it went to look at the roster a path names.
///
/// Three answers, and the difference between the last two is an operator's
/// next move: an unaddressable roster is TERMINAL (no amount of gossip makes a
/// non-address resolve — the commitment has to be reissued), while a
/// not-found roster may simply not have reached this peer yet.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "status")]
pub enum RosterEvidence {
    /// The roster commitment was read off this conductor's DHT view.
    Read {
        /// The agent keys the roster names. An empty list is a real answer —
        /// a roster nobody is on, which no signer can satisfy.
        members: Vec<String>,
        /// The constitution the ROSTER declares itself under. Cross-checked
        /// against the path's own root: an electorate minted under a different
        /// constitution is not this constitution's electorate.
        constitution_root: Option<String>,
    },
    /// The path names a roster that is not an ADDRESS at all — nothing this
    /// conductor could ever be asked about. A fact about the commitment, not
    /// about our reachability, and terminal.
    Unaddressable,
    /// The conductor answered, and answered "no such entry". Fail-closed by
    /// DEFAULT as well as by value: a `PathEvidence` deserialized from a peer
    /// one build behind, carrying no roster field, must never read as a
    /// satisfied roster.
    #[default]
    NotFound,
}

/// Where the artifact came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuiltFrom {
    pub git_commit: String,
    #[serde(default)]
    pub git_branch: Option<String>,
    #[serde(default)]
    pub dirty: Option<bool>,
    #[serde(default)]
    pub repository: Option<String>,
}

/// Who built this, with what, from where.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Provenance {
    /// A builder's own attestation never suffices to EARN its release (C1).
    /// Diagnostic label only. The signed version supplies the exclusion.
    pub builder_agent: String,
    pub toolchain: String,
    /// The artifact's OWN self-reported build info. Never the pin tag — the
    /// conductor-pin-ships-base-binary incident proved that untrustworthy.
    pub build_info: serde_json::Value,
    pub built_from: BuiltFrom,
}

/// A runtime release published as an EPR object on the content dataplane.
///
/// Mirror of `epr:schema:rakia:release-manifest:v1`. **Open by construction**
/// (see the module docs): no `deny_unknown_fields`, every optional field
/// defaulted, so a peer one build behind still reads a release that ADDED a
/// field within the lineage window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseManifest {
    /// Always `release-manifest` — the `metadata_json` discriminator.
    pub kind: String,
    /// `"2.0"` (required since the address crossing). Bumps only on a
    /// NON-additive shape change.
    #[serde(default)]
    pub manifest_version: Option<String>,
    pub channel_id: String,
    pub artifact_class: ArtifactClass,
    pub artifacts: Vec<Artifact>,
    pub applies_to: AppliesTo,
    pub envelope: Envelope,
    pub provenance: Provenance,
    /// The narrow-never-widen law applies to runtime heads verbatim.
    pub declared_reach: Reach,
    /// Constitutional artifact of the ceremony, notarized alongside the
    /// release. Reused verbatim from the attestation module (T5) so C1's
    /// builder exclusion is one type obligation, not two spellings.
    pub adoption_discipline: crate::services::release_attestation::ChannelAdoptionDiscipline,
    #[serde(default)]
    pub notes: Option<String>,
    /// The action hash of the declaration that names, for this class of result and each reach,
    /// the space and the policies a graduation is judged by. Named by the result itself, so the
    /// person who graduates it never chooses. Held as the JSON it came as and written by nothing
    /// yet, like [`Artifact::derivation`]; a release without it cannot graduate, and adopts as
    /// before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub declaration: Option<serde_json::Value>,
}

/// What applying a release changes on this peer. Two applications that overlap cannot
/// both be what the peer still runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Change {
    /// Cells of any role. A coordinator bundle changes every role it carries, which can
    /// be more than its manifest names.
    AnyRole,
    /// The cells of one role.
    Role(String),
    Settings,
    Program,
    /// The apps behind these content slugs.
    Apps(std::collections::BTreeSet<String>),
}

impl Change {
    pub(crate) fn overlaps(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::AnyRole, Self::AnyRole | Self::Role(_)) | (Self::Role(_), Self::AnyRole) => true,
            (Self::Role(one), Self::Role(two)) => one == two,
            (Self::Settings, Self::Settings) | (Self::Program, Self::Program) => true,
            (Self::Apps(one), Self::Apps(two)) => !one.is_disjoint(two),
            _ => false,
        }
    }
}

impl ReleaseManifest {
    pub(crate) fn change(&self) -> Change {
        match self.artifact_class {
            ArtifactClass::CoordinatorBundle | ArtifactClass::HappBundle => Change::AnyRole,
            ArtifactClass::HappLineage => {
                let roles = self.applies_to.roles.iter();
                let mut crossed = roles.filter(|(_, binding)| binding.migrate_from.is_some());
                match (crossed.next(), crossed.next()) {
                    (Some((role, _)), None) => Change::Role(role.clone()),
                    _ => Change::AnyRole,
                }
            }
            ArtifactClass::ConfigEpr => Change::Settings,
            ArtifactClass::StorageBinary => Change::Program,
            ArtifactClass::AppBundle => {
                Change::Apps(self.applies_to.apps.keys().cloned().collect())
            }
        }
    }
}

// ---------------------------------------------------------------------------
// The currency T4 implements against (names normative — task atom §Interface)
// ---------------------------------------------------------------------------

/// A release that passed the whole verify floor on THIS peer, with its bytes on
/// disk. The **only** thing an [`ApplyVehicle`] is ever handed.
///
/// Construction is private to [`verify`]: there is no way to mint one of these
/// without having run the floor, which is what makes "verified" a type fact
/// rather than a call-order convention.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifiedRelease {
    /// The channel this release is a version of.
    pub channel_id: String,
    /// The winning version's action hash (base64) — what the channel's
    /// canonical head declaration points at. This is the idempotency key: a
    /// sweep that sees the same `(channel_id, release_cid)` must be a no-op.
    pub release_cid: String,
    pub manifest: ReleaseManifest,
    /// Verified bytes on disk, **one per `manifest.artifacts` entry, in
    /// manifest order**. Each file is named by its artifact's `filename` and
    /// its digest has been checked against `sha256`; the vehicle owns
    /// placement from here.
    pub artifact_paths: Vec<PathBuf>,
}

/// What an apply vehicle returns when it succeeded. T4 fills the shape in; it
/// is declared here so the receipt T6 reads is fixed before any vehicle exists.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppliedReceipt {
    pub channel_id: String,
    pub release_cid: String,
    /// Which vehicle acted (e.g. `sync_coordinators`, `runtime_config_reload`).
    pub vehicle: String,
    /// Unix seconds the apply completed.
    pub applied_at_unix: i64,
    /// Vehicle-specific evidence (per-role applied/skipped, config keys
    /// changed, exe-slot before/after). Additive by construction.
    #[serde(default)]
    pub detail: serde_json::Value,
    /// **Rung 6.** The lineage carry a
    /// [`apply::HappLineageVehicle`] performed, when that is the vehicle that
    /// acted. `None` — and absent from the wire — for every other vehicle,
    /// which is what keeps this an ADDITIVE receipt change: a peer one build
    /// behind reads a `happ-lineage` receipt without it, and every existing
    /// receipt serialises byte-for-byte as before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carry: Option<LineageCarryReceipt>,
}

/// **Rung 6.** What a whole `happ-lineage` carry amounted to, for ONE role —
/// the storage-side fold of the per-page `CarryReceipt`s the v2 cell's
/// `carry_from` returns.
///
/// # Two receipts, deliberately two names
///
/// The zome's receipt is per PAGE (`apply::CarryReceipt`: `carried`,
/// `next_cursor`, `v1_digest`, `witness_hash`); this one is per CARRY. Giving
/// them the same name would make "which one is on the wire here?" a question a
/// reader has to answer from context at every call site, and the two shapes are
/// not interchangeable: one is a cursor step, the other is a completed crossing.
///
/// The deliverable's assertion — `carried == v1_count` and `digest ==
/// v1_digest` — is read off exactly these fields on the mesh (Task 11's
/// Station 3/4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineageCarryReceipt {
    /// The role whose v1 cell was carried into v2.
    pub role: String,
    /// Records carried, summed over every page the cursor walked.
    pub carried: u32,
    /// The v1 cell's OWN total record count, as v1 stated it
    /// ([`apply::CarryReceipt::v1_total`], last non-`None` page wins).
    ///
    /// `None` means v1 never told us — an honest unknown, and absent from the
    /// wire. It is **never** derived from `carried`: the deliverable's
    /// assertion is `carried == v1_count`, and a `v1_count` this side computed
    /// from its own walk would make that equality true by construction and
    /// prove nothing about completeness.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub v1_count: Option<u32>,
    /// The digest the LAST page reported — what the carry ended up with.
    pub digest: String,
    /// The digest the FIRST page reported — what the carry started from.
    pub v1_digest: String,
    /// Every page's witness hash, in cursor order. The audit trail C8 asks
    /// for: one witness per page, never a single summary hash that hides
    /// which pages actually ran.
    pub witness_hashes: Vec<String>,
}

/// The apply seam. Implemented per artifact class in [`apply`] (T4).
///
/// A vehicle takes a [`VerifiedRelease`] and nothing else — it cannot re-read
/// the channel, re-fetch bytes, or second-guess the floor. That is the point:
/// verification is floor-protected and happens exactly once, here.
///
/// # Why this is `async` (a T4 amendment to T3's declared shape)
///
/// T3 declared `fn apply(&self, …)` — synchronous — before any vehicle existed.
/// Two of the four vehicles (`coordinator-bundle`, `happ-bundle`) route to
/// `happ_manager::sync_coordinators_report`, which is an `async` conductor
/// admin call, and there is no honest way to reach it from a sync fn on this
/// runtime: `Handle::block_on` panics inside a tokio worker and
/// `block_in_place` parks a worker thread for the whole of a multi-second
/// hot-swap. Widening to `async` is therefore the minimum change that lets the
/// seam mean what it says. Everything else about the currency is unchanged —
/// the argument, the return type, the typed refusal, and the additive
/// [`handles`](ApplyVehicle::handles) default are all exactly as declared.
#[async_trait::async_trait]
pub trait ApplyVehicle: Send + Sync {
    /// Apply a verified release locally. Refuse with a typed reason; never
    /// panic, never partially apply without saying so in the receipt.
    async fn apply(&self, v: &VerifiedRelease) -> Result<AppliedReceipt, AdoptionRefusal>;

    /// Which artifact classes this vehicle handles. The default is **none** —
    /// a vehicle that does not declare its classes is never routed to, which
    /// is the safe direction: a vehicle that forgets to declare its classes is
    /// inert rather than promiscuous.
    fn handles(&self) -> &'static [ArtifactClass] {
        &[]
    }

    /// A short, stable name for the receipt's `vehicle` field. Also the name an
    /// operator reads on `/admin/adoption`.
    fn name(&self) -> &'static str;
}

// ---------------------------------------------------------------------------
// Typed refusals (C8 — every arm carries a reason)
// ---------------------------------------------------------------------------

/// Which arm of the loop produced a decision. The metric's `arm` label.
///
/// [`DecisionArm::Apply`] was named by T3 before any vehicle existed and was
/// deliberately left un-pre-touched then — a zero on `{arm="apply"}` would have
/// read as "the apply arm ran and did nothing". **T4 landed the vehicles, so it
/// is now pre-touched like every other arm** (`watch::pretouch_metrics`): a
/// zero there is a measured zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecisionArm {
    Watch,
    Fetch,
    Verify,
    Apply,
}

impl ReasonLabel for DecisionArm {
    const ALL: &'static [Self] = &[
        DecisionArm::Watch,
        DecisionArm::Fetch,
        DecisionArm::Verify,
        DecisionArm::Apply,
    ];

    fn label(&self) -> &'static str {
        match self {
            DecisionArm::Watch => "watch",
            DecisionArm::Fetch => "fetch",
            DecisionArm::Verify => "verify",
            DecisionArm::Apply => "apply",
        }
    }
}

/// The `reason` label emitted when an arm ended WITHOUT a refusal.
pub const REASON_OK: &str = "ok";

/// The `reason` label for the honest-absence exit: the channel resolved, and
/// there is no head to judge. Not a refusal — C3/C4's idle.
pub const REASON_IDLE: &str = "idle";

/// **C6b.** The `reason` label for the idempotent apply exit: this peer has
/// already applied exactly this `(channelId, releaseCid)` pair, so a re-sweep
/// is a no-op.
///
/// Deliberately NOT a [`RefusalReason`]: nothing refused, and nothing needs to
/// change. It is also deliberately not folded into [`REASON_OK`] — a run of
/// `already_current` is the shape of a CONVERGED peer, and reading that as a
/// run of fresh applies is how a dashboard reports a stable fleet as a churning
/// one. It is emitted from the apply arm before ANY conductor call beyond the
/// head resolve.
pub const REASON_ALREADY_CURRENT: &str = "already_current";

/// **Already current BY BYTES (2026-09-04).** The `vehicle` label recorded on
/// [`state::AppliedRelease`] when convergence was reached without a vehicle
/// acting: this peer's installed reality already equalled what the release's
/// artifact bytes would install, for every role the release touches
/// ([`verify::already_runs_target`]).
///
/// A distinct label rather than a vehicle name, because no vehicle ran. An
/// operator reading `/admin/adoption` must be able to tell "the hot-swap
/// applied this" from "this peer was already there when the manifest was
/// re-authored over the same bytes" — the second is exactly what a threshold-0
/// revert produces on a peer that had already adopted the bytes in canary mode.
pub const VEHICLE_ALREADY_INSTALLED: &str = "already_installed";

/// **Design 2026-09-01 (canary-first adoption).** The `reason` label for
/// [`state::Verdict::Waiting`]: a peer in `apply` mode verified a STAGING
/// head and is doing nothing wrong — `apply` adopts EARNED heads only, and
/// only a `canary` soaks a staging one. Deliberately NOT a [`RefusalReason`]
/// (nothing refused) and deliberately not folded into [`REASON_OK`]
/// (dashboarding "waiting for promotion" as "verified and stopped" would hide
/// the exact deadlock this mode exists to avoid: a fleet stuck here forever
/// with no canary configured looks identical to a fleet in healthy observe
/// mode unless the reason is its own series).
pub const REASON_AWAITING_PROMOTION: &str = "awaiting_promotion";

/// The other `reason` label for [`state::Verdict::Waiting`]: a peer in `apply`
/// mode verified a head and sees no declaration for it at all. Its own series
/// because the cure differs: a promotion may already exist and simply not have
/// reached this peer, so "wait for the canary" would be the wrong advice.
pub const REASON_AWAITING_DECLARATION: &str = "awaiting_declaration";

/// Why the controller refused. One variant per genuinely distinct cause: the
/// metric is only as useful as its ability to tell a correct refusal from a
/// substrate failure, and folding those two is the documented way a dashboard
/// stops being readable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefusalReason {
    /// The channel's head resolved, but the winning version's `metadata_json`
    /// carries no `kind: "release-manifest"` envelope. A channel root, or a
    /// non-release version.
    ManifestAbsent,
    /// The envelope is there but the JSON did not decode.
    ManifestUndecodable,
    /// The manifest decoded but violates T1's schema (a required field, or a
    /// field whose pattern the schema pins).
    ManifestSchemaInvalid,
    /// The manifest's `channelId` is not the channel we resolved it from — a
    /// laundered or misfiled release.
    ChannelIdMismatch,
    /// A followed channel declares a mode this build refuses. Only `observe`
    /// is legal until T4 lands.
    ModeNotPermitted,
    /// No source served the artifact's bytes. **Not** absence — the bytes may
    /// simply not have replicated yet; the next sweep asks again.
    ArtifactUnavailable,
    /// Bytes arrived at a different length than the manifest declares.
    ArtifactLengthMismatch,
    /// Bytes arrived with a different digest than the manifest declares.
    ArtifactDigestMismatch,
    /// This peer could not read its own installed reality (no conductor admin
    /// connection, or the inventory timed out). C4: this is *unreachable*, not
    /// "the envelope does not match" — the envelope was never checked.
    InstalledRealityUnknown,
    /// The release binds to a role this peer does not run.
    RoleNotInstalled,
    /// **The DNA line.** The release binds to a different integrity lineage
    /// than the installed cell. The same per-role refusal
    /// `happ_manager::lineage_mismatch_error` enforces at apply time, moved to
    /// verify time. Crossing it is rung 6's ceremony.
    DnaLineageMismatch,
    /// The release supersedes coordinator wasm hashes this peer does not run.
    CoordinatorLineageMismatch,
    /// The release speaks no wire epoch this build speaks.
    WireEpochUnsupported,
    /// The release does not assert the additive-wire floor. A removal or
    /// repurposing is a declared fork or a rung-6 migration — never an
    /// accepted envelope.
    AdditiveFloorBroken,
    /// The manifest's declared lineage parent disagrees with the channel's L2
    /// version chain. The body field is a hint that MUST match.
    LineageParentMismatch,
    /// The L2 version chain could not be read, so the lineage hint establishes
    /// nothing in either direction (C5).
    LineageUnverifiable,
    /// An explicit builder key conflicts with the version author.
    Builder,
    /// The attestation threshold could not be read. **Not a pass** — the
    /// spec's explicit instruction for the pre-T5 world, kept as a live arm
    /// because a conductor that cannot answer must not be read as consent.
    ThresholdUnchecked,
    /// The threshold was read and is not met yet. The ordinary staging state.
    ThresholdUnmet,
    /// The threshold count is short and may be incomplete (`is_degraded`): a
    /// reason to sweep again, never to promote.
    ThresholdEvidenceDegraded,
    /// This peer has no conductor to resolve through. Unreachable, never
    /// absence — a topology fact about us, not a fact about the channel.
    ConductorUnavailable,

    // ── the apply arm (T4) ────────────────────────────────────────────────
    //
    // Every reason below belongs to [`DecisionArm::Apply`]. They exist as
    // separate variants rather than one `apply_failed` because the CURES
    // differ, and a metric that cannot tell an operator-gate refusal from a
    // conductor failure from a stakes refusal is a metric that sends every
    // investigation down the same wrong path.
    /// The release verified, this peer is in `apply` mode, and no compiled
    /// vehicle declares the release's `artifactClass`. Terminal: only a new
    /// release (of a class this build handles) changes it.
    NoVehicleForClass,
    /// The vehicle's operator gate refuses. Today that is
    /// `ALLOW_COORDINATOR_UPDATE` (inheriting `ALLOW_DNA_REINSTALL`) for the
    /// coordinator/hApp classes — the SAME gate the boot path and
    /// `POST /admin/coordinators/sync` honour, so the three can never drift.
    ApplyNotPermitted,
    /// **C11.** The node is under a pressure signal it can read cheaply, so
    /// the apply is deferred to a later sweep — lag-within-window rather than
    /// churn. Transient by definition.
    DeferredBackpressure,
    /// The vehicle ran and its mechanism failed (a conductor error, an IO
    /// error, a drifted role the hot-swap could not heal). Transient: the
    /// substrate may be different next sweep. The detail carries what broke.
    ApplyFailed,
    /// **Spec §9.** A `storage-binary` release, on a peer whose DECLARED
    /// network stakes are not `Simulacra`. Fleet binaries stay out of this
    /// rung; the local/mesh developer trust context is the only one where a
    /// binary may be staged. Fail-closed: the default declaration is
    /// `Bootstrap`, so a node that declares nothing refuses.
    BinaryStakesNotSimulacra,
    /// **Spec §6.4.** A `happ-bundle` release on a peer that is not joined —
    /// it has no cell on this network's DNA, so it structurally cannot have
    /// performed the verified local resolve for the very channel that supplies
    /// the DNA. Its first bundle is seeded out of band. Transient: once the
    /// peer joins, the same release applies.
    BootstrapOutOfBand,
    /// A `config-epr` release names a knob this process captures once at boot
    /// (`runtime_config::BOOT_ONLY`). Writing it would report `applied` and
    /// change nothing — the exact lie that list exists to prevent. Terminal:
    /// only a new release, naming different keys, changes it.
    ConfigKnobBootOnly,
    /// A `config-epr` release on a node with no watched runtime-config path
    /// (`ELOHIM_RUNTIME_CONFIG_PATH` unset). Writing a file nothing reads is
    /// the same lie in a different costume.
    RuntimeConfigUnwatched,
    /// The verified artifact bytes are not usable by the vehicle its class
    /// routes to (no artifact at all, or a payload the vehicle cannot parse).
    /// Terminal — the bytes verified, so they will not become different.
    ApplyPayloadUnusable,

    // ── rung 6: crossing the DNA line under a notarized path ───────────────
    //
    // All four belong to [`DecisionArm::Verify`] — [`verify::verify_path`]
    // runs in the verify arm, right after [`verify::verify_lineage`] and
    // before [`verify::verify_threshold`].
    /// No migrates-lineage commitment evidence was supplied for this peer
    /// (`Answer::Absent`), the supplied evidence names a different commitment
    /// than `adoptionDiscipline.path.commitmentCid`, the commitment is not
    /// `active`, or its `fromDnaHash`/`toDnaHash` do not match this peer's
    /// installed hash and the release's binding. **Not** absence of the
    /// commitment on the DHT — it may simply not have notarized yet.
    PathNotNotarized,
    /// The commitment WAS notarized and IS the manifest's named path, but has
    /// since been revoked. Terminal: a revoked path stays revoked; only a new
    /// commitment (and a new release naming it) reopens the crossing.
    PathRevoked,
    /// The commitment has fewer signatures than its discipline requires.
    /// Substrate catching up — a later sweep may see more signatures land.
    QuorumUnmet,
    /// The path's notarized `constitutionRoot` disagrees with this peer's own
    /// installed root. Terminal for this release: only a release whose path
    /// was notarized under the peer's actual root can cross.
    RootMismatch,

    // ── slice 2: the app bundle as elected content ─────────────────────────
    /// **Verify arm.** A browser zip the release carries cannot boot:
    /// `app_deliverability::judge_deliverability` read its `index.html` and
    /// found a missing asset, no index at all, or not a zip. Terminal — the
    /// bytes verified, so they will not become bootable; only a new release
    /// changes it. No row moves.
    AppBundleCannotBoot,
    /// **Verify arm.** The browser zips could not be judged on this peer (the
    /// staged bytes were not readable as entries). Transient — never a pass,
    /// never a verdict about the release.
    AppBundleNotJudged,
    /// **Apply arm.** A slug the release binds has no content row on this peer
    /// yet. Transient: the row may simply not have projected here.
    AppSlugRowAbsent,
    /// **Apply arm.** A slug the release binds does not name this channel in
    /// its own `metadata_json.releaseChannel` — the mutual binding check. A
    /// slug is elected by exactly one mechanism, chosen in its own metadata;
    /// a release cannot capture a slug that did not choose it. Terminal until
    /// the slug is bound (`release-ceremony.ts channel bind`).
    AppSlugNotBoundToChannel,

    // ── whose declaration is installed (see `publisher_standing`) ──────────
    /// This device's follow entry names no root author for the channel.
    /// Terminal: only the device's steward changes the entry.
    RootAuthorUnpinned,
    /// The channel's root author is not the one the follow entry names.
    /// Terminal: a new pin, or a recorded succession, changes it.
    RootAuthorMismatch,
    /// Whose declaration this is could not be told yet: the conductor reports
    /// no root author, holds no declaration of the head, or could not be read.
    /// Transient, and never read as standing.
    RootAuthorUnreported,
    /// A head that is not earned was declared only by agents without earned
    /// standing. Terminal for this head: only a declaration by the root author
    /// or the bootstrap steward changes it.
    DeclarerWithoutStanding,
}

impl ReasonLabel for RefusalReason {
    const ALL: &'static [Self] = &[
        RefusalReason::ManifestAbsent,
        RefusalReason::ManifestUndecodable,
        RefusalReason::ManifestSchemaInvalid,
        RefusalReason::ChannelIdMismatch,
        RefusalReason::ModeNotPermitted,
        RefusalReason::ArtifactUnavailable,
        RefusalReason::ArtifactLengthMismatch,
        RefusalReason::ArtifactDigestMismatch,
        RefusalReason::InstalledRealityUnknown,
        RefusalReason::RoleNotInstalled,
        RefusalReason::DnaLineageMismatch,
        RefusalReason::CoordinatorLineageMismatch,
        RefusalReason::WireEpochUnsupported,
        RefusalReason::AdditiveFloorBroken,
        RefusalReason::LineageParentMismatch,
        RefusalReason::LineageUnverifiable,
        RefusalReason::Builder,
        RefusalReason::ThresholdUnchecked,
        RefusalReason::ThresholdUnmet,
        RefusalReason::ThresholdEvidenceDegraded,
        RefusalReason::ConductorUnavailable,
        RefusalReason::NoVehicleForClass,
        RefusalReason::ApplyNotPermitted,
        RefusalReason::DeferredBackpressure,
        RefusalReason::ApplyFailed,
        RefusalReason::BinaryStakesNotSimulacra,
        RefusalReason::BootstrapOutOfBand,
        RefusalReason::ConfigKnobBootOnly,
        RefusalReason::RuntimeConfigUnwatched,
        RefusalReason::ApplyPayloadUnusable,
        RefusalReason::PathNotNotarized,
        RefusalReason::PathRevoked,
        RefusalReason::QuorumUnmet,
        RefusalReason::RootMismatch,
        RefusalReason::AppBundleCannotBoot,
        RefusalReason::AppBundleNotJudged,
        RefusalReason::AppSlugRowAbsent,
        RefusalReason::AppSlugNotBoundToChannel,
        RefusalReason::RootAuthorUnpinned,
        RefusalReason::RootAuthorMismatch,
        RefusalReason::RootAuthorUnreported,
        RefusalReason::DeclarerWithoutStanding,
    ];

    fn label(&self) -> &'static str {
        match self {
            RefusalReason::ManifestAbsent => "manifest_absent",
            RefusalReason::ManifestUndecodable => "manifest_undecodable",
            RefusalReason::ManifestSchemaInvalid => "manifest_schema_invalid",
            RefusalReason::ChannelIdMismatch => "channel_id_mismatch",
            RefusalReason::ModeNotPermitted => "mode_not_permitted",
            RefusalReason::ArtifactUnavailable => "artifact_unavailable",
            RefusalReason::ArtifactLengthMismatch => "artifact_length_mismatch",
            RefusalReason::ArtifactDigestMismatch => "artifact_digest_mismatch",
            RefusalReason::InstalledRealityUnknown => "installed_reality_unknown",
            RefusalReason::RoleNotInstalled => "role_not_installed",
            RefusalReason::DnaLineageMismatch => "dna_lineage_mismatch",
            RefusalReason::CoordinatorLineageMismatch => "coordinator_lineage_mismatch",
            RefusalReason::WireEpochUnsupported => "wire_epoch_unsupported",
            RefusalReason::AdditiveFloorBroken => "additive_floor_broken",
            RefusalReason::LineageParentMismatch => "lineage_parent_mismatch",
            RefusalReason::LineageUnverifiable => "lineage_unverifiable",
            RefusalReason::Builder => "builder",
            RefusalReason::ThresholdUnchecked => "threshold_unchecked",
            RefusalReason::ThresholdUnmet => "threshold_unmet",
            RefusalReason::ThresholdEvidenceDegraded => "threshold_evidence_degraded",
            RefusalReason::ConductorUnavailable => "conductor_unavailable",
            RefusalReason::NoVehicleForClass => "no_vehicle_for_class",
            RefusalReason::ApplyNotPermitted => "apply_not_permitted",
            RefusalReason::DeferredBackpressure => "deferred_backpressure",
            RefusalReason::ApplyFailed => "apply_failed",
            RefusalReason::BinaryStakesNotSimulacra => "binary_stakes_not_simulacra",
            RefusalReason::BootstrapOutOfBand => "bootstrap_out_of_band",
            RefusalReason::ConfigKnobBootOnly => "config_knob_boot_only",
            RefusalReason::RuntimeConfigUnwatched => "runtime_config_unwatched",
            RefusalReason::ApplyPayloadUnusable => "apply_payload_unusable",
            RefusalReason::PathNotNotarized => "path_not_notarized",
            RefusalReason::PathRevoked => "path_revoked",
            RefusalReason::QuorumUnmet => "quorum_unmet",
            RefusalReason::RootMismatch => "root_mismatch",
            RefusalReason::AppBundleCannotBoot => "app_bundle_cannot_boot",
            RefusalReason::AppBundleNotJudged => "app_bundle_not_judged",
            RefusalReason::AppSlugRowAbsent => "app_slug_row_absent",
            RefusalReason::AppSlugNotBoundToChannel => "app_slug_not_bound_to_channel",
            RefusalReason::RootAuthorUnpinned => "root_author_unpinned",
            RefusalReason::RootAuthorMismatch => "root_author_mismatch",
            RefusalReason::RootAuthorUnreported => "root_author_unreported",
            RefusalReason::DeclarerWithoutStanding => "declarer_without_standing",
        }
    }
}

impl RefusalReason {
    /// The arm this reason can be emitted from. Used to pre-touch exactly the
    /// series a real branch can reach — a pre-touch of an unreachable
    /// `(arm, reason)` pair would be the same false-green as an absent series,
    /// pointing the other way.
    pub fn arm(self) -> DecisionArm {
        match self {
            RefusalReason::ConductorUnavailable
            | RefusalReason::ModeNotPermitted
            | RefusalReason::ManifestAbsent
            | RefusalReason::ManifestUndecodable => DecisionArm::Watch,

            RefusalReason::ArtifactUnavailable
            | RefusalReason::ArtifactLengthMismatch
            | RefusalReason::ArtifactDigestMismatch => DecisionArm::Fetch,

            RefusalReason::ManifestSchemaInvalid
            | RefusalReason::ChannelIdMismatch
            | RefusalReason::InstalledRealityUnknown
            | RefusalReason::RoleNotInstalled
            | RefusalReason::DnaLineageMismatch
            | RefusalReason::CoordinatorLineageMismatch
            | RefusalReason::WireEpochUnsupported
            | RefusalReason::AdditiveFloorBroken
            | RefusalReason::LineageParentMismatch
            | RefusalReason::LineageUnverifiable
            | RefusalReason::Builder
            | RefusalReason::ThresholdUnchecked
            | RefusalReason::ThresholdUnmet
            | RefusalReason::ThresholdEvidenceDegraded
            | RefusalReason::PathNotNotarized
            | RefusalReason::PathRevoked
            | RefusalReason::QuorumUnmet
            | RefusalReason::RootMismatch
            | RefusalReason::AppBundleCannotBoot
            | RefusalReason::AppBundleNotJudged
            | RefusalReason::RootAuthorUnpinned
            | RefusalReason::RootAuthorMismatch
            | RefusalReason::RootAuthorUnreported
            | RefusalReason::DeclarerWithoutStanding => DecisionArm::Verify,

            RefusalReason::NoVehicleForClass
            | RefusalReason::ApplyNotPermitted
            | RefusalReason::DeferredBackpressure
            | RefusalReason::ApplyFailed
            | RefusalReason::BinaryStakesNotSimulacra
            | RefusalReason::BootstrapOutOfBand
            | RefusalReason::ConfigKnobBootOnly
            | RefusalReason::RuntimeConfigUnwatched
            | RefusalReason::ApplyPayloadUnusable
            | RefusalReason::AppSlugRowAbsent
            | RefusalReason::AppSlugNotBoundToChannel => DecisionArm::Apply,
        }
    }

    /// Whether a later sweep could plausibly change this verdict WITHOUT a new
    /// release being published.
    ///
    /// This is the retry axis, and it is deliberately separate from the reason
    /// itself: `dna_lineage_mismatch` is a correct, terminal refusal (only a
    /// new release changes it), while `artifact_unavailable` is a substrate
    /// state that heals on its own. Backing off the same on both is how a
    /// controller either hammers a wall or sleeps through a cure.
    pub fn is_transient(self) -> bool {
        matches!(
            self,
            RefusalReason::ArtifactUnavailable
                | RefusalReason::InstalledRealityUnknown
                | RefusalReason::LineageUnverifiable
                | RefusalReason::ThresholdUnchecked
                | RefusalReason::ThresholdUnmet
                | RefusalReason::ThresholdEvidenceDegraded
                | RefusalReason::ConductorUnavailable
                // Rung 6's transient half. `path_not_notarized` covers "no
                // evidence yet" — the commitment may simply not have
                // replicated to this peer's conductor, exactly the same
                // substrate-lag story as `artifact_unavailable`.
                // `quorum_unmet` is substrate catching up: more signatures
                // may land by the next sweep. `path_revoked` and
                // `root_mismatch` are declarations that stay true absent a
                // NEW commitment/release, so they are terminal below.
                | RefusalReason::PathNotNotarized
                | RefusalReason::QuorumUnmet
                // The apply arm's transient half. `deferred_backpressure` is
                // transient BY DEFINITION (it is a statement about us, not the
                // release); `apply_failed` because the mechanism may work next
                // sweep; `bootstrap_out_of_band` because a peer that joins has
                // changed the fact the refusal was about — the same release
                // then applies. Everything else on this arm is a standing
                // declaration (a stakes level, an operator gate, a key the
                // manifest names) that only a NEW release or a deliberate
                // operator act reopens, so it parks at the ladder's ceiling
                // rather than climbing to it — still re-checked every half
                // hour, never hammered.
                | RefusalReason::DeferredBackpressure
                | RefusalReason::ApplyFailed
                | RefusalReason::BootstrapOutOfBand
                // Slice 2's transient half: bytes this peer could not read as
                // entries, and a slug row that has not projected here yet.
                // `app_bundle_cannot_boot` and `app_slug_not_bound_to_channel`
                // are facts about the release and the slug's own declaration,
                // so they are terminal.
                | RefusalReason::AppBundleNotJudged
                | RefusalReason::AppSlugRowAbsent
                // The conductor may simply not hold the root or the
                // declaration yet.
                | RefusalReason::RootAuthorUnreported
        )
    }
}

/// A refusal with its evidence. The `reason` is what the metric counts; the
/// payload is what the operator reads on `/admin/adoption`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdoptionRefusal {
    /// Metric-safe label — `reason.label()`, flattened so the JSON is readable
    /// without a lookup table.
    pub reason: String,
    /// Human-readable evidence. Never load-bearing for a decision.
    pub detail: String,
    /// Which arm refused.
    pub arm: String,
    /// Whether a later sweep could change this without a new release.
    pub transient: bool,
    #[serde(skip)]
    reason_code: RefusalReason,
}

impl AdoptionRefusal {
    pub fn new(reason: RefusalReason, detail: impl Into<String>) -> Self {
        Self {
            reason: reason.label().to_string(),
            detail: detail.into(),
            arm: reason.arm().label().to_string(),
            transient: reason.is_transient(),
            reason_code: reason,
        }
    }

    /// The typed reason. Read this, never the `reason` string — the string is
    /// the wire/metric projection, the code is the decision.
    pub fn reason_code(&self) -> RefusalReason {
        self.reason_code
    }

    /// Force this refusal terminal on the RETRY axis, keeping its reason.
    ///
    /// [`RefusalReason::is_transient`] is the reason's default answer, and for
    /// `apply_failed` that default is "transient" because most apply mechanics
    /// (a conductor error, an IO error) really may work next sweep. One case
    /// under that reason is not like the others: a hot-swap the conductor
    /// REFUSED for DNA-lineage reasons will be refused identically forever —
    /// only a new release changes it — so retrying it on the transient ladder
    /// is hammering a wall. Overriding the axis without inventing a parallel
    /// reason keeps the metric cardinality (and the operator's cure lookup)
    /// exactly where it was.
    pub fn non_transient(mut self) -> Self {
        self.transient = false;
        self
    }
}

impl std::fmt::Display for AdoptionRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.reason, self.detail)
    }
}

impl std::error::Error for AdoptionRefusal {}

/// Manifest fixtures shared by more than one child module's tests.
///
/// Lives here rather than in whichever module happened to need it first: a
/// `happ-lineage` manifest is read by the path-evidence fetch, by the lineage
/// vehicle, and by the floor, and three private copies of it would drift into
/// three different ideas of what a lineage release looks like.
#[cfg(test)]
pub(crate) mod test_support {
    use super::*;
    use std::collections::BTreeMap;

    /// The DNA hash a mesh peer runs BEFORE the crossing.
    pub const INSTALLED_NR: &str = "uhC0kiK2ZWeqhFWCEPyYngFb51yBMWXaSCrUZoL8g5ubbbPIa84yR";
    /// The DNA hash a `happ-lineage` release crosses TO.
    pub const V2_NR: &str = "uhC0knBUbHoWC8FJowoRoWD8s7bA16J7PglOU3shVv5UTG79BG16Q";
    /// The commitment a lineage manifest's `adoptionDiscipline.path` names.
    ///
    /// A REAL entry hash, computed rather than spelled, because
    /// `path_evidence::fetch_path_evidence` now refuses an unaddressable path
    /// cid as `Absent` before it ever dials (Task 16 hardening 4). A
    /// hand-written `uhCEkLineagePathCommitment` is not an address, so a
    /// fixture carrying one would have silently exercised the refusal arm in
    /// every test that meant to exercise the read.
    pub fn lineage_path_cid() -> String {
        holochain_types::prelude::EntryHash::from_raw_32(vec![0x7E; 32]).to_string()
    }
    /// The role the MVP rehearsal crosses (spec §4.1).
    pub const ROLE: &str = "node_registry";

    /// Read the shipped coordinator-bundle fixture and reshape it — the same
    /// two-independent-sources discipline `verify`'s own tests use: the
    /// envelope, provenance and reach come off disk, so a schema change breaks
    /// this rather than being mirrored by it.
    fn from_fixture() -> ReleaseManifest {
        const FIXTURE: &str =
            "../../genesis/a2o/scripts/__tests__/fixtures/release-manifest-coordinator-bundle.json";
        let text = std::fs::read_to_string(FIXTURE)
            .unwrap_or_else(|e| panic!("fixture {FIXTURE} unreadable: {e}"));
        let body: serde_json::Value = serde_json::from_str(&text).expect("fixture is JSON");
        verify::verify_shape(&body).expect("fixture is a legal manifest")
    }

    /// A `happ-lineage` manifest whose one role declares the crossing
    /// [`INSTALLED_NR`] → [`V2_NR`], with a path naming [`lineage_path_cid`].
    pub fn lineage_manifest() -> ReleaseManifest {
        let mut m = from_fixture();
        m.artifact_class = ArtifactClass::HappLineage;
        let mut roles = BTreeMap::new();
        roles.insert(
            ROLE.to_string(),
            RoleBinding {
                dna_hash: V2_NR.to_string(),
                coordinator_wasm_hashes: vec!["uhCEkTargetWasm".to_string()],
                coordinator_zomes: None,
                migrate_from: Some(INSTALLED_NR.to_string()),
                lineage: Some(vec![INSTALLED_NR.to_string()]),
                // Task 17b: the shared lineage fixture declares NO root, so
                // every test that does not opt in exercises the `Undeclared`
                // branch — the state every peer is in today.
                constitution_root: None,
            },
        );
        m.applies_to = AppliesTo {
            roles,
            ..AppliesTo::default()
        };
        m.adoption_discipline.path = Some(crate::services::release_attestation::PathRef {
            commitment_cid: lineage_path_cid(),
        });
        m
    }

    /// A lineage manifest declaring TWO crossings — the shape the vehicle
    /// refuses before installing anything, because a failure part-way through
    /// would leave the first role's window already open.
    pub fn lineage_manifest_with_two_crossings() -> ReleaseManifest {
        let mut m = lineage_manifest();
        let mut second = m.applies_to.roles[ROLE].clone();
        second.dna_hash = "uhC0kSecondRoleV2Hash".to_string();
        m.applies_to.roles.insert("lamad".to_string(), second);
        m
    }

    /// The same manifest with the crossing REMOVED — a `happ-lineage` release
    /// whose roles declare no `migrateFrom`, which the vehicle refuses.
    pub fn lineage_manifest_without_migrate_from() -> ReleaseManifest {
        let mut m = lineage_manifest();
        for binding in m.applies_to.roles.values_mut() {
            binding.migrate_from = None;
        }
        m
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use seam_contracts::{assert_reason_labels_conformant, assert_reason_labels_stable};

    /// **C8.** Every reason projects to a distinct, metric-safe label. A
    /// duplicate would silently merge two outcomes into one series — how a
    /// correct refusal and a substrate failure end up in the same bucket.
    #[test]
    fn refusal_reason_labels_are_conformant() {
        assert_reason_labels_conformant::<RefusalReason>();
        assert_reason_labels_conformant::<DecisionArm>();
    }

    /// The label set is a dashboard contract: pinning it makes a rename a
    /// deliberate act with a failing test attached, not a silent series break.
    #[test]
    fn refusal_reason_labels_are_stable() {
        assert_reason_labels_stable::<RefusalReason>(&[
            "manifest_absent",
            "manifest_undecodable",
            "manifest_schema_invalid",
            "channel_id_mismatch",
            "mode_not_permitted",
            "artifact_unavailable",
            "artifact_length_mismatch",
            "artifact_digest_mismatch",
            "installed_reality_unknown",
            "role_not_installed",
            "dna_lineage_mismatch",
            "coordinator_lineage_mismatch",
            "wire_epoch_unsupported",
            "additive_floor_broken",
            "lineage_parent_mismatch",
            "lineage_unverifiable",
            "builder",
            "threshold_unchecked",
            "threshold_unmet",
            "threshold_evidence_degraded",
            "conductor_unavailable",
            "no_vehicle_for_class",
            "apply_not_permitted",
            "deferred_backpressure",
            "apply_failed",
            "binary_stakes_not_simulacra",
            "bootstrap_out_of_band",
            "config_knob_boot_only",
            "runtime_config_unwatched",
            "apply_payload_unusable",
            "path_not_notarized",
            "path_revoked",
            "quorum_unmet",
            "root_mismatch",
            "app_bundle_cannot_boot",
            "app_bundle_not_judged",
            "app_slug_row_absent",
            "app_slug_not_bound_to_channel",
            "root_author_unpinned",
            "root_author_mismatch",
            "root_author_unreported",
            "declarer_without_standing",
        ]);
        assert_reason_labels_stable::<DecisionArm>(&["watch", "fetch", "verify", "apply"]);
    }

    /// **Task 8.** `GET /admin/adoption` renders `refusal.reason` straight
    /// off `AdoptionRefusal::new` (`reason.label().to_string()`) — the same
    /// field the a2o path-refusal story quotes verbatim (underscores
    /// normalised to spaces by the a2o step). `refusal_reason_labels_are_stable`
    /// above pins the `label()` constants; this pins that the CONSTRUCTED
    /// refusal actually carries them on the field the report serializes.
    #[test]
    fn admin_adoption_names_the_path_and_lineage_refusal_reasons_verbatim() {
        for (reason, expected) in [
            (RefusalReason::PathNotNotarized, "path_not_notarized"),
            (RefusalReason::PathRevoked, "path_revoked"),
            (RefusalReason::QuorumUnmet, "quorum_unmet"),
            (RefusalReason::RootMismatch, "root_mismatch"),
            (RefusalReason::DnaLineageMismatch, "dna_lineage_mismatch"),
        ] {
            let refusal = AdoptionRefusal::new(reason, "detail");
            assert_eq!(refusal.reason, expected);
        }
    }

    /// The two non-refusal reason labels are distinct from each other and from
    /// every refusal label. `already_current` sharing a bucket with `ok` would
    /// report a CONVERGED fleet as a continuously-applying one — which is
    /// exactly the reading that makes an apply-rate panel useless.
    #[test]
    fn the_non_refusal_reason_labels_never_collide_with_a_refusal() {
        assert_ne!(REASON_OK, REASON_IDLE);
        assert_ne!(REASON_OK, REASON_ALREADY_CURRENT);
        assert_ne!(REASON_IDLE, REASON_ALREADY_CURRENT);
        assert_ne!(REASON_OK, REASON_AWAITING_PROMOTION);
        assert_ne!(REASON_IDLE, REASON_AWAITING_PROMOTION);
        assert_ne!(REASON_ALREADY_CURRENT, REASON_AWAITING_PROMOTION);
        assert_ne!(REASON_OK, REASON_AWAITING_DECLARATION);
        assert_ne!(REASON_IDLE, REASON_AWAITING_DECLARATION);
        assert_ne!(REASON_ALREADY_CURRENT, REASON_AWAITING_DECLARATION);
        assert_ne!(REASON_AWAITING_PROMOTION, REASON_AWAITING_DECLARATION);
        for reason in RefusalReason::ALL {
            let label = reason.label();
            assert_ne!(label, REASON_OK);
            assert_ne!(label, REASON_IDLE);
            assert_ne!(label, REASON_ALREADY_CURRENT);
            assert_ne!(label, REASON_AWAITING_PROMOTION);
            assert_ne!(label, REASON_AWAITING_DECLARATION);
        }
    }

    /// A terminal refusal and a transient one must not share a retry posture.
    /// The DNA-line refusal is the canonical terminal case: only a NEW release
    /// can change it, so a controller that keeps re-fetching for it is burning
    /// a conductor on a decided question.
    #[test]
    fn the_dna_line_refusal_is_terminal_and_absence_is_not() {
        assert!(!RefusalReason::DnaLineageMismatch.is_transient());
        assert!(!RefusalReason::AdditiveFloorBroken.is_transient());
        assert!(RefusalReason::ArtifactUnavailable.is_transient());
        assert!(RefusalReason::InstalledRealityUnknown.is_transient());
        assert!(RefusalReason::ThresholdUnchecked.is_transient());
    }

    /// A refusal carries its arm so the metric cannot be labelled at the call
    /// site — the pairing is a property of the reason, not of who emitted it.
    #[test]
    fn every_refusal_names_the_arm_it_can_come_from() {
        for reason in RefusalReason::ALL {
            let refusal = AdoptionRefusal::new(*reason, "fixture");
            assert_eq!(refusal.arm, reason.arm().label());
            assert_eq!(refusal.reason_code(), *reason);
        }
    }

    /// **T4.** The apply arm is now REACHABLE — the inverse of T3's assertion
    /// that no refusal could claim it. Every one of the four arms must have at
    /// least one reason that can be emitted from it, or the arm vocabulary
    /// carries a name with no code behind it (the false-green the pre-touch
    /// discipline exists to deny, pointing the other way).
    #[test]
    fn every_decision_arm_has_at_least_one_reachable_refusal() {
        for arm in DecisionArm::ALL {
            assert!(
                RefusalReason::ALL.iter().any(|r| r.arm() == *arm),
                "arm {:?} names no refusal that can be emitted from it",
                arm
            );
        }
    }

    /// The apply arm's transient/terminal split is a COST decision, and it is
    /// deliberately asymmetric: a pressure deferral or a failed mechanism may
    /// cure itself, while a stakes declaration, an operator gate, or a key the
    /// manifest names does not — those park at the ladder's ceiling instead of
    /// spending four more sweeps climbing to it.
    #[test]
    fn the_apply_arms_retry_posture_splits_substrate_from_declaration() {
        assert!(RefusalReason::DeferredBackpressure.is_transient());
        assert!(RefusalReason::ApplyFailed.is_transient());
        assert!(RefusalReason::BootstrapOutOfBand.is_transient());

        assert!(!RefusalReason::BinaryStakesNotSimulacra.is_transient());
        assert!(!RefusalReason::ApplyNotPermitted.is_transient());
        assert!(!RefusalReason::ConfigKnobBootOnly.is_transient());
        assert!(!RefusalReason::NoVehicleForClass.is_transient());
        assert!(!RefusalReason::RuntimeConfigUnwatched.is_transient());
        assert!(!RefusalReason::ApplyPayloadUnusable.is_transient());
    }

    /// **Slice 2.** A browser zip that cannot boot is a fact about the bytes
    /// (terminal); one this peer could not judge is a fact about us
    /// (transient). A slug row that has not projected yet heals on its own; a
    /// slug that never chose this channel does not.
    #[test]
    fn the_app_bundle_refusals_split_the_bytes_from_the_substrate() {
        assert!(!RefusalReason::AppBundleCannotBoot.is_transient());
        assert!(RefusalReason::AppBundleNotJudged.is_transient());
        assert!(RefusalReason::AppSlugRowAbsent.is_transient());
        assert!(!RefusalReason::AppSlugNotBoundToChannel.is_transient());
        assert_eq!(
            RefusalReason::AppBundleCannotBoot.arm(),
            DecisionArm::Verify
        );
        assert_eq!(
            RefusalReason::AppSlugNotBoundToChannel.arm(),
            DecisionArm::Apply
        );
    }

    /// **Slice 2 wire floor.** An app-bundle artifact and binding round-trip
    /// through the mirror, and a non-app manifest serialises WITHOUT the new
    /// fields — so a peer one build behind reads every existing class
    /// byte-for-byte as before.
    #[test]
    fn app_bundle_fields_are_additive_on_the_wire() {
        let art: Artifact = serde_json::from_value(serde_json::json!({
            "blobCid": elohim_epr::address::compute_bytes_cid(b"b.zip").to_string(),
            "bytes": 3, "profile": { "epoch": 0 }, "filename": "b.zip",
            "app": "lamad-spa", "kind": "server"
        }))
        .expect("an app-bundle artifact decodes");
        assert_eq!(art.app.as_deref(), Some("lamad-spa"));
        assert_eq!(art.kind, Some(AppArtifactKind::Server));

        let plain: Artifact = serde_json::from_value(serde_json::json!({
            "blobCid": elohim_epr::address::compute_bytes_cid(b"c.wasm").to_string(),
            "bytes": 3, "profile": { "epoch": 0 }, "filename": "c.wasm"
        }))
        .expect("an artifact without app fields still decodes");
        let wire = serde_json::to_value(&plain).unwrap();
        assert!(wire.get("app").is_none() && wire.get("kind").is_none());
        let applies = serde_json::to_value(AppliesTo::default()).unwrap();
        assert!(
            applies.get("apps").is_none(),
            "an empty apps map stays off the wire"
        );
    }
}
