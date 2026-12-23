//! Adoption state — **Ephemeral (C)**, and deliberately so.
//!
//! Spec §5 classifies `AdoptionState` as Category C: node-local, in-memory,
//! reconstructable from a single sweep, surfaced on an admin route, **never
//! notarized and never gossiped as authority**. Nothing in this file is a
//! source of truth about a channel — it is a record of what THIS peer's
//! controller last saw and decided. Fleet visibility over these states stays
//! observational (`version-matrix --observed`), exactly as the runtime
//! passport's is.
//!
//! Two things live here that a naive controller would scatter:
//!
//! 1. **The followed-channel set** — parsed from the rung-4 runtime-config
//!    surface, so a peer can start or stop following a channel on a running
//!    node in seconds. `observe` and `apply` are the legal modes (T4 landed
//!    the second); `observe` is what a bare channel id means, so applying is
//!    always something an operator asked for by name. An illegal mode is
//!    recorded as a typed refusal rather than dropped — a channel that
//!    silently vanishes from the report because its mode was misspelled is the
//!    failure this module refuses to ship, and a misspelling that silently
//!    became `apply` would be the far worse half of the same bug.
//!
//! 2. **The backoff ladder** — finite by construction (C6a). A refusal that a
//!    later sweep could plausibly cure backs off along
//!    [`BACKOFF_LADDER_SECS`] and then holds at its last rung; a terminal
//!    refusal (the DNA line, a broken additive floor) goes straight to the
//!    ceiling, because only a NEW release can change it and re-asking the
//!    conductor about a decided question is pure cost.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use seam_contracts::Answer;
use serde::ser::SerializeMap;
use serde::{Serialize, Serializer};

use super::apply::AppMountPlan;
use super::verify::{self, BundleDnaHashes, InstalledReality, TargetCoordinators};
use super::{AdoptionRefusal, AppliesTo, ArtifactClass, Change, RefusalReason, ReleaseManifest};
use crate::services::release_attestation::QualifyingEvidence;

/// Runtime-config key naming the channels this peer follows.
///
/// Value is a comma- (or whitespace-) separated list of `channelId` or
/// `channelId=mode` entries, e.g.
///
/// ```text
/// ELOHIM_RELEASE_CHANNELS = "runtime:coordinators:elohim:canary-a=observe, runtime:config:elohim:commons"
/// ```
///
/// The key is the ENV VAR NAME, per the runtime-config module's one-vocabulary
/// rule: an operator who knows the flag knows the file key.
pub const RELEASE_CHANNELS_KEY: &str = "ELOHIM_RELEASE_CHANNELS";

/// Finite backoff ladder, in seconds. A channel that keeps refusing climbs it
/// and then **holds at the last rung** — it never grows without bound and never
/// stops asking entirely, which is the shape C6a asks for: bounded work per
/// sweep, and a liveness floor so a cured substrate is noticed.
///
/// bounded-work: `watch::MAX_CHANNELS_PER_SWEEP` head resolves per tick (with
/// `watch::MAX_THRESHOLD_READS_PER_SWEEP` attestation reads and
/// `watch::MAX_ARTIFACT_BYTES_PER_SWEEP` bytes staged inside it). Those are the
/// per-SWEEP budget — the ceiling on what one tick may cost. This ladder is the
/// per-CHANNEL half of the same discipline: it decides how much of that budget
/// a channel is allowed to keep asking for. Without it a single permanently
/// refusing channel would consume its slice of `MAX_CHANNELS_PER_SWEEP` every
/// 60 s forever, which is bounded per tick and unbounded in total; with it, a
/// terminal refusal costs one resolve per `TERMINAL_BACKOFF_SECS`. The two must
/// be read together — neither alone bounds the work.
pub const BACKOFF_LADDER_SECS: [u64; 5] = [0, 30, 120, 600, 1800];

/// Where a terminal refusal parks immediately: the ladder's ceiling. Only a new
/// release changes a terminal verdict, and the channel head is what tells us
/// one arrived — so we keep checking at the slowest rung, never faster.
pub const TERMINAL_BACKOFF_SECS: u64 = BACKOFF_LADDER_SECS[BACKOFF_LADDER_SECS.len() - 1];

// ---------------------------------------------------------------------------
// Followed channels
// ---------------------------------------------------------------------------

/// How this peer participates in a channel.
///
/// **`Observe` remains the default** — a bare `channelId` with no `=mode`
/// suffix parses to it, so a config that says nothing about applying never
/// applies. `Apply` and `Canary` must each be asked for by name, per channel.
///
/// **The threshold gates promotion (an EARNED head), never staging
/// adoption** (design 2026-09-01, the canary-first-adoption fix). `Apply`
/// adopts EARNED heads only — a verified STAGING head there, or one with no
/// visible declaration, reports `Verdict::Waiting`, never a refusal, because
/// the threshold this mode enforces can only ever be met once a canary has
/// soaked the release first.
/// `Canary` is what closes that loop: it adopts a STAGING head (no threshold
/// enforced — the soak IS the evidence being gathered) as well as an EARNED
/// one (threshold enforced, exactly like `Apply`).
pub use ark_core::declaration::FollowMode as AdoptionMode;

/// One channel this peer follows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FollowedChannel {
    pub channel_id: String,
    pub mode: AdoptionMode,
}

/// A config entry that did NOT become a followed channel, and why.
///
/// Surfaced on `/admin/adoption` rather than logged and dropped: "I edited the
/// ConfigMap and nothing happened" must be answerable from the report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelConfigRefusal {
    pub entry: String,
    pub refusal: AdoptionRefusal,
}

/// The result of reading the followed-channel config.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FollowedChannels {
    pub channels: Vec<FollowedChannel>,
    pub refused: Vec<ChannelConfigRefusal>,
}

/// Parse the `ELOHIM_RELEASE_CHANNELS` value.
///
/// Tolerant of the shapes an operator actually types (commas, newlines, extra
/// spaces) and intolerant of the ones that would change behaviour silently (an
/// unknown mode, a duplicate channel with a conflicting mode). Duplicates of the
/// SAME channel with the same mode collapse — idempotent config is not an
/// error.
pub fn parse_followed_channels(raw: &str) -> FollowedChannels {
    let parsed = ark_core::declaration::parse_followed_channels(raw);
    FollowedChannels {
        channels: parsed
            .follows
            .into_iter()
            .filter(|f| !f.channel.starts_with("bin:"))
            .map(|f| FollowedChannel {
                channel_id: f.channel,
                mode: f.mode,
            })
            .collect(),
        refused: parsed
            .refused
            .into_iter()
            .map(|r| ChannelConfigRefusal {
                entry: r.entry,
                refusal: AdoptionRefusal::new(RefusalReason::ModeNotPermitted, r.detail),
            })
            .collect(),
    }
}

// ---------------------------------------------------------------------------
// Per-channel state
// ---------------------------------------------------------------------------

/// The election tier behind a resolved head.
///
/// **C4.** `None` is a real, reportable answer — "this conductor sees no
/// election for this channel" — and it is NOT "latest", NOT "nothing exists",
/// and NOT an error. An `apply` peer waits on it ([`WaitReason::Declaration`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum HeadTier {
    /// The winning declaration carried the EARNED provenance marker.
    Earned,
    /// A declaration stands, but staging-tier.
    Staging,
    /// No election resolved — the root-author fallback, or a pre-cure
    /// coordinator. Honest absence of authority, never a guess at one.
    None,
}

impl HeadTier {
    pub fn label(self) -> &'static str {
        match self {
            HeadTier::Earned => "earned",
            HeadTier::Staging => "staging",
            HeadTier::None => "none",
        }
    }

    /// Read the tier off a resolved head answer. Mirrors
    /// `ContentHeadWire::canonical_tier_label` exactly — the meter must not
    /// claim an election it has no evidence for, so the absence of
    /// `canonical_earned` reads as `none`, not as `staging`.
    pub fn from_canonical_earned(canonical_earned: Option<bool>) -> Self {
        match canonical_earned {
            Some(true) => HeadTier::Earned,
            Some(false) => HeadTier::Staging,
            None => HeadTier::None,
        }
    }
}

/// The head a sweep resolved, as reported.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedHead {
    /// The winning version's action hash (base64) — the release CID.
    pub cid: String,
    pub tier: HeadTier,
}

/// What a [`Verdict::Waiting`] peer is waiting for. The two need different cures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitReason {
    /// The head is STAGING: a canary soaks it, then the ceremony promotes it.
    Promotion,
    /// No declaration is visible here. One may exist and not have arrived yet.
    Declaration,
}

impl WaitReason {
    /// The metric `reason` label, and the `reason` on the wire.
    pub const fn label(self) -> &'static str {
        match self {
            WaitReason::Promotion => super::REASON_AWAITING_PROMOTION,
            WaitReason::Declaration => super::REASON_AWAITING_DECLARATION,
        }
    }
}

/// What a sweep concluded about one channel.
///
/// `Idle` is the C4/C3 answer and is structurally distinct from both `Ok` and
/// `Refused`: a channel this conductor sees no head for has not passed and has
/// not failed — there is nothing to judge yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// The channel resolved and there is no head to judge (no election, or the
    /// channel carries no release manifest yet).
    Idle { note: String },
    /// The release passed the whole verify floor on this peer. In `observe`
    /// mode this is where a sweep ends.
    ///
    /// **T4 (2026-09-08), additive.** `runs_target` names the SAME by-bytes
    /// exit `Applied.already_current` names for the apply/canary arms
    /// ([`super::verify::already_runs_target`]) — this peer's installed
    /// coordinator zomes already equal every role this release touches. An
    /// `observe`-mode peer never calls `record_applied` (there is no vehicle
    /// to run), so before this field the ONLY peer-adoption signal on this
    /// surface was `appliedRelease`, which stays permanently `null` for a
    /// release cut FOR a fleet this peer's own controller is not a member
    /// of — even when this peer already runs the exact bytes it would
    /// install. `release_cid` is the exact candidate this bit is about: a
    /// reader MUST compare it to the head it cares about before trusting
    /// `runs_target` — a stale row's bit says nothing about a newer head.
    Ok {
        release_cid: String,
        runs_target: bool,
    },
    /// **T4.** The release passed the floor AND this peer is converged on it.
    ///
    /// `already_current` distinguishes the two ways that is true: a fresh apply
    /// this sweep (`false`), or an idempotent no-op because the peer had
    /// already applied this exact `(channelId, releaseCid)` (`true`). Both are
    /// success; only one is a change, and a report that could not tell them
    /// apart would show a converged fleet as a continuously-applying one.
    Applied {
        release_cid: String,
        vehicle: String,
        already_current: bool,
    },
    /// **Design 2026-09-01 (canary-first adoption).** The release passed the
    /// whole verify floor, but its head is not EARNED ([`WaitReason`] says which
    /// way) and this peer's mode is `Apply`, which adopts EARNED heads only.
    /// Neither a pass-and-stop (`Ok`) nor a refusal: nothing about the release or this peer is wrong,
    /// it is simply not the mode that soaks a staging head. `Canary` mode
    /// never produces this — a canary applies a verified staging head; only
    /// `Apply` waits for the promotion ceremony instead.
    Waiting {
        release_cid: String,
        reason: WaitReason,
        detail: String,
    },
    /// The controller refused, with a typed reason.
    Refused { refusal: AdoptionRefusal },
}

/// Hand-written so the wire shape can carry BOTH discriminators.
///
/// The task atom's report contract spells a verdict `{ok} | {refusal: …}` —
/// keyed. A tagged `state` field is the more robust form and is the only one
/// that can name the third honest case (`idle`), which the two-way contract has
/// no room for. Emitting both means a consumer may key on either and neither is
/// a rename away from silence — and it keeps `/admin/adoption` additive for T6,
/// which is the one extension rule this surface has.
impl Serialize for Verdict {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        match self {
            Verdict::Idle { note } => {
                map.serialize_entry("state", "idle")?;
                map.serialize_entry("note", note)?;
            }
            Verdict::Ok {
                release_cid,
                runs_target,
            } => {
                map.serialize_entry("state", "ok")?;
                map.serialize_entry("ok", &true)?;
                map.serialize_entry("releaseCid", release_cid)?;
                // ADDITIVE (T4, 2026-09-08): "I have adopted" means "I run
                // the target bytes" — see the field's doc comment.
                map.serialize_entry("runsTarget", runs_target)?;
            }
            Verdict::Applied {
                release_cid,
                vehicle,
                already_current,
            } => {
                map.serialize_entry("state", "applied")?;
                // ADDITIVE: `applied` still answers `ok: true`, so a T6 reader
                // keyed on the atom's `{ok} | {refusal}` contract keeps working
                // unchanged when a channel moves from observe to apply.
                map.serialize_entry("ok", &true)?;
                map.serialize_entry("releaseCid", release_cid)?;
                map.serialize_entry("vehicle", vehicle)?;
                map.serialize_entry("alreadyCurrent", already_current)?;
            }
            Verdict::Waiting {
                release_cid,
                reason,
                detail,
            } => {
                map.serialize_entry("state", "waiting")?;
                // ADDITIVE, same reasoning as `applied`: the release DID
                // verify, so a T6 reader keyed on the atom's `{ok} | {refusal}`
                // contract still sees a pass, while a tagged-`state` reader
                // gets the strictly more informative `waiting` plus why.
                map.serialize_entry("ok", &true)?;
                map.serialize_entry("releaseCid", release_cid)?;
                map.serialize_entry("reason", reason.label())?;
                map.serialize_entry("detail", detail)?;
            }
            Verdict::Refused { refusal } => {
                map.serialize_entry("state", "refused")?;
                map.serialize_entry("refusal", refusal)?;
            }
        }
        map.end()
    }
}

impl Verdict {
    /// The metric `reason` label for this verdict.
    pub fn reason_label(&self) -> &str {
        match self {
            Verdict::Idle { .. } => super::REASON_IDLE,
            Verdict::Ok { .. } => super::REASON_OK,
            Verdict::Applied {
                already_current: true,
                ..
            } => super::REASON_ALREADY_CURRENT,
            Verdict::Applied { .. } => super::REASON_OK,
            Verdict::Waiting { reason, .. } => reason.label(),
            Verdict::Refused { refusal } => &refusal.reason,
        }
    }
}

/// What this peer has actually applied on a channel — the `appliedRelease` row
/// on `GET /admin/adoption`, and the **idempotency key** the apply arm reads
/// before it spends anything.
///
/// Ephemeral (C) like everything else here: it is a record of what THIS process
/// did, not an authority claim, and it is deliberately not persisted. A
/// restarted peer re-derives convergence from its own installed reality via the
/// verify floor rather than trusting a file about its own past — which is the
/// same reason `already_current` is cheap to be wrong about in the safe
/// direction (a re-apply of the current head is a no-op at the vehicle too).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppliedRelease {
    /// The release CID (the winning version's action hash).
    pub cid: String,
    /// Unix seconds the apply completed.
    pub at: i64,
    /// Which vehicle acted.
    pub vehicle: String,
    /// **Rung 6.** The carry the `happ-lineage` vehicle performed — `None`, and
    /// absent from the wire, for every other vehicle, so every pre-rung-6
    /// receipt stays byte-identical.
    ///
    /// It is HERE because this is the only place the receipt survives the
    /// sweep. [`AppliedReceipt`](super::AppliedReceipt) carries it out of the
    /// vehicle, and before this field the apply arm read `pendingRestart` off
    /// the receipt's detail and dropped the rest — so the one fact the crossing
    /// exists to prove (`carried == v1_count`, `digest == v1_digest`, one
    /// witness per page) reached a tracing line and nothing else. A completeness
    /// proof no operator and no check can read is not a proof.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carry: Option<super::LineageCarryReceipt>,
}

/// What is kept of an applied release, so that it can be observed and recognised again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AppliedSubject {
    /// What applying it changed on this peer.
    pub(crate) change: Change,
    /// The wait it asks for.
    pub(crate) soak_secs: u64,
    /// Whether it runs in the app that a lineage window opened, and only while that
    /// window stands.
    pub(crate) in_window: bool,
    /// Whether it carries every role of its app, and not some of them.
    is_whole_app: bool,
    applies_to: AppliesTo,
    target_coordinators: Answer<TargetCoordinators>,
    bundle_dna_hashes: Answer<BundleDnaHashes>,
    /// Where it points the rows of its apps.
    pub(crate) app_mounts: Vec<AppMountPlan>,
}

impl AppliedSubject {
    /// The last two are what the staged bytes of the release would install.
    pub(crate) fn new(
        manifest: &ReleaseManifest,
        target_coordinators: Answer<TargetCoordinators>,
        bundle_dna_hashes: Answer<BundleDnaHashes>,
    ) -> Self {
        Self {
            change: manifest.change(),
            soak_secs: manifest.adoption_discipline.soak_secs,
            in_window: manifest.artifact_class == ArtifactClass::HappLineage,
            is_whole_app: manifest.artifact_class == ArtifactClass::HappBundle,
            applies_to: manifest.applies_to.clone(),
            target_coordinators,
            bundle_dna_hashes,
            app_mounts: Vec::new(),
        }
    }

    /// A subject that says only what it changed.
    #[cfg(test)]
    pub(crate) fn of(change: Change) -> Self {
        Self {
            change,
            soak_secs: 60,
            in_window: false,
            is_whole_app: false,
            applies_to: AppliesTo::default(),
            target_coordinators: Answer::Absent,
            bundle_dna_hashes: Answer::Absent,
            app_mounts: Vec::new(),
        }
    }

    /// The roles whose cells the release touches. `has_role` says which ones the app has:
    /// a coordinator bundle leaves out the others. Empty when that is not known.
    pub(crate) fn required_roles(&self, has_role: impl Fn(&str) -> bool) -> BTreeSet<String> {
        match (&self.change, &self.target_coordinators) {
            (Change::Role(role), _) => BTreeSet::from([role.clone()]),
            (Change::AnyRole, Answer::Present(target)) => {
                let roles = target
                    .keys()
                    .filter(|role| self.is_whole_app || has_role(role));
                roles.cloned().collect()
            }
            _ => BTreeSet::new(),
        }
    }

    /// Whether `installed` shows all of `required`, with the coordinators of the release.
    pub(crate) fn runs_on(
        &self,
        installed: &Answer<InstalledReality>,
        required: &BTreeSet<String>,
    ) -> bool {
        let Answer::Present(reality) = installed else {
            return false;
        };
        required.iter().all(|role| reality.roles.contains_key(role))
            && verify::runs_target(
                &self.applies_to,
                installed,
                &self.target_coordinators,
                &self.bundle_dna_hashes,
            )
    }
}

/// Everything the controller knows about one followed channel right now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelAdoptionState {
    pub channel_id: String,
    pub mode: AdoptionMode,
    /// `None` when the head could not be resolved at all. **Unreachable is not
    /// absence**: a null here plus a `conductor_unavailable` refusal says "we
    /// could not ask", while a `tier: "none"` says "we asked and there is no
    /// election".
    pub resolved_head: Option<ResolvedHead>,
    /// `None` until the first sweep touches this channel.
    pub verdict: Option<Verdict>,
    /// Unix seconds of the last completed check.
    pub last_checked_at: Option<i64>,
    /// Unix seconds before which the next sweep skips this channel — the
    /// backoff ladder made visible so an operator can see WHY a channel looks
    /// stale instead of inferring it.
    pub next_check_not_before: Option<i64>,
    /// How many consecutive sweeps ended in a refusal. Resets on `Ok`/`Idle`.
    pub consecutive_refusals: u32,
    /// Total sweeps that touched this channel.
    pub sweeps: u64,
    /// **T4, additive.** What this peer has applied on this channel, or `None`
    /// in `observe` mode / before the first apply. The apply arm's idempotency
    /// key: a sweep that resolves this same `cid` again is `already_current`
    /// and spends nothing beyond the resolve.
    #[serde(default)]
    pub applied_release: Option<AppliedRelease>,
    /// **T4, additive.** True when a vehicle staged something that only takes
    /// effect on the next process start — today exactly the `storage-binary`
    /// exe-slot, which is STAGED and never self-exec'd. T6's mesh receipt reads
    /// this alongside the slot path.
    #[serde(default)]
    pub pending_restart: bool,
    /// **Design 2026-09-01.** The attestation-threshold evidence this sweep
    /// read for the channel's resolved head — populated whenever the read was
    /// attempted this sweep, `None` when it was not (per-sweep read budget
    /// exhausted, or the check ended before the threshold arm). On a STAGING
    /// head this is soak PROGRESS, not a gate: `verify::verify` enforces the
    /// threshold only at `HeadTier::Earned`. Read this to see WHY a `canary`
    /// hasn't attested yet, or how close an `apply`/`observe` peer's staging
    /// head is to promotion.
    #[serde(default)]
    pub attestations: Option<QualifyingEvidence>,
    /// Which application `applied_release` records. No two applications of this process
    /// share a number, also not two of one release. `None` once what was applied has
    /// been taken back.
    #[serde(skip)]
    application: Option<u64>,
    /// What `applied_release` is. It stays when the application ends, so that the release
    /// can be recognised if this peer turns out to run it still.
    #[serde(skip)]
    subject: Option<Arc<AppliedSubject>>,
}

/// The number the next application gets.
static NEXT_APPLICATION: AtomicU64 = AtomicU64::new(1);

impl ChannelAdoptionState {
    pub fn new(channel: &FollowedChannel) -> Self {
        Self {
            channel_id: channel.channel_id.clone(),
            mode: channel.mode,
            resolved_head: None,
            verdict: None,
            last_checked_at: None,
            next_check_not_before: None,
            consecutive_refusals: 0,
            sweeps: 0,
            applied_release: None,
            pending_restart: false,
            attestations: None,
            application: None,
            subject: None,
        }
    }

    /// Whether a sweep at `now_unix` should skip this channel for backoff.
    pub fn is_backing_off(&self, now_unix: i64) -> bool {
        self.next_check_not_before
            .is_some_and(|not_before| now_unix < not_before)
    }

    /// Whether a sweep should actually honour that backoff, given the cid the
    /// channel's canonical election resolves to RIGHT NOW (`None` when that
    /// election read itself failed — unreachable or absent — this tick).
    ///
    /// The backoff on this row was computed for a SPECIFIC resolved head —
    /// `resolved_head`, set by whatever check (a pass or a refusal) last
    /// advanced the ladder. A different resolved head is new information a
    /// channel must never sit out mid-backoff: a refusal that says "your OLD
    /// head doesn't fit my reality" carries zero information about a head
    /// published afterward. Only an UNCHANGED head — or a failed election
    /// read, which has nothing new to offer — honours the timer.
    pub fn should_skip_for_backoff(&self, now_unix: i64, current_head_cid: Option<&str>) -> bool {
        if !self.is_backing_off(now_unix) {
            return false;
        }
        match current_head_cid {
            Some(cid) => self
                .resolved_head
                .as_ref()
                .is_some_and(|recorded| recorded.cid == cid),
            None => true,
        }
    }

    /// Record a completed check. Owns the backoff ladder so a caller cannot
    /// forget to advance (or to reset) it.
    ///
    /// `attestations` is the threshold evidence this check actually read (or
    /// `None` when it never reached that arm this sweep) — overwritten every
    /// check exactly like `resolved_head`, so a stale count never survives a
    /// sweep that could not re-read it.
    pub fn record(
        &mut self,
        now_unix: i64,
        head: Option<ResolvedHead>,
        verdict: Verdict,
        attestations: Option<QualifyingEvidence>,
    ) {
        self.sweeps += 1;
        self.last_checked_at = Some(now_unix);
        self.resolved_head = head;
        self.attestations = attestations;
        let backoff = match &verdict {
            Verdict::Ok { .. } | Verdict::Idle { .. } | Verdict::Applied { .. }
            // A `Waiting` peer is doing nothing wrong — `apply` mode adopts
            // EARNED heads only, and this is what soaking a staging head
            // through a different mode is SUPPOSED to look like. It clears
            // the ladder exactly like a pass: a channel promoted (or
            // reverted) by the ceremony must be re-checked at full cadence,
            // not throttled as if it had refused.
            | Verdict::Waiting { .. } => {
                self.consecutive_refusals = 0;
                BACKOFF_LADDER_SECS[0]
            }
            Verdict::Refused { refusal } => {
                self.consecutive_refusals = self.consecutive_refusals.saturating_add(1);
                if refusal.reason_code().is_transient() {
                    let rung =
                        (self.consecutive_refusals as usize).min(BACKOFF_LADDER_SECS.len() - 1);
                    BACKOFF_LADDER_SECS[rung]
                } else {
                    // Terminal: only a NEW release changes this. Park at the
                    // ceiling immediately rather than climbing to it.
                    TERMINAL_BACKOFF_SECS
                }
            }
        };
        self.next_check_not_before = if backoff == 0 {
            None
        } else {
            Some(now_unix.saturating_add(backoff as i64))
        };
        self.verdict = Some(verdict);
    }

    /// Record that a vehicle applied a release on this channel.
    ///
    /// `pending_restart` is OR-ed in, never assigned: a staged artifact that
    /// only a process restart consumes stays pending until that restart ends
    /// this process. A later apply of a different class must not clear it.
    /// Returns the number of this application.
    pub fn record_applied(&mut self, applied: AppliedRelease, pending_restart: bool) -> u64 {
        let application = NEXT_APPLICATION.fetch_add(1, Ordering::Relaxed);
        self.application = Some(application);
        self.subject = None;
        self.applied_release = Some(applied);
        self.pending_restart = self.pending_restart || pending_restart;
        application
    }

    /// Whether `application` is what this channel still runs, and then whether it waits
    /// for a restart. `None` when it was replaced or taken back.
    fn standing(&self, application: u64) -> Option<bool> {
        (self.application == Some(application)).then_some(self.pending_restart)
    }

    /// Ends the application here when `change` overlaps what it changed.
    fn end_application_under(&mut self, change: &Change) {
        let own = self.subject.as_ref();
        if own.is_some_and(|own| own.change.overlaps(change)) {
            self.end_application();
        }
    }

    fn end_application(&mut self) {
        self.application = None;
    }

    /// What `release_cid` is and the number of its application, or no number when that ended.
    fn applied_subject(&self, release_cid: &str) -> Option<(Option<u64>, Arc<AppliedSubject>)> {
        let is_applied = self.applied_release.as_ref()?.cid == release_cid;
        let subject = self.subject.clone().filter(|_| is_applied)?;
        Some((self.application, subject))
    }

    /// Gives an ended application a new number, because `release_cid` may run still. The
    /// old number stays ended: what ran in between is not known.
    fn resume_application(&mut self, release_cid: &str) -> Option<u64> {
        let applied = self.applied_release.as_ref()?;
        if applied.cid != release_cid || self.application.is_some() {
            return None;
        }
        self.application = Some(NEXT_APPLICATION.fetch_add(1, Ordering::Relaxed));
        self.application
    }
}

// ---------------------------------------------------------------------------
// The process-local registry (Ephemeral C)
// ---------------------------------------------------------------------------

struct Registry {
    channels: Mutex<BTreeMap<String, ChannelAdoptionState>>,
    config_refusals: Mutex<Vec<ChannelConfigRefusal>>,
    controller_running: Mutex<bool>,
    last_sweep_unix: Mutex<Option<i64>>,
    sweeps: Mutex<u64>,
    /// **Task 13a.** Every lineage window this process has reverted, newest
    /// last, bounded at [`MAX_REVERTS_KEPT`]. Keyed by nothing: a revert is an
    /// EVENT, not a state, and collapsing two reverts of the same role onto
    /// one row would hide the second.
    reverts: Mutex<Vec<super::revert::RevertReceipt>>,
    /// **Task 14b.** Every lineage window this process has SUNSET, newest
    /// last, bounded at [`MAX_REVERTS_KEPT`]. Same reasoning as `reverts`: a
    /// sunset is an EVENT. Unlike a revert it can happen at most once per
    /// role per crossing, but a peer that crossed twice has two of them and
    /// collapsing them onto a role key would hide the first.
    sunsets: Mutex<Vec<super::sunset::SunsetReceipt>>,
    /// **The fleet's own answer to "what do you run?"** The controller's
    /// last installed-reality read (passport-derived, TTL-cached), kept here
    /// so `GET /admin/adoption` can say per role which DNA and which
    /// coordinator wasm this peer ACTUALLY runs. A release is verified
    /// against exactly this map, so a packager cutting a release FOR this
    /// peer reads it from here rather than from the builder's own conductor —
    /// which is how 2026-09-06's first workspace→fleet release was refused
    /// `coordinator_lineage_mismatch` on 5/7 peers: it was cut for the
    /// workspace's mishpat coordinator, not the fleet's.
    installed_reality: Mutex<Option<(i64, serde_json::Value)>>,
}

/// How many revert receipts `/admin/adoption` keeps. A revert is a rare,
/// ceremonial event — a peer that has done more than this many in one process
/// lifetime has a problem the oldest receipt will not explain, and an
/// unbounded list on a long-lived process is a leak.
const MAX_REVERTS_KEPT: usize = 32;

static REGISTRY: LazyLock<Registry> = LazyLock::new(|| Registry {
    channels: Mutex::new(BTreeMap::new()),
    config_refusals: Mutex::new(Vec::new()),
    controller_running: Mutex::new(false),
    last_sweep_unix: Mutex::new(None),
    sweeps: Mutex::new(0),
    reverts: Mutex::new(Vec::new()),
    sunsets: Mutex::new(Vec::new()),
    installed_reality: Mutex::new(None),
});

/// Record the controller's latest installed-reality read for the report.
/// `Unreachable` / `Absent` are recorded as `null` with the answer named, so a
/// reader can tell "this peer could not read its conductor" from "no roles".
pub fn record_installed_reality(
    read_at_unix: i64,
    reality: &seam_contracts::Answer<super::verify::InstalledReality>,
) {
    let value = match reality {
        Answer::Present(reality) => serde_json::json!({
            "answer": "present",
            "appId": reality.app_id,
            "roles": reality.roles.iter().map(|(role, installed)| {
                (role.clone(), serde_json::json!({
                    "dnaHash": installed.dna_hash,
                    "coordinatorZomes": installed.coordinator_zomes,
                }))
            }).collect::<serde_json::Map<_, _>>(),
        }),
        Answer::Unreachable => serde_json::json!({ "answer": "unreachable", "roles": null }),
        Answer::Absent => serde_json::json!({ "answer": "absent", "roles": null }),
    };
    *REGISTRY.installed_reality.lock().unwrap() = Some((read_at_unix, value));
}

/// Record one reverted window. Called by the controller's revert sweep after
/// the vehicle's revert path returns.
pub fn record_revert(receipt: super::revert::RevertReceipt) {
    let mut reverts = REGISTRY.reverts.lock().unwrap();
    reverts.push(receipt);
    let overflow = reverts.len().saturating_sub(MAX_REVERTS_KEPT);
    if overflow > 0 {
        reverts.drain(..overflow);
    }
}

/// Every revert this process has performed, oldest first.
pub fn reverts() -> Vec<super::revert::RevertReceipt> {
    REGISTRY.reverts.lock().unwrap().clone()
}

/// Record one sunset window. Called by the controller's sunset arm after the
/// vehicle's seal has landed and the window is closed.
pub fn record_sunset(receipt: super::sunset::SunsetReceipt) {
    let mut sunsets = REGISTRY.sunsets.lock().unwrap();
    sunsets.push(receipt);
    let overflow = sunsets.len().saturating_sub(MAX_REVERTS_KEPT);
    if overflow > 0 {
        sunsets.drain(..overflow);
    }
}

/// Every sunset this process has performed, oldest first.
pub fn sunsets() -> Vec<super::sunset::SunsetReceipt> {
    REGISTRY.sunsets.lock().unwrap().clone()
}

pub fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Mark the controller as live. Reported so a flat `/admin/adoption` is
/// distinguishable from "the controller never started".
pub fn mark_controller_running(running: bool) {
    *REGISTRY.controller_running.lock().unwrap() = running;
}

/// Reconcile the registry against the current followed-channel config.
///
/// Channels that left the config are DROPPED (their state was only ever a
/// record of a sweep); channels that arrived get a fresh state; channels that
/// stayed keep their backoff and history. A mode change resets the state, which
/// is the honest thing: the previous verdict was reached under a different
/// participation contract.
pub fn reconcile_followed(followed: &FollowedChannels) {
    let mut channels = REGISTRY.channels.lock().unwrap();
    channels.retain(|id, _| followed.channels.iter().any(|c| &c.channel_id == id));
    for channel in &followed.channels {
        match channels.get_mut(&channel.channel_id) {
            Some(existing) if existing.mode == channel.mode => {}
            _ => {
                channels.insert(
                    channel.channel_id.clone(),
                    ChannelAdoptionState::new(channel),
                );
            }
        }
    }
    *REGISTRY.config_refusals.lock().unwrap() = followed.refused.clone();
}

/// Snapshot of one channel's state, for a sweep to decide whether to skip it.
pub fn channel_state(channel_id: &str) -> Option<ChannelAdoptionState> {
    REGISTRY.channels.lock().unwrap().get(channel_id).cloned()
}

/// Is `channel_id` in the follow set right now? A map lookup, no clone — the
/// sync apply path asks this for every content id it offers.
///
/// A poisoned registry answers `false` rather than panicking: the callers are
/// on the sync apply and signal paths, which must not inherit a panic from
/// here.
pub fn is_followed(channel_id: &str) -> bool {
    REGISTRY
        .channels
        .lock()
        .is_ok_and(|channels| channels.contains_key(channel_id))
}

/// Clear a channel's refusal streak because its canonical election moved to a
/// NEW resolved head while the channel was backing off.
///
/// Called only from the sweep gate, immediately before the bypassed
/// `check_channel` runs and calls [`record_check`]: that call still owns the
/// backoff/verdict/`resolvedHead` transition (this does not touch them), it
/// only makes sure the ladder rung `record_check` computes reflects a streak
/// against the NEW head — one, if it refuses again — rather than a count
/// inherited from a head this check is not even about.
pub fn reset_refusals_for_new_head(channel_id: &str) {
    if let Some(state) = REGISTRY.channels.lock().unwrap().get_mut(channel_id) {
        state.consecutive_refusals = 0;
    }
}

/// Clear the refusal streak and backoff of every channel whose last verdict
/// is `conductor_unavailable`, returning how many it cleared.
///
/// Called once, when a controller built without a conductor is replaced by
/// one wired through it ([`super::watch::spawn_late_bound`]). The verdict is
/// kept — it is still the latest thing this node knows until the next sweep
/// overwrites it — only the timer goes, because a refusal that said "this node
/// has no conductor" carries no information once it has one.
pub fn clear_conductor_unavailable_backoff() -> usize {
    let mut channels = REGISTRY.channels.lock().unwrap();
    let mut cleared = 0;
    for state in channels.values_mut() {
        let waiting_on_conductor = matches!(
            &state.verdict,
            Some(Verdict::Refused { refusal })
                if refusal.reason_code() == RefusalReason::ConductorUnavailable
        );
        if waiting_on_conductor {
            state.consecutive_refusals = 0;
            state.next_check_not_before = None;
            cleared += 1;
        }
    }
    cleared
}

/// Record a completed check for one channel.
pub fn record_check(
    channel_id: &str,
    now_unix_secs: i64,
    head: Option<ResolvedHead>,
    verdict: Verdict,
    attestations: Option<QualifyingEvidence>,
) {
    if let Some(state) = REGISTRY.channels.lock().unwrap().get_mut(channel_id) {
        state.record(now_unix_secs, head, verdict, attestations);
    }
}

/// The release this peer has applied on `channel_id`, if any.
///
/// **C6b — the idempotency read.** The apply arm calls this BEFORE it spends a
/// threshold read, a byte of staging, or a conductor call: a sweep that
/// resolves a head this peer has already applied costs exactly one head
/// resolve and nothing else.
pub fn applied_release(channel_id: &str) -> Option<AppliedRelease> {
    REGISTRY
        .channels
        .lock()
        .unwrap()
        .get(channel_id)
        .and_then(|s| s.applied_release.clone())
}

/// Record that a vehicle applied a release on `channel_id`.
///
/// Separate from [`record_check`] because it is a different KIND of fact: a
/// check is per-sweep and is overwritten every tick, while an apply is a thing
/// this peer did, and it survives every later verdict — including a refusal, so
/// "we applied X and are now refusing Y" is readable rather than erased.
///
/// Returns the number of this application, or `None` when the channel is no longer
/// followed.
pub fn record_applied(
    channel_id: &str,
    applied: AppliedRelease,
    pending_restart: bool,
) -> Option<u64> {
    let mut channels = REGISTRY.channels.lock().unwrap();
    let state = channels.get_mut(channel_id)?;
    Some(state.record_applied(applied, pending_restart))
}

/// [`record_applied`] with what was applied, so that it can be observed. Both at once: an
/// overlapping apply finds what to end by the subject.
pub(crate) fn record_applied_subject(
    channel_id: &str,
    applied: AppliedRelease,
    pending_restart: bool,
    subject: AppliedSubject,
) {
    if let Some(state) = REGISTRY.channels.lock().unwrap().get_mut(channel_id) {
        state.record_applied(applied, pending_restart);
        state.subject = Some(Arc::new(subject));
    }
}

/// Call this before a vehicle starts on `channel_id`. It ends the application there, and
/// on every other channel the one that `change` overlaps.
///
/// Before and not after, because a vehicle that fails halfway has changed this peer too.
pub(crate) fn begin_application(channel_id: &str, change: &Change) {
    let mut channels = REGISTRY.channels.lock().unwrap();
    for (id, state) in channels.iter_mut() {
        if id == channel_id {
            state.end_application();
        } else {
            state.end_application_under(change);
        }
    }
}

/// See [`ChannelAdoptionState::applied_subject`].
pub(crate) fn applied_subject(
    channel_id: &str,
    release_cid: &str,
) -> Option<(Option<u64>, Arc<AppliedSubject>)> {
    let channels = REGISTRY.channels.lock().unwrap();
    channels.get(channel_id)?.applied_subject(release_cid)
}

/// See [`ChannelAdoptionState::resume_application`]. The caller must then look what runs:
/// an apply that failed can have changed the peer.
pub(crate) fn resume_application(channel_id: &str, release_cid: &str) -> Option<u64> {
    let mut channels = REGISTRY.channels.lock().unwrap();
    channels
        .get_mut(channel_id)?
        .resume_application(release_cid)
}

/// Call this before the lineage window of `role` goes back.
pub fn begin_revert(role: &str) {
    let change = Change::Role(role.to_string());
    for state in REGISTRY.channels.lock().unwrap().values_mut() {
        state.end_application_under(&change);
    }
}

/// Whether this peer still runs what `application` put on `channel_id`, and then whether
/// that waits for a restart.
///
/// `None` when something replaced it or began to, when it went back, and when the
/// channel is unfollowed or has another mode. `followed` is the configuration of this
/// moment: the registry learns of a change only at the next sweep.
pub fn standing_application(
    followed: &FollowedChannels,
    channel_id: &str,
    application: u64,
) -> Option<bool> {
    let channels = REGISTRY.channels.lock().unwrap();
    let state = channels.get(channel_id)?;
    let is_followed = followed
        .channels
        .iter()
        .any(|channel| channel.channel_id == channel_id && channel.mode == state.mode);
    is_followed.then(|| state.standing(application)).flatten()
}

/// Record that a sweep completed.
pub fn record_sweep(now_unix_secs: i64) {
    *REGISTRY.last_sweep_unix.lock().unwrap() = Some(now_unix_secs);
    let mut sweeps = REGISTRY.sweeps.lock().unwrap();
    *sweeps = sweeps.saturating_add(1);
}

/// Every channel's state, in channel-id order.
pub fn snapshot() -> Vec<ChannelAdoptionState> {
    REGISTRY
        .channels
        .lock()
        .unwrap()
        .values()
        .cloned()
        .collect()
}

/// Rebuild runtime facts from the controller receipts and verified local tool custody.
pub fn runtime_observation() -> ark_core::passport::RuntimeObservation {
    let channels = snapshot();
    let mut observed = ark_core::passport::RuntimeObservation {
        follows: channels
            .iter()
            .map(|channel| ark_core::passport::FollowPassport {
                channel: channel.channel_id.clone(),
                mode: channel.mode,
                applied_release: channel.applied_release.as_ref().map(|r| r.cid.clone()),
            })
            .collect(),
        tools: Vec::new(),
    };
    if let (Some(path), Some(bin_root)) = (
        crate::runtime_config::config_path(),
        std::env::var_os("BIN_STORE"),
    ) {
        if let Ok(manifest) = elohim_device_runtime::manifest_store::for_runtime_config(&path)
            .and_then(|store| store.read())
        {
            let applied = observed
                .follows
                .iter()
                .filter_map(|f| {
                    f.applied_release
                        .as_ref()
                        .map(|cid| (f.channel.clone(), cid.clone()))
                })
                .collect();
            if let Ok(custody) = elohim_device_runtime::manifest_store::observe(
                &manifest,
                std::path::Path::new(&bin_root),
                &applied,
            ) {
                observed.tools = custody.tools;
                observed.follows.extend(
                    custody
                        .follows
                        .into_iter()
                        .filter(|f| f.channel.starts_with("bin:")),
                );
            }
        }
    }
    observed
}

/// Body for `GET /admin/adoption`.
///
/// **T6's receipt input — extend only additively.** Every field here is either
/// an observation this peer made or a declaration it read; nothing is an
/// authority claim.
pub fn report_json() -> serde_json::Value {
    let channels = snapshot();
    let observed = runtime_observation();
    let config_refusals = REGISTRY.config_refusals.lock().unwrap().clone();
    serde_json::json!({
        "controller": {
            "running": *REGISTRY.controller_running.lock().unwrap(),
            // Whether this BINARY can apply at all, stated as a fact of the
            // build rather than of the config — so `mode: observe` on every
            // channel is never mistaken for a build that could not have done
            // otherwise, and (since T4) `mode: apply` is never mistaken for a
            // build that has a vehicle for the class in question.
            "applyVehiclesCompiled": true,
            // Which artifact classes THIS process actually has a vehicle for.
            // Registered at boot; empty when no vehicles were wired (a node
            // with no conductor and no config path), which is the honest
            // reading of "compiled but not equipped".
            "applyVehicles": super::apply::registered_vehicle_labels(),
            "configKey": RELEASE_CHANNELS_KEY,
            "sweepIntervalSecs": super::watch::SWEEP_INTERVAL_SECS,
            "maxChannelsPerSweep": super::watch::MAX_CHANNELS_PER_SWEEP,
            "maxArtifactBytesPerSweep": super::watch::MAX_ARTIFACT_BYTES_PER_SWEEP,
            "backoffLadderSecs": BACKOFF_LADDER_SECS,
            // A settled channel is resolved once per `restedSweeps + 1` sweeps,
            // so its `lastCheckedAt` can be that many intervals old with no
            // backoff standing; a poked channel is checked every sweep for
            // `alertSweeps`. Named here so a stale-looking row is explicable.
            "restedSweeps": super::watch::RESTED_SWEEPS,
            "alertSweeps": super::watch::ALERT_SWEEPS,
            "sweeps": *REGISTRY.sweeps.lock().unwrap(),
            "lastSweepUnixSecs": *REGISTRY.last_sweep_unix.lock().unwrap(),
        },
        "channels": channels,
        "runtimeObservation": observed,
        // What this peer runs, per role — the map every release is verified
        // against. `null` until the controller's first passport read.
        "installedReality": REGISTRY
            .installed_reality
            .lock()
            .unwrap()
            .as_ref()
            .map(|(read_at, value)| {
                let mut value = value.clone();
                value["readAtUnixSecs"] = serde_json::json!(read_at);
                value
            }),
        "configRefusals": config_refusals,
        // **Task 13a.** What this peer reverted and why. Always present (an
        // empty array on a peer that never crossed), because an operator
        // checking "did my revert land?" must be able to tell an empty list
        // from a field this build does not have.
        "reverts": reverts(),
        // **Task 14b.** What this peer sealed shut, and under which commitment.
        // Always present (an empty array on a peer that never sunset) for the
        // same reason `reverts` is: an operator checking "did my sunset land?"
        // must be able to tell an empty list from a field this build lacks.
        // It is the ONLY place the close/open hashes surface outside a
        // conductor.
        "sunsets": sunsets(),
        // What the last release retention pass kept and let go, per channel.
        // `null` until the first pass (one interval after boot).
        "retention": super::retention::report_json(),
        // Why this peer holds each blob in its blob store, by reason, and the
        // blobs it brought here itself that nothing names. `null` until the
        // first pass. Node-local: the doorway's projection of this report
        // does not carry it.
        "holds": crate::services::holds::report_json(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn observe(id: &str) -> FollowedChannel {
        FollowedChannel {
            channel_id: id.to_string(),
            mode: AdoptionMode::Observe,
        }
    }

    #[test]
    fn a_bare_channel_id_defaults_to_observe() {
        let parsed = parse_followed_channels("runtime:coordinators:elohim:commons");
        assert_eq!(
            parsed.channels,
            vec![observe("runtime:coordinators:elohim:commons")]
        );
        assert!(parsed.refused.is_empty());
    }

    #[test]
    fn commas_newlines_and_spaces_all_separate_entries() {
        let parsed = parse_followed_channels(
            " runtime:coordinators:elohim:commons=observe ,\n runtime:config:elohim:commons ",
        );
        assert_eq!(
            parsed.channels,
            vec![
                observe("runtime:coordinators:elohim:commons"),
                observe("runtime:config:elohim:commons"),
            ]
        );
    }

    /// An unknown mode must never silently degrade to `observe`: a peer told to
    /// `apply` that quietly observes looks compliant while doing something
    /// else. It is refused, and the refusal is REPORTED — dropping it is how
    /// "I edited the ConfigMap and nothing happened" becomes unanswerable.
    #[test]
    fn an_illegal_mode_is_refused_and_reported_never_downgraded() {
        let parsed = parse_followed_channels("runtime:coordinators:elohim:commons=aply");
        assert!(parsed.channels.is_empty());
        assert_eq!(parsed.refused.len(), 1);
        assert_eq!(
            parsed.refused[0].refusal.reason_code(),
            RefusalReason::ModeNotPermitted
        );
        assert_eq!(
            parsed.refused[0].entry,
            "runtime:coordinators:elohim:commons=aply"
        );
    }

    /// **T4's mode gate, and its default.** `apply` is now a legal declaration
    /// — and it must be spelled exactly, per channel. A bare channel id, and
    /// anything that merely LOOKS like `apply`, must never become one: a peer
    /// that applies because of a typo is the failure mode the whole
    /// observe-first ladder exists to avoid.
    #[test]
    fn apply_is_legal_but_only_when_asked_for_by_exact_name() {
        let parsed = parse_followed_channels(
            "runtime:coordinators:elohim:canary-a=apply, runtime:config:elohim:commons",
        );
        assert_eq!(
            parsed.channels,
            vec![
                FollowedChannel {
                    channel_id: "runtime:coordinators:elohim:canary-a".to_string(),
                    mode: AdoptionMode::Apply,
                },
                observe("runtime:config:elohim:commons"),
            ],
            "apply must be per-channel and observe must remain the bare default"
        );
        assert!(parsed.refused.is_empty());
        assert!(AdoptionMode::Apply.applies());
        assert!(!AdoptionMode::Observe.applies());

        // Near-misses are refusals, never applies.
        for typo in ["aply", "apply!", "applying", "app ly", "APPLY-", "auto"] {
            let entry = format!("runtime:coordinators:elohim:x={typo}");
            let parsed = parse_followed_channels(&entry);
            assert!(
                parsed.channels.is_empty() && parsed.refused.len() == 1,
                "'{typo}' must refuse, not apply"
            );
        }
        // Case and surrounding whitespace are the only tolerances.
        assert_eq!(AdoptionMode::parse(" APPLY "), Ok(AdoptionMode::Apply));
    }

    /// **The canary-first-adoption fix.** `canary` is the third legal mode,
    /// spelled exactly, per channel — the same discipline `apply` got in T4.
    /// A typo must refuse, never silently become a mode that ACTS.
    #[test]
    fn canary_is_legal_but_only_when_asked_for_by_exact_name() {
        let parsed = parse_followed_channels(
            "runtime:coordinators:elohim:canary-a=canary, runtime:config:elohim:commons",
        );
        assert_eq!(
            parsed.channels,
            vec![
                FollowedChannel {
                    channel_id: "runtime:coordinators:elohim:canary-a".to_string(),
                    mode: AdoptionMode::Canary,
                },
                observe("runtime:config:elohim:commons"),
            ],
            "canary must be per-channel and observe must remain the bare default"
        );
        assert!(parsed.refused.is_empty());
        assert!(AdoptionMode::Canary.applies());

        // Near-misses are refusals, never a silent canary.
        for typo in [
            "canry",
            "canary!",
            "canarying",
            "can ary",
            "CANARY-",
            "canaries",
        ] {
            let entry = format!("runtime:coordinators:elohim:x={typo}");
            let parsed = parse_followed_channels(&entry);
            assert!(
                parsed.channels.is_empty() && parsed.refused.len() == 1,
                "'{typo}' must refuse, not become canary"
            );
        }
        // Case and surrounding whitespace are the only tolerances.
        assert_eq!(AdoptionMode::parse(" CANARY "), Ok(AdoptionMode::Canary));
    }

    /// A mode CHANGE resets the channel's state — the previous verdict was
    /// reached under a different participation contract, and an
    /// `appliedRelease` carried across an observe⇄apply flip would let a
    /// re-enabled channel claim convergence it never re-established.
    #[test]
    fn flipping_a_channel_between_observe_and_apply_resets_its_state() {
        let mut state = ChannelAdoptionState::new(&observe("c"));
        state.applied_release = Some(AppliedRelease {
            cid: "uhCkkOld".to_string(),
            at: 1_000,
            vehicle: "sync_coordinators".to_string(),
            carry: None,
        });
        state.pending_restart = true;

        let flipped = ChannelAdoptionState::new(&FollowedChannel {
            channel_id: "c".to_string(),
            mode: AdoptionMode::Apply,
        });
        assert_eq!(flipped.applied_release, None);
        assert!(!flipped.pending_restart);
        assert_ne!(flipped.mode, state.mode);
    }

    #[test]
    fn a_duplicate_declaration_of_the_same_channel_collapses() {
        let same = parse_followed_channels("a=observe,a=observe");
        assert_eq!(same.channels.len(), 1);
        assert!(same.refused.is_empty());
    }

    /// **C6a.** The ladder is finite: a channel that refuses forever holds at
    /// the ceiling, so the controller neither hammers nor gives up.
    #[test]
    fn transient_refusals_climb_a_finite_ladder_and_hold_at_the_ceiling() {
        let mut state = ChannelAdoptionState::new(&observe("c"));
        let mut previous = 0i64;
        for sweep in 1..=10 {
            let now = sweep * 10_000;
            state.record(
                now,
                None,
                Verdict::Refused {
                    refusal: AdoptionRefusal::new(RefusalReason::ArtifactUnavailable, "no peer"),
                },
                None,
            );
            let delay = state.next_check_not_before.unwrap() - now;
            assert!(delay <= TERMINAL_BACKOFF_SECS as i64, "ladder is finite");
            assert!(delay >= previous, "ladder is monotone");
            previous = delay;
        }
        assert_eq!(previous, TERMINAL_BACKOFF_SECS as i64);
    }

    /// A terminal refusal parks at the ceiling on the FIRST sweep. Climbing to
    /// it would spend four more conductor round trips on a question only a new
    /// release can reopen.
    #[test]
    fn a_terminal_refusal_parks_at_the_ceiling_immediately() {
        let mut state = ChannelAdoptionState::new(&observe("c"));
        state.record(
            1_000,
            None,
            Verdict::Refused {
                refusal: AdoptionRefusal::new(
                    RefusalReason::DnaLineageMismatch,
                    "role lamad binds a different DNA",
                ),
            },
            None,
        );
        assert_eq!(
            state.next_check_not_before,
            Some(1_000 + TERMINAL_BACKOFF_SECS as i64)
        );
        assert!(state.is_backing_off(1_500));
        assert!(!state.is_backing_off(1_000 + TERMINAL_BACKOFF_SECS as i64));
    }

    /// The r10 defect this guards: a channel refused non-transiently (a
    /// `coordinator_lineage_mismatch`, terminal backoff) whose canonical
    /// election then moves to a NEW release on the SAME channel must not sit
    /// out the 30-minute timer — the refusal was about the OLD head, and a
    /// different resolved head is new information regardless of what the
    /// timer says. `should_skip_for_backoff` is the pure decision the sweep
    /// gate consults every tick; unlike `is_backing_off` it also takes the
    /// freshly-resolved head cid so the two concerns (is a timer running? is
    /// this still the same situation the timer was about?) are each testable
    /// on their own.
    #[test]
    fn backoff_is_bypassed_only_when_the_resolved_head_actually_changed() {
        let mut state = ChannelAdoptionState::new(&observe("c"));
        state.record(
            1_000,
            Some(ResolvedHead {
                cid: "uhCkkH1".to_string(),
                tier: HeadTier::Staging,
            }),
            Verdict::Refused {
                refusal: AdoptionRefusal::new(
                    RefusalReason::CoordinatorLineageMismatch,
                    "james's own reality moved out from under H1",
                ),
            },
            None,
        );
        assert!(state.is_backing_off(1_100), "terminal backoff is running");

        // (no backoff) -> check: the base case `is_backing_off` already
        // covers, restated here so the three cases in this test read as one
        // table.
        let fresh = ChannelAdoptionState::new(&observe("c"));
        assert!(!fresh.should_skip_for_backoff(1_100, Some("uhCkkH1")));

        // (backoff active, head unchanged) -> skip: the election still
        // resolves the same H1 this refusal was about — nothing new to act
        // on, honour the timer.
        assert!(state.should_skip_for_backoff(1_100, Some("uhCkkH1")));

        // (backoff active, head changed) -> check: the steward published H2
        // on the same channel; the election now resolves H2, which this row
        // has never been judged against. The timer must not apply.
        assert!(!state.should_skip_for_backoff(1_100, Some("uhCkkH2")));

        // (backoff active, election read failed) -> skip: unreachable/absent
        // carries no new information, so the existing timer still governs —
        // no behaviour change on that path.
        assert!(state.should_skip_for_backoff(1_100, None));

        // Once the backoff window itself has elapsed, the timer no longer
        // applies regardless of the head — `is_backing_off` alone decides.
        assert!(
            !state.should_skip_for_backoff(1_000 + TERMINAL_BACKOFF_SECS as i64, Some("uhCkkH1"))
        );
    }

    /// **C4.** A success or an honest idle clears the ladder entirely — a cured
    /// channel is checked at full cadence on the very next sweep.
    #[test]
    fn success_and_honest_idle_both_clear_the_backoff() {
        let mut state = ChannelAdoptionState::new(&observe("c"));
        state.record(
            1_000,
            None,
            Verdict::Refused {
                refusal: AdoptionRefusal::new(RefusalReason::ArtifactUnavailable, "no peer"),
            },
            None,
        );
        assert!(state.next_check_not_before.is_some());
        state.record(
            2_000,
            None,
            Verdict::Idle {
                note: "no election".to_string(),
            },
            None,
        );
        assert_eq!(state.next_check_not_before, None);
        assert_eq!(state.consecutive_refusals, 0);
    }

    /// **C4.** The three tiers are distinguishable, and a missing
    /// `canonical_earned` reads as `none` — never as `staging`. Claiming a tier
    /// the answer carries no evidence for is the failure this mirrors
    /// `ContentHeadWire::canonical_tier_label` to avoid.
    #[test]
    fn head_tier_never_invents_an_election() {
        assert_eq!(
            HeadTier::from_canonical_earned(Some(true)),
            HeadTier::Earned
        );
        assert_eq!(
            HeadTier::from_canonical_earned(Some(false)),
            HeadTier::Staging
        );
        assert_eq!(HeadTier::from_canonical_earned(None), HeadTier::None);
        assert_eq!(HeadTier::None.label(), "none");
    }

    #[test]
    fn verdicts_project_the_metric_reason_label() {
        assert_eq!(
            Verdict::Ok {
                release_cid: "x".into(),
                runs_target: false,
            }
            .reason_label(),
            "ok"
        );
        assert_eq!(
            Verdict::Idle {
                note: "n".to_string()
            }
            .reason_label(),
            "idle"
        );
        assert_eq!(
            Verdict::Refused {
                refusal: AdoptionRefusal::new(RefusalReason::ThresholdUnchecked, "t")
            }
            .reason_label(),
            "threshold_unchecked"
        );
    }

    /// **T6's receipt contract.** The wire shape is pinned because it is
    /// consumed by a task that has not been written yet: a rename here would be
    /// silent until that receipt lands red on a live mesh. Both discriminators
    /// are asserted — the atom's keyed `{ok} | {refusal: …}` AND the tagged
    /// `state`, which is the only one that can name `idle`.
    #[test]
    fn the_admin_adoption_verdict_shape_is_pinned_for_t6() {
        let ok = serde_json::to_value(Verdict::Ok {
            release_cid: "uhCkkWinner".to_string(),
            runs_target: false,
        })
        .unwrap();
        assert_eq!(ok["state"], "ok");
        assert_eq!(ok["ok"], true);
        assert_eq!(ok["releaseCid"], "uhCkkWinner");
        assert_eq!(ok["runsTarget"], false);

        // T4 (2026-09-08): the by-bytes exit surfaced on an `observe`-mode
        // peer — the ceremony's "runs the target bytes" adoption check reads
        // exactly this bit.
        let ok_runs_target = serde_json::to_value(Verdict::Ok {
            release_cid: "uhCkkWinner".to_string(),
            runs_target: true,
        })
        .unwrap();
        assert_eq!(ok_runs_target["state"], "ok");
        assert_eq!(ok_runs_target["runsTarget"], true);

        let refused = serde_json::to_value(Verdict::Refused {
            refusal: AdoptionRefusal::new(RefusalReason::DnaLineageMismatch, "role lamad"),
        })
        .unwrap();
        assert_eq!(refused["state"], "refused");
        assert_eq!(refused["refusal"]["reason"], "dna_lineage_mismatch");
        assert_eq!(refused["refusal"]["arm"], "verify");
        assert_eq!(refused["refusal"]["transient"], false);
        assert_eq!(refused["refusal"]["detail"], "role lamad");

        let idle = serde_json::to_value(Verdict::Idle {
            note: "no election".to_string(),
        })
        .unwrap();
        assert_eq!(idle["state"], "idle");
        assert!(
            idle.get("ok").is_none() && idle.get("refusal").is_none(),
            "idle is neither a pass nor a refusal — it must not answer to either key"
        );
    }

    /// **T4, additive.** The `applied` verdict extends the pinned shape without
    /// breaking it: a T6 reader keyed on the atom's `{ok} | {refusal}` contract
    /// still sees `ok: true`, while a reader keyed on the tagged `state` gets
    /// the strictly more informative `applied` plus the vehicle that acted and
    /// whether anything actually changed.
    #[test]
    fn the_applied_verdict_extends_the_pinned_shape_without_breaking_it() {
        let fresh = serde_json::to_value(Verdict::Applied {
            release_cid: "uhCkkWinner".to_string(),
            vehicle: "sync_coordinators".to_string(),
            already_current: false,
        })
        .unwrap();
        assert_eq!(fresh["state"], "applied");
        assert_eq!(fresh["ok"], true, "T6's keyed contract still answers");
        assert_eq!(fresh["releaseCid"], "uhCkkWinner");
        assert_eq!(fresh["vehicle"], "sync_coordinators");
        assert_eq!(fresh["alreadyCurrent"], false);

        let converged = Verdict::Applied {
            release_cid: "uhCkkWinner".to_string(),
            vehicle: "sync_coordinators".to_string(),
            already_current: true,
        };
        assert_eq!(
            converged.reason_label(),
            super::super::REASON_ALREADY_CURRENT,
            "a converged peer must not be metered as a continuously-applying one"
        );
        assert_eq!(
            Verdict::Applied {
                release_cid: "c".to_string(),
                vehicle: "v".to_string(),
                already_current: false,
            }
            .reason_label(),
            super::super::REASON_OK
        );
    }

    /// **The canary-first-adoption fix.** `waiting` extends the pinned shape
    /// the same additive way `applied` does: `ok: true` because the release
    /// DID verify, plus its own `reason`/`detail` so a T6 reader can tell "not
    /// applied because staging" apart from "not applied because refused".
    #[test]
    fn the_waiting_verdict_extends_the_pinned_shape_without_breaking_it() {
        let waiting = serde_json::to_value(Verdict::Waiting {
            release_cid: "uhCkkStaging".to_string(),
            reason: WaitReason::Promotion,
            detail: "verified; this peer adopts only earned releases — the canary soaks it \
                     first"
                .to_string(),
        })
        .unwrap();
        assert_eq!(waiting["state"], "waiting");
        assert_eq!(waiting["ok"], true, "T6's keyed contract still answers");
        assert_eq!(waiting["releaseCid"], "uhCkkStaging");
        assert_eq!(waiting["reason"], super::super::REASON_AWAITING_PROMOTION);
        assert!(waiting.get("refusal").is_none(), "waiting is not a refusal");
    }

    /// The `state` discriminator is a dashboard contract exactly like the
    /// refusal-reason label set (`refusal_reason_labels_are_stable` in
    /// `mod.rs`) — pinning it makes a rename a deliberate, test-visible act
    /// rather than a silent break of whatever reads `/admin/adoption`.
    #[test]
    fn the_verdict_state_tags_are_stable() {
        fn state_tag(v: &Verdict) -> String {
            serde_json::to_value(v).unwrap()["state"]
                .as_str()
                .unwrap()
                .to_string()
        }
        assert_eq!(
            state_tag(&Verdict::Idle {
                note: "n".to_string()
            }),
            "idle"
        );
        assert_eq!(
            state_tag(&Verdict::Ok {
                release_cid: "c".to_string(),
                runs_target: false,
            }),
            "ok"
        );
        assert_eq!(
            state_tag(&Verdict::Applied {
                release_cid: "c".to_string(),
                vehicle: "v".to_string(),
                already_current: false,
            }),
            "applied"
        );
        assert_eq!(
            state_tag(&Verdict::Waiting {
                release_cid: "c".to_string(),
                reason: WaitReason::Declaration,
                detail: "d".to_string(),
            }),
            "waiting"
        );
        assert_eq!(
            state_tag(&Verdict::Refused {
                refusal: AdoptionRefusal::new(RefusalReason::ThresholdUnchecked, "t"),
            }),
            "refused"
        );
    }

    /// A successful apply clears the backoff exactly as `Ok`/`Idle` do — a
    /// converged channel is re-checked at full cadence, which is what makes a
    /// REVERT (the ceremony declaring a prior head canonical) land in one
    /// sweep instead of up to half an hour later.
    #[test]
    fn a_successful_apply_clears_the_backoff_so_a_revert_lands_next_sweep() {
        let mut state = ChannelAdoptionState::new(&FollowedChannel {
            channel_id: "c".to_string(),
            mode: AdoptionMode::Apply,
        });
        state.record(
            1_000,
            None,
            Verdict::Refused {
                refusal: AdoptionRefusal::new(RefusalReason::DeferredBackpressure, "under load"),
            },
            None,
        );
        assert!(state.next_check_not_before.is_some());
        state.record(
            2_000,
            None,
            Verdict::Applied {
                release_cid: "uhCkkA".to_string(),
                vehicle: "sync_coordinators".to_string(),
                already_current: false,
            },
            None,
        );
        assert_eq!(state.next_check_not_before, None);
        assert_eq!(state.consecutive_refusals, 0);
        assert!(!state.is_backing_off(2_001));
    }

    /// **Peer-pull (2026-09-04).** `artifact_unavailable` is transient, so a
    /// channel whose bytes have not replicated climbs the ladder — 30 s, then
    /// 120 s, then 600 s — and both epic deliveries of 2026-09-04 sat there
    /// until an operator hand-PUT the blob. With
    /// [`super::artifact_pull::PeerPullArtifactSource`] wired, the pull that finally
    /// lands must put the channel back on FULL cadence, not leave it serving
    /// its climbed rung: the ladder measures consecutive refusals, and the
    /// first non-refusal is the evidence that the condition is over.
    #[test]
    fn a_pull_that_finally_lands_clears_the_artifact_unavailable_ladder() {
        let mut state = ChannelAdoptionState::new(&FollowedChannel {
            channel_id: "runtime:coordinators:elohim:epic".to_string(),
            mode: AdoptionMode::Apply,
        });
        for tick in 1..=3 {
            state.record(
                1_000 * tick,
                None,
                Verdict::Refused {
                    refusal: AdoptionRefusal::new(
                        RefusalReason::ArtifactUnavailable,
                        "blob is not held locally",
                    ),
                },
                None,
            );
        }
        assert_eq!(state.consecutive_refusals, 3);
        let climbed = state
            .next_check_not_before
            .expect("a transient refusal is on the ladder");
        assert!(climbed > 3_000, "three refusals have climbed the ladder");

        state.record(
            4_000,
            None,
            Verdict::Applied {
                release_cid: "uhCkkPulledThenApplied".to_string(),
                vehicle: "sync_coordinators".to_string(),
                already_current: false,
            },
            None,
        );
        assert_eq!(
            state.consecutive_refusals, 0,
            "the ladder is reset, not held"
        );
        assert_eq!(state.next_check_not_before, None);
        assert!(!state.is_backing_off(4_001));
    }

    /// **Already current BY BYTES (2026-09-04).** The by-bytes exit reports
    /// `Applied { already_current: true }` with the
    /// [`super::VEHICLE_ALREADY_INSTALLED`] label — a success, so it clears the
    /// ladder a run of `coordinator_lineage_mismatch` refusals had climbed, and
    /// it records an `appliedRelease` the C6b exit reads next sweep.
    #[test]
    fn already_current_by_bytes_clears_the_ladder_and_records_the_applied_release() {
        let mut state = ChannelAdoptionState::new(&FollowedChannel {
            channel_id: "runtime:coordinators:elohim:epic".to_string(),
            mode: AdoptionMode::Apply,
        });
        state.record(
            1_000,
            None,
            Verdict::Refused {
                refusal: AdoptionRefusal::new(
                    RefusalReason::CoordinatorLineageMismatch,
                    "release supersedes coordinator wasm this peer does not run",
                ),
            },
            None,
        );
        assert_eq!(state.consecutive_refusals, 1);

        state.record_applied(
            AppliedRelease {
                cid: "uhCkktI48lSxdGOi7Hx9Ew10wkmq1iDrJJ98oG7W02G3q6".to_string(),
                at: 2_000,
                vehicle: super::super::VEHICLE_ALREADY_INSTALLED.to_string(),
                carry: None,
            },
            false,
        );
        state.record(
            2_000,
            None,
            Verdict::Applied {
                release_cid: "uhCkktI48lSxdGOi7Hx9Ew10wkmq1iDrJJ98oG7W02G3q6".to_string(),
                vehicle: super::super::VEHICLE_ALREADY_INSTALLED.to_string(),
                already_current: true,
            },
            None,
        );

        assert_eq!(state.consecutive_refusals, 0);
        assert_eq!(state.next_check_not_before, None);
        assert!(
            !state.pending_restart,
            "nothing was staged — no vehicle ran at all"
        );
        let applied = state
            .applied_release
            .as_ref()
            .expect("the C6b exit needs an appliedRelease to read next sweep");
        assert_eq!(applied.vehicle, super::super::VEHICLE_ALREADY_INSTALLED);
        assert_eq!(
            state.verdict.as_ref().unwrap().reason_label(),
            super::super::REASON_ALREADY_CURRENT
        );
    }

    /// **The canary-first fix.** `Waiting` is neither a pass-and-stop nor a
    /// refusal — a peer in `apply` mode that verified a STAGING head is doing
    /// nothing wrong, so it must be checked at full cadence next sweep, never
    /// throttled by the ladder that exists for genuine refusals.
    #[test]
    fn a_waiting_verdict_clears_the_backoff_and_never_counts_as_a_refusal() {
        let mut state = ChannelAdoptionState::new(&FollowedChannel {
            channel_id: "c".to_string(),
            mode: AdoptionMode::Apply,
        });
        state.record(
            1_000,
            None,
            Verdict::Refused {
                refusal: AdoptionRefusal::new(RefusalReason::ArtifactUnavailable, "no peer"),
            },
            None,
        );
        assert!(state.next_check_not_before.is_some());
        state.record(
            2_000,
            Some(ResolvedHead {
                cid: "uhCkkStaging".to_string(),
                tier: HeadTier::Staging,
            }),
            Verdict::Waiting {
                release_cid: "uhCkkStaging".to_string(),
                reason: WaitReason::Promotion,
                detail: "verified; this peer adopts only earned releases — the canary soaks it \
                         first"
                    .to_string(),
            },
            Some(QualifyingEvidence {
                qualifying: 0,
                threshold: 1,
                total: 0,
                ..Default::default()
            }),
        );
        assert_eq!(state.next_check_not_before, None);
        assert_eq!(state.consecutive_refusals, 0);
        assert_eq!(
            state.verdict.as_ref().unwrap().reason_label(),
            super::super::REASON_AWAITING_PROMOTION
        );
        assert!(
            state.attestations.is_some(),
            "soak progress is reported even though it was never enforced"
        );
    }

    /// `pendingRestart` is STICKY. A staged binary is on disk until a restart
    /// consumes it; a later sweep reporting `pendingRestart: false` while the
    /// slot still exists is exactly the lie T6's receipt would read as "the
    /// swap already happened".
    #[test]
    fn an_application_stands_until_it_is_replaced_or_taken_back() {
        let mut state = ChannelAdoptionState::new(&FollowedChannel {
            channel_id: "runtime:lineage:elohim:mesh".to_string(),
            mode: AdoptionMode::Canary,
        });
        let release = |cid: &str| AppliedRelease {
            cid: cid.to_string(),
            at: 1_000,
            vehicle: "a vehicle".to_string(),
            carry: None,
        };
        let role = |role: &str| Change::Role(role.to_string());
        let first = state.record_applied(release("A"), false);
        assert_eq!(state.standing(first), Some(false));

        let other = state.record_applied(release("B"), false);
        assert_eq!(state.standing(first), None, "B replaced A");
        assert_eq!(state.standing(other), Some(false));

        let again = state.record_applied(release("A"), false);
        state.subject = Some(Arc::new(AppliedSubject::of(role("lamad"))));
        assert_eq!(state.standing(first), None, "a later A is not the first A");
        state.end_application_under(&role("imagodei"));
        assert_eq!(state.standing(again), Some(false), "another role changed");
        state.end_application_under(&role("lamad"));
        assert_eq!(state.standing(again), None, "its own role changed");

        let staged = state.record_applied(release("C"), true);
        assert_eq!(state.standing(staged), Some(true));
        state.end_application();
        assert_eq!(state.standing(staged), None, "a vehicle started here");
    }

    #[test]
    fn an_ended_application_resumes_under_a_new_number() {
        let mut state = ChannelAdoptionState::new(&FollowedChannel {
            channel_id: "runtime:coordinators:elohim:mesh".to_string(),
            mode: AdoptionMode::Apply,
        });
        let release = |cid: &str| AppliedRelease {
            cid: cid.to_string(),
            at: 1_000,
            vehicle: "a vehicle".to_string(),
            carry: None,
        };
        assert_eq!(state.applied_subject("A"), None, "nothing is applied");
        let first = state.record_applied(release("A"), false);
        assert_eq!(state.applied_subject("A"), None, "not known what it is");
        let coordinators = Arc::new(AppliedSubject::of(Change::AnyRole));
        state.subject = Some(coordinators.clone());
        let running = Some((Some(first), coordinators.clone()));
        assert_eq!(state.applied_subject("A"), running);
        assert_eq!(state.applied_subject("B"), None, "another release");
        assert_eq!(state.resume_application("A"), None, "it never ended");

        state.end_application_under(&Change::Role("lamad".to_string()));
        let ended = Some((None, coordinators));
        assert_eq!(state.applied_subject("A"), ended, "it may run still");
        assert_eq!(state.resume_application("B"), None, "another release");
        let again = state.resume_application("A").expect("a new number");
        assert_eq!(state.standing(first), None, "the first one stays ended");
        assert_eq!(state.standing(again), Some(false));

        state.record_applied(release("B"), false);
        assert_eq!(state.applied_subject("B"), None, "A's subject is not B's");
    }

    /// The coordinators of each role, by the name of its one zome's hash.
    fn coordinators(roles: &[(&str, &str)]) -> TargetCoordinators {
        let zome = |hash: &str| BTreeMap::from([("zome".to_string(), hash.to_string())]);
        let roles = roles.iter();
        roles
            .map(|(role, hash)| (role.to_string(), zome(hash)))
            .collect()
    }

    #[test]
    fn a_release_touches_the_roles_it_carries() {
        let has_role = |role: &str| role != "newer";
        let mut bundle = AppliedSubject::of(Change::AnyRole);
        assert!(bundle.required_roles(has_role).is_empty(), "not known");
        let carried = coordinators(&[("lamad", "new"), ("newer", "new")]);
        bundle.target_coordinators = Answer::Present(carried);
        let lamad = BTreeSet::from(["lamad".to_string()]);
        assert_eq!(bundle.required_roles(has_role), lamad);
        bundle.is_whole_app = true;
        assert_eq!(
            bundle.required_roles(has_role).len(),
            2,
            "also a missing one"
        );
        let crossed = AppliedSubject::of(Change::Role("lamad".to_string()));
        assert_eq!(crossed.required_roles(has_role), lamad);
    }

    #[test]
    fn a_release_runs_where_every_role_was_read_with_its_coordinators() {
        let mut bundle = AppliedSubject::of(Change::AnyRole);
        bundle.applies_to = serde_json::from_value(serde_json::json!({
            "roles": { "lamad": { "dnaHash": "dna", "coordinatorWasmHashes": [] } },
        }))
        .unwrap();
        let carried = coordinators(&[("lamad", "new"), ("mishpat", "new")]);
        let required = carried.keys().cloned().collect();
        bundle.target_coordinators = Answer::Present(carried);
        let runs_on = |installed: &[(&str, &str)]| {
            let role = |(role, coordinator_zomes): (String, _)| {
                let installed = verify::InstalledRole {
                    role: role.clone(),
                    dna_hash: "dna".to_string(),
                    coordinator_zomes,
                    constitution_root: None,
                };
                (role, installed)
            };
            let reality = InstalledReality {
                app_id: "elohim".to_string(),
                roles: coordinators(installed).into_iter().map(role).collect(),
            };
            bundle.runs_on(&Answer::Present(reality), &required)
        };
        assert!(runs_on(&[("lamad", "new"), ("mishpat", "new")]));
        assert!(!runs_on(&[("lamad", "new"), ("mishpat", "old")]));
        assert!(!runs_on(&[("lamad", "new")]), "one was not read");
        assert!(!bundle.runs_on(&Answer::Unreachable, &required));
    }

    #[test]
    fn changes_overlap_when_the_second_can_replace_what_the_first_put() {
        let role = |role: &str| Change::Role(role.to_string());
        let apps = |slug: &str| Change::Apps([slug.to_string()].into());
        for (one, two, expected) in [
            (Change::AnyRole, Change::AnyRole, true),
            (Change::AnyRole, role("lamad"), true),
            (role("lamad"), role("lamad"), true),
            (role("lamad"), role("imagodei"), false),
            (Change::Settings, Change::Settings, true),
            (Change::Program, Change::Program, true),
            (apps("home"), apps("home"), true),
            (apps("home"), apps("lamad"), false),
            (Change::Settings, Change::AnyRole, false),
            (Change::Program, apps("home"), false),
        ] {
            assert_eq!(one.overlaps(&two), expected, "{one:?} {two:?}");
            assert_eq!(two.overlaps(&one), expected, "{two:?} {one:?}");
        }
    }

    #[test]
    fn a_pending_restart_is_never_cleared_by_a_later_sweep() {
        let mut state = ChannelAdoptionState::new(&FollowedChannel {
            channel_id: "runtime:binary:elohim:mesh".to_string(),
            mode: AdoptionMode::Apply,
        });
        state.record_applied(
            AppliedRelease {
                cid: "uhCkkBinary".to_string(),
                at: 1_000,
                vehicle: "exe_slot_stage".to_string(),
                carry: None,
            },
            true,
        );
        // A LATER apply of a class that stages nothing must not clear it.
        state.record_applied(
            AppliedRelease {
                cid: "uhCkkConfig".to_string(),
                at: 2_000,
                vehicle: "runtime_config_reload".to_string(),
                carry: None,
            },
            false,
        );
        assert!(state.pending_restart, "pendingRestart must not be cleared");
        assert_eq!(state.applied_release.as_ref().map(|a| a.at), Some(2_000));

        // And an ordinary sweep verdict leaves both alone entirely.
        state.record(
            3_000,
            None,
            Verdict::Idle {
                note: "no election".to_string(),
            },
            None,
        );
        assert!(state.pending_restart);
        assert_eq!(state.applied_release.as_ref().map(|a| a.at), Some(2_000));
    }

    /// The report names the build's posture as a FACT OF THE BINARY, so a
    /// reader never has to infer from the per-channel modes whether applying
    /// was a config choice that could have gone the other way.
    #[test]
    fn the_report_states_the_builds_apply_posture() {
        let report = report_json();
        assert_eq!(report["controller"]["applyVehiclesCompiled"], true);
        // Installed reality rides the report once recorded — the per-role map a
        // packager reads to cut a release FOR this peer.
        {
            use super::super::verify::{InstalledReality, InstalledRole};
            let mut roles = std::collections::BTreeMap::new();
            roles.insert(
                "mishpat".to_string(),
                InstalledRole {
                    role: "mishpat".to_string(),
                    dna_hash: "uhC0kdna".to_string(),
                    coordinator_zomes: [("mishpat".to_string(), "uhCokwasm".to_string())]
                        .into_iter()
                        .collect(),
                    constitution_root: None,
                },
            );
            record_installed_reality(
                4_242,
                &Answer::Present(InstalledReality {
                    app_id: "elohim".to_string(),
                    roles,
                }),
            );
            let report = report_json();
            assert_eq!(report["installedReality"]["answer"], "present");
            assert_eq!(report["installedReality"]["readAtUnixSecs"], 4_242);
            assert_eq!(
                report["installedReality"]["roles"]["mishpat"]["coordinatorZomes"]["mishpat"],
                "uhCokwasm"
            );
            record_installed_reality(4_243, &Answer::Unreachable);
            let report = report_json();
            assert_eq!(report["installedReality"]["answer"], "unreachable");
            assert!(report["installedReality"]["roles"].is_null());
        }
        assert!(
            report["controller"]["applyVehicles"].is_array(),
            "the equipped classes are a fact this node reports, not one a reader infers"
        );
        assert_eq!(report["controller"]["configKey"], RELEASE_CHANNELS_KEY);
        assert!(report["channels"].is_array());
        assert!(report["configRefusals"].is_array());
    }
}
