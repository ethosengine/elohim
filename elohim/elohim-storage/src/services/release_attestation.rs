//! Release soak/build attestations — the evidence leg that moves a release
//! from *staging* to *earned*.
//!
//! Spec: `genesis/docs/superpowers/specs/2026-09-01-runtime-artifacts-elected-content-design.md`
//! §5 (BuildAttestation / SoakAttestation). Atom:
//! `genesis/data/timeline/backlog/task-release-soak-attestation-rail.md`.
//!
//! Two public functions, both consumed by the adoption controller: T3 calls
//! [`count_qualifying_attestations`] in its threshold arm, T4 calls
//! [`author_soak_attestation`] post-apply. Both compose against the structs in
//! this module, never against storage tables.
//!
//! ## The DNA-hash constraint this module is shaped by
//!
//! The generated `ATTESTATION_KINDS` list is compiled INTO the integrity zome
//! (`content_store_integrity::attestation_validator` floor 1 +
//! `generated_attestation_kinds.rs`). A NEW attestation kind is therefore a
//! DNA-hash move — a network event, not a deploy. Proven live on the household
//! mesh 2026-09-01: `attestation:release-soak` is refused with
//! `unknown_attestation_subtype`.
//!
//! So release attestations RIDE an existing kind. The chosen kind is
//! [`RIDDEN_ATTESTATION_KIND`] = `attestation:device-health` (infrastructure
//! pillar). Rationale:
//!
//! - **The payload axis fits exactly.** device-health's declared metadata is a
//!   health metric summarised over an observation window
//!   (`device_id`, `health_metric`, `period_start`, `period_end`,
//!   `sample_count`, `summary_value`) — which is precisely a soak window.
//! - **The reading it produces is honest**: "device D reports availability over
//!   window [start,end], while running the release this attestation is anchored
//!   to." The subject anchor is the release; `device_id` names the device.
//! - **Its live reader cannot be poisoned.** The only consumer of
//!   `attestation:device-health` (`infrastructure` zome, ~lib.rs:821) reads
//!   `get_attestations_for_subject(doorway_id, …)` — keyed on a DEVICE cid.
//!   Release attestations anchor on a RELEASE cid, so the two streams never
//!   intersect.
//! - **The rejected alternative** was `attestation:content-quality`: its subject
//!   axis is right (a release manifest is a `Content` entry) but it is a
//!   *reach-grant* attestation with a closed `quality_dimension` enum, and it
//!   HAS a live consumer that renders verification badges
//!   (`app/lamad/.../data-loader.service.ts` `listBySubject(contentId,
//!   'attestation:content-quality')`). Riding it would make release soak
//!   evidence surface as content-verification badges to learners. That is
//!   semantic violence with a user-visible blast radius; device-health has
//!   none.
//!
//! The residual strain: the infrastructure manifest declares
//! `subject_kinds: ["device"]` while we anchor on a release CID. Nothing
//! enforces `subject_kinds` today (floors 2/3/4 are `TODO(C.3)`), and the
//! §11.1 constitutional DNA batch is where first-class
//! `attestation:soak` / `attestation:build-provenance` kinds belong.
//!
//! ## Where the discriminator and context live
//!
//! Inside `metadata_json`, under `proof_evidence` — NOT under
//! `evidence_json.summary_metric`. Three reasons, in order of force:
//!
//! 1. `proof_evidence` is *semantically* the right home: probe results are the
//!    evidence, `buildInfo` is the provenance of what was proven, `outcome` is
//!    the verdict.
//! 2. Integrity floor 8 validates `proof_evidence.class` and its required
//!    material, so our shape passes a LIVE validator floor rather than an
//!    unenforced one (proven on the mesh: `class: "audit"` without
//!    `merkle_root` is refused with `floor8_failed`).
//! 3. It keeps `evidence_json.summary_metric` conformant to the ridden kind's
//!    declared metadata schema (`device-health-metadata.schema.json`, which is
//!    `additionalProperties: false`), so a real device-health reader that ever
//!    encounters one of these rows sees a well-formed device-health summary.
//!
//! ## Why this module reads through the CONDUCTOR, not the local projection
//!
//! The `attestations` SQL table looks like the obvious source — it carries
//! `proof_evidence_json` verbatim and is indexed by `subject_cid`. It is NOT
//! usable as the threshold reader's source because issuer provenance must be
//! read from the conductor. Older storage versions allowed backfill to re-author
//! an attestation from a SQL row. On the 2026-09-01 household probe, three
//! projected attestations on `jessica` named the local issuer. Historical rows
//! can still carry that attribution after upgrading.
//!
//! The reader goes to the conductor for BOTH halves and cross-checks them:
//!
//! 1. `content_store::get_attestations_for_subject(release_cid)` walks the
//!    `AttestationToSubject` links and yields the AUTHENTICATED `(cid, issuer)`
//!    pairs — the links are only ever created inside `issue_attestation`, so a
//!    re-authored copy has no link and cannot appear here.
//! 2. `content_store::get_content_by_id("attest-{kind}-{issuer}-{subject}")`
//!    yields the full `Content` — `author_id` plus `metadata_json` with the
//!    context. The subject-bearing key prevents one release from shadowing
//!    another release by the same issuer and kind.
//! 3. The two must AGREE (`content.author_id == link issuer`) and the entry's
//!    own `subject_cid` / `proof_evidence.releaseCid` must both name the
//!    release under test.
//!
//! Step 3 keeps the reader **fail-closed**: a laundered copy fails the author
//! check, and stale/legacy entries that resolve to a different release fail the
//! release check. Neither can inflate a count; both can only deflate one — which is why
//! [`QualifyingEvidence`] reports `provenance_mismatched` and `unresolved`
//! alongside `qualifying`, so a caller can never read an under-count as a real
//! evidence deficit.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::conductor_admission::AdmissionClass;
use crate::hc_client::HcClient;

/// Zome hosting the attestation coordinator (the `lamad` role's cell — the same
/// zome [`crate::services::conductor_writes`] addresses).
const ZOME_NAME: &str = "content_store";

/// The existing generated attestation kind release attestations ride.
/// See the module docs for the choice rationale; a NEW kind moves the DNA hash.
pub const RIDDEN_ATTESTATION_KIND: &str = "attestation:device-health";

/// `metadata_json.proof_evidence.kind` discriminator for a soak attestation.
pub const SOAK_DISCRIMINATOR: &str = "release-soak";

/// `metadata_json.proof_evidence.kind` discriminator for a build attestation.
/// Authored by the same rail (the builder's own evidence), and deliberately
/// NOT counted toward a promotion threshold — see [`count_qualifying_attestations`].
pub const BUILD_DISCRIMINATOR: &str = "release-build";

/// The `health_metric` a soak window reports on the ridden kind's metadata
/// schema. `availability` is the enum member that means "did it stay up".
const SOAK_HEALTH_METRIC: &str = "availability";

/// Ceiling on the per-issuer entry resolves one threshold read will make.
///
/// A `call_zome` cannot be cancelled — a caller-side timeout abandons the call
/// while the conductor keeps executing it, still holding the read permit. So
/// the work is SIZED before any call is made: attesters beyond this ceiling are
/// reported as `unresolved` (an honest partial, never a failure) and the next
/// sweep picks them up. A release's canary set is single-digit by design
/// (spec §5 head-plane cost), so this ceiling is slack, not a cap on ambition.
const MAX_RESOLVES_PER_SWEEP: usize = 32;

// ---------------------------------------------------------------------------
// Typed refusals (spec §6 step 5 — every arm carries a typed reason)
// ---------------------------------------------------------------------------

/// Why a release-attestation operation refused. Every variant is a *reason*, so
/// the adoption controller can attach a per-decision metric without re-deriving
/// the cause from a string.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TypedRefusal {
    #[error("release_cid_empty: a release attestation must name the release it attests")]
    ReleaseCidEmpty,

    #[error("soak_context_incomplete: {field} is required to author a soak attestation")]
    SoakContextIncomplete { field: &'static str },

    #[error(
        "proof_evidence_incomplete: class '{class}' requires '{material}' \
         (integrity floor 8 would refuse this commit)"
    )]
    ProofEvidenceIncomplete {
        class: &'static str,
        material: &'static str,
    },

    #[error("conductor_unavailable: {0}")]
    ConductorUnavailable(String),

    #[error("conductor_refused: {0}")]
    ConductorRefused(String),

    #[error("wire_decode_failed: {0}")]
    WireDecodeFailed(String),
}

// ---------------------------------------------------------------------------
// Context
// ---------------------------------------------------------------------------

/// Handles the two public functions need. T3/T4 already hold an [`HcClient`];
/// both halves of this module are conductor-sourced (see the module docs on why
/// the local projection is not the reader's source), so this carries nothing
/// else.
pub struct ReleaseAttestationCtx {
    pub hc: Arc<HcClient>,
}

impl ReleaseAttestationCtx {
    pub fn new(hc: Arc<HcClient>) -> Self {
        Self { hc }
    }
}

/// One probe run inside the soak window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeResult {
    pub name: String,
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl ProbeResult {
    pub fn green(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ok: true,
            detail: None,
        }
    }
    pub fn red(name: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ok: false,
            detail: Some(detail.into()),
        }
    }
}

/// The context that makes a release attestation worth reading — the reason the
/// spec calls this evidence *context-bearing*. Two peers' different experiences
/// of the same release are information (rakia stage-2-canopy), and archetype +
/// region are what let a regional channel elect the head that FITS while the
/// commons head holds the envelope.
///
/// Populate with [`SoakContext::from_runtime`], which reads the same sources
/// boot registration does (`Config.device_archetype` / `household_id` /
/// `node_role` / `region`) plus the runtime passport's own build info.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoakContext {
    /// `runtime:<artifact-class>:<network>:<channel-name>` — the channel whose
    /// head this release is a version under.
    pub channel_id: String,
    /// This node's own device/agent cid. Lands in the ridden kind's required
    /// `device_id` metadata field.
    pub device_id: String,
    /// `Config.device_archetype` — the diversity axis a later threshold can
    /// require (spec §11.2), carried now so that becomes additive.
    pub device_archetype: String,
    /// Archetype capability level (`devices.json`), 0 when unknown.
    pub capability_level: i32,
    /// `Config.region` — the other diversity axis.
    pub region: Option<String>,
    pub household_id: Option<String>,
    pub node_role: Option<String>,
    /// The RUNNING binary's own build info — never the pin tag. Closes the
    /// base-vs-fork axis the conductor-pin-ships-base-binary incident opened.
    pub build_info: BuildInfoRef,
    /// RFC3339. Floor 5's parser accepts `YYYY-MM-DDTHH:MM:SS` + `Z`/offset.
    pub window_start: String,
    pub window_end: String,
}

/// The subset of the runtime passport's build info a release attestation
/// carries. A local mirror rather than a dependency, so the seam stays explicit
/// (the convention `conductor_writes::CollectiveWire` uses).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildInfoRef {
    pub version: String,
    pub commit: String,
    pub service: String,
}

impl From<&elohim_compute::BuildInfo> for BuildInfoRef {
    fn from(b: &elohim_compute::BuildInfo) -> Self {
        Self {
            version: b.version.clone(),
            commit: b.commit.clone(),
            service: b.service.clone(),
        }
    }
}

impl SoakContext {
    /// Populate from the same runtime sources boot registration reads.
    ///
    /// `capability_level` is passed in rather than re-derived: the archetype
    /// fixture loader in
    /// [`crate::services::boot_registration`] is private, and the value it
    /// resolved is already on this node's `stewarded_nodes` row. Callers that
    /// have neither pass `0` — the field is a diversity hint, never a gate.
    pub fn from_runtime(
        config: &crate::config::Config,
        channel_id: impl Into<String>,
        device_id: impl Into<String>,
        capability_level: i32,
        build: &elohim_compute::BuildInfo,
        window_start: impl Into<String>,
        window_end: impl Into<String>,
    ) -> Self {
        Self {
            channel_id: channel_id.into(),
            device_id: device_id.into(),
            device_archetype: config
                .device_archetype
                .clone()
                .unwrap_or_else(|| "unknown".to_string()),
            capability_level,
            region: config.region.clone(),
            household_id: config.household_id.clone(),
            node_role: config.node_role.clone(),
            build_info: BuildInfoRef::from(build),
            window_start: window_start.into(),
            window_end: window_end.into(),
        }
    }

    fn validate(&self) -> Result<(), TypedRefusal> {
        for (field, value) in [
            ("channelId", self.channel_id.as_str()),
            ("deviceId", self.device_id.as_str()),
            ("deviceArchetype", self.device_archetype.as_str()),
            ("windowStart", self.window_start.as_str()),
            ("windowEnd", self.window_end.as_str()),
        ] {
            if value.trim().is_empty() {
                return Err(TypedRefusal::SoakContextIncomplete { field });
            }
        }
        Ok(())
    }
}

/// The verdict a soak window reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SoakVerdict {
    Pass,
    Fail,
}

impl SoakVerdict {
    fn as_str(self) -> &'static str {
        match self {
            SoakVerdict::Pass => "pass",
            SoakVerdict::Fail => "fail",
        }
    }
}

/// What the soak observed. A FAILING soak is still authored — the refusal and
/// the evidence behind it are what feed contest/revert (spec §6 step 5) — it
/// simply never qualifies toward a promotion threshold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoakOutcome {
    pub verdict: SoakVerdict,
    pub probe_results: Vec<ProbeResult>,
    pub note: Option<String>,
}

impl SoakOutcome {
    pub fn pass(probe_results: Vec<ProbeResult>) -> Self {
        Self {
            verdict: SoakVerdict::Pass,
            probe_results,
            note: None,
        }
    }
    pub fn fail(probe_results: Vec<ProbeResult>, note: impl Into<String>) -> Self {
        Self {
            verdict: SoakVerdict::Fail,
            probe_results,
            note: Some(note.into()),
        }
    }
    fn green_count(&self) -> usize {
        self.probe_results.iter().filter(|p| p.ok).count()
    }
}

/// What an authored attestation is addressed by. Mirrors the coordinator's
/// `AttestationOutput`; `cid` is the entry's `EntryHash`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttestationRef {
    pub cid: String,
    pub attestation_kind: String,
    pub subject_cid: String,
    pub issuer_cid: String,
}

// ---------------------------------------------------------------------------
// Adoption discipline — C1 is enforced by the type, not by remembering
// ---------------------------------------------------------------------------

/// The channel's declared discipline, exactly as it appears in a release
/// manifest's `adoptionDiscipline` block (T1's schema). Deserializes straight
/// from that JSON.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelAdoptionDiscipline {
    /// How long a canary must run clean before its attestation counts.
    pub soak_secs: u64,
    /// How many QUALIFYING attestations earn promotion.
    pub attestation_threshold: u32,
    /// Canary ordering — carried through for T3; not read by this module.
    #[serde(default)]
    pub canary_order: Vec<String>,
    /// **Rung 6.** The notarized migrates-lineage commitment a `happ-lineage`
    /// release crosses the DNA line under. `None` for every other artifact
    /// class; required for `happ-lineage` —
    /// `crate::services::release_adoption::verify::verify_path` refuses
    /// `ManifestSchemaInvalid` on a `happ-lineage` release that omits it.
    #[serde(default)]
    pub path: Option<PathRef>,
}

/// A pointer at the one notarized commitment `adoptionDiscipline.path` names.
/// The evidence itself (`PathEvidence`) is fetched by the caller and never
/// held here — this struct rides the manifest; the evidence rides the
/// `VerifyInput`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PathRef {
    pub commitment_cid: String,
}

mod builder;

impl ChannelAdoptionDiscipline {
    /// **C1.** Bind this channel discipline to ONE release by naming that
    /// release's authenticated version signer.
    ///
    /// This is the only way to construct an [`AdoptionDiscipline`], and the
    /// reader takes nothing else — so the builder exclusion cannot be forgotten
    /// at a call site. A builder's own attestation never suffices to earn its
    /// release; making that a type obligation rather than a remembered step is
    /// the whole point.
    fn for_release(&self, release_cid: &str, builder_agent: String) -> AdoptionDiscipline {
        AdoptionDiscipline {
            soak_secs: self.soak_secs,
            attestation_threshold: self.attestation_threshold,
            canary_order: self.canary_order.clone(),
            release_cid: release_cid.to_owned(),
            excluded_agents: vec![builder_agent],
        }
    }
}

/// A channel discipline bound to one release. Construct via
/// `ChannelAdoptionDiscipline::for_signed_release`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdoptionDiscipline {
    release_cid: String,
    pub soak_secs: u64,
    pub attestation_threshold: u32,
    pub canary_order: Vec<String>,
    /// Agents whose attestations never qualify. Always contains the release's
    /// builder (C1); a channel ceremony may add more later.
    excluded_agents: Vec<String>,
}

impl AdoptionDiscipline {
    pub fn excluded_agents(&self) -> &[String] {
        &self.excluded_agents
    }
    /// The release's builder as a signer. C1 excludes the builder's PRINCIPAL,
    /// so every key that resolves to the builder is excluded, not only this
    /// one. The signed release record supplies the key.
    pub fn builder(&self) -> Signer {
        // `for_release` puts the builder first, and nothing removes it.
        Signer::HolochainAgent(self.excluded_agents.first().cloned().unwrap_or_default())
    }

    fn tally(&self, verdicts: Vec<Verdict>) -> QualifyingEvidence {
        // SHADOW (F6-k1, ruling question 5): today's count decides; S2's reading
        // rides beside it until a real agent-to-principal read exists and the
        // steward switches.
        tally(
            verdicts,
            self.attestation_threshold,
            &self.release_cid,
            &self.builder(),
            &EachSignerIsItsOwnPrincipal,
            Some(&NoStandingRead),
        )
    }

    fn excludes(&self, agent: &str) -> bool {
        self.excluded_agents.iter().any(|a| a == agent)
    }
    /// Add a further exclusion (e.g. a contested peer). The builder exclusion
    /// established at construction is never removable.
    pub fn also_excluding(mut self, agent: impl Into<String>) -> Self {
        self.excluded_agents.push(agent.into());
        self
    }
}

/// What the threshold reader found. `qualifying` is the number the controller
/// gates on; every other field exists so an under-count is never mistaken for a
/// real evidence deficit.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QualifyingEvidence {
    /// Distinct non-excluded agents with a PASSING soak attestation naming this
    /// release. This is the promotion number.
    pub qualifying: u32,
    /// Every release attestation seen for this release, qualifying or not.
    pub total: u32,
    /// Diversity axis — `qualifying` broken down by attester archetype. Carried
    /// now so a diversity threshold (spec §11.2) is purely additive.
    pub by_archetype: BTreeMap<String, u32>,
    /// Excluded by C1 (or a further channel exclusion).
    pub builder_excluded: u32,
    /// Attestations that failed their soak. Not a deficit — evidence.
    pub failed: u32,
    /// Link-walk issuer disagreed with the entry's `author_id`: a re-authored /
    /// laundered copy. Never counted; surfaced so the deficit is legible.
    pub provenance_mismatched: u32,
    /// The link walk named an attestation this conductor could not resolve to a
    /// release-bearing entry (id collision, or not yet gossiped in).
    pub unresolved: u32,
    /// The threshold this evidence was measured against.
    pub threshold: u32,
    /// Passing attestations whose signer did not resolve to a principal, by
    /// [`Uncounted`] reason. Each counts zero under its own reason (S2). Not a
    /// substrate gap, so it does not make the count degraded.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub uncounted: BTreeMap<String, u32>,
    /// Set when the whole count was refused: the builder's own principal did
    /// not resolve (S9), so nobody can be excluded and nothing may count. A
    /// refused count never meets a threshold, even a threshold of zero.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused: Option<String>,
    /// The label of the [`StandingResolver`] that produced `qualifying`.
    #[serde(default)]
    pub resolver: String,
    /// What a second resolver would have counted from the same records. It
    /// decides nothing; it shows the gap before anyone switches resolvers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standing_shadow: Option<StandingShadow>,
}

/// A shadow reading of the same records through another resolver. It never
/// feeds [`QualifyingEvidence::threshold_met`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StandingShadow {
    /// The shadow resolver's label.
    pub resolver: String,
    /// Distinct principals the shadow resolver would have counted.
    pub qualifying: u32,
    /// Records the shadow resolver excluded as the builder's.
    pub builder_excluded: u32,
    /// Records the shadow resolver could not count, by reason.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub uncounted: BTreeMap<String, u32>,
    /// The shadow resolver's refusal of the whole count, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused: Option<String>,
}

impl QualifyingEvidence {
    /// Whether promotion is earned. Deliberately a method and not a stored
    /// field: the comparison is the controller's decision, not the reader's.
    /// A refused count (an unresolved builder) is never met.
    pub fn threshold_met(&self) -> bool {
        self.refused.is_none() && self.qualifying >= self.threshold
    }
    /// True when the count is provably incomplete — the honest signal that a
    /// "not enough evidence" verdict may be a substrate problem, not a real one.
    pub fn is_degraded(&self) -> bool {
        self.provenance_mismatched > 0 || self.unresolved > 0
    }
}

// ---------------------------------------------------------------------------
// Counting principals, not agent keys (station F6-k1)
// ---------------------------------------------------------------------------
//
// One human with two devices and an agent holds three Holochain agent keys.
// Counted by key, that human is three voices toward a promotion threshold.
// The count therefore keys voices on the PRINCIPAL a signer resolves to, read
// through a [`StandingResolver`]. The interface is section 5 of
// `genesis/docs/superpowers/specs/2026-12-18-standing-read-claude-ruling-review.md`,
// as ruled by the steward on 2026-12-18 (rulings S2, S5, S9; question 5).
//
// No agent-to-principal read exists yet. A resolver that resolves nothing
// would turn every promotion into `qualifying = 0`, so the reader runs in
// SHADOW: the deciding resolver is [`EachSignerIsItsOwnPrincipal`], which
// reproduces the agent-key count exactly, and [`NoStandingRead`] reports what
// S2 would count beside it. Switching the deciding resolver is the steward's
// word.

/// The space a release promotion's standing is read in. Ruling 1 fixes the
/// space by the release channel's declared `adoptionDiscipline`, never by the
/// act; until that block names a space, the reader names the discipline.
pub const RELEASE_PROMOTION_SPACE: &str = "release-channel:adoption-discipline";

/// Which namespace a signer is in. Never compared across variants by string.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Signer {
    /// `ed01…` multikey hex, as `epr peer verdicts` prints it.
    BritKey(String),
    /// `did:key:…`.
    Device(String),
    /// `uhCAk…`, as the attestation link walk yields it.
    HolochainAgent(String),
}

impl Signer {
    /// The namespace tag and the key, kept apart so no caller compares keys
    /// across namespaces.
    fn parts(&self) -> (&'static str, &str) {
        match self {
            Signer::BritKey(k) => ("brit", k),
            Signer::Device(k) => ("device", k),
            Signer::HolochainAgent(k) => ("agent", k),
        }
    }
}

/// The principal a signer counts as: a chain root (native) or an identity root
/// (DNA).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Principal(pub String);

/// Why one record counts zero. Each is a per-record reason, never a refusal of
/// the whole count (that is [`CountRefusal`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Uncounted {
    UnboundSigner,
    DeviceNotInRoster,
    Contested,
    NoAgentBinding,
    NotAMember,
    UnauthenticatedMembership,
    SpaceMismatch,
    Withdrawn,
    AgentKind,
    GrantInvalid,
    SponsoredRunner,
}

impl Uncounted {
    /// The reason as the standing-read design spells it.
    pub fn as_str(self) -> &'static str {
        match self {
            Uncounted::UnboundSigner => "unbound-signer",
            Uncounted::DeviceNotInRoster => "device-not-in-roster",
            Uncounted::Contested => "contested",
            Uncounted::NoAgentBinding => "no-agent-binding",
            Uncounted::NotAMember => "not-a-member",
            Uncounted::UnauthenticatedMembership => "unauthenticated-membership",
            Uncounted::SpaceMismatch => "space-mismatch",
            Uncounted::Withdrawn => "withdrawn",
            Uncounted::AgentKind => "agent-kind",
            Uncounted::GrantInvalid => "grant-invalid",
            Uncounted::SponsoredRunner => "sponsored-runner",
        }
    }
}

/// What one signer resolves to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolution {
    /// Counts as `principal`. `represents` names the principals it acts for
    /// under cited grants (S9): a builder excludes all of them.
    Counted {
        principal: Principal,
        represents: Vec<Principal>,
    },
    /// Counts zero, for this reason.
    Uncounted(Uncounted),
}

/// Reads which principal a signer counts as.
pub trait StandingResolver {
    /// Pure over the resolver's own snapshot; `space` and `head` name what it
    /// read.
    fn resolve(&self, signer: &Signer, space: &str, head: &str) -> Resolution;

    /// A name for the reading, carried on every count it produces, so that a
    /// default implementor is always labelled as what it is.
    fn label(&self) -> &'static str;
}

/// Refusals that apply to the whole count, kept apart from per-record reasons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CountRefusal {
    /// The builder's own principal did not resolve, so no record can be shown
    /// not to be the builder's (S9).
    BuilderUnresolved(Uncounted),
    /// The witness could not certify the closure it read (S7). This reader is
    /// not a witness and never returns it.
    NoCertifiedClosure,
}

impl CountRefusal {
    /// The refusal as one stable line.
    pub fn reason(&self) -> String {
        match self {
            CountRefusal::BuilderUnresolved(u) => format!("builder-unresolved:{}", u.as_str()),
            CountRefusal::NoCertifiedClosure => "no-certified-closure".to_string(),
        }
    }
}

/// What a count found. A caller may not drop `uncounted`: it is what makes a
/// short count legible.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Count<R> {
    /// Distinct principals that count. This set's size is the number of voices.
    pub principals: std::collections::BTreeSet<Principal>,
    /// Each counted record with the principal it counted as, in input order.
    pub counted: Vec<(R, Principal)>,
    /// Each record that counts zero, with its reason.
    pub uncounted: Vec<(R, Uncounted)>,
    /// Records that resolve to the builder's principal, to a principal the
    /// builder represents, or to a signer acting for the builder.
    pub builder_excluded: Vec<R>,
}

/// Count the distinct principals behind `records`, excluding the builder's.
///
/// Records are collapsed by principal, so one human's several keys are one
/// voice and a signer that appears twice is one voice. An unresolved signer
/// counts zero under its own reason (S2). An unresolved builder refuses the
/// whole count (S9). Pure: no conductor, no store, no clock.
pub fn count<R: Clone>(
    records: &[(R, Signer)],
    space: &str,
    head: &str,
    builder: &Signer,
    resolver: &dyn StandingResolver,
) -> Result<Count<R>, CountRefusal> {
    let (builder_principal, builder_represents) = match resolver.resolve(builder, space, head) {
        Resolution::Counted {
            principal,
            represents,
        } => (principal, represents),
        Resolution::Uncounted(reason) => return Err(CountRefusal::BuilderUnresolved(reason)),
    };
    let mut excluded: std::collections::BTreeSet<Principal> =
        builder_represents.into_iter().collect();
    excluded.insert(builder_principal.clone());

    let mut out = Count {
        principals: std::collections::BTreeSet::new(),
        counted: Vec::new(),
        uncounted: Vec::new(),
        builder_excluded: Vec::new(),
    };
    for (record, signer) in records {
        match resolver.resolve(signer, space, head) {
            Resolution::Uncounted(reason) => out.uncounted.push((record.clone(), reason)),
            Resolution::Counted {
                principal,
                represents,
            } => {
                if excluded.contains(&principal) || represents.contains(&builder_principal) {
                    out.builder_excluded.push(record.clone());
                } else {
                    out.principals.insert(principal.clone());
                    out.counted.push((record.clone(), principal));
                }
            }
        }
    }
    Ok(out)
}

/// Today's count, labelled as such: every signer is its own principal, so one
/// human's several agent keys still count as several voices. It reproduces the
/// agent-key count this reader made before principals existed, and it decides
/// promotion until the steward switches resolvers. An empty key is unbound.
#[derive(Debug, Clone, Copy, Default)]
pub struct EachSignerIsItsOwnPrincipal;

impl StandingResolver for EachSignerIsItsOwnPrincipal {
    fn resolve(&self, signer: &Signer, _space: &str, _head: &str) -> Resolution {
        let (namespace, key) = signer.parts();
        if key.trim().is_empty() {
            return Resolution::Uncounted(Uncounted::UnboundSigner);
        }
        Resolution::Counted {
            principal: Principal(format!("{namespace}:{key}")),
            represents: Vec::new(),
        }
    }

    fn label(&self) -> &'static str {
        "each-signer-is-its-own-principal"
    }
}

/// S2 on a node that has no agent-to-principal read: nothing is shown to be a
/// principal, so every signer counts zero and the builder cannot be resolved.
/// The shadow beside today's count; it decides nothing.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoStandingRead;

impl StandingResolver for NoStandingRead {
    fn resolve(&self, signer: &Signer, _space: &str, _head: &str) -> Resolution {
        Resolution::Uncounted(match signer {
            Signer::BritKey(_) => Uncounted::UnboundSigner,
            Signer::Device(_) => Uncounted::DeviceNotInRoster,
            Signer::HolochainAgent(_) => Uncounted::NoAgentBinding,
        })
    }

    fn label(&self) -> &'static str {
        "s2-no-standing-read"
    }
}

// ---------------------------------------------------------------------------
// Wire mirrors of the coordinator's shapes
// ---------------------------------------------------------------------------

/// Local mirror of `content_store::attestation::IssueAttestationInput`.
///
/// A mirror rather than a dependency on the DNA crate: elohim-storage does not
/// link the zome crates (the convention `conductor_writes::CollectiveWire`
/// establishes). Field names and order are the coordinator's — snake_case, and
/// every field is required by the zome's `Deserialize`.
#[derive(Debug, Clone, Serialize)]
struct IssueAttestationWire {
    attestation_kind: String,
    subject_cid: String,
    subject_kind: String,
    title: String,
    description: Option<String>,
    reach: String,
    metadata: serde_json::Value,
    parent_governance_action_cid: Option<String>,
    vote_value: Option<String>,
    proof_class: String,
    proof_evidence: serde_json::Value,
    expires_at: Option<String>,
}

/// Local mirror of `content_store::attestation::AttestationOutput`.
#[derive(Debug, Clone, Deserialize)]
struct AttestationOutputWire {
    cid: String,
    attestation_kind: String,
    subject_cid: String,
    issuer_cid: String,
}

impl From<AttestationOutputWire> for AttestationRef {
    fn from(w: AttestationOutputWire) -> Self {
        Self {
            cid: w.cid,
            attestation_kind: w.attestation_kind,
            subject_cid: w.subject_cid,
            issuer_cid: w.issuer_cid,
        }
    }
}

/// The coordinator's deterministic, subject-bearing content id for an attestation:
/// `format!("attest-{kind}-{issuer}-{subject}")`
/// (`content_store/src/attestation.rs`).
///
/// Reproduced here because it is the ONLY handle by which a context-bearing
/// attestation entry can be read back through an existing extern — the link
/// walk yields an `EntryHash` and no extern resolves a `Content` from one.
fn attestation_content_id(kind: &str, issuer_cid: &str, subject_cid: &str) -> String {
    format!("attest-{kind}-{issuer_cid}-{subject_cid}")
}

// ---------------------------------------------------------------------------
// Authoring
// ---------------------------------------------------------------------------

/// Build the `metadata` block — kept conformant to the ridden kind's declared
/// metadata schema (`device-health-metadata.schema.json`), which is
/// `additionalProperties: false`. Pure; the authoring test asserts the shape.
fn soak_metadata(soak: &SoakContext, outcome: &SoakOutcome) -> serde_json::Value {
    serde_json::json!({
        "device_id": soak.device_id,
        "health_metric": SOAK_HEALTH_METRIC,
        "period_start": soak.window_start,
        "period_end": soak.window_end,
        "sample_count": outcome.probe_results.len().max(1),
        "summary_value": format!(
            "{SOAK_DISCRIMINATOR} {} {}/{}",
            outcome.verdict.as_str(),
            outcome.green_count(),
            outcome.probe_results.len()
        ),
    })
}

/// Build the `proof_evidence` block — the discriminator plus the context the
/// threshold reader keys on. `class: "witness"` because the attesting peer is a
/// witness to its own soak window; witness is the one floor-8 class that
/// requires no additional material, so the block cannot be refused for missing
/// proof material it does not have.
fn soak_proof_evidence(
    release_cid: &str,
    soak: &SoakContext,
    outcome: &SoakOutcome,
) -> serde_json::Value {
    serde_json::json!({
        "class": "witness",
        "kind": SOAK_DISCRIMINATOR,
        "releaseCid": release_cid,
        "channelId": soak.channel_id,
        "deviceArchetype": soak.device_archetype,
        "capabilityLevel": soak.capability_level,
        "region": soak.region,
        "householdId": soak.household_id,
        "nodeRole": soak.node_role,
        "outcome": outcome.verdict.as_str(),
        "note": outcome.note,
        "probeResults": outcome.probe_results,
        "buildInfo": soak.build_info,
        "soakWindow": { "start": soak.window_start, "end": soak.window_end },
    })
}

/// Integrity floor 8, pre-checked locally so a malformed block is a typed
/// refusal here rather than an `InvalidCommit` from the conductor.
fn check_floor8(proof_evidence: &serde_json::Value) -> Result<(), TypedRefusal> {
    let class = proof_evidence.get("class").and_then(|v| v.as_str());
    let has = |k: &str| proof_evidence.get(k).and_then(|v| v.as_str()).is_some();
    match class {
        Some("witness") => Ok(()),
        Some("audit") if has("merkle_root") => Ok(()),
        Some("audit") => Err(TypedRefusal::ProofEvidenceIncomplete {
            class: "audit",
            material: "merkle_root",
        }),
        Some("proof") if has("proof_blob") => Ok(()),
        Some("proof") => Err(TypedRefusal::ProofEvidenceIncomplete {
            class: "proof",
            material: "proof_blob",
        }),
        Some("confirmation") if has("confirmer_signature") => Ok(()),
        Some("confirmation") => Err(TypedRefusal::ProofEvidenceIncomplete {
            class: "confirmation",
            material: "confirmer_signature",
        }),
        _ => Err(TypedRefusal::ProofEvidenceIncomplete {
            class: "unknown",
            material: "class",
        }),
    }
}

/// Pure builder for the coordinator input. Separated from the zome call so the
/// entire wire shape is unit-testable without a conductor.
fn build_soak_input(
    release_cid: &str,
    soak: &SoakContext,
    outcome: &SoakOutcome,
) -> Result<IssueAttestationWire, TypedRefusal> {
    if release_cid.trim().is_empty() {
        return Err(TypedRefusal::ReleaseCidEmpty);
    }
    soak.validate()?;
    let proof_evidence = soak_proof_evidence(release_cid, soak, outcome);
    check_floor8(&proof_evidence)?;
    Ok(IssueAttestationWire {
        attestation_kind: RIDDEN_ATTESTATION_KIND.to_string(),
        subject_cid: release_cid.to_string(),
        // The subject is the release manifest — a `Content` entry (spec §5).
        subject_kind: "content".to_string(),
        title: format!("Release soak: {release_cid} on {}", soak.device_archetype),
        description: Some(format!(
            "soak {} — {}/{} probes green over {}..{}",
            outcome.verdict.as_str(),
            outcome.green_count(),
            outcome.probe_results.len(),
            soak.window_start,
            soak.window_end
        )),
        reach: "community".to_string(),
        metadata: soak_metadata(soak, outcome),
        parent_governance_action_cid: None,
        vote_value: None,
        proof_class: "witness".to_string(),
        proof_evidence,
        expires_at: None,
    })
}

/// Author this peer's soak attestation for `release_cid` through its own
/// conductor.
///
/// Composes the existing consolidated-attestation rail
/// (`content_store::issue_attestation`) — the same coordinator the
/// infrastructure DNA's device-health bridge calls. No parallel rail, no new
/// entry type, no DNA-hash move.
///
/// The T4 (post-apply) call site: apply a release, run the soak window, then
/// author whatever the probes actually observed. A FAILING soak is authored too
/// — that evidence is what feeds contest/revert.
pub async fn author_soak_attestation(
    ctx: &ReleaseAttestationCtx,
    release_cid: &str,
    soak: SoakContext,
    outcome: SoakOutcome,
) -> Result<AttestationRef, TypedRefusal> {
    let input = build_soak_input(release_cid, &soak, &outcome)?;
    let payload = rmp_serde::to_vec_named(&input).map_err(|e| {
        TypedRefusal::WireDecodeFailed(format!("encode IssueAttestationInput: {e}"))
    })?;
    // The node speaks, once, because a declared soak window closed.
    let bytes = crate::chain_write_gate::as_writer(
        crate::chain_write_gate::WriterKind::ReleaseSoak,
        ctx.hc.call_zome(ZOME_NAME, "issue_attestation", payload),
    )
    .await
    .map_err(|e| TypedRefusal::ConductorRefused(e.to_string()))?;
    let out: AttestationOutputWire = rmp_serde::from_slice(&bytes)
        .map_err(|e| TypedRefusal::WireDecodeFailed(format!("decode AttestationOutput: {e}")))?;
    tracing::info!(
        release_cid = %release_cid,
        cid = %out.cid,
        archetype = %soak.device_archetype,
        outcome = %outcome.verdict.as_str(),
        "release soak attestation authored"
    );
    Ok(out.into())
}

// ---------------------------------------------------------------------------
// Reading — the threshold arm
// ---------------------------------------------------------------------------

/// One attestation as the link walk reports it: an AUTHENTICATED `(cid, issuer)`
/// pair. The `AttestationToSubject` link is only ever created inside
/// `issue_attestation`, so a re-authored copy cannot appear here.
#[derive(Debug, Clone, Deserialize)]
struct SubjectAttestationWire {
    #[serde(rename = "cid")]
    _cid: String,
    #[serde(rename = "attestation_kind")]
    _attestation_kind: String,
    #[serde(rename = "subject_cid")]
    _subject_cid: String,
    issuer_cid: String,
}

/// How one candidate attestation was classified. Every non-`Qualifies` variant
/// is a reason, so [`QualifyingEvidence`] can report the shape of a shortfall.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Verdict {
    /// Counts. Carries the attester and the diversity axis.
    Qualifies { agent: String, archetype: String },
    /// Excluded by C1 (or a further channel exclusion).
    Excluded,
    /// A real, well-formed attestation whose soak did not pass.
    Failed,
    /// The entry's `author_id` disagreed with the link walk's issuer — a
    /// re-authored / laundered copy.
    ProvenanceMismatch,
    /// Could not be resolved to a release-bearing entry on this conductor.
    Unresolved,
    /// Resolved, but it is not release evidence at all (a genuine
    /// device-health row, or a `release-build` attestation, which never counts
    /// toward a soak threshold).
    NotReleaseSoakEvidence,
}

/// Classify one resolved candidate. PURE — the entire decision surface of the
/// threshold reader lives here, so it is unit-testable without a conductor.
///
/// `entry` is the `Content` the conductor resolved for the issuer's attestation
/// id; `link_issuer` is the authenticated issuer the link walk reported.
fn classify(
    link_issuer: &str,
    entry: Option<&ResolvedEntry>,
    release_cid: &str,
    discipline: &AdoptionDiscipline,
) -> Verdict {
    let Some(entry) = entry else {
        return Verdict::Unresolved;
    };

    // Provenance FIRST: a laundered copy must never be read for its content.
    if entry.author_id.as_deref() != Some(link_issuer) {
        return Verdict::ProvenanceMismatch;
    }

    // The resolved entry must actually be about THIS release — on both the
    // entry's own subject and the attested payload. This also fails closed for
    // legacy entries authored before ids became subject-bearing.
    if entry.subject_cid != release_cid || entry.release_cid.as_deref() != Some(release_cid) {
        return Verdict::Unresolved;
    }

    if entry.discriminator.as_deref() != Some(SOAK_DISCRIMINATOR) {
        return Verdict::NotReleaseSoakEvidence;
    }

    if entry.revoked {
        return Verdict::NotReleaseSoakEvidence;
    }

    if discipline.excludes(link_issuer) {
        return Verdict::Excluded;
    }

    if entry.outcome.as_deref() != Some(SoakVerdict::Pass.as_str()) {
        return Verdict::Failed;
    }

    Verdict::Qualifies {
        agent: link_issuer.to_string(),
        archetype: entry
            .device_archetype
            .clone()
            .unwrap_or_else(|| "unknown".to_string()),
    }
}

/// The fields the reader needs out of a resolved `Content` entry, decoded once.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct ResolvedEntry {
    author_id: Option<String>,
    subject_cid: String,
    release_cid: Option<String>,
    discriminator: Option<String>,
    outcome: Option<String>,
    device_archetype: Option<String>,
    revoked: bool,
}

impl ResolvedEntry {
    /// Decode from the entry's `metadata_json` + `author_id`. PURE.
    fn from_metadata(author_id: Option<String>, metadata_json: &str) -> Self {
        let meta: serde_json::Value = serde_json::from_str(metadata_json).unwrap_or_default();
        let pe = meta.get("proof_evidence");
        let s = |v: Option<&serde_json::Value>, k: &str| {
            v.and_then(|o| o.get(k))
                .and_then(|x| x.as_str())
                .map(str::to_string)
        };
        Self {
            author_id,
            subject_cid: meta
                .get("subject_cid")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
            release_cid: s(pe, "releaseCid"),
            discriminator: s(pe, "kind"),
            outcome: s(pe, "outcome"),
            device_archetype: s(pe, "deviceArchetype"),
            revoked: meta
                .get("revocation")
                .map(|r| !r.is_null())
                .unwrap_or(false),
        }
    }
}

/// One resolver's reading of the passing records: the principal count and its
/// accounting.
#[derive(Debug, Default)]
struct PrincipalReading {
    qualifying: u32,
    by_archetype: BTreeMap<String, u32>,
    builder_excluded: u32,
    uncounted: BTreeMap<String, u32>,
    refused: Option<String>,
}

/// Read the passing records `(archetype, signer)` through `resolver`. One voice
/// per principal; a principal's archetype is that of its first counted record,
/// so the diversity axis counts voices too.
fn read_principals(
    records: &[(String, Signer)],
    release_cid: &str,
    builder: &Signer,
    resolver: &dyn StandingResolver,
) -> PrincipalReading {
    let found = match count(
        records,
        RELEASE_PROMOTION_SPACE,
        release_cid,
        builder,
        resolver,
    ) {
        Ok(found) => found,
        Err(refusal) => {
            return PrincipalReading {
                refused: Some(refusal.reason()),
                ..Default::default()
            }
        }
    };
    let mut archetype_of: BTreeMap<&Principal, &str> = BTreeMap::new();
    for (archetype, principal) in &found.counted {
        archetype_of.entry(principal).or_insert(archetype.as_str());
    }
    let mut by_archetype = BTreeMap::new();
    for archetype in archetype_of.values() {
        *by_archetype.entry((*archetype).to_string()).or_insert(0) += 1;
    }
    let mut uncounted = BTreeMap::new();
    for (_, reason) in &found.uncounted {
        *uncounted.entry(reason.as_str().to_string()).or_insert(0) += 1;
    }
    PrincipalReading {
        qualifying: u32::try_from(found.principals.len()).unwrap_or(u32::MAX),
        by_archetype,
        builder_excluded: u32::try_from(found.builder_excluded.len()).unwrap_or(u32::MAX),
        uncounted,
        refused: None,
    }
}

/// Fold classified verdicts into the evidence report. PURE. One qualifying
/// voice per PRINCIPAL, as `resolver` reads it: a peer that attests twice does
/// not become two peers, and (once a resolver can read standing) one human's
/// several keys do not become several voices. `shadow`, when given, reads the
/// same records through a second resolver and decides nothing.
fn tally(
    verdicts: Vec<Verdict>,
    threshold: u32,
    release_cid: &str,
    builder: &Signer,
    resolver: &dyn StandingResolver,
    shadow: Option<&dyn StandingResolver>,
) -> QualifyingEvidence {
    let mut ev = QualifyingEvidence {
        threshold,
        resolver: resolver.label().to_string(),
        ..Default::default()
    };
    let mut passing: Vec<(String, Signer)> = Vec::new();
    for v in verdicts {
        ev.total += 1;
        match v {
            Verdict::Qualifies { agent, archetype } => {
                passing.push((archetype, Signer::HolochainAgent(agent)));
            }
            Verdict::Excluded => ev.builder_excluded += 1,
            Verdict::Failed => ev.failed += 1,
            Verdict::ProvenanceMismatch => ev.provenance_mismatched += 1,
            Verdict::Unresolved => ev.unresolved += 1,
            Verdict::NotReleaseSoakEvidence => {
                // Not evidence about this release at all — do not even count it
                // in `total`, which is scoped to release attestations.
                ev.total -= 1;
            }
        }
    }
    let reading = read_principals(&passing, release_cid, builder, resolver);
    ev.qualifying = reading.qualifying;
    ev.by_archetype = reading.by_archetype;
    ev.builder_excluded += reading.builder_excluded;
    ev.uncounted = reading.uncounted;
    ev.refused = reading.refused;
    ev.standing_shadow = shadow.map(|shadow| {
        let read = read_principals(&passing, release_cid, builder, shadow);
        StandingShadow {
            resolver: shadow.label().to_string(),
            qualifying: read.qualifying,
            builder_excluded: read.builder_excluded,
            uncounted: read.uncounted,
            refused: read.refused,
        }
    });
    ev
}

/// Count the attestations that qualify `release_cid` for promotion under
/// `discipline`.
///
/// Reads through THIS peer's own conductor (I1: never adopt from a payload) in
/// two legs — the authenticated link walk, then a context-bearing entry read
/// per attester — and cross-checks them. See the module docs for why the local
/// SQL projection is not the source, and what the cross-check protects against.
///
/// Bounded: `1 + N` zome calls per read, `N` = attesters for this release.
/// Admitted as [`AdmissionClass::Background`] — a controller sweep must never
/// occupy the lane a person is standing in.
///
/// The T3 (verify) call site: gate promotion on
/// [`QualifyingEvidence::threshold_met`], and treat
/// [`QualifyingEvidence::is_degraded`] as "this count is provably incomplete" —
/// a reason to retry the sweep, never to promote.
pub async fn count_qualifying_attestations(
    ctx: &ReleaseAttestationCtx,
    discipline: &AdoptionDiscipline,
) -> Result<QualifyingEvidence, TypedRefusal> {
    let release_cid = discipline.release_cid.as_str();
    if release_cid.trim().is_empty() {
        return Err(TypedRefusal::ReleaseCidEmpty);
    }

    // Leg 1 — the authenticated (cid, issuer) set from the link walk.
    let payload = rmp_serde::to_vec_named(&release_cid.to_string())
        .map_err(|e| TypedRefusal::WireDecodeFailed(format!("encode subject_cid: {e}")))?;
    let bytes = ctx
        .hc
        .call_zome_timed(
            ZOME_NAME,
            "get_attestations_for_subject",
            payload,
            AdmissionClass::Background,
        )
        .await
        .map(|(b, _timing)| b)
        .map_err(|e| TypedRefusal::ConductorUnavailable(e.to_string()))?;
    let linked: Vec<SubjectAttestationWire> = rmp_serde::from_slice(&bytes).map_err(|e| {
        TypedRefusal::WireDecodeFailed(format!("decode Vec<AttestationOutput>: {e}"))
    })?;

    // Leg 2 — resolve each attester's entry for its context, once per issuer.
    let mut issuers: Vec<String> = Vec::new();
    for l in &linked {
        if !issuers.contains(&l.issuer_cid) {
            issuers.push(l.issuer_cid.clone());
        }
    }

    // Size the work BEFORE any resolve: a conductor call cannot be cancelled,
    // so the bound has to be on how many we start, never on abandoning one.
    let (resolvable, deferred) = if issuers.len() > MAX_RESOLVES_PER_SWEEP {
        let (head, tail) = issuers.split_at(MAX_RESOLVES_PER_SWEEP);
        tracing::warn!(
            release_cid = %release_cid,
            attesters = issuers.len(),
            ceiling = MAX_RESOLVES_PER_SWEEP,
            "release attestation attesters exceed the per-sweep resolve ceiling — \
             remainder reported as unresolved and picked up next sweep"
        );
        (head.to_vec(), tail.len())
    } else {
        (issuers.clone(), 0)
    };

    let mut verdicts = Vec::with_capacity(issuers.len());
    for _ in 0..deferred {
        verdicts.push(Verdict::Unresolved);
    }
    for issuer in &resolvable {
        let id = attestation_content_id(RIDDEN_ATTESTATION_KIND, issuer, release_cid);
        // `get_content_by_id` is classified a WRITE: its healing fallback commits
        // an id link on a v2 miss. Here that commit is release adoption's.
        let resolved = match crate::chain_write_gate::as_writer(
            crate::chain_write_gate::WriterKind::ReleaseAdoption,
            crate::services::conductor_writes::get_content_by_id(&ctx.hc, &id),
        )
        .await
        {
            Ok(Some(out)) => Some(ResolvedEntry::from_metadata(
                out.content.author_id.clone(),
                &out.content.metadata_json,
            )),
            Ok(None) => None,
            Err(e) => {
                // A single unreadable entry deflates the count; it must never
                // fail the whole sweep, or one cold entry blocks every release.
                tracing::warn!(
                    release_cid = %release_cid,
                    issuer = %issuer,
                    error = %e,
                    "release attestation entry unreadable — counted as unresolved"
                );
                None
            }
        };
        verdicts.push(classify(issuer, resolved.as_ref(), release_cid, discipline));
    }

    let evidence = discipline.tally(verdicts);
    let shadow = evidence.standing_shadow.as_ref();
    tracing::info!(
        release_cid = %release_cid,
        qualifying = evidence.qualifying,
        total = evidence.total,
        excluded = evidence.builder_excluded,
        unresolved = evidence.unresolved,
        provenance_mismatched = evidence.provenance_mismatched,
        threshold = evidence.threshold,
        met = evidence.threshold_met(),
        resolver = %evidence.resolver,
        refused = ?evidence.refused,
        shadow_resolver = ?shadow.map(|s| s.resolver.as_str()),
        shadow_qualifying = ?shadow.map(|s| s.qualifying),
        shadow_refused = ?shadow.and_then(|s| s.refused.as_deref()),
        "release attestation threshold measured"
    );
    Ok(evidence)
}

// ---------------------------------------------------------------------------
// Tests — every pure decision surface, no conductor required
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx_for(archetype: &str) -> SoakContext {
        SoakContext {
            channel_id: "runtime:coordinator-bundle:household:test".to_string(),
            device_id: "uhCAk-device".to_string(),
            device_archetype: archetype.to_string(),
            capability_level: 3,
            region: Some("household".to_string()),
            household_id: Some("household-test".to_string()),
            node_role: Some("steward".to_string()),
            build_info: BuildInfoRef {
                version: "0.1.0".to_string(),
                commit: "abc1234".to_string(),
                service: "elohim-storage".to_string(),
            },
            window_start: "2026-09-01T10:00:00Z".to_string(),
            window_end: "2026-09-01T10:30:00Z".to_string(),
        }
    }

    fn discipline(threshold: u32, builder: &str) -> AdoptionDiscipline {
        ChannelAdoptionDiscipline {
            soak_secs: 1800,
            attestation_threshold: threshold,
            canary_order: vec![],
            path: None,
        }
        .for_release("release-abc", builder.to_owned())
    }

    /// An entry as it would decode from a genuine attestation by `issuer`.
    fn entry(issuer: &str, release: &str, outcome: &str, archetype: &str) -> ResolvedEntry {
        let meta = serde_json::json!({
            "attestation_kind": RIDDEN_ATTESTATION_KIND,
            "subject_cid": release,
            "subject_kind": "content",
            "proof_evidence": {
                "class": "witness",
                "kind": SOAK_DISCRIMINATOR,
                "releaseCid": release,
                "deviceArchetype": archetype,
                "outcome": outcome,
            },
        });
        ResolvedEntry::from_metadata(Some(issuer.to_string()), &meta.to_string())
    }

    // ---- authoring shape -------------------------------------------------

    #[test]
    fn ridden_kind_is_a_generated_kind_not_a_new_one() {
        // The constraint the whole module is shaped by: authoring must name a
        // kind the integrity zome already compiles in. This asserts we never
        // drift back to a bespoke `attestation:release-*`.
        assert!(!RIDDEN_ATTESTATION_KIND.contains("release"));
        assert_eq!(RIDDEN_ATTESTATION_KIND, "attestation:device-health");
    }

    #[test]
    fn soak_input_rides_the_generated_kind_and_anchors_on_the_release() {
        let input = build_soak_input(
            "release-abc",
            &ctx_for("home-server"),
            &SoakOutcome::pass(vec![]),
        )
        .expect("input");
        assert_eq!(input.attestation_kind, RIDDEN_ATTESTATION_KIND);
        assert_eq!(input.subject_cid, "release-abc");
        assert_eq!(input.subject_kind, "content");
    }

    #[test]
    fn metadata_stays_conformant_to_the_ridden_kinds_schema() {
        // device-health-metadata.schema.json is additionalProperties:false with
        // device_id / health_metric / period_start / period_end required.
        let input = build_soak_input(
            "release-abc",
            &ctx_for("workstation"),
            &SoakOutcome::pass(vec![
                ProbeResult::green("health"),
                ProbeResult::green("p2p"),
            ]),
        )
        .expect("input");
        let m = input.metadata.as_object().expect("object");
        let allowed = [
            "device_id",
            "health_metric",
            "period_start",
            "period_end",
            "sample_count",
            "summary_value",
        ];
        for key in m.keys() {
            assert!(allowed.contains(&key.as_str()), "extra metadata key {key}");
        }
        for key in ["device_id", "health_metric", "period_start", "period_end"] {
            assert!(m.contains_key(key), "missing required {key}");
        }
        assert_eq!(m["health_metric"], serde_json::json!(SOAK_HEALTH_METRIC));
        assert_eq!(m["sample_count"], serde_json::json!(2));
    }

    #[test]
    fn discriminator_and_context_ride_in_proof_evidence() {
        let input = build_soak_input(
            "release-abc",
            &ctx_for("workstation"),
            &SoakOutcome::pass(vec![ProbeResult::green("health")]),
        )
        .expect("input");
        let pe = &input.proof_evidence;
        assert_eq!(pe["kind"], serde_json::json!(SOAK_DISCRIMINATOR));
        assert_eq!(pe["releaseCid"], serde_json::json!("release-abc"));
        assert_eq!(pe["deviceArchetype"], serde_json::json!("workstation"));
        assert_eq!(pe["outcome"], serde_json::json!("pass"));
        assert_eq!(pe["class"], serde_json::json!("witness"));
        assert!(pe["buildInfo"]["commit"].is_string());
        assert!(pe["probeResults"].is_array());
    }

    #[test]
    fn floor8_accepts_witness_and_refuses_incomplete_material() {
        assert!(check_floor8(&serde_json::json!({"class": "witness"})).is_ok());
        assert_eq!(
            check_floor8(&serde_json::json!({"class": "audit"})),
            Err(TypedRefusal::ProofEvidenceIncomplete {
                class: "audit",
                material: "merkle_root"
            })
        );
        assert!(check_floor8(&serde_json::json!({"class": "audit", "merkle_root": "ab"})).is_ok());
        assert!(check_floor8(&serde_json::json!({"class": "nope"})).is_err());
        assert!(check_floor8(&serde_json::json!({})).is_err());
    }

    #[test]
    fn authoring_refuses_an_empty_release_or_incomplete_context() {
        assert_eq!(
            build_soak_input("  ", &ctx_for("x"), &SoakOutcome::pass(vec![])).unwrap_err(),
            TypedRefusal::ReleaseCidEmpty
        );
        let mut bad = ctx_for("x");
        bad.channel_id = String::new();
        assert_eq!(
            build_soak_input("r", &bad, &SoakOutcome::pass(vec![])).unwrap_err(),
            TypedRefusal::SoakContextIncomplete { field: "channelId" }
        );
    }

    #[test]
    fn a_failing_soak_is_still_authored_and_says_so() {
        let input = build_soak_input(
            "release-abc",
            &ctx_for("home-server"),
            &SoakOutcome::fail(
                vec![ProbeResult::red("p2p", "no peers")],
                "arc never filled",
            ),
        )
        .expect("input");
        assert_eq!(input.proof_evidence["outcome"], serde_json::json!("fail"));
        assert_eq!(
            input.proof_evidence["note"],
            serde_json::json!("arc never filled")
        );
    }

    #[test]
    fn attestation_content_id_matches_the_coordinators_format() {
        assert_eq!(
            attestation_content_id("attestation:device-health", "uhCAkAgent", "release-abc"),
            "attest-attestation:device-health-uhCAkAgent-release-abc"
        );
    }

    // ---- C1: the builder exclusion cannot be forgotten --------------------

    #[test]
    fn discipline_cannot_be_built_without_naming_the_builder() {
        let d = discipline(2, "uhCAkBuilder");
        assert_eq!(d.excluded_agents(), ["uhCAkBuilder".to_string()]);
        assert!(d.excludes("uhCAkBuilder"));
        assert!(!d.excludes("uhCAkPeer"));
    }

    #[test]
    fn channel_discipline_deserialises_from_the_manifest_block() {
        let d: ChannelAdoptionDiscipline = serde_json::from_str(
            r#"{"soakSecs":1800,"attestationThreshold":2,"canaryOrder":["a","b"]}"#,
        )
        .expect("discipline");
        assert_eq!(d.soak_secs, 1800);
        assert_eq!(d.attestation_threshold, 2);
        assert_eq!(d.canary_order, vec!["a".to_string(), "b".to_string()]);
    }

    #[test]
    fn the_builders_own_attestation_never_qualifies() {
        let d = discipline(2, "uhCAkBuilder");
        let e = entry("uhCAkBuilder", "release-abc", "pass", "builder-node");
        assert_eq!(
            classify("uhCAkBuilder", Some(&e), "release-abc", &d),
            Verdict::Excluded
        );
    }

    // ---- classification --------------------------------------------------

    #[test]
    fn a_passing_peer_soak_qualifies_with_its_archetype() {
        let d = discipline(2, "uhCAkBuilder");
        let e = entry("uhCAkPeer", "release-abc", "pass", "home-server");
        assert_eq!(
            classify("uhCAkPeer", Some(&e), "release-abc", &d),
            Verdict::Qualifies {
                agent: "uhCAkPeer".to_string(),
                archetype: "home-server".to_string()
            }
        );
    }

    #[test]
    fn a_laundered_copy_is_refused_before_its_content_is_read() {
        // The measured defect: a receiving peer re-authors the attestation
        // under its own key. The link walk still names the REAL issuer, so the
        // disagreement is detectable — and must never be counted.
        let d = discipline(2, "uhCAkBuilder");
        let laundered = entry("uhCAkLocalPeer", "release-abc", "pass", "workstation");
        assert_eq!(
            classify("uhCAkRealIssuer", Some(&laundered), "release-abc", &d),
            Verdict::ProvenanceMismatch
        );
    }

    #[test]
    fn a_legacy_or_stale_entry_for_another_release_is_unresolved_not_counted() {
        // Subject-bearing ids prevent this for newly-authored attestations, but
        // legacy rows and stale conductors still require a fail-closed check.
        let d = discipline(2, "uhCAkBuilder");
        let other = entry("uhCAkPeer", "release-OTHER", "pass", "home-server");
        assert_eq!(
            classify("uhCAkPeer", Some(&other), "release-abc", &d),
            Verdict::Unresolved
        );
    }

    #[test]
    fn a_missing_entry_is_unresolved() {
        let d = discipline(2, "uhCAkBuilder");
        assert_eq!(
            classify("uhCAkPeer", None, "release-abc", &d),
            Verdict::Unresolved
        );
    }

    #[test]
    fn a_failing_soak_is_evidence_but_never_qualifies() {
        let d = discipline(2, "uhCAkBuilder");
        let e = entry("uhCAkPeer", "release-abc", "fail", "home-server");
        assert_eq!(
            classify("uhCAkPeer", Some(&e), "release-abc", &d),
            Verdict::Failed
        );
    }

    #[test]
    fn a_genuine_device_health_row_is_not_release_evidence() {
        let d = discipline(2, "uhCAkBuilder");
        let meta = serde_json::json!({
            "subject_cid": "release-abc",
            "proof_evidence": { "class": "witness" },
        });
        let e = ResolvedEntry::from_metadata(Some("uhCAkPeer".into()), &meta.to_string());
        // No releaseCid at all → not about this release.
        assert_eq!(
            classify("uhCAkPeer", Some(&e), "release-abc", &d),
            Verdict::Unresolved
        );
    }

    #[test]
    fn a_build_attestation_does_not_count_toward_a_soak_threshold() {
        let d = discipline(2, "uhCAkBuilder");
        let meta = serde_json::json!({
            "subject_cid": "release-abc",
            "proof_evidence": {
                "class": "witness",
                "kind": BUILD_DISCRIMINATOR,
                "releaseCid": "release-abc",
                "outcome": "pass",
            },
        });
        let e = ResolvedEntry::from_metadata(Some("uhCAkPeer".into()), &meta.to_string());
        assert_eq!(
            classify("uhCAkPeer", Some(&e), "release-abc", &d),
            Verdict::NotReleaseSoakEvidence
        );
    }

    #[test]
    fn a_revoked_attestation_stops_counting() {
        let d = discipline(2, "uhCAkBuilder");
        let meta = serde_json::json!({
            "subject_cid": "release-abc",
            "revocation": { "reason": "probe was wrong", "supersedes_cid": "uhCEkx" },
            "proof_evidence": {
                "class": "witness",
                "kind": SOAK_DISCRIMINATOR,
                "releaseCid": "release-abc",
                "outcome": "pass",
            },
        });
        let e = ResolvedEntry::from_metadata(Some("uhCAkPeer".into()), &meta.to_string());
        assert_eq!(
            classify("uhCAkPeer", Some(&e), "release-abc", &d),
            Verdict::NotReleaseSoakEvidence
        );
    }

    // ---- tally -----------------------------------------------------------

    #[test]
    fn two_peers_meet_a_threshold_of_two_and_the_builder_is_excluded() {
        let ev = today(
            vec![
                Verdict::Qualifies {
                    agent: "a".into(),
                    archetype: "workstation".into(),
                },
                Verdict::Qualifies {
                    agent: "b".into(),
                    archetype: "home-server".into(),
                },
                Verdict::Excluded,
            ],
            2,
        );
        assert_eq!(ev.qualifying, 2);
        assert_eq!(ev.total, 3);
        assert_eq!(ev.builder_excluded, 1);
        assert_eq!(ev.by_archetype["workstation"], 1);
        assert_eq!(ev.by_archetype["home-server"], 1);
        assert!(ev.threshold_met());
        assert!(!ev.is_degraded());
    }

    #[test]
    fn one_peer_attesting_twice_is_still_one_voice() {
        let ev = today(
            vec![
                Verdict::Qualifies {
                    agent: "a".into(),
                    archetype: "workstation".into(),
                },
                Verdict::Qualifies {
                    agent: "a".into(),
                    archetype: "workstation".into(),
                },
            ],
            2,
        );
        assert_eq!(ev.qualifying, 1);
        assert_eq!(ev.by_archetype["workstation"], 1);
        assert!(!ev.threshold_met());
    }

    #[test]
    fn a_degraded_count_is_flagged_so_it_is_never_read_as_a_real_deficit() {
        let ev = today(vec![Verdict::ProvenanceMismatch, Verdict::Unresolved], 2);
        assert_eq!(ev.qualifying, 0);
        assert_eq!(ev.provenance_mismatched, 1);
        assert_eq!(ev.unresolved, 1);
        assert!(!ev.threshold_met());
        assert!(ev.is_degraded());
    }

    #[test]
    fn non_release_rows_do_not_inflate_the_total() {
        let ev = today(
            vec![
                Verdict::Qualifies {
                    agent: "a".into(),
                    archetype: "workstation".into(),
                },
                Verdict::NotReleaseSoakEvidence,
            ],
            1,
        );
        assert_eq!(ev.total, 1);
        assert_eq!(ev.qualifying, 1);
        assert!(ev.threshold_met());
    }

    // ---- F6-k1: one human counts as one voice ----------------------------

    const RELEASE: &str = "release-abc";
    const BUILDER_KEY: &str = "uhCAkBuilder";

    /// Today's deciding count, as `count_qualifying_attestations` runs it.
    fn today(verdicts: Vec<Verdict>, threshold: u32) -> QualifyingEvidence {
        tally(
            verdicts,
            threshold,
            RELEASE,
            &Signer::HolochainAgent(BUILDER_KEY.into()),
            &EachSignerIsItsOwnPrincipal,
            None,
        )
    }

    /// The fake resolver section 5 of the 2026-12-18 review names: a map from
    /// a namespaced signer to what it resolves to. Anything absent has no
    /// agent binding, so it counts zero (S2).
    struct FakeStanding(BTreeMap<String, Resolution>);

    impl StandingResolver for FakeStanding {
        fn resolve(&self, signer: &Signer, _space: &str, _head: &str) -> Resolution {
            let (namespace, key) = signer.parts();
            self.0
                .get(&format!("{namespace}:{key}"))
                .cloned()
                .unwrap_or(Resolution::Uncounted(Uncounted::NoAgentBinding))
        }
        fn label(&self) -> &'static str {
            "fake-standing"
        }
    }

    fn agent(key: &str) -> Signer {
        Signer::HolochainAgent(key.to_string())
    }

    fn principal(name: &str) -> Principal {
        Principal(name.to_string())
    }

    fn counted(name: &str) -> Resolution {
        Resolution::Counted {
            principal: principal(name),
            represents: Vec::new(),
        }
    }

    /// matthew holds three agent keys (two devices and an agent) and the
    /// builder is someone else.
    fn standing(entries: &[(&str, Resolution)]) -> FakeStanding {
        let mut map = BTreeMap::new();
        map.insert(format!("agent:{BUILDER_KEY}"), counted("human:builder"));
        for (key, resolution) in entries {
            map.insert(format!("agent:{key}"), resolution.clone());
        }
        FakeStanding(map)
    }

    fn passes(keys: &[&str]) -> Vec<Verdict> {
        keys.iter()
            .map(|key| Verdict::Qualifies {
                agent: key.to_string(),
                archetype: format!("archetype-of-{key}"),
            })
            .collect()
    }

    #[test]
    fn three_agent_keys_bound_to_one_human_yield_one_qualifying_voice() {
        let resolver = standing(&[
            ("uhCAkLaptop", counted("human:matthew")),
            ("uhCAkPhone", counted("human:matthew")),
            ("uhCAkAgent", counted("human:matthew")),
        ]);
        let records: Vec<(u8, Signer)> = vec![
            (1, agent("uhCAkLaptop")),
            (2, agent("uhCAkPhone")),
            (3, agent("uhCAkAgent")),
        ];
        let found = count(
            &records,
            RELEASE_PROMOTION_SPACE,
            RELEASE,
            &agent(BUILDER_KEY),
            &resolver,
        )
        .expect("the builder resolves");
        assert_eq!(found.principals.len(), 1, "one human is one voice");
        assert_eq!(found.counted.len(), 3, "every record is still accounted");
        assert!(found.uncounted.is_empty());
        assert!(found.builder_excluded.is_empty());

        // Through the reader's own fold, a threshold of two is not met by one
        // human, and the diversity axis counts that human once.
        let ev = tally(
            passes(&["uhCAkLaptop", "uhCAkPhone", "uhCAkAgent"]),
            2,
            RELEASE,
            &agent(BUILDER_KEY),
            &resolver,
            None,
        );
        assert_eq!(ev.qualifying, 1);
        assert_eq!(ev.by_archetype.values().sum::<u32>(), 1);
        assert!(!ev.threshold_met());

        // The case this station exists for: today's count reads three voices.
        let ev = today(passes(&["uhCAkLaptop", "uhCAkPhone", "uhCAkAgent"]), 2);
        assert_eq!(ev.qualifying, 3, "each agent key is its own principal");
        assert!(ev.threshold_met());
    }

    #[test]
    fn two_humans_are_two_voices_and_never_collapse_by_count() {
        let resolver = standing(&[
            ("uhCAkMatthew", counted("human:matthew")),
            ("uhCAkJessica", counted("human:jessica")),
        ]);
        let ev = tally(
            passes(&["uhCAkMatthew", "uhCAkJessica"]),
            2,
            RELEASE,
            &agent(BUILDER_KEY),
            &resolver,
            None,
        );
        assert_eq!(ev.qualifying, 2);
        assert!(ev.threshold_met());
    }

    #[test]
    fn two_humans_read_as_one_principal_count_once_and_only_lower_the_count() {
        // A shared device bound to one handle, or a forged link from a victim's
        // agent to another human: the read collapses two people into one. S2
        // accepts that under-count; it must never become an over-count.
        let resolver = standing(&[
            ("uhCAkFamilyLaptop", counted("human:matthew")),
            ("uhCAkVictim", counted("human:matthew")),
        ]);
        let ev = tally(
            passes(&["uhCAkFamilyLaptop", "uhCAkVictim"]),
            2,
            RELEASE,
            &agent(BUILDER_KEY),
            &resolver,
            None,
        );
        assert_eq!(ev.qualifying, 1);
        assert!(!ev.threshold_met());
    }

    #[test]
    fn the_builders_principal_excludes_every_key_it_holds() {
        let resolver = FakeStanding(BTreeMap::from([
            (
                "agent:uhCAkBuildLaptop".to_string(),
                counted("human:builder"),
            ),
            (
                "agent:uhCAkBuildPhone".to_string(),
                counted("human:builder"),
            ),
            (
                "agent:uhCAkBuildAgent".to_string(),
                counted("human:builder"),
            ),
            ("agent:uhCAkPeer".to_string(), counted("human:peer")),
        ]));
        let records: Vec<(&str, Signer)> = vec![
            ("phone", agent("uhCAkBuildPhone")),
            ("agent", agent("uhCAkBuildAgent")),
            ("peer", agent("uhCAkPeer")),
        ];
        let found = count(
            &records,
            RELEASE_PROMOTION_SPACE,
            RELEASE,
            &agent("uhCAkBuildLaptop"),
            &resolver,
        )
        .expect("the builder resolves");
        assert_eq!(found.builder_excluded, vec!["phone", "agent"]);
        assert_eq!(
            found.principals,
            std::collections::BTreeSet::from([principal("human:peer")])
        );
    }

    #[test]
    fn a_signer_acting_for_the_builder_and_whoever_the_builder_represents_are_excluded() {
        let resolver = FakeStanding(BTreeMap::from([
            (
                format!("agent:{BUILDER_KEY}"),
                Resolution::Counted {
                    principal: principal("human:builder"),
                    represents: vec![principal("collective:builders-coop")],
                },
            ),
            (
                // A runner the builder sponsors, acting under the builder's grant.
                "agent:uhCAkRunner".to_string(),
                Resolution::Counted {
                    principal: principal("runner:ci"),
                    represents: vec![principal("human:builder")],
                },
            ),
            (
                "agent:uhCAkCoop".to_string(),
                counted("collective:builders-coop"),
            ),
            ("agent:uhCAkPeer".to_string(), counted("human:peer")),
        ]));
        let ev = tally(
            passes(&["uhCAkRunner", "uhCAkCoop", "uhCAkPeer"]),
            1,
            RELEASE,
            &agent(BUILDER_KEY),
            &resolver,
            None,
        );
        assert_eq!(ev.qualifying, 1, "only the independent peer counts");
        assert_eq!(ev.builder_excluded, 2);
    }

    #[test]
    fn an_unresolved_builder_refuses_the_promotion_whatever_the_threshold() {
        let resolver = FakeStanding(BTreeMap::from([(
            "agent:uhCAkPeer".to_string(),
            counted("human:peer"),
        )]));
        let records: Vec<(u8, Signer)> = vec![(1, agent("uhCAkPeer"))];
        assert_eq!(
            count(
                &records,
                RELEASE_PROMOTION_SPACE,
                RELEASE,
                &agent(BUILDER_KEY),
                &resolver,
            ),
            Err(CountRefusal::BuilderUnresolved(Uncounted::NoAgentBinding))
        );
        for threshold in [0, 1] {
            let ev = tally(
                passes(&["uhCAkPeer"]),
                threshold,
                RELEASE,
                &agent(BUILDER_KEY),
                &resolver,
                None,
            );
            assert_eq!(ev.qualifying, 0);
            assert_eq!(
                ev.refused.as_deref(),
                Some("builder-unresolved:no-agent-binding")
            );
            assert!(!ev.threshold_met(), "threshold {threshold}");
        }
    }

    #[test]
    fn an_unresolved_attester_counts_zero_under_its_own_reason() {
        let resolver = standing(&[
            ("uhCAkPeer", counted("human:peer")),
            ("uhCAkRevoked", Resolution::Uncounted(Uncounted::Contested)),
            (
                "uhCAkJenkins",
                Resolution::Uncounted(Uncounted::SponsoredRunner),
            ),
        ]);
        let ev = tally(
            passes(&["uhCAkPeer", "uhCAkRevoked", "uhCAkJenkins", "uhCAkStranger"]),
            2,
            RELEASE,
            &agent(BUILDER_KEY),
            &resolver,
            None,
        );
        assert_eq!(ev.qualifying, 1);
        assert_eq!(ev.uncounted["contested"], 1);
        assert_eq!(ev.uncounted["sponsored-runner"], 1);
        assert_eq!(ev.uncounted["no-agent-binding"], 1);
        assert!(ev.refused.is_none());
        assert!(
            !ev.is_degraded(),
            "a standing deficit is not a substrate gap"
        );
        assert!(!ev.threshold_met());
    }

    #[test]
    fn todays_resolver_never_compares_keys_across_namespaces() {
        let same = "z6MkSameBytes";
        let records: Vec<(u8, Signer)> = vec![
            (1, Signer::BritKey(same.into())),
            (2, Signer::Device(same.into())),
            (3, Signer::HolochainAgent(same.into())),
        ];
        let found = count(
            &records,
            RELEASE_PROMOTION_SPACE,
            RELEASE,
            &Signer::Device(same.into()),
            &EachSignerIsItsOwnPrincipal,
        )
        .expect("a non-empty key resolves");
        assert_eq!(found.builder_excluded, vec![2]);
        assert_eq!(found.principals.len(), 2);
    }

    #[test]
    fn todays_resolver_refuses_an_empty_builder_key() {
        let ev = tally(
            passes(&["uhCAkPeer"]),
            1,
            RELEASE,
            &agent(" "),
            &EachSignerIsItsOwnPrincipal,
            None,
        );
        assert_eq!(
            ev.refused.as_deref(),
            Some("builder-unresolved:unbound-signer")
        );
        assert!(!ev.threshold_met());
    }

    #[test]
    fn the_shadow_reports_the_s2_count_and_decides_nothing() {
        let ev = tally(
            passes(&["uhCAkPeerA", "uhCAkPeerB"]),
            2,
            RELEASE,
            &agent(BUILDER_KEY),
            &EachSignerIsItsOwnPrincipal,
            Some(&NoStandingRead),
        );
        assert_eq!(ev.resolver, "each-signer-is-its-own-principal");
        assert_eq!(ev.qualifying, 2);
        assert!(ev.threshold_met(), "today's count still decides");
        let shadow = ev.standing_shadow.expect("shadow read");
        assert_eq!(shadow.resolver, "s2-no-standing-read");
        assert_eq!(shadow.qualifying, 0);
        assert_eq!(
            shadow.refused.as_deref(),
            Some("builder-unresolved:no-agent-binding")
        );
    }

    #[test]
    fn the_discipline_names_its_builder_as_a_holochain_signer() {
        assert_eq!(discipline(2, BUILDER_KEY).builder(), agent(BUILDER_KEY));
    }

    #[test]
    fn evidence_without_the_new_fields_still_deserialises() {
        let ev: QualifyingEvidence = serde_json::from_str(
            r#"{"qualifying":2,"total":2,"byArchetype":{},"builderExcluded":0,"failed":0,
                "provenanceMismatched":0,"unresolved":0,"threshold":2}"#,
        )
        .expect("older evidence");
        assert!(ev.threshold_met());
        assert!(ev.standing_shadow.is_none());
    }
}
