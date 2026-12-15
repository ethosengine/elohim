//! The runtime declaration and its pure validation and identity operations.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

/// Current runtime-manifest schema version: the one every manifest is emitted at unless its
/// content needs a later one ([`RuntimeManifest::required_schema`]).
pub const MANIFEST_SCHEMA: u32 = 1;

/// The schema a manifest needs once any child carries `require_tier`. An ark that predates the
/// field refuses any schema but 1, so it refuses such a manifest rather than ignoring the
/// requirement and starting the child below it. A manifest without the field stays schema 1,
/// with its bytes and CID unchanged.
pub const MANIFEST_SCHEMA_REQUIRE_TIER: u32 = 2;

/// Schema key used when a runtime manifest becomes an EPR Manifest payload.
pub const MANIFEST_KIND: &str = "runtime-manifest";

/// AQ, AV: the longest shutdown grace a child may declare, in milliseconds, so whoever waits for
/// ark's stop (ark itself, and `epr device supervise`, whose hard bound is this plus a margin) can
/// hold every declared grace. A manifest declaring more is refused, never clamped, by its own
/// check ([`RuntimeManifest::check_shutdown_grace`]) where a declaration is accepted and where ark
/// starts; reading one (every decode) never fails on it, so a head stored before the bound can
/// still be read, stopped and declared again. Ten minutes outlasts any real shutdown and keeps a
/// wait a person can see end.
pub const MAX_SHUTDOWN_GRACE_MS: u64 = 600_000;

/// A content-addressed declaration of the processes occupying one berth.
///
/// KEPT rather than projected onto [`elohim_epr_rea::model::ProcessSpec`]: that is the VF
/// *knowledge-level* recipe — stages and conversion edges, reusable across runs — while this
/// declares which artifacts occupy one berth on one host. Same word, different level.
///
/// Every serialisation (JSON, dag-cbor, and so [`RuntimeManifest::cid`]) goes through
/// [`EmittedManifest`], which raises `schema` to what the content requires: a manifest whose child
/// carries `require_tier` is always emitted at schema 2, whatever its `schema` field says, so no
/// producer can emit it at schema 1 for an older ark to read and drop the requirement silently.
/// A manifest without the field is emitted exactly as before.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "snake_case", into = "EmittedManifest")]
pub struct RuntimeManifest {
    /// Manifest schema version.
    #[serde(default = "default_manifest_schema")]
    pub schema: u32,
    /// Manifest schema key.
    #[serde(default = "default_manifest_kind")]
    pub kind: String,
    /// CID string of the previous manifest in this lineage.
    #[serde(default)]
    pub supersedes: Option<String>,
    /// EPR reach encoded as its kebab-case string.
    #[serde(default = "default_reach")]
    pub reach: String,
    /// Processes declared in this runtime.
    #[serde(default)]
    pub processes: Vec<ChildSpec>,
    /// Six-field compute contract declaration; declaration is not enforcement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub envelope: Option<RuntimeEnvelope>,
    /// Device archetype selecting the outward renderer's request floor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archetype: Option<String>,
    /// Device-private channel declarations; absent on historical manifests.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub follows: Vec<crate::declaration::Follow>,
    /// Executable registry owned by this declaration.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tools: BTreeMap<String, crate::declaration::ToolSpec>,
}

/// The serialised form of a [`RuntimeManifest`]: the same fields, in the same order, with `schema`
/// raised to [`RuntimeManifest::required_schema`]. Private: it exists only so the raise cannot be
/// skipped.
#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
struct EmittedManifest {
    schema: u32,
    kind: String,
    supersedes: Option<String>,
    reach: String,
    processes: Vec<ChildSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    envelope: Option<RuntimeEnvelope>,
    #[serde(skip_serializing_if = "Option::is_none")]
    archetype: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    follows: Vec<crate::declaration::Follow>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    tools: BTreeMap<String, crate::declaration::ToolSpec>,
}

impl From<RuntimeManifest> for EmittedManifest {
    fn from(manifest: RuntimeManifest) -> Self {
        let schema = manifest.schema.max(manifest.required_schema());
        // Exhaustive: a field added to the manifest and not here fails to compile.
        let RuntimeManifest {
            schema: _,
            kind,
            supersedes,
            reach,
            processes,
            envelope,
            archetype,
            follows,
            tools,
        } = manifest;
        Self {
            schema,
            kind,
            supersedes,
            reach,
            processes,
            envelope,
            archetype,
            follows,
            tools,
        }
    }
}

impl Default for RuntimeManifest {
    fn default() -> Self {
        Self {
            schema: MANIFEST_SCHEMA,
            kind: MANIFEST_KIND.to_string(),
            supersedes: None,
            reach: default_reach(),
            processes: Vec::new(),
            envelope: None,
            archetype: None,
            follows: Vec::new(),
            tools: BTreeMap::new(),
        }
    }
}

/// Declaration of one child process.
///
/// Named `ChildSpec` rather than `ProcessSpec` because the substrate already owns that word:
/// [`elohim_epr_rea::model::ProcessSpec`] is the VF *knowledge-level* recipe (stages and
/// conversion edges), a different thing at a different level from this berth-local child
/// declaration. The serde key on [`RuntimeManifest`] stays `processes`, so no manifest's CID
/// moves — pinned by `manifest_cid_is_unmoved_by_the_child_spec_rename`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "snake_case")]
pub struct ChildSpec {
    /// Stable process name within the manifest.
    #[serde(default)]
    pub name: String,
    /// Execution model requested for the process.
    #[serde(default)]
    pub kind: ProcessKind,
    /// Immutable or channel-based artifact reference.
    #[serde(default)]
    pub artifact: ArtifactRef,
    /// Process argv, including argv[0].
    #[serde(default)]
    pub argv: Vec<String>,
    /// Environment entries applied after the optional scrub.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// Whether the inherited environment is removed before applying `env`.
    #[serde(default = "default_env_scrub")]
    pub env_scrub: bool,
    /// Source connected to the child's standard input.
    #[serde(default)]
    pub stdin: StdinSource,
    /// Ordered readiness ladder.
    #[serde(default)]
    pub readiness: Vec<Probe>,
    /// Restart and shutdown policy.
    #[serde(default)]
    pub policy: ChildPolicy,
    /// Output retention policy.
    #[serde(default)]
    pub listen: Listen,
    /// Provider envelope: ark enforces its bound on its own leaf and, when it names a shed order,
    /// sheds under memory pressure (`crate::shed`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quota: Option<ProcessQuota>,
}

impl Default for ChildSpec {
    fn default() -> Self {
        Self {
            name: String::new(),
            kind: ProcessKind::Native,
            artifact: ArtifactRef::default(),
            argv: Vec::new(),
            env: BTreeMap::new(),
            env_scrub: true,
            stdin: StdinSource::Null,
            readiness: Vec::new(),
            policy: ChildPolicy::default(),
            listen: Listen::default(),
            quota: None,
        }
    }
}

/// The six-field compute contract's declaration (2026-08-29 virtual-peer contract).
/// Declaration is not enforcement; reciprocity events belong to the future enforcing runtime.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default, rename_all = "snake_case")]
pub struct RuntimeEnvelope {
    /// Provider's envelope: resources consented to, not enforced here.
    pub bound: ResourceQuota,
    /// Optional scheduler request override; absence uses the device archetype floor.
    /// This is a declaration, not runtime enforcement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requests: Option<ResourceQuota>,
    /// Provider's envelope: explicit memory reserved outside child quotas, not inferred.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headroom_bytes: Option<u64>,
    /// The measure: declares what memory counts; does not take a measurement.
    pub measure: Measure,
    /// Provider's protected set: named children the pressure step never sheds.
    pub protected: Vec<String>,
    /// Recipient's shed order: named children, disposable first. Each position is a rung the
    /// supervisor's pressure step sheds under memory pressure (`crate::shed`); a child in
    /// neither list is never shed.
    pub shed_order: Vec<String>,
    /// Graded obligations: soft/high/hard bands that replace the default 70/80/88 for shedding.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graded: Option<Bands>,
}

/// The memory measure the pressure step reads against the governing limit. Ark implements
/// [`Measure::Committed`]; a measure it does not implement is read, and nothing is shed on it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Measure {
    /// Committed memory, ram-guard's sum: anon + kernel + shmem + unevictable from the governing
    /// level's `memory.stat`; reclaimable page cache is not charged.
    #[default]
    Committed,
    /// A measure a newer writer declared, which this ark does not implement.
    #[serde(other)]
    Unknown,
}

/// Graded bands, integer percentages of the governing memory limit, read by the pressure step
/// (`crate::shed`). A declaration gives `0 < soft < high < hard <= 100`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Bands {
    /// Soft: the band is said; nothing is shed.
    pub soft_pct: u8,
    /// High: ark sheds rung 0 of the shed order. The child is signalled; nothing is asked of it.
    pub high_pct: u8,
    /// Hard: ark walks every rung of the shed order.
    pub hard_pct: u8,
}

/// Provider's resource envelope: its bound is enforced on ark's own leaf, and a non-empty shed
/// order is enforced by shedding under memory pressure (`crate::shed`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct ResourceQuota {
    /// Provider's envelope: memory ceiling in bytes; absent means undeclared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_bytes: Option<u64>,
    /// Provider's envelope: CPU budget in thousandths of a core.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_millis: Option<u32>,
    /// Provider's envelope: process-count ceiling.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pids: Option<u32>,
    /// Provider's envelope: disk ceiling in bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disk_bytes: Option<u64>,
}

/// Child's share of the six-field contract; declaration is not enforcement.
///
/// An unknown field is refused, not dropped: a misspelt `require_tier` (`requireTier`,
/// `require-tier`) would otherwise read as a manifest with no requirement at all.
///
/// So a new field here requires a schema bump (as `require_tier` raised the manifest to
/// [`MANIFEST_SCHEMA_REQUIRE_TIER`]): an older ark then refuses the manifest on its schema
/// number, which names the cause, and never on the field.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(deny_unknown_fields)]
pub struct ProcessQuota {
    /// Provider's envelope: this child's memory ceiling in bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_max_bytes: Option<u64>,
    /// Provider's envelope: this child's CPU share in thousandths of a core.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_share_millis: Option<u32>,
    /// Recipient's shedding contract: whether the child is one OOM shed unit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oom_group: Option<bool>,
    /// Recipient's shedding contract: requested kernel victim preference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oom_score_adj: Option<i16>,
    /// This child's process-count ceiling. Absent on every historical manifest, so no CID moves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pids_max: Option<u32>,
    /// This child's hard CPU ceiling in thousandths of a core (`cpu.max`); a share is not a
    /// ceiling and stays `cpu_share_millis`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_max_millis: Option<u32>,
    /// The lowest enforcement tier this child may start at. A child whose achieved tier is below
    /// it is not started, and the refusal is recorded (`ark_core::enforce`). Absent: the child
    /// runs at whatever tier is achieved, and the achieved tier is recorded. Read strictly: a
    /// tier this build does not know (and the literal `unknown`) is refused at parse, never read
    /// as the lowest rung, which every achieved tier would meet. The passport's achieved tier
    /// keeps its tolerance.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "required_tier"
    )]
    pub require_tier: Option<crate::passport::EffectiveTier>,
}

/// The strict reader of `ProcessQuota::require_tier`: only a tier this build knows is a
/// requirement, and the error names the field.
fn required_tier<'de, D>(
    deserializer: D,
) -> Result<Option<crate::passport::EffectiveTier>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use crate::passport::EffectiveTier;
    let Some(name) = Option::<String>::deserialize(deserializer)? else {
        return Ok(None);
    };
    let tier = match name.as_str() {
        "enforced" => EffectiveTier::Enforced,
        "bounded" => EffectiveTier::Bounded,
        "delegated" => EffectiveTier::Delegated,
        "intrinsic" => EffectiveTier::Intrinsic,
        "none" => EffectiveTier::None,
        other => {
            return Err(serde::de::Error::custom(format!(
                "require_tier `{other}` is not a tier this build knows (enforced, bounded, \
                 delegated, intrinsic, none)"
            )))
        }
    };
    Ok(Some(tier))
}

/// Process execution model.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ProcessKind {
    /// A native operating-system process.
    #[default]
    Native,
    /// A process linked into the launcher.
    InProcess,
    /// A WebAssembly process.
    Wasm,
    /// A process delegated to another runtime.
    Delegated,
}

/// Artifact identity and resolution declaration.
///
/// KEPT rather than projected onto [`elohim_epr_rea::model::PinnedRef`]: a `PinnedRef` pins
/// `id@version` (a declared dependency, resolved by a registry), whereas an artifact is pinned
/// by content digest — a strictly stronger and differently-checkable claim, verified against
/// the bytes on disk before spawn.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ArtifactRef {
    /// A mutable channel, resolved in a later slice.
    Channel {
        /// Channel identifier.
        channel_id: String,
    },
    /// An immutable artifact pinned by its SHA-256 digest.
    Pinned {
        /// Optional artifact CID string.
        #[serde(default)]
        cid: Option<String>,
        /// Mandatory lowercase hexadecimal SHA-256 digest.
        sha256: String,
        /// Optional expected file size.
        #[serde(default)]
        bytes: Option<u64>,
    },
}

impl Default for ArtifactRef {
    fn default() -> Self {
        Self::Pinned {
            cid: None,
            sha256: String::new(),
            bytes: None,
        }
    }
}

/// Source connected to a child's standard input.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum StdinSource {
    /// Connect a null input source.
    #[default]
    Null,
    /// Supply the berth's passphrase.
    Passphrase,
}

/// One rung of the readiness ladder.
///
/// KEPT rather than projected onto [`elohim_epr_rea::model::ValidatorRef`]: a validator names
/// a conformance mechanism already enforcing a recipe edge elsewhere, while a probe is a local
/// wait with a patience budget that decides nothing about conformance.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Probe {
    /// Verify the running native executable against this child's pinned artifact.
    /// Place after service readiness: a wrapper that execs another image must not
    /// certify the wrapper's digest as the running runtime. Unsupported drivers
    /// and unreadable process images leave this rung unsatisfied.
    ExecutableIdentity {
        /// Maximum wait for this rung.
        patience_ms: u64,
    },
    /// Wait for a matching standard-output line.
    StdoutLine {
        /// Substring required in a line.
        contains: String,
        /// Maximum wait for this rung.
        patience_ms: u64,
    },
    /// Wait for a declared berth port to accept TCP connections.
    TcpListen {
        /// Key resolved against `Berth.ports`.
        port_key: String,
        /// Maximum wait for this rung.
        patience_ms: u64,
    },
}

/// Restart, shutdown, intensity, and backoff policy for a child.
///
/// KEPT rather than projected onto [`elohim_epr_rea::model::Commitment`]: a commitment is a
/// promise between two agents, while this is a local supervision rule nobody promised anyone.
/// Its one genuinely economic part — the intensity ceiling — DOES project, via
/// [`ChildPolicy::intensity_bound`] onto [`elohim_epr_rea::model::Bound`].
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "snake_case")]
pub struct ChildPolicy {
    /// When the child is eligible for restart.
    #[serde(default)]
    pub restart: Restart,
    /// Graceful shutdown behavior.
    #[serde(default)]
    pub shutdown: Shutdown,
    /// Maximum death intensity.
    #[serde(default)]
    pub intensity: Intensity,
    /// Restart delay progression.
    #[serde(default)]
    pub backoff: Backoff,
    /// Consecutive same-cause deaths permitted before give-up.
    #[serde(default = "default_same_cause_limit")]
    pub same_cause_limit: u32,
}

impl Default for ChildPolicy {
    fn default() -> Self {
        Self {
            restart: Restart::Permanent,
            shutdown: Shutdown::default(),
            intensity: Intensity::default(),
            backoff: Backoff::default(),
            same_cause_limit: default_same_cause_limit(),
        }
    }
}

/// Restart eligibility mode.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Restart {
    /// Restart after every termination.
    #[default]
    Permanent,
    /// Restart only after an unclean termination.
    Transient,
    /// Never restart.
    Temporary,
}

/// Graceful shutdown settings.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "snake_case")]
pub struct Shutdown {
    /// Signal sent for graceful termination.
    #[serde(default = "default_shutdown_signal")]
    pub signal: i32,
    /// Grace period before forced termination.
    #[serde(default = "default_shutdown_grace_ms")]
    pub grace_ms: u64,
}

impl Default for Shutdown {
    fn default() -> Self {
        Self {
            signal: default_shutdown_signal(),
            grace_ms: default_shutdown_grace_ms(),
        }
    }
}

/// Sliding-window child-death limit.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "snake_case")]
pub struct Intensity {
    /// Maximum deaths allowed in the window.
    #[serde(default = "default_max_deaths")]
    pub max_deaths: u32,
    /// Sliding-window width in seconds.
    #[serde(default = "default_intensity_window_s")]
    pub window_s: u64,
}

impl Default for Intensity {
    fn default() -> Self {
        Self {
            max_deaths: default_max_deaths(),
            window_s: default_intensity_window_s(),
        }
    }
}

/// Restart delay progression.
///
/// KEPT with no substrate counterpart checked and rejected: the substrate models a limit
/// ([`elohim_epr_rea::model::Bound`]) and an observation span
/// ([`elohim_epr_rea::stock::Window`]); a delay schedule is neither, and inventing an atom for
/// it would mint vocabulary for a number that never leaves this host.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "snake_case")]
pub struct Backoff {
    /// Minimum restart delay in seconds.
    #[serde(default = "default_backoff_min_s")]
    pub min_s: u64,
    /// Maximum restart delay in seconds.
    #[serde(default = "default_backoff_max_s")]
    pub max_s: u64,
    /// Number of delay steps between the bounds.
    #[serde(default = "default_backoff_steps")]
    pub steps: u32,
}

impl Default for Backoff {
    fn default() -> Self {
        Self {
            min_s: default_backoff_min_s(),
            max_s: default_backoff_max_s(),
            steps: default_backoff_steps(),
        }
    }
}

/// In-memory output retention settings.
///
/// KEPT with no substrate counterpart: [`elohim_epr_rea::stock::Stock`] is the nearest shape
/// and models a measured level with inflow and outflow, whereas this only says how many lines
/// of text to keep in RAM.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "snake_case")]
pub struct Listen {
    /// Number of lines retained in the output ring.
    #[serde(default = "default_ring_lines")]
    pub ring_lines: usize,
    /// Number of trailing lines copied into a witness.
    #[serde(default = "default_tail_lines")]
    pub tail_lines: usize,
}

impl Default for Listen {
    fn default() -> Self {
        Self {
            ring_lines: default_ring_lines(),
            tail_lines: default_tail_lines(),
        }
    }
}

/// Runtime-manifest decoding, validation, or canonical encoding failure.
#[derive(thiserror::Error, Clone, Debug, PartialEq)]
pub enum ManifestError {
    /// Input was not valid manifest JSON.
    #[error("manifest JSON: {0}")]
    Json(String),
    /// The schema version is unsupported.
    #[error("manifest schema: {0}")]
    Schema(String),
    /// The manifest kind is unsupported.
    #[error("manifest kind: {0}")]
    Kind(String),
    /// A manifest invariant is violated.
    #[error("invalid manifest: {0}")]
    Invalid(String),
    /// Canonical dag-cbor encoding failed.
    #[error("manifest encoding: {0}")]
    Encode(String),
}

impl RuntimeManifest {
    /// Decodes and validates a hand-authored JSON runtime manifest.
    pub fn from_json(s: &str) -> Result<Self, ManifestError> {
        let manifest: Self =
            serde_json::from_str(s).map_err(|error| ManifestError::Json(error.to_string()))?;
        manifest.validate()?;
        Ok(manifest)
    }

    /// Decode an immutable version from the private chain and validate it.
    pub fn from_cbor(bytes: &[u8]) -> Result<Self, ManifestError> {
        let manifest: Self = serde_ipld_dagcbor::from_slice(bytes)
            .map_err(|error| ManifestError::Encode(error.to_string()))?;
        manifest.validate()?;
        Ok(manifest)
    }

    /// Encodes this record as dag-cbor bytes.
    pub fn canonical_bytes(&self) -> Result<Vec<u8>, ManifestError> {
        serde_ipld_dagcbor::to_vec(self).map_err(|error| ManifestError::Encode(error.to_string()))
    }

    /// Computes this record's canonical CID string.
    pub fn cid(&self) -> Result<String, ManifestError> {
        Ok(elohim_epr::cid::compute_cid(&self.canonical_bytes()?).to_string())
    }

    /// Finds a declared process by name.
    pub fn process(&self, name: &str) -> Option<&ChildSpec> {
        self.processes.iter().find(|process| process.name == name)
    }

    /// Declared child memory parts shared by validation and the REA projection.
    pub(crate) fn memory_quota_parts(&self) -> impl Iterator<Item = u64> + '_ {
        self.processes.iter().filter_map(|child| {
            child
                .quota
                .as_ref()
                .and_then(|quota| quota.memory_max_bytes)
        })
    }

    /// The lowest schema this manifest's content may be read at: 2 when any child carries
    /// `require_tier`, 1 otherwise.
    pub fn required_schema(&self) -> u32 {
        let requires = self.processes.iter().any(|process| {
            process
                .quota
                .as_ref()
                .is_some_and(|quota| quota.require_tier.is_some())
        });
        if requires {
            MANIFEST_SCHEMA_REQUIRE_TIER
        } else {
            MANIFEST_SCHEMA
        }
    }

    /// AV: refuses a child whose shutdown grace is above [`MAX_SHUTDOWN_GRACE_MS`], naming the
    /// child, its value, the bound and the cure for its kind of artifact: a `bin:` child is
    /// declared again (a run act declares the default grace); any other is lowered in the
    /// manifest that declares it and adopted again. Ark runs it at its start, and
    /// `epr device supervise` before anything is stopped. Never part of [`Self::validate`], so no
    /// read of a manifest fails on it.
    pub fn check_shutdown_grace(&self) -> Result<(), ManifestError> {
        match self.processes.iter().find(|p| above_grace_bound(p)) {
            Some(process) => {
                let cure = match &process.artifact {
                    ArtifactRef::Channel { channel_id } => channel_id.strip_prefix("bin:"),
                    ArtifactRef::Pinned { .. } => None,
                }
                .map_or_else(adopt_cure, |tool| {
                    let name = &process.name;
                    format!(
                        "declare it again: `epr device run {tool} --name {name} --stop`, then \
                         `epr device run {tool} --name {name}` with its arguments, which \
                         declares the default grace of {} ms",
                        default_shutdown_grace_ms()
                    )
                });
                Err(grace_refusal(process, &cure))
            }
            None => Ok(()),
        }
    }

    /// AV: [`Self::check_shutdown_grace`] where this manifest is a declaration about to become
    /// the head after `prior`: only a child it introduces or changes is refused, so a head that
    /// already carries a longer grace stays re-declarable (that child carried forward unchanged,
    /// stopped, or declared again). The cure is where the declaration came from.
    pub fn check_declared_shutdown_grace(
        &self,
        prior: Option<&RuntimeManifest>,
    ) -> Result<(), ManifestError> {
        let changed = |process: &&ChildSpec| {
            prior.and_then(|prior| prior.process(&process.name)) != Some(*process)
        };
        match self
            .processes
            .iter()
            .filter(changed)
            .find(|p| above_grace_bound(p))
        {
            Some(process) => Err(grace_refusal(process, &adopt_cure())),
            None => Ok(()),
        }
    }

    /// BC6: the envelope's declaration check, with the shutdown grace's "new or changed against
    /// the prior" rule ([`Self::check_declared_shutdown_grace`]) and at the same places a manifest
    /// becomes a declaration: `declaration::supersede`, and the device store's commit and
    /// headless apply. Stored manifests still decode. Preflight and startup use this check
    /// without a prior to diagnose and disable unusable shedding.
    ///
    /// Judged only when the envelope differs from `prior`'s, or a child its `shed_order` names
    /// appears, disappears or changes execution kind. Then the bands, when declared, must satisfy
    /// `0 < soft < high < hard <= 100` ([`crate::shed::bands_in_order`]); every `shed_order`
    /// name must be a declared child this ark can shed, which a [`ProcessKind::Delegated`] one
    /// is not (ark never starts it: another runtime owns it); and no name may appear in
    /// `shed_order` twice. The refusal names the cure.
    pub fn check_declared_envelope(
        &self,
        prior: Option<&RuntimeManifest>,
    ) -> Result<(), ManifestError> {
        if prior
            .and_then(|head| head.envelope.as_ref())
            .is_some_and(|e| e.measure == Measure::Unknown)
        {
            return Err(ManifestError::Invalid("the prior declares an unknown memory measure. Use an ark that knows that measure before superseding it".into()));
        }
        let Some(envelope) = &self.envelope else {
            return Ok(());
        };
        let child_changed = |name: &String| {
            prior
                .and_then(|prior| prior.process(name))
                .map(|child| &child.kind)
                != self.process(name).map(|child| &child.kind)
        };
        let changed = prior.map(|prior| &prior.envelope) != Some(&self.envelope)
            || envelope.shed_order.iter().any(child_changed);
        if !changed {
            return Ok(());
        }
        let refuse = |what: String| {
            ManifestError::Invalid(format!(
                "{what}; declare the envelope again without it in the manifest that declares it \
                 and adopt that with `epr device apply --base <manifest.json>`"
            ))
        };
        if let Some(bands) = envelope
            .graded
            .as_ref()
            .filter(|bands| !crate::shed::bands_in_order(bands))
        {
            return Err(refuse(format!(
                "graded bands must be 0 < soft < high < hard <= 100, got {}/{}/{}",
                bands.soft_pct, bands.high_pct, bands.hard_pct
            )));
        }
        let mut named = BTreeSet::new();
        for name in &envelope.shed_order {
            if !named.insert(name.as_str()) {
                return Err(refuse(format!(
                    "process {name} appears in shed_order more than once"
                )));
            }
            match self.process(name) {
                None => {
                    return Err(refuse(format!(
                        "shed_order names {name}, which is not a declared process"
                    )))
                }
                Some(child) if child.kind == ProcessKind::Delegated => {
                    return Err(refuse(format!(
                        "shed_order names {name}, a delegated child: another runtime owns it, \
                         ark never starts it and cannot shed it"
                    )))
                }
                Some(_) => {}
            }
        }
        Ok(())
    }

    pub fn validate(&self) -> Result<(), ManifestError> {
        if self.schema != MANIFEST_SCHEMA && self.schema != MANIFEST_SCHEMA_REQUIRE_TIER {
            return Err(ManifestError::Schema(format!(
                "expected {MANIFEST_SCHEMA} or {MANIFEST_SCHEMA_REQUIRE_TIER}, got {}",
                self.schema
            )));
        }
        if self.schema < self.required_schema() {
            return Err(ManifestError::Schema(format!(
                "a child carries require_tier, which needs schema {MANIFEST_SCHEMA_REQUIRE_TIER}; got {}",
                self.schema
            )));
        }
        if self.kind != MANIFEST_KIND {
            return Err(ManifestError::Kind(format!(
                "expected {MANIFEST_KIND}, got {}",
                self.kind
            )));
        }
        crate::declaration::validate(self)?;
        if self.processes.is_empty() && self.tools.is_empty() && self.follows.is_empty() {
            return Err(ManifestError::Invalid(
                "at least one process is required".to_string(),
            ));
        }

        let mut names = BTreeSet::new();
        for process in &self.processes {
            if process.name.is_empty() {
                return Err(ManifestError::Invalid(
                    "process name must not be empty".to_string(),
                ));
            }
            if !names.insert(process.name.as_str()) {
                return Err(ManifestError::Invalid(format!(
                    "duplicate process name: {}",
                    process.name
                )));
            }
            if process.argv.is_empty() {
                return Err(ManifestError::Invalid(format!(
                    "process {} has an empty argv",
                    process.name
                )));
            }
            if let Some(ceiling) = process
                .quota
                .as_ref()
                .and_then(|quota| quota.cpu_max_millis)
                .filter(|ceiling| *ceiling < crate::enforce::CPU_CEILING_MIN_MILLIS)
            {
                return Err(ManifestError::Invalid(format!(
                    "process {} cpu_max_millis {ceiling} is below the smallest ceiling the kernel can hold, {}",
                    process.name,
                    crate::enforce::CPU_CEILING_MIN_MILLIS
                )));
            }
            if let Some(required) = process
                .quota
                .as_ref()
                .and_then(|quota| quota.require_tier.as_ref())
            {
                let bound =
                    crate::enforce::child_bound(self.envelope.as_ref(), process.quota.as_ref());
                if crate::enforce::tier_rank(required) > 0 && !bound.declares_anything() {
                    return Err(ManifestError::Invalid(format!(
                        "process {} requires tier {required:?} but declares no figure to hold it at",
                        process.name
                    )));
                }
            }
            if let ArtifactRef::Pinned { sha256, .. } = &process.artifact {
                let valid = sha256.len() == 64
                    && sha256
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
                if !valid {
                    return Err(ManifestError::Invalid(format!(
                        "process {} pinned artifact sha256 must be 64 lowercase hexadecimal characters",
                        process.name
                    )));
                }
            }
        }

        if let Some(envelope) = &self.envelope {
            for (list, entries) in [
                ("protected", &envelope.protected),
                ("shed_order", &envelope.shed_order),
            ] {
                for name in entries {
                    if !names.contains(name.as_str()) {
                        return Err(ManifestError::Invalid(format!(
                            "{list} names unknown process: {name}"
                        )));
                    }
                }
            }
            for name in &envelope.protected {
                if envelope.shed_order.contains(name) {
                    return Err(ManifestError::Invalid(format!(
                        "process {name} appears in both protected and shed_order"
                    )));
                }
            }
            // BC6: band order and values are not read here. A stored manifest is never refused
            // for them; a declaration is (`check_declared_envelope`), and ark sheds nothing on
            // bands it cannot use.
            if let Some(root) = envelope.bound.memory_bytes {
                // u128 keeps the refusal exact even when u64 child quotas overflow u64.
                let children: u128 = self.memory_quota_parts().map(u128::from).sum();
                let headroom = envelope.headroom_bytes.unwrap_or(0);
                let total = children + u128::from(headroom);
                if total > u128::from(root) {
                    return Err(ManifestError::Invalid(format!(
                        "child memory total {children} + headroom {headroom} = {total} exceeds root memory {root}"
                    )));
                }
            }
            if let Some(root) = envelope.bound.cpu_millis {
                // Delegated shares are sibling-runtime reservations inside this bound.
                let delegated: u128 = self
                    .processes
                    .iter()
                    .filter(|child| child.kind == ProcessKind::Delegated)
                    .filter_map(|child| {
                        child
                            .quota
                            .as_ref()
                            .and_then(|quota| quota.cpu_share_millis)
                    })
                    .map(u128::from)
                    .sum();
                if delegated > u128::from(root) {
                    return Err(ManifestError::Invalid(format!(
                        "delegated child CPU total {delegated} exceeds root CPU {root}"
                    )));
                }
            }
        }

        Ok(())
    }
}

fn default_manifest_schema() -> u32 {
    MANIFEST_SCHEMA
}

fn default_manifest_kind() -> String {
    MANIFEST_KIND.to_string()
}

fn default_reach() -> String {
    "trusted".to_string()
}

fn default_env_scrub() -> bool {
    true
}

fn default_shutdown_signal() -> i32 {
    2
}

fn default_shutdown_grace_ms() -> u64 {
    20_000
}

fn above_grace_bound(process: &ChildSpec) -> bool {
    process.policy.shutdown.grace_ms > MAX_SHUTDOWN_GRACE_MS
}

fn adopt_cure() -> String {
    format!(
        "lower its grace_ms to at most {MAX_SHUTDOWN_GRACE_MS} in the manifest that declares it \
         and adopt that with `epr device apply --base <manifest.json>`"
    )
}

fn grace_refusal(process: &ChildSpec, cure: &str) -> ManifestError {
    ManifestError::Invalid(format!(
        "process {} declares shutdown grace_ms {}, above the bound {MAX_SHUTDOWN_GRACE_MS} ms \
         that a stop of ark is waited out to; {cure}",
        process.name, process.policy.shutdown.grace_ms
    ))
}

fn default_max_deaths() -> u32 {
    5
}

fn default_intensity_window_s() -> u64 {
    300
}

fn default_backoff_min_s() -> u64 {
    1
}

fn default_backoff_max_s() -> u64 {
    60
}

fn default_backoff_steps() -> u32 {
    6
}

fn default_same_cause_limit() -> u32 {
    3
}

fn default_ring_lines() -> usize {
    200
}

fn default_tail_lines() -> usize {
    40
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_manifest_cid_is_unmoved_by_absent_envelope() {
        // Embedded verbatim from the main tree's matthew/ark/manifest.json:
        // local-dev berths are untracked and absent in this worktree. No runtime I/O.
        let manifest = RuntimeManifest::from_json(
            r#"{
  "schema": 1,
  "kind": "runtime-manifest",
  "reach": "trusted",
  "processes": [
    {
      "name": "conductor",
      "kind": "native",
      "artifact": {
        "pinned": {
          "sha256": "ffa40a0c6fab5ce062c4af76328dfe2de143256ddf791a504d72bca698a9ba20"
        }
      },
      "argv": [
        "{artifact}",
        "--piped",
        "--structured=Log",
        "--config-path",
        "{data_root}/conductor-config.yaml"
      ],
      "stdin": "passphrase",
      "readiness": [
        {
          "stdout_line": {
            "contains": "Conductor ready.",
            "patience_ms": 120000
          }
        },
        {
          "tcp_listen": {
            "port_key": "admin_ws",
            "patience_ms": 30000
          }
        }
      ],
      "policy": {
        "shutdown": {
          "signal": 2,
          "grace_ms": 20000
        }
      }
    }
  ]
}
"#,
        )
        .unwrap();
        assert!(manifest.envelope.is_none());
        assert!(manifest.processes.iter().all(|child| child.quota.is_none()));
        assert_eq!(
            manifest.cid().unwrap(),
            "bafyreihagg75knog3e2fkiygpghcgqge35ovzka3vxken2zjleqnerdcaa"
        );
    }

    fn quota_manifest(root: Option<u64>, child: u64, headroom: u64) -> RuntimeManifest {
        let mut manifest = RuntimeManifest::from_json(&minimal_manifest_json()).unwrap();
        manifest.envelope = Some(RuntimeEnvelope {
            bound: ResourceQuota {
                memory_bytes: root,
                ..Default::default()
            },
            headroom_bytes: Some(headroom),
            ..Default::default()
        });
        manifest.processes[0].quota = Some(ProcessQuota {
            memory_max_bytes: Some(child),
            ..Default::default()
        });
        manifest
    }

    /// AV: the grace bound is its own check, apart from the checks every decode runs. A
    /// manifest declaring a longer grace is still read (`validate`, `from_json`, `from_cbor`);
    /// [`RuntimeManifest::check_shutdown_grace`] refuses it naming the child, its value, the
    /// bound and a cure for its kind of artifact; and a declaration refuses only a child it
    /// introduces or changes, so a head carrying one forward stays re-declarable.
    #[test]
    fn a_shutdown_grace_above_the_bound_is_read_and_refused_by_its_own_check() {
        let mut manifest = RuntimeManifest::from_json(&minimal_manifest_json()).unwrap();
        manifest.processes[0].policy.shutdown.grace_ms = MAX_SHUTDOWN_GRACE_MS;
        assert_eq!(manifest.check_shutdown_grace(), Ok(()));
        let name = manifest.processes[0].name.clone();
        manifest.processes[0].policy.shutdown.grace_ms = MAX_SHUTDOWN_GRACE_MS + 1;
        // Read: no decode refuses it, and nothing clamps it.
        assert_eq!(manifest.validate(), Ok(()));
        let json = serde_json::to_string(&manifest).unwrap();
        assert_eq!(RuntimeManifest::from_json(&json).unwrap(), manifest);
        let bytes = manifest.canonical_bytes().unwrap();
        assert_eq!(RuntimeManifest::from_cbor(&bytes).unwrap(), manifest);
        // Refused by its own check, with the cure for a pinned child.
        assert_eq!(
            manifest.check_shutdown_grace(),
            Err(ManifestError::Invalid(format!(
                "process {name} declares shutdown grace_ms 600001, above the bound 600000 ms \
                 that a stop of ark is waited out to; lower its grace_ms to at most 600000 in \
                 the manifest that declares it and adopt that with \
                 `epr device apply --base <manifest.json>`"
            )))
        );
        // A `bin:` child's cure is to declare it again, which declares the default grace.
        manifest.processes[0].artifact = ArtifactRef::Channel {
            channel_id: "bin:epr".into(),
        };
        assert_eq!(
            manifest.check_shutdown_grace(),
            Err(ManifestError::Invalid(format!(
                "process {name} declares shutdown grace_ms 600001, above the bound 600000 ms \
                 that a stop of ark is waited out to; declare it again: \
                 `epr device run epr --name {name} --stop`, then `epr device run epr --name \
                 {name}` with its arguments, which declares the default grace of 20000 ms"
            )))
        );
        // A declaration: carried forward unchanged, accepted; introduced or changed, refused.
        let prior = manifest.clone();
        assert_eq!(manifest.check_declared_shutdown_grace(Some(&prior)), Ok(()));
        let mut changed = manifest.clone();
        changed.processes[0].argv.push("--again".into());
        // A declaration being accepted is cured where it came from, whatever its artifact.
        let refused = changed
            .check_declared_shutdown_grace(Some(&prior))
            .unwrap_err()
            .to_string();
        assert!(
            refused.contains("above the bound 600000 ms")
                && refused.contains("`epr device apply --base <manifest.json>`"),
            "{refused}"
        );
        assert!(manifest.check_declared_shutdown_grace(None).is_err());
        let mut lowered = prior.clone();
        lowered.processes[0].policy.shutdown.grace_ms = default_shutdown_grace_ms();
        assert_eq!(lowered.check_declared_shutdown_grace(Some(&prior)), Ok(()));
    }

    #[test]
    fn memory_sum_plus_headroom_over_root_names_totals() {
        let manifest = quota_manifest(Some(100), 90, 11);
        assert_eq!(
            manifest.validate(),
            Err(ManifestError::Invalid(
                "child memory total 90 + headroom 11 = 101 exceeds root memory 100".into()
            ))
        );
    }

    #[test]
    fn memory_sum_at_root_minus_headroom_passes() {
        let mut manifest = quota_manifest(Some(100), 60, 10);
        let mut second = manifest.processes[0].clone();
        second.name = "storage".into();
        second.quota.as_mut().unwrap().memory_max_bytes = Some(30);
        manifest.processes.push(second);
        assert_eq!(manifest.validate(), Ok(()));
    }

    #[test]
    fn delegated_quota_counts_toward_memory_and_cpu_roots() {
        const GIB: u64 = 1024 * 1024 * 1024;
        let mut manifest = quota_manifest(Some(8 * GIB), 2 * GIB, 0);
        manifest.processes[0].kind = ProcessKind::Delegated;
        manifest.processes[0]
            .quota
            .as_mut()
            .unwrap()
            .cpu_share_millis = Some(2_000);
        manifest.envelope.as_mut().unwrap().bound.cpu_millis = Some(8_000);
        assert_eq!(manifest.validate(), Ok(()));

        manifest.processes[0]
            .quota
            .as_mut()
            .unwrap()
            .memory_max_bytes = Some(9 * GIB);
        assert!(manifest
            .validate()
            .unwrap_err()
            .to_string()
            .contains("9663676416 + headroom 0 = 9663676416 exceeds root memory 8589934592"));

        manifest.processes[0]
            .quota
            .as_mut()
            .unwrap()
            .memory_max_bytes = Some(2 * GIB);
        manifest.processes[0]
            .quota
            .as_mut()
            .unwrap()
            .cpu_share_millis = Some(9_000);
        assert_eq!(
            manifest.validate(),
            Err(ManifestError::Invalid(
                "delegated child CPU total 9000 exceeds root CPU 8000".into()
            ))
        );
    }

    #[test]
    fn undeclared_memory_never_refuses_the_sum() {
        assert_eq!(quota_manifest(None, u64::MAX, u64::MAX).validate(), Ok(()));
    }

    #[test]
    fn memory_sum_cannot_wrap_past_root() {
        let mut manifest = quota_manifest(Some(u64::MAX), u64::MAX, 1);
        assert!(matches!(
            manifest.validate(),
            Err(ManifestError::Invalid(_))
        ));
        let mut child = manifest.processes[0].clone();
        child.name = "storage".into();
        manifest.processes.push(child);
        let error = manifest.validate().unwrap_err().to_string();
        assert!(error.contains("36893488147419103230"));
        assert!(error.contains("36893488147419103231"));
    }

    #[test]
    fn unknown_shed_order_process_is_refused() {
        let mut manifest = quota_manifest(None, 10, 0);
        manifest
            .envelope
            .as_mut()
            .unwrap()
            .shed_order
            .push("missing".into());
        assert_eq!(
            manifest.validate(),
            Err(ManifestError::Invalid(
                "shed_order names unknown process: missing".into()
            ))
        );
    }

    #[test]
    fn unknown_protected_process_and_conflicting_lists_are_refused() {
        let mut manifest = quota_manifest(None, 10, 0);
        let envelope = manifest.envelope.as_mut().unwrap();
        envelope.protected.push("missing".into());
        assert_eq!(
            manifest.validate(),
            Err(ManifestError::Invalid(
                "protected names unknown process: missing".into()
            ))
        );
        let envelope = manifest.envelope.as_mut().unwrap();
        envelope.protected = vec!["conductor".into()];
        envelope.shed_order = vec!["conductor".into()];
        assert_eq!(
            manifest.validate(),
            Err(ManifestError::Invalid(
                "process conductor appears in both protected and shed_order".into()
            ))
        );
    }

    fn graded(soft: u8, high: u8, hard: u8) -> RuntimeManifest {
        let mut manifest = quota_manifest(Some(100), 90, 10);
        manifest.envelope.as_mut().unwrap().graded = Some(Bands {
            soft_pct: soft,
            high_pct: high,
            hard_pct: hard,
        });
        manifest
    }

    /// BC6 (1): a stored manifest is never refused for its bands. Decoding and validation read
    /// bands in any order, from JSON and from dag-cbor, as they were stored.
    #[test]
    fn a_stored_manifest_with_bands_out_of_order_decodes() {
        for (soft, high, hard) in [
            (80, 70, 88),
            (70, 80, 80),
            (70, 70, 88),
            (70, 80, 101),
            (0, 80, 88),
        ] {
            let stored = graded(soft, high, hard);
            assert_eq!(stored.validate(), Ok(()), "{soft}/{high}/{hard}");
            let read = RuntimeManifest::from_cbor(&stored.canonical_bytes().unwrap()).unwrap();
            assert_eq!(read, stored);
            let json = serde_json::to_string(&stored).unwrap();
            assert_eq!(RuntimeManifest::from_json(&json).unwrap(), stored);
        }
    }

    /// BC9: a measure a newer writer declared decodes as unknown; committed keeps its encoding.
    /// Compatibility guard for the existing wire encoding.
    #[test]
    fn guard_existing_a_measure_this_ark_does_not_implement_decodes_as_unknown() {
        let measure: Measure = serde_json::from_str("\"working_set\"").unwrap();
        assert_eq!(measure, Measure::Unknown);
        assert_eq!(
            serde_json::to_string(&Measure::Committed).unwrap(),
            "\"committed\""
        );
    }

    /// BC6 (2): an act on a head whose stored bands are out of order carries the envelope
    /// unchanged, and `supersede` accepts it.
    #[test]
    fn an_act_on_a_head_with_stored_bands_out_of_order_is_accepted() {
        let head = graded(90, 80, 88);
        let next = crate::declaration::supersede(
            &head,
            crate::declaration::ManifestAct::ReplaceFollows(head.follows.clone()),
        )
        .unwrap();
        assert_eq!(next.envelope, head.envelope);
    }

    /// BC6 (2): a new or changed envelope is refused at declaration: bands out of
    /// `0 < soft < high < hard <= 100`, a shed_order name that this ark cannot shed (not
    /// declared, or delegated to another runtime), or a name twice in shed_order. The refusal
    /// names the cure. An envelope carried unchanged against the prior is accepted.
    #[test]
    fn declaring_an_unusable_envelope_is_refused_and_one_carried_unchanged_is_not() {
        for (soft, high, hard) in [
            (80, 70, 88),
            (70, 80, 80),
            (70, 70, 88),
            (70, 80, 101),
            (0, 80, 88),
        ] {
            let declared = graded(soft, high, hard);
            let refused = declared
                .check_declared_envelope(None)
                .unwrap_err()
                .to_string();
            assert!(
                refused.contains("0 < soft < high < hard <= 100")
                    && refused.contains(&format!("{soft}/{high}/{hard}"))
                    && refused.contains("epr device apply --base"),
                "{refused}"
            );
            // Carried unchanged from the head it already was: accepted.
            assert_eq!(declared.check_declared_envelope(Some(&declared)), Ok(()));
            // Changed against that head (another bad set): refused again.
            let mut changed = declared.clone();
            changed
                .envelope
                .as_mut()
                .unwrap()
                .graded
                .as_mut()
                .unwrap()
                .hard_pct = 120;
            assert!(changed.check_declared_envelope(Some(&declared)).is_err());
        }
        assert_eq!(graded(70, 85, 100).check_declared_envelope(None), Ok(()));
        assert_eq!(graded(1, 2, 3).check_declared_envelope(None), Ok(()));
        assert_eq!(
            quota_manifest(Some(100), 90, 10).check_declared_envelope(None),
            Ok(())
        );

        // A name twice in shed_order.
        let mut twice = quota_manifest(Some(100), 90, 10);
        let name = twice.processes[0].name.clone();
        twice.envelope.as_mut().unwrap().shed_order = vec![name.clone(), name.clone()];
        let refused = twice.check_declared_envelope(None).unwrap_err().to_string();
        assert!(
            refused.contains("more than once") && refused.contains(&name),
            "{refused}"
        );
        assert_eq!(twice.check_declared_envelope(Some(&twice)), Ok(()));

        // A delegated child: ark never runs it, so it cannot shed it.
        let mut delegated = quota_manifest(Some(100), 90, 10);
        delegated.processes[0].kind = ProcessKind::Delegated;
        delegated.envelope.as_mut().unwrap().shed_order = vec![name.clone()];
        let refused = delegated
            .check_declared_envelope(None)
            .unwrap_err()
            .to_string();
        assert!(
            refused.contains("delegated") && refused.contains(&name),
            "{refused}"
        );
        // The child changed to delegated under an unchanged envelope is a change too.
        let mut native = delegated.clone();
        native.processes[0].kind = ProcessKind::Native;
        assert_eq!(native.check_declared_envelope(None), Ok(()));
        assert!(delegated.check_declared_envelope(Some(&native)).is_err());
    }

    #[test]
    fn envelope_json_dag_cbor_round_trip_keeps_cid() {
        let mut manifest = quota_manifest(Some(100), 90, 10);
        let envelope = manifest.envelope.as_mut().unwrap();
        envelope.bound.cpu_millis = Some(500);
        envelope.bound.pids = Some(32);
        envelope.bound.disk_bytes = Some(4096);
        envelope.graded = Some(Bands {
            soft_pct: 70,
            high_pct: 85,
            hard_pct: 100,
        });
        envelope.protected.push("conductor".into());
        let quota = manifest.processes[0].quota.as_mut().unwrap();
        quota.cpu_share_millis = Some(250);
        quota.oom_group = Some(false);
        quota.oom_score_adj = Some(-100);
        let json = serde_json::to_string(&manifest).unwrap();
        let decoded = RuntimeManifest::from_json(&json).unwrap();
        let bytes = decoded.canonical_bytes().unwrap();
        let from_cbor: RuntimeManifest = serde_ipld_dagcbor::from_slice(&bytes).unwrap();
        assert_eq!(from_cbor, manifest);
        assert_eq!(from_cbor.canonical_bytes().unwrap(), bytes);
        assert_eq!(from_cbor.cid().unwrap(), manifest.cid().unwrap());
        assert_eq!(
            manifest.cid().unwrap(),
            "bafyreifvczj4a37ijg5m3xtklkpdhb4xijmygkqvsva4y7w73o4rxidsaa"
        );
    }

    const SHA256: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    /// The CID of `minimal_manifest_json` as it stood at commit 0200ff77c, when the child
    /// declaration was still called `ProcessSpec`. A Rust type name is not on the wire — the
    /// serde key stays `processes` — so the rename must leave this literal untouched, or every
    /// berth's declared manifest is silently re-addressed.
    const S0_MANIFEST_CID: &str = "bafyreighn7z4ph4u2j7jhoat7lvxoxyj2yeudoax4lvhcy7ewwqq4aeqtu";

    fn minimal_manifest_json() -> String {
        format!(
            r#"{{
                "processes": [{{
                    "name": "conductor",
                    "artifact": {{"pinned": {{"sha256": "{SHA256}"}}}},
                    "argv": ["{{artifact}}"]
                }}]
            }}"#
        )
    }

    #[test]
    fn manifest_json_round_trips_and_defaults_apply() {
        let manifest = RuntimeManifest::from_json(&minimal_manifest_json()).unwrap();
        let process = manifest.process("conductor").unwrap();

        assert_eq!(manifest.schema, MANIFEST_SCHEMA);
        assert_eq!(manifest.kind, MANIFEST_KIND);
        assert_eq!(manifest.reach, "trusted");
        assert_eq!(process.kind, ProcessKind::Native);
        assert_eq!(process.policy, ChildPolicy::default());
        assert!(process.env_scrub);
        assert_eq!(process.stdin, StdinSource::Null);
        assert_eq!(process.listen.ring_lines, 200);

        let json = serde_json::to_string(&manifest).unwrap();
        assert_eq!(RuntimeManifest::from_json(&json).unwrap(), manifest);
    }

    #[test]
    fn manifest_cid_is_stable_and_order_insensitive_to_json_whitespace() {
        let compact = format!(
            r#"{{"processes":[{{"name":"conductor","artifact":{{"pinned":{{"sha256":"{SHA256}"}}}},"argv":["{{artifact}}"]}}]}}"#
        );
        let spaced = minimal_manifest_json();

        let compact_cid = RuntimeManifest::from_json(&compact).unwrap().cid().unwrap();
        let spaced_cid = RuntimeManifest::from_json(&spaced).unwrap().cid().unwrap();

        assert_eq!(compact_cid, spaced_cid);
        assert!(compact_cid.starts_with("bafy"));
    }

    #[test]
    fn manifest_cid_is_unmoved_by_the_child_spec_rename() {
        let manifest = RuntimeManifest::from_json(&minimal_manifest_json()).unwrap();

        assert_eq!(manifest.cid().unwrap(), S0_MANIFEST_CID);
        assert_eq!(
            serde_json::to_value(&manifest).unwrap()["processes"][0]["name"],
            "conductor",
            "the wire key is `processes`; only the Rust type was renamed"
        );
    }

    fn with_quota(quota: &str) -> String {
        minimal_manifest_json().replacen(
            "\"argv\": [\"{artifact}\"]",
            &format!("\"argv\": [\"{{artifact}}\"], \"quota\": {quota}"),
            1,
        )
    }

    #[test]
    fn a_manifest_without_require_tier_stays_schema_1_with_its_bytes() {
        let manifest =
            RuntimeManifest::from_json(&with_quota(r#"{"memory_max_bytes": 33554432}"#)).unwrap();
        assert_eq!(manifest.required_schema(), MANIFEST_SCHEMA);
        assert_eq!(manifest.cid().unwrap(), QUOTA_MANIFEST_CID);
        // The fixture with no quota keeps its historical CID.
        let minimal = RuntimeManifest::from_json(&minimal_manifest_json()).unwrap();
        assert_eq!(minimal.cid().unwrap(), S0_MANIFEST_CID);
    }

    #[test]
    fn a_misspelt_quota_field_is_refused_not_dropped() {
        let quota = |field: &str| {
            format!(
                r#"{{"schema":2,"processes":[{{"name":"child","quota":{{"pids_max":4,"{field}":"enforced"}}}}]}}"#
            )
        };
        for misspelt in ["requireTier", "require-tier", "require_teir"] {
            let read = serde_json::from_str::<RuntimeManifest>(&quota(misspelt));
            assert!(
                read.is_err(),
                "{misspelt} was dropped: the manifest read as {read:?}"
            );
        }
        let read: RuntimeManifest = serde_json::from_str(&quota("require_tier")).unwrap();
        assert_eq!(
            read.processes[0].quota.as_ref().unwrap().require_tier,
            Some(crate::passport::EffectiveTier::Enforced)
        );
    }

    /// The required side of a tier is strict: a tier this build does not know, misspelt or newer,
    /// is refused at parse naming the field, never read as the lowest rung (which every achieved
    /// tier meets). The literal `unknown` is not a tier a manifest may ask for either.
    #[test]
    fn a_required_tier_this_build_does_not_know_is_refused_naming_the_field() {
        for unknown in ["enforcd", "unknown", "Enforced", ""] {
            let json = with_quota(&format!(
                r#"{{"memory_max_bytes": 33554432, "require_tier": "{unknown}"}}"#
            ))
            .replacen("{\n", "{\n \"schema\": 2,\n", 1);
            match RuntimeManifest::from_json(&json) {
                Err(ManifestError::Json(why)) => {
                    assert!(why.contains("require_tier"), "{unknown}: {why}");
                }
                other => panic!("require_tier {unknown:?} was not refused at parse: {other:?}"),
            }
        }
        // Every tier this build knows still reads, and an absent or null field is no requirement.
        for known in ["enforced", "bounded", "delegated", "intrinsic", "none"] {
            let json = with_quota(&format!(
                r#"{{"memory_max_bytes": 33554432, "require_tier": "{known}"}}"#
            ))
            .replacen("{\n", "{\n \"schema\": 2,\n", 1);
            RuntimeManifest::from_json(&json).unwrap();
        }
        let null = with_quota(r#"{"memory_max_bytes": 33554432, "require_tier": null}"#);
        let read = RuntimeManifest::from_json(&null).unwrap();
        assert_eq!(read.processes[0].quota.as_ref().unwrap().require_tier, None);
        assert_eq!(read.cid().unwrap(), QUOTA_MANIFEST_CID);
    }

    #[test]
    fn every_public_serialisation_of_a_required_tier_says_schema_2() {
        let json = with_quota(r#"{"memory_max_bytes": 33554432, "require_tier": "enforced"}"#)
            .replacen("{\n", "{\n \"schema\": 2,\n", 1);
        let honest = RuntimeManifest::from_json(&json).unwrap();
        // A producer that forgot: the struct says schema 1 while a child requires a tier.
        let mut forgot = honest.clone();
        forgot.schema = MANIFEST_SCHEMA;
        let emitted: serde_json::Value = serde_json::to_value(&forgot).unwrap();
        assert_eq!(emitted["schema"], 2, "JSON emitted at schema 1");
        let decoded: RuntimeManifest =
            serde_ipld_dagcbor::from_slice(&forgot.canonical_bytes().unwrap()).unwrap();
        assert_eq!(decoded.schema, 2, "dag-cbor emitted at schema 1");
        assert_eq!(forgot.cid().unwrap(), honest.cid().unwrap());
        // Whatever was emitted reads back as a valid manifest.
        RuntimeManifest::from_json(&serde_json::to_string(&forgot).unwrap()).unwrap();
        // A requirement-free manifest is emitted exactly as before.
        let plain =
            RuntimeManifest::from_json(&with_quota(r#"{"memory_max_bytes": 33554432}"#)).unwrap();
        assert_eq!(serde_json::to_value(&plain).unwrap()["schema"], 1);
        assert_eq!(plain.cid().unwrap(), QUOTA_MANIFEST_CID);
        let minimal = RuntimeManifest::from_json(&minimal_manifest_json()).unwrap();
        assert_eq!(minimal.cid().unwrap(), S0_MANIFEST_CID);
    }

    /// The CID of `with_quota(r#"{"memory_max_bytes": 33554432}"#)` at schema 1.
    const QUOTA_MANIFEST_CID: &str = "bafyreicfdjx3eb6rvoqmfcx65gd43bktrcch6ea36pctffcdprmiujbti4";

    #[test]
    fn a_manifest_carrying_require_tier_is_emitted_and_required_at_schema_2() {
        let json = with_quota(r#"{"memory_max_bytes": 33554432, "require_tier": "enforced"}"#);
        // Read at schema 1 (the default), it is refused: an older ark would ignore the field.
        assert!(matches!(
            RuntimeManifest::from_json(&json),
            Err(ManifestError::Schema(_))
        ));
        let at_two = json.replacen("{\n", "{\n \"schema\": 2,\n", 1);
        let manifest = RuntimeManifest::from_json(&at_two).unwrap();
        assert_eq!(manifest.required_schema(), MANIFEST_SCHEMA_REQUIRE_TIER);
        // Emitting stamps the schema the content needs.
        let mut emitted = manifest.clone();
        emitted.schema = MANIFEST_SCHEMA;
        assert_eq!(serde_json::to_value(&emitted).unwrap()["schema"], 2);
        // A schema this ark does not know is refused.
        let at_three = json.replacen("{\n", "{\n \"schema\": 3,\n", 1);
        assert!(matches!(
            RuntimeManifest::from_json(&at_three),
            Err(ManifestError::Schema(_))
        ));
    }

    #[test]
    fn a_cpu_ceiling_below_the_kernel_minimum_is_invalid_and_names_the_child() {
        let Err(ManifestError::Invalid(why)) =
            RuntimeManifest::from_json(&with_quota(r#"{"cpu_max_millis": 5}"#))
        else {
            panic!("an unexpressible ceiling was accepted");
        };
        assert!(why.contains("conductor") && why.contains("10"), "{why}");
        RuntimeManifest::from_json(&with_quota(r#"{"cpu_max_millis": 10}"#)).unwrap();
    }

    #[test]
    fn a_required_tier_with_no_figure_to_hold_is_invalid_and_names_the_child() {
        let json =
            with_quota(r#"{"require_tier": "bounded"}"#).replacen("{\n", "{\n \"schema\": 2,\n", 1);
        let Err(ManifestError::Invalid(why)) = RuntimeManifest::from_json(&json) else {
            panic!("a requirement with nothing to hold was accepted");
        };
        assert!(why.contains("conductor"), "{why}");
        // Requiring None asks for nothing and is accepted.
        let none =
            with_quota(r#"{"require_tier": "none"}"#).replacen("{\n", "{\n \"schema\": 2,\n", 1);
        RuntimeManifest::from_json(&none).unwrap();
        // An envelope figure is a figure the child runs under.
        let enveloped = with_quota(r#"{"require_tier": "bounded"}"#).replacen(
            "{\n",
            "{\n \"schema\": 2, \"envelope\": {\"bound\": {\"pids\": 64}},\n",
            1,
        );
        RuntimeManifest::from_json(&enveloped).unwrap();
    }

    #[test]
    fn manifest_refuses_wrong_kind_duplicate_names_and_bad_sha() {
        let wrong_kind = minimal_manifest_json().replacen(
            "{\n                \"processes\"",
            "{\n                \"kind\": \"other\",\n                \"processes\"",
            1,
        );
        assert!(matches!(
            RuntimeManifest::from_json(&wrong_kind),
            Err(ManifestError::Kind(_))
        ));

        let duplicate = format!(
            r#"{{"processes":[
                {{"name":"same","artifact":{{"pinned":{{"sha256":"{SHA256}"}}}},"argv":["one"]}},
                {{"name":"same","artifact":{{"pinned":{{"sha256":"{SHA256}"}}}},"argv":["two"]}}
            ]}}"#
        );
        assert!(matches!(
            RuntimeManifest::from_json(&duplicate),
            Err(ManifestError::Invalid(_))
        ));

        let bad_sha = minimal_manifest_json().replace(SHA256, "not-a-sha256");
        assert!(matches!(
            RuntimeManifest::from_json(&bad_sha),
            Err(ManifestError::Invalid(_))
        ));

        // Uppercase hex would never equal the driver's lowercase digest (exit 66) and
        // would make one artifact CID-distinct from itself — refused at the manifest.
        let upper_sha = minimal_manifest_json().replace(SHA256, &SHA256.to_ascii_uppercase());
        assert!(matches!(
            RuntimeManifest::from_json(&upper_sha),
            Err(ManifestError::Invalid(_))
        ));

        // `#[serde(default)]` lets a mistyped key yield a nameless process; refused.
        let nameless = minimal_manifest_json().replace("\"name\"", "\"nme\"");
        assert!(matches!(
            RuntimeManifest::from_json(&nameless),
            Err(ManifestError::Invalid(_))
        ));
    }

    #[test]
    fn moving_a_pin_preserves_stored_bands_but_swapping_bands_does_not() {
        let mut head = graded(90, 80, 88);
        head.envelope.as_mut().unwrap().shed_order = vec![head.processes[0].name.clone()];
        let mut next = head.clone();
        next.processes[0].artifact = ArtifactRef::Pinned {
            cid: None,
            sha256: "b".repeat(64),
            bytes: None,
        };
        assert_eq!(next.check_declared_envelope(Some(&head)), Ok(()));
        next.envelope.as_mut().unwrap().graded = graded(90, 88, 80).envelope.unwrap().graded;
        assert!(next.check_declared_envelope(Some(&head)).is_err());
    }
    #[test]
    fn an_unknown_prior_measure_cannot_be_rewritten() {
        let mut head = graded(70, 80, 88);
        head.envelope.as_mut().unwrap().measure = Measure::Unknown;
        let err = crate::declaration::supersede(
            &head,
            crate::declaration::ManifestAct::ReplaceFollows(head.follows.clone()),
        )
        .unwrap_err();
        assert!(err.to_string().contains("measure"));
    }
}
