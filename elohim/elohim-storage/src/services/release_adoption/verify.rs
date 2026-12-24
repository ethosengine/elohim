//! The verify floor (spec §6.3, §8) — **floor-protected, never stage-priced**.
//!
//! Everything in this file is a pure function. No I/O, no conductor, no clock:
//! a caller assembles the evidence (the manifest bytes, this peer's installed
//! reality, the channel's L2 lineage, the fetched artifact digests, the
//! attestation count) and this module decides. That split is deliberate —
//! it is what lets the whole floor be contract-tested without a mesh, and it is
//! what makes "verified" a property of the evidence rather than of the call
//! order in `watch.rs`.
//!
//! # The five checks, in the order a refusal is cheapest
//!
//! 1. **Shape** — the manifest against T1's schema. Serde alone is not enough:
//!    the schema pins `pattern`s (a `blobCid` must be a raw-codec CIDv1, a
//!    `dnaHash` must be `uhC0k…`) that a `String` field happily accepts. A
//!    `sha256-<hex>` in a `cid` field is the exact legacy-address confusion the
//!    addressing canon exists to refuse, so it is refused here.
//! 2. **Channel identity** — the manifest's own `channelId` must be the channel
//!    we resolved it from. A release found on the wrong channel is laundered,
//!    whatever else is true about it.
//! 3. **Envelope** — against the runtime passport's INSTALLED reality. The
//!    per-role DNA-hash guard is `happ_manager::lineage_mismatch_error`'s
//!    refusal moved to verify time: `update_coordinators` matches integrity
//!    dependencies BY NAME, so a cross-lineage bundle would splice coordinators
//!    onto integrity zomes they were never compiled against. Crossing the DNA
//!    line is rung 6's ceremony; here it is structurally refused.
//! 4. **Lineage** — the manifest's `envelope.lineageParentCid` against the
//!    channel's L2 version chain (the resolved head's `supersedes`). The body
//!    field is a HINT that must match; a mismatch is a typed refusal, never an
//!    accepted envelope.
//! 5. **Threshold** — per the manifest's own `adoptionDiscipline`, read through
//!    T5's `count_qualifying_attestations`. When it cannot be read the verdict
//!    is `threshold_unchecked`, which is **not a pass**.
//! 6. **Artifacts, then already-current, then coordinator lineage** — the
//!    envelope's coordinator-wasm (SUPERSEDES) leg is the one check that cannot
//!    be settled before the bytes are on disk, because the question it should
//!    ask first is *does this peer already run what these bytes install?*
//!    ([`already_runs_target`]). A channel re-authored over the SAME bytes — a
//!    threshold-0 revert — produces a new release CID for coordinator wasm the
//!    peer is already running, and the supersedes check alone can only see that
//!    the peer no longer runs the OLD bytes. That is convergence being reported
//!    as `coordinator_lineage_mismatch`, forever, which is what this ordering
//!    fixes (measured live on the household mesh, 2026-09-04).
//!
//! # Why the artifact check is byte-exact and not "close enough"
//!
//! The schema says a fetch that yields a different length is a typed refusal,
//! never a retry. Both length and digest are checked, and separately: a length
//! mismatch is a truncation/wrong-object story, a digest mismatch with the right
//! length is a corruption/substitution story, and folding them loses the only
//! signal that tells those apart.

use elohim_epr::address::ByteCid;
use elohim_epr::profile::BYTE_PROFILE_EPOCH;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use seam_contracts::Answer;

use super::path_evidence::DEFAULT_REQUIRED_SIGNATURES;
use super::{
    AdoptionRefusal, AppArtifactKind, Artifact, ArtifactClass, HeadTier, PathEvidence,
    RefusalReason, ReleaseManifest, RoleBinding, RosterEvidence, VerifiedRelease,
    RELEASE_MANIFEST_KIND,
};
use crate::services::release_attestation::QualifyingEvidence;

/// Wire-format epochs this build SPEAKS.
///
/// The sync-state contract's epoch-before-position axis (spec §8.1). A release
/// that declares no epoch in this set speaks a protocol this binary does not,
/// and adopting it would be the big-bang roll the whole rung exists to retire.
///
/// NOT the publisher boot epoch from `p2p/sync_state.rs`, which is a per-process
/// runtime value with an unrelated meaning.
pub const SUPPORTED_WIRE_EPOCHS: &[u32] = &[0, 1];

// ---------------------------------------------------------------------------
// Installed reality — the passport, projected into what the envelope needs
// ---------------------------------------------------------------------------

/// One role as this peer actually runs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledRole {
    pub role: String,
    pub dna_hash: String,
    /// zome name → wasm hash, exactly the shape the runtime passport reports.
    pub coordinator_zomes: BTreeMap<String, String>,
    /// **Rung 6.** The constitutional root this role's DNA declares, when the
    /// passport exposes one. `None` when the role declares no root — which is
    /// every role today (`HappRolePassport` carries no such field yet); wired
    /// through as `None` at [`InstalledReality::from_happ_passport`] rather
    /// than invented here. [`verify_path`] only compares roots when this is
    /// `Some` — a role with no declared root imposes no root constraint.
    pub constitution_root: Option<String>,
}

impl InstalledRole {
    /// The role's coordinator wasm hashes, sorted and deduplicated — the shape
    /// the manifest's NORMATIVE `coordinatorWasmHashes` field is in.
    pub fn wasm_hashes(&self) -> BTreeSet<&str> {
        self.coordinator_zomes
            .values()
            .map(String::as_str)
            .collect()
    }
}

/// What this peer has installed, as the envelope check needs to see it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InstalledReality {
    pub app_id: String,
    pub roles: BTreeMap<String, InstalledRole>,
}

impl InstalledReality {
    /// Project the runtime passport's hApp leg.
    ///
    /// **C4.** A passport whose `happ.error` is set, or whose role list is
    /// empty, is *unreachable*, not "no roles installed" — so this returns an
    /// [`Answer`], and the caller may not flatten it. Reading a failed conductor
    /// inventory as "this peer runs nothing" would make every envelope check
    /// trivially refuse for a reason that is a fact about us, not the release.
    /// A per-role `error` demotes that ONE role, not the whole answer.
    ///
    /// # **Task 14b — a CROSSED role's installed reality is the AUTHORING cell**
    ///
    /// The passport walks the BASE app's cells, so `dna_hash`,
    /// `coordinatorWasmHashes` and `constitutionRoot` all describe v1. For a
    /// role that has crossed — a window open, or SUNSET — that is the wrong
    /// cell: the one answering for the role is the side app's, and it is the
    /// only one carrying the root `install_lineage` minted for the crossing.
    ///
    /// Reading the base cell there had a specific, silent cost:
    /// `verify_path`'s root check fires only when the installed role declares
    /// a root, so on every crossed role `RootSource::Installed` was dead and
    /// the check fell through to the roster's root — the exact hole the Task
    /// 17b review named as a design note for this task.
    ///
    /// So when the passport's lineage view says the role is crossed
    /// (`closed`, or authoring pointing at a different app id from reading),
    /// all three fields come from that view instead — and from ONE cell, so
    /// they cannot describe two. A view whose authoring lookup failed reports
    /// `"unknown"`, and that role is demoted exactly as an errored one is
    /// rather than silently falling back to v1's identity, which would be a
    /// fact about the wrong cell wearing the right role's name.
    pub fn from_happ_passport(happ: &crate::runtime_passport::HappPassport) -> Answer<Self> {
        if happ.error.is_some() {
            return Answer::Unreachable;
        }
        let mut roles = BTreeMap::new();
        for role in &happ.roles {
            if role.error.is_some() || role.dna_hash == "unknown" {
                continue;
            }
            let crossed = role
                .lineage
                .as_ref()
                .filter(|l| l.closed || l.authoring_app_id != l.reading_app_id);
            if crossed.is_some_and(|l| l.authoring_dna_hash == "unknown") {
                // The authoring cell could not be read. Demoting the role is
                // the honest answer; reporting v1's hash for a role that
                // authors on v2 is not.
                continue;
            }
            roles.insert(
                role.role.clone(),
                InstalledRole {
                    role: role.role.clone(),
                    dna_hash: crossed
                        .map(|l| l.authoring_dna_hash.clone())
                        .unwrap_or_else(|| role.dna_hash.clone()),
                    coordinator_zomes: crossed
                        .map(|l| l.authoring_coordinator_wasm_hashes.clone())
                        .unwrap_or_else(|| role.coordinator_wasm_hashes.clone()),
                    // **Task 17.** Carried from the passport, which reads it
                    // off the INSTALLED cell's own DNA modifiers. Until this
                    // line, every role reported `None` and `verify_path`'s
                    // root check — which only fires when the installed role
                    // declares a root — could never fire on a live peer.
                    // `None` still means "this role declares no root", and
                    // imposes no root constraint.
                    //
                    // **Task 14b.** On a crossed role it is the AUTHORING
                    // cell's root, for the reason in this function's docs.
                    constitution_root: match crossed {
                        Some(l) => l.authoring_constitution_root.clone(),
                        None => role.constitution_root.clone(),
                    },
                },
            );
        }
        if roles.is_empty() {
            // The app is installed but nothing about its roles could be read.
            // Not an installed reality; not evidence of absence either.
            return Answer::Unreachable;
        }
        Answer::Present(Self {
            app_id: happ.app_id.clone(),
            roles,
        })
    }
}

/// The channel's L2 version chain, as far as the resolve could see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineageEvidence {
    /// The prior RELEASE the chain proves — never the manifest's own
    /// self-report. Proven by ORDER when the superseded record is itself a
    /// release (release→release); proven by EXISTENCE on this channel when
    /// it is not (a star chain around the channel root, which is what
    /// `update_content` targets for every non-first version). `None` for a
    /// channel's first release: the head's declaration may still
    /// structurally supersede an EARLIER action (the channel root, or an
    /// ordinary content version), but that action is not itself a release,
    /// so it is never reported here as one.
    pub supersedes: Option<String>,
}

// ---------------------------------------------------------------------------
// Shape — T1's schema, enforced where serde cannot reach
// ---------------------------------------------------------------------------

fn refuse(reason: RefusalReason, detail: impl Into<String>) -> AdoptionRefusal {
    AdoptionRefusal::new(reason, detail)
}

/// `^runtime:[a-z0-9][a-z0-9-]*:[a-z0-9][a-z0-9-]*:[a-z0-9][a-z0-9-]*$`
// The channel-id shape is the slug's declaration (`crate::release_channel`);
// this module reads the same predicate the row-write guard reads.
pub use crate::release_channel::is_channel_id;
pub(crate) use crate::release_channel::is_lower_slug;

/// `^[a-z][a-z0-9_-]*$` — the schema's role-name shape.
fn is_role_name(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_lowercase() => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

/// Whether `s` is a byte CID, by full decode ([`ByteCid::parse`]): CIDv1, raw codec,
/// BLAKE3-256, 36 bytes, canonical spelling. A `sha256-<hex>`, a `bafkrei…` (sha2)
/// citation CID or any malformed text fails; there is no prefix check.
pub fn is_blob_cid(s: &str) -> bool {
    ByteCid::parse(s).is_ok()
}

/// The release-manifest version this build reads.
pub const RELEASE_MANIFEST_VERSION: &str = "2.0";

/// `^uhC0k[A-Za-z0-9_-]{48}$` — a Holochain DnaHash.
pub fn is_dna_hash(s: &str) -> bool {
    is_holo_hash(s, "uhC0k")
}

/// `^uhCok[A-Za-z0-9_-]{48}$` — a Holochain WasmHash.
pub fn is_wasm_hash(s: &str) -> bool {
    is_holo_hash(s, "uhCok")
}

fn is_holo_hash(s: &str, prefix: &str) -> bool {
    let Some(rest) = s.strip_prefix(prefix) else {
        return false;
    };
    rest.len() == 48
        && rest
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// `^[0-9a-f]{7,40}$`
fn is_git_commit(s: &str) -> bool {
    (7..=40).contains(&s.len())
        && s.chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
}

/// Decode and shape-check a manifest body against T1's schema.
///
/// The mirror is OPEN (unknown properties pass, per the additive-wire floor);
/// this function enforces the half serde cannot: required fields with pinned
/// patterns, and the cross-field agreement the schema describes in prose.
pub fn verify_shape(body: &serde_json::Value) -> Result<ReleaseManifest, AdoptionRefusal> {
    let manifest: ReleaseManifest = serde_json::from_value(body.clone())
        .map_err(|e| refuse(RefusalReason::ManifestSchemaInvalid, format!("decode: {e}")))?;

    if manifest.kind != RELEASE_MANIFEST_KIND {
        return Err(refuse(
            RefusalReason::ManifestSchemaInvalid,
            format!(
                "kind must be '{RELEASE_MANIFEST_KIND}', got '{}'",
                manifest.kind
            ),
        ));
    }
    if manifest.manifest_version.as_deref() != Some(RELEASE_MANIFEST_VERSION) {
        return Err(refuse(
            RefusalReason::ManifestSchemaInvalid,
            format!(
                "manifestVersion must be '{RELEASE_MANIFEST_VERSION}', got {:?}",
                manifest.manifest_version
            ),
        ));
    }
    if !is_channel_id(&manifest.channel_id) {
        return Err(refuse(
            RefusalReason::ManifestSchemaInvalid,
            format!(
                "channelId '{}' is not `runtime:<class>:<network>:<name>`",
                manifest.channel_id
            ),
        ));
    }
    if manifest.artifacts.is_empty() {
        return Err(refuse(
            RefusalReason::ManifestSchemaInvalid,
            "artifacts must carry at least one entry",
        ));
    }
    for artifact in &manifest.artifacts {
        verify_artifact_shape(artifact)?;
    }
    // Which half of `appliesTo` is required is a per-class rule (the schema's
    // root `allOf`): an app bundle binds app SLUGS and no conductor cell;
    // every other class binds ROLES.
    if manifest.artifact_class == ArtifactClass::AppBundle {
        verify_app_bundle_shape(&manifest)?;
    } else if manifest.applies_to.roles.is_empty() {
        return Err(refuse(
            RefusalReason::ManifestSchemaInvalid,
            "appliesTo.roles must name at least one role",
        ));
    }
    for (role, binding) in &manifest.applies_to.roles {
        if !is_role_name(role) {
            return Err(refuse(
                RefusalReason::ManifestSchemaInvalid,
                format!("appliesTo.roles key '{role}' is not a role name"),
            ));
        }
        if !is_dna_hash(&binding.dna_hash) {
            return Err(refuse(
                RefusalReason::ManifestSchemaInvalid,
                format!(
                    "appliesTo.roles.{role}.dnaHash '{}' is not a DnaHash (uhC0k…)",
                    binding.dna_hash
                ),
            ));
        }
        for hash in &binding.coordinator_wasm_hashes {
            if !is_wasm_hash(hash) {
                return Err(refuse(
                    RefusalReason::ManifestSchemaInvalid,
                    format!(
                        "appliesTo.roles.{role}.coordinatorWasmHashes carries '{hash}', \
                         which is not a WasmHash (uhCok…)"
                    ),
                ));
            }
        }
        let mut seen = BTreeSet::new();
        for hash in &binding.coordinator_wasm_hashes {
            if !seen.insert(hash) {
                return Err(refuse(
                    RefusalReason::ManifestSchemaInvalid,
                    format!("appliesTo.roles.{role}.coordinatorWasmHashes repeats '{hash}'"),
                ));
            }
        }
        // The additive `coordinatorZomes` map is DETAIL over the normative
        // array — so it is cross-checked against it, never trusted alongside
        // it. A map naming a hash the array omits is two declarations of the
        // same fact that disagree, which is exactly the drift the normative
        // field exists to settle.
        if let Some(zomes) = &binding.coordinator_zomes {
            for (zome, hash) in zomes {
                if !is_wasm_hash(hash) {
                    return Err(refuse(
                        RefusalReason::ManifestSchemaInvalid,
                        format!(
                            "appliesTo.roles.{role}.coordinatorZomes.{zome} '{hash}' \
                             is not a WasmHash (uhCok…)"
                        ),
                    ));
                }
                if !binding.coordinator_wasm_hashes.iter().any(|h| h == hash) {
                    return Err(refuse(
                        RefusalReason::ManifestSchemaInvalid,
                        format!(
                            "appliesTo.roles.{role}.coordinatorZomes.{zome} names '{hash}', \
                             absent from the normative coordinatorWasmHashes array"
                        ),
                    ));
                }
            }
        }
        // **Rung 6.** `migrateFrom` and `lineage` are cross-field agreement
        // the vendored schema mirror does not pin (see module docs — it is
        // OPEN by design). Enforced here rather than left as an implicit
        // manifest-author convention: a `happ-lineage` release whose
        // `migrateFrom` names a hash absent from its own `lineage` chain
        // could never establish [`ArtifactClass::HappLineage`]'s crossing_ok
        // in [`verify_envelope`] for THAT hash — better to refuse it at shape
        // time, naming the role, than let it silently fall through to a
        // `dna_lineage_mismatch` that gives no hint why.
        if manifest.artifact_class == ArtifactClass::HappLineage {
            if let Some(from) = &binding.migrate_from {
                let in_lineage = binding
                    .lineage
                    .as_ref()
                    .is_some_and(|l| l.iter().any(|h| h == from));
                if !in_lineage {
                    return Err(refuse(
                        RefusalReason::ManifestSchemaInvalid,
                        format!(
                            "appliesTo.roles.{role}.migrateFrom '{from}' is not a member of its \
                             own lineage chain"
                        ),
                    ));
                }
            }
        }
    }
    if manifest.envelope.wire_epochs.is_empty() {
        return Err(refuse(
            RefusalReason::ManifestSchemaInvalid,
            "envelope.wireEpochs must declare at least one epoch",
        ));
    }
    if manifest.provenance.builder_agent.trim().is_empty() {
        return Err(refuse(
            RefusalReason::ManifestSchemaInvalid,
            "provenance.builderAgent must not be empty",
        ));
    }
    if manifest.provenance.toolchain.trim().is_empty() {
        return Err(refuse(
            RefusalReason::ManifestSchemaInvalid,
            "provenance.toolchain must not be empty",
        ));
    }
    if !is_git_commit(&manifest.provenance.built_from.git_commit) {
        return Err(refuse(
            RefusalReason::ManifestSchemaInvalid,
            format!(
                "provenance.builtFrom.gitCommit '{}' is not a 7-40 char hex commit",
                manifest.provenance.built_from.git_commit
            ),
        ));
    }
    Ok(manifest)
}

/// **Slice 2.** The app-bundle half of the shape floor — the cross-field
/// agreement the schema states per artifact (`app` + `kind` required) and the
/// part it cannot state at all: that the artifacts and `appliesTo.apps` name
/// the SAME set of (app, kind) pairs, one artifact each.
///
/// Exactly-one-per-pair is what lets the vehicle resolve "the browser bytes of
/// `lamad-spa`" without guessing. Two browser zips for one slug would make the
/// served pointer a function of array order; a declared kind with no artifact
/// would make the vehicle write half an app.
fn verify_app_bundle_shape(manifest: &ReleaseManifest) -> Result<(), AdoptionRefusal> {
    let apps = &manifest.applies_to.apps;
    if apps.is_empty() {
        return Err(refuse(
            RefusalReason::ManifestSchemaInvalid,
            "an app-bundle release must name at least one app in appliesTo.apps",
        ));
    }
    let mut declared: BTreeSet<(&str, AppArtifactKind)> = BTreeSet::new();
    for (slug, binding) in apps {
        if !is_lower_slug(slug) {
            return Err(refuse(
                RefusalReason::ManifestSchemaInvalid,
                format!("appliesTo.apps key '{slug}' is not an app slug (^[a-z0-9][a-z0-9-]*$)"),
            ));
        }
        if binding.kinds.is_empty() {
            return Err(refuse(
                RefusalReason::ManifestSchemaInvalid,
                format!("appliesTo.apps.{slug}.kinds must name at least one kind"),
            ));
        }
        for kind in &binding.kinds {
            if !declared.insert((slug.as_str(), *kind)) {
                return Err(refuse(
                    RefusalReason::ManifestSchemaInvalid,
                    format!("appliesTo.apps.{slug}.kinds repeats '{}'", kind.label()),
                ));
            }
        }
        if let Some(mount) = binding.mount.as_deref() {
            if !mount.starts_with('/') {
                return Err(refuse(
                    RefusalReason::ManifestSchemaInvalid,
                    format!("appliesTo.apps.{slug}.mount '{mount}' must start with '/'"),
                ));
            }
        }
    }
    let mut carried: BTreeSet<(&str, AppArtifactKind)> = BTreeSet::new();
    let mut filenames: BTreeSet<&str> = BTreeSet::new();
    for artifact in &manifest.artifacts {
        // Artifacts are staged by filename into one directory per release, so
        // two artifacts sharing a name would overwrite each other's bytes.
        if !filenames.insert(artifact.filename.as_str()) {
            return Err(refuse(
                RefusalReason::ManifestSchemaInvalid,
                format!(
                    "app-bundle carries two artifacts named '{}' — they would be staged over \
                     each other",
                    artifact.filename
                ),
            ));
        }
        let (Some(app), Some(kind)) = (artifact.app.as_deref(), artifact.kind) else {
            return Err(refuse(
                RefusalReason::ManifestSchemaInvalid,
                format!(
                    "app-bundle artifact '{}' must name its app and kind",
                    artifact.filename
                ),
            ));
        };
        if !declared.contains(&(app, kind)) {
            return Err(refuse(
                RefusalReason::ManifestSchemaInvalid,
                format!(
                    "app-bundle artifact '{}' names ({app}, {}), which appliesTo.apps does not \
                     declare",
                    artifact.filename,
                    kind.label()
                ),
            ));
        }
        if !carried.insert((app, kind)) {
            return Err(refuse(
                RefusalReason::ManifestSchemaInvalid,
                format!(
                    "app-bundle carries more than one artifact for ({app}, {}) — the served \
                     pointer would be a function of array order",
                    kind.label()
                ),
            ));
        }
    }
    if let Some((app, kind)) = declared.difference(&carried).next() {
        return Err(refuse(
            RefusalReason::ManifestSchemaInvalid,
            format!(
                "appliesTo.apps.{app} declares kind '{}' but the release carries no artifact for \
                 it — the vehicle would write half an app",
                kind.label()
            ),
        ));
    }
    Ok(())
}

fn verify_artifact_shape(artifact: &Artifact) -> Result<(), AdoptionRefusal> {
    if let Err(error) = ByteCid::parse(&artifact.blob_cid) {
        return Err(refuse(
            RefusalReason::ManifestSchemaInvalid,
            format!(
                "artifact blobCid '{}' is not a byte CID ({}): only raw + BLAKE3-256 \
                 (bafkr4i…) addresses bytes",
                artifact.blob_cid,
                error.check()
            ),
        ));
    }
    if artifact.profile.epoch != BYTE_PROFILE_EPOCH {
        return Err(refuse(
            RefusalReason::WireEpochUnsupported,
            format!(
                "artifact '{}' declares byte profile epoch {}; this build reads {}",
                artifact.filename, artifact.profile.epoch, BYTE_PROFILE_EPOCH
            ),
        ));
    }
    if artifact.filename.is_empty()
        || artifact.filename.contains('/')
        || artifact.filename.contains('\\')
    {
        return Err(refuse(
            RefusalReason::ManifestSchemaInvalid,
            format!(
                "artifact filename '{}' must be a bare base name — the apply vehicle owns \
                 placement",
                artifact.filename
            ),
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Envelope — against this peer's installed reality
// ---------------------------------------------------------------------------

/// **The compatibility envelope (spec §8).** Variety lives above it; unity is
/// enforced AT it.
///
/// Since 2026-09-04 this covers the additive floor, the wire epochs, role
/// presence and **the DNA line** — everything that can be, and therefore is,
/// decided before a byte is fetched. The coordinator-wasm (SUPERSEDES) leg
/// moved to [`verify_coordinator_lineage`], which runs after the artifacts so
/// [`already_runs_target`] can answer first. Watch's early call to this function
/// is unchanged and still pays for the DNA-line refusal up front.
pub fn verify_envelope(
    manifest: &ReleaseManifest,
    installed: &Answer<InstalledReality>,
) -> Result<(), AdoptionRefusal> {
    if !manifest.envelope.additive_only {
        return Err(refuse(
            RefusalReason::AdditiveFloorBroken,
            "envelope.additiveOnly is false — a removal or repurposing beyond the additive \
             wire floor is a declared fork or a rung-6 migration, never an accepted envelope",
        ));
    }

    let spoken: Vec<u32> = manifest
        .envelope
        .wire_epochs
        .iter()
        .copied()
        .filter(|e| SUPPORTED_WIRE_EPOCHS.contains(e))
        .collect();
    if spoken.is_empty() {
        return Err(refuse(
            RefusalReason::WireEpochUnsupported,
            format!(
                "release speaks wire epochs {:?}; this build speaks {SUPPORTED_WIRE_EPOCHS:?} — \
                 no common epoch, so mixed-version peers could not keep talking across it",
                manifest.envelope.wire_epochs
            ),
        ));
    }

    // **Slice 2.** An app bundle binds app slugs, not conductor cells: there
    // is no installed role for it to match and no DNA line for it to cross, so
    // the installed-reality leg is skipped rather than refused. Its floor is
    // [`verify_app_bundle_boots`] over the bytes, and the vehicle's mutual
    // slug↔channel binding check at apply time.
    if manifest.artifact_class == ArtifactClass::AppBundle {
        return Ok(());
    }

    let installed = match installed {
        Answer::Present(reality) => reality,
        // C4: we could not READ our own installed reality. The envelope was
        // never checked; saying "mismatch" would be a claim we have no
        // evidence for, in the direction that looks like diligence.
        Answer::Unreachable | Answer::Absent => {
            return Err(refuse(
                RefusalReason::InstalledRealityUnknown,
                "this peer's own installed reality could not be read (no conductor admin \
                 connection, or the hApp inventory did not answer) — the envelope was not \
                 checked, which is not the same as failing it",
            ));
        }
    };

    for (role, binding) in &manifest.applies_to.roles {
        let Some(installed_role) = installed.roles.get(role) else {
            return Err(refuse(
                RefusalReason::RoleNotInstalled,
                format!(
                    "release binds role '{role}', which this peer does not run (installed: {:?})",
                    installed.roles.keys().collect::<Vec<_>>()
                ),
            ));
        };

        // THE DNA LINE. `update_coordinators` matches integrity dependencies by
        // NAME, so a cross-lineage bundle would splice coordinators onto
        // integrity zomes they were never compiled against. This is
        // `happ_manager::lineage_mismatch_error`'s refusal, moved to verify
        // time. **Rung 6 (2026-09-04):** a `happ-lineage` release may cross
        // this line — but ONLY by declaring the installed hash as BOTH its
        // `migrateFrom` and a member of its `lineage` chain. Declaring intent
        // is not evidence: [`verify_path`] still has to find a notarized,
        // unrevoked, quorum-met commitment naming this exact crossing before
        // the release is verified — this check just lets the manifest SAY it
        // wants to cross, structurally refusing every other class the same
        // as before.
        if binding.dna_hash != installed_role.dna_hash {
            let crossing_ok = manifest.artifact_class == ArtifactClass::HappLineage
                && binding.migrate_from.as_deref() == Some(installed_role.dna_hash.as_str())
                && binding
                    .lineage
                    .as_ref()
                    .is_some_and(|l| l.iter().any(|h| h == &installed_role.dna_hash));
            if !crossing_ok {
                return Err(refuse(
                    RefusalReason::DnaLineageMismatch,
                    format!(
                        "role '{role}': release binds DNA {} but this peer runs {} — crossing \
                         the DNA line needs a happ-lineage release whose migrateFrom names the \
                         installed hash and whose lineage contains it (spec \
                         2026-09-03-holochain-evolution-epic-design §4)",
                        binding.dna_hash, installed_role.dna_hash
                    ),
                ));
            }
        }

        // The coordinator-wasm (SUPERSEDES) leg is deliberately NOT here — see
        // [`verify_coordinator_lineage`]. It has to run AFTER the artifact
        // bytes are on disk, because the by-bytes exit that precedes it can
        // only be decided from those bytes.
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Already current BY BYTES — the exit that precedes the supersedes check
// ---------------------------------------------------------------------------

/// What a release's artifact bytes WOULD install, per role: role name → (zome
/// name → coordinator wasm hash). Derived from the staged bundle itself
/// (`happ_manager::bundle_role_dna_and_coordinators`), because a release
/// manifest declares only the hashes it SUPERSEDES and never the ones it
/// provides.
pub type TargetCoordinators = BTreeMap<String, BTreeMap<String, String>>;

/// What integrity line a release's artifact bytes CARRY, per role: role name →
/// DNA hash (`uhC0k…`). Read from the same unpack as [`TargetCoordinators`].
pub type BundleDnaHashes = BTreeMap<String, String>;

/// **The artifact's own DNA line, against installed reality.**
///
/// # The hole this closes (measured on alpha, 2026-09-06)
///
/// [`verify_envelope`] ties the MANIFEST's `appliesTo[role].dnaHash` to the
/// installed cell. That is a check on what the release DECLARES. It says
/// nothing whatsoever about what the release CARRIES — and on 2026-09-06 james
/// applied a coordinator-bundle release whose `appliesTo` hashes matched the
/// fleet exactly (so the envelope passed) while the artifact's own bytes
/// carried a different integrity line for four of its five roles, because the
/// workspace toolchain that packaged it moved integrity bytes. The vehicle
/// hot-swapped `lamad`, the per-role guard in
/// `happ_manager::sync_coordinators_for_app_info` refused `infrastructure`,
/// `imagodei`, `mishpat` and `node_registry` with `dnaHashMismatch`, and the
/// verdict came back `applied`. The peer was left running a MIXTURE that
/// [`already_runs_target`] can never exit and [`verify_coordinator_lineage`]
/// refuses forever.
///
/// The manifest and the artifact were two independent claims and only one of
/// them was ever checked. This checks the other one.
///
/// # Why bundle-vs-installed is the sufficient comparison
///
/// One might instead tie the manifest's `appliesTo` dnaHash to the BUNDLE's.
/// It is not needed: [`verify_envelope`] already ties `appliesTo` → installed,
/// so for any role in BOTH sets this check composes into
/// `appliesTo == installed == bundle`. And it is not enough on its own either
/// — the incident's four poisoned roles were carried by the bundle without
/// being named in `appliesTo` at all, so an `appliesTo`-vs-bundle check would
/// have had nothing to compare. Installed reality is the thing a hot-swap
/// actually splices into, so installed reality is what the bytes are judged
/// against.
///
/// # Scope
///
/// - **Roles in the bundle AND installed** — compared. Any mismatch refuses,
///   naming EVERY mismatching role with both hashes (one refusal, whole truth
///   — the incident's log named them one ERROR line at a time and the verdict
///   named none of them).
/// - **Roles in the bundle but NOT installed** — skipped, following the
///   existing convention for absent roles: `sync_coordinators_for_app_info`
///   iterates the installed app's cells and simply never visits a bundle role
///   this peer does not run, so such a role cannot be corrupted by a hot-swap
///   and is not this check's business. Role PRESENCE is `verify_envelope`'s
///   job, and only for roles the manifest binds.
/// - **`happ-lineage` releases** — exempt. Crossing the DNA line is the entire
///   point of that class; `verify_envelope`'s `crossing_ok` arm and
///   [`verify_path`]'s notarized-commitment requirement govern it.
/// - **Absent / unreachable evidence** — no refusal. Honest absence never
///   takes an exit, in either direction: a `config-epr` release has no bundle
///   to read, and an unreadable one is already covered by the per-role guard
///   the vehicle runs a second time.
///
/// Non-transient by reason: `dna_lineage_mismatch` stays true until a new
/// release is cut.
pub fn verify_artifact_dna_line(
    manifest: &ReleaseManifest,
    installed: &Answer<InstalledReality>,
    bundle_dna_hashes: &Answer<BundleDnaHashes>,
) -> Result<(), AdoptionRefusal> {
    if manifest.artifact_class == ArtifactClass::HappLineage {
        return Ok(());
    }
    let (Answer::Present(installed), Answer::Present(bundle)) = (installed, bundle_dna_hashes)
    else {
        return Ok(());
    };

    let mismatched: Vec<String> = bundle
        .iter()
        .filter_map(|(role, bundle_dna)| {
            let installed_role = installed.roles.get(role)?;
            (installed_role.dna_hash != *bundle_dna).then(|| {
                format!(
                    "{role} (installed {}, artifact {bundle_dna})",
                    installed_role.dna_hash
                )
            })
        })
        .collect();

    if !mismatched.is_empty() {
        return Err(refuse(
            RefusalReason::DnaLineageMismatch,
            format!(
                "the STAGED ARTIFACT carries a different integrity line than this peer runs for \
                 {} role(s): {}. The manifest's appliesTo hashes may well match — they are a \
                 separate claim, and this is the one about the bytes. Applying would hot-swap \
                 only the roles whose lines happen to agree and leave this peer running a \
                 MIXTURE no later sweep can exit (alpha, 2026-09-06). Crossing the DNA line \
                 needs a happ-lineage release under a notarized path, never a coordinator bundle",
                mismatched.len(),
                mismatched.join("; ")
            ),
        ));
    }
    Ok(())
}

/// **Already current by BYTES.** Does this peer's installed reality ALREADY
/// equal what this release would install, for every role the release touches?
///
/// Why this is not the same question as `appliedRelease.cid == resolvedHead.cid`
/// (the C6b idempotence exit in `watch`): a channel can be re-authored as a NEW
/// manifest over the SAME bytes — a threshold-0 revert does exactly that — and
/// then the CIDs differ while the bytes do not. Measured live on the household
/// mesh 2026-09-04: james ran the release's target coordinator wasm and refused
/// the re-authored manifest for it on every sweep with
/// `coordinator_lineage_mismatch`, because the only thing the supersedes check
/// can see is that james does not run the OLD bytes — which is precisely what
/// having already adopted the new ones means.
///
/// # Scope (Opus review of 2529226 — two false-positive paths closed here)
///
/// The comparison is over **every role in (bundle ∩ installed)**, not just the
/// roles `manifest.applies_to.roles` names, and it now also requires the DNA
/// line to agree:
///
/// 1. **ROLE SCOPE.** The apply vehicle
///    (`happ_manager::sync_coordinators_for_app_info`) iterates EVERY role the
///    bundle carries — `bundle_role_dna_files` walks the installed app's
///    cells, not `appliesTo`'s keys. On alpha 2026-09-06 the bundle carried
///    four roles beyond `appliesTo` whose coordinators diverged from what was
///    installed; comparing only the named subset would have reported
///    `runsTarget: true` for a peer the apply would still change. `target`
///    (the by-bytes evidence) is read from the SAME unpack for every role the
///    bundle resolves — `staged_bundle_evidence` populates it for the whole
///    bundle, not just `appliesTo` — so it already carries the data this
///    needs; no new evidence, just a wider comparison.
/// 2. **THE INTEGRITY LINE.** [`verify_artifact_dna_line`] ties the bundle's
///    DNA hash to installed reality for every artifact class BUT exempts
///    `happ-lineage` — crossing the DNA line is the entire point of that
///    class. That exemption leaves a hole here: a `happ-lineage` release whose
///    coordinator wasm is unchanged across the crossing (an integrity-only
///    change) would satisfy the coordinator comparison on a peer that has not
///    crossed the DNA line at all. A lineage crossing is never "already
///    running the bytes" until the DNA hash itself agrees, so this checks the
///    bundle's DNA hash directly rather than leaning on a check that exempts
///    exactly the class that needs it here.
///
/// Four states now, and only the first is an exit:
///
/// - every role in (bundle ∩ installed) has an equal coordinator map AND an
///   equal DNA hash → the peer is CURRENT; applying would be a byte-for-byte
///   no-op.
/// - some role's coordinators differ (including a role `appliesTo` does not
///   name) → NOT current: fall through to [`verify_coordinator_lineage`],
///   which decides whether this peer is one this release was cut for.
/// - some role's DNA hash differs from the bundle's → NOT current, same
///   fall-through — a peer mid-crossing is not a peer already running the
///   target.
/// - the target is unknown (a non-bundle artifact class, unreadable bytes, or
///   an installed reality we could not read) → NOT current, same fall-through.
///   Absence of evidence never takes an exit that STOPS work.
///
/// Exactness is the safety property: the comparison is the whole per-role zome
/// map (and, now, the per-role DNA hash), which is the same drift unit
/// `happ_manager::role_report` computes, so "already current" here means
/// exactly "a hot-swap of this bundle would report zero drift for this role".
/// A peer running NEITHER the superseded nor the target bytes fails it and is
/// refused, as before. No partial match, in either dimension.
pub fn already_runs_target(
    manifest: &ReleaseManifest,
    installed: &Answer<InstalledReality>,
    target: &Answer<TargetCoordinators>,
    bundle_dna_hashes: &Answer<BundleDnaHashes>,
) -> bool {
    let (Answer::Present(installed), Answer::Present(target)) = (installed, target) else {
        return false;
    };
    // A release that touches no role can never be "already current by bytes":
    // there is nothing to have equalled.
    if manifest.applies_to.roles.is_empty() {
        return false;
    }
    // Every role the MANIFEST names must equal the target — unchanged from
    // before this fix.
    let named_roles_current = manifest.applies_to.roles.keys().all(|role| {
        match (installed.roles.get(role), target.get(role)) {
            // An empty target map is not equality evidence — it is a bundle
            // that resolved no coordinator zomes for the role at all.
            (Some(running), Some(want)) if !want.is_empty() => running.coordinator_zomes == *want,
            _ => false,
        }
    });
    if !named_roles_current {
        return false;
    }

    // **ROLE SCOPE.** Every role the BUNDLE carries and this peer has
    // installed must ALSO agree — see the doc comment above. A role the
    // bundle resolved no coordinators for is not equality evidence either way
    // (skipped, same convention as the named-role comparison above); a role
    // this peer does not install is not this check's business (role presence
    // is `verify_envelope`'s job, and only for roles `appliesTo` binds).
    let bundle_roles_current = target.iter().all(|(role, want)| {
        if want.is_empty() {
            return true;
        }
        match installed.roles.get(role) {
            Some(running) => running.coordinator_zomes == *want,
            None => true,
        }
    });
    if !bundle_roles_current {
        return false;
    }

    // **THE INTEGRITY LINE.** Same scope as the coordinator comparison above
    // — every role the bundle carries and this peer has installed — but over
    // the DNA hash the bundle's own bytes carry, never the manifest's
    // declaration of it. `Answer::Absent`/`Unreachable` (a non-bundle class,
    // or unreadable bytes) establishes nothing and never blocks the exit —
    // consistent with `verify_artifact_dna_line`'s own honest-absence rule.
    if let Answer::Present(bundle_dna) = bundle_dna_hashes {
        let dna_line_current =
            bundle_dna
                .iter()
                .all(|(role, dna_hash)| match installed.roles.get(role) {
                    Some(running) => &running.dna_hash == dna_hash,
                    None => true,
                });
        if !dna_line_current {
            return false;
        }
    }

    true
}

/// The coordinator-wasm leg of the envelope: **who this release was cut for.**
///
/// For a coordinator-bundle release the manifest's declared hashes are what the
/// release SUPERSEDES — what it applies ONTO. A peer that does not run them is
/// not the peer this release was cut for.
///
/// Split out of [`verify_envelope`] so the by-bytes exit
/// ([`already_runs_target`]) can be decided first: the target hashes live in the
/// artifact bytes, so this check is the one part of the envelope that cannot be
/// settled before those bytes are staged and verified. Everything the envelope
/// decides about corruption — the DNA line above all — stays in
/// `verify_envelope`, where it is still paid for before a byte is fetched.
pub fn verify_coordinator_lineage(
    manifest: &ReleaseManifest,
    installed: &Answer<InstalledReality>,
) -> Result<(), AdoptionRefusal> {
    let installed = match installed {
        Answer::Present(reality) => reality,
        Answer::Unreachable | Answer::Absent => {
            return Err(refuse(
                RefusalReason::InstalledRealityUnknown,
                "this peer's own installed reality could not be read — the coordinator lineage \
                 was not checked, which is not the same as failing it",
            ));
        }
    };
    // Every divergent role, in ONE refusal. Returning on the first one made
    // the refusal detail a keyhole: on alpha 2026-09-06 the peer that was left
    // running a mixture of five roles reported a single role name, and the
    // shape of the actual problem — that four roles diverged and one did not —
    // was invisible from the verdict. Same reason code, same pass/fail, whole
    // truth. `role_not_installed` still short-circuits: it is a different
    // refusal, and `verify_envelope` has already raised it for every role the
    // manifest binds before this function ever runs.
    let mut divergent: Vec<String> = Vec::new();
    for (role, binding) in &manifest.applies_to.roles {
        let Some(installed_role) = installed.roles.get(role) else {
            return Err(refuse(
                RefusalReason::RoleNotInstalled,
                format!(
                    "release binds role '{role}', which this peer does not run (installed: {:?})",
                    installed.roles.keys().collect::<Vec<_>>()
                ),
            ));
        };
        let running = installed_role.wasm_hashes();
        let missing: Vec<&String> = binding
            .coordinator_wasm_hashes
            .iter()
            .filter(|h| !running.contains(h.as_str()))
            .collect();
        if !missing.is_empty() {
            divergent.push(format!(
                "role '{role}': release supersedes coordinator wasm {missing:?}, which this peer \
                 does not run (running: {running:?})"
            ));
        }
    }
    if !divergent.is_empty() {
        return Err(refuse(
            RefusalReason::CoordinatorLineageMismatch,
            format!(
                "{} role(s) do not run what this release supersedes — {}",
                divergent.len(),
                divergent.join("; ")
            ),
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Lineage — the body field is a HINT that must match the L2 chain
// ---------------------------------------------------------------------------

/// Verify the manifest's declared lineage parent against the channel's L2
/// version chain.
///
/// **C5.** Unreadable lineage establishes nothing in either direction, so it is
/// its own refusal (`lineage_unverifiable`) rather than a pass or a mismatch.
pub fn verify_lineage(
    manifest: &ReleaseManifest,
    chain: &Answer<LineageEvidence>,
) -> Result<(), AdoptionRefusal> {
    let chain = match chain {
        Answer::Present(evidence) => evidence,
        Answer::Absent | Answer::Unreachable => {
            return Err(refuse(
                RefusalReason::LineageUnverifiable,
                "the channel's L2 version chain could not be read, so the manifest's declared \
                 lineage parent proves nothing in either direction",
            ));
        }
    };
    let declared = manifest.envelope.lineage_parent_cid.as_deref();
    let actual = chain.supersedes.as_deref();
    if declared != actual {
        return Err(refuse(
            RefusalReason::LineageParentMismatch,
            format!(
                "envelope.lineageParentCid declares {declared:?} but the channel's release \
                 chain supersedes {actual:?} — the body field is a hint that MUST match the L2 \
                 chain; when the channel's version chain does not order releases (a star chain \
                 around the root, which `update_content` targets for every non-first version), \
                 the declared parent must exist as a release on this channel"
            ),
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Path — rung 6's notarized crossing, checked before the threshold
// ---------------------------------------------------------------------------

/// **Rung 6.** Verify the notarized migrates-lineage commitment a
/// `happ-lineage` release crosses the DNA line under.
///
/// A no-op — `Ok(())` — for every artifact class but [`ArtifactClass::HappLineage`];
/// every other class never touches `adoptionDiscipline.path`, so there is
/// nothing for this check to do on their behalf. `path` is caller-fetched
/// evidence (module docs: this module does no I/O), typed [`Answer`] for the
/// same C4 reason every other floor input is: `Answer::Absent` means "not
/// notarized (yet)", never "refused"; `Answer::Unreachable` means this peer's
/// own conductor could not answer, which establishes nothing about the
/// commitment either way.
/// Where the root a crossing is checked against came from, or that there is
/// none.
///
/// **Task 17b.** The precedence is the whole of the design decision:
///
/// 1. **The INSTALLED cell's root wins.** It is a fact about THIS peer, read
///    off its own DNA modifiers by the runtime passport — not a claim the
///    release makes about itself. A release can never use its own declaration
///    to escape a root the peer already stands under.
/// 2. **Otherwise the manifest's DECLARED `roleBinding.constitutionRoot`.**
///    Every cell installed before the property existed declares nothing, and
///    without this fallback every such crossing would go unchecked — the root
///    check would be dead code on exactly the fleet it was written for.
/// 3. **Otherwise undeclared**, and the check is SKIPPED and said out loud.
///    Skipping is not passing: nothing was verified, and reporting that is the
///    same C4 discipline `threshold_unchecked` applies to a count nobody could
///    take.
fn root_to_check_against<'a>(inst: &'a InstalledRole, binding: &'a RoleBinding) -> RootSource<'a> {
    if let Some(root) = inst.constitution_root.as_deref().filter(|r| !r.is_empty()) {
        return RootSource::Installed(root);
    }
    match binding
        .constitution_root
        .as_deref()
        .filter(|r| !r.is_empty())
    {
        Some(root) => RootSource::Declared(root),
        None => RootSource::Undeclared,
    }
}

/// The three answers [`root_to_check_against`] gives, kept typed so the
/// precedence is unit-testable without reaching through `verify_path`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RootSource<'a> {
    /// The adopting peer's own installed cell declares this root.
    Installed(&'a str),
    /// The installed cell declares none; the manifest declares this one.
    Declared(&'a str),
    /// Nobody declares a root. The check is skipped, and says so.
    Undeclared,
}

impl RootSource<'_> {
    /// How the refusal names where the root came from — "running under" reads
    /// as the fact it is, "declared under" as the claim it is.
    fn origin(&self) -> &'static str {
        match self {
            RootSource::Installed(_) => "running under installed",
            RootSource::Declared(_) => "declared under",
            RootSource::Undeclared => "under no",
        }
    }
}

pub fn verify_path(
    manifest: &ReleaseManifest,
    installed: &InstalledReality,
    path: &Answer<PathEvidence>,
) -> Result<(), AdoptionRefusal> {
    if manifest.artifact_class != ArtifactClass::HappLineage {
        return Ok(());
    }
    let wanted = manifest.adoption_discipline.path.as_ref().ok_or_else(|| {
        refuse(
            RefusalReason::ManifestSchemaInvalid,
            "artifactClass is happ-lineage without adoptionDiscipline.path — a lineage release \
             with no notarized commitment to cross under is not a legal manifest",
        )
    })?;

    let ev = match path {
        Answer::Present(ev) => ev,
        // C4: not notarized YET is not the same as refused. The commitment
        // may simply not have replicated to this peer's conductor.
        Answer::Absent => {
            return Err(refuse(
                RefusalReason::PathNotNotarized,
                format!(
                    "no migrates-lineage commitment {} is notarized on this peer's conductor",
                    wanted.commitment_cid
                ),
            ));
        }
        // C4: this peer could not read the commitment at all — a fact about
        // us, not about the commitment. Not the same refusal as "read it and
        // it did not match."
        Answer::Unreachable => {
            return Err(refuse(
                RefusalReason::ConductorUnavailable,
                "path evidence unreadable — establishes nothing in either direction (C4)",
            ));
        }
    };

    if ev.commitment_cid != wanted.commitment_cid {
        return Err(refuse(
            RefusalReason::PathNotNotarized,
            format!(
                "commitment {} is not the manifest's path {}",
                ev.commitment_cid, wanted.commitment_cid
            ),
        ));
    }
    if ev.revoked_at.is_some() {
        return Err(refuse(
            RefusalReason::PathRevoked,
            format!(
                "path {} revoked at {}",
                ev.commitment_cid,
                ev.revoked_at.clone().unwrap()
            ),
        ));
    }
    if ev.state != "active" {
        return Err(refuse(
            RefusalReason::PathNotNotarized,
            format!("path {} is {}, not active", ev.commitment_cid, ev.state),
        ));
    }
    // FLOORED AT THE USE SITE as well as at the parse site. `evidence_from`
    // floors what it parses, but a `PathEvidence` can also arrive
    // DESERIALIZED — from an older peer, from a cached verdict — and such a
    // value never passed through that parse. `0 of 0` satisfies every
    // comparison below, so an unfloored zero arriving by any route would mint
    // a path needing no signature at all. The floor is cheap; the assumption
    // that every construction site went through the parser is not.
    let required_signatures = ev.required_signatures.max(DEFAULT_REQUIRED_SIGNATURES);
    if ev.signatures < required_signatures {
        return Err(refuse(
            RefusalReason::QuorumUnmet,
            format!("{} of {} signatures", ev.signatures, required_signatures),
        ));
    }

    // **Task 16 — the roster check (epic §4.1).** The count above says HOW
    // MANY signed; this says WHOSE signature was ever allowed to count. Until
    // it existed, a `migrates-lineage` commitment notarized through a
    // household peer whose key sits on no roster at all was accepted by every
    // peer on the mesh (measured, Station 10, `cucumber-stations-mvp-r14`) —
    // the quorum was a headcount with no electorate.
    //
    // EVIDENCE, NEVER AUTHORITY (C5). The roster was read through this peer's
    // OWN conductor from the commitment the body's `roster_cid` names, never
    // taken from the body's word for who its signers are.
    //
    // AND THE HONEST LIMIT, stated where the check is: the roster check is a
    // coherence check against an author-supplied, author-mintable electorate —
    // mishpat integrity verifies no signatures and no arm binds a roster to the
    // elohim's key or root — so it raises forgery cost from one commitment to
    // two; it is not yet a trust boundary.
    let members = match &ev.roster {
        RosterEvidence::Read {
            members,
            constitution_root,
        } => {
            // An electorate minted under a DIFFERENT constitution — or under
            // none — is not this constitution's electorate. Without this, a
            // forger needed only to mint any roster at all; with it, the roster
            // has to at least agree with the root the path claims.
            //
            // A PATH that declares no root has nothing to compare the roster
            // against, so this arm is SKIPPED — and said out loud, exactly as
            // `root: undeclared` is below. Skipping is not passing: the
            // electorate went unbound, and a silent pass would read as though
            // it had been checked.
            if ev.constitution_root.is_empty() {
                tracing::info!(
                    roster_cid = %ev.roster_cid,
                    commitment_cid = %ev.commitment_cid,
                    "release-adoption: root: undeclared on the path — the roster's own root is \
                     not compared, so the electorate is UNBOUND (the check is skipped, not passed)"
                );
            } else if constitution_root.as_deref() != Some(ev.constitution_root.as_str()) {
                return Err(refuse(
                    RefusalReason::RootMismatch,
                    format!(
                        "roster {} declares root {} — path {} is notarized under {}",
                        ev.roster_cid,
                        constitution_root.as_deref().unwrap_or("none"),
                        ev.commitment_cid,
                        ev.constitution_root
                    ),
                ));
            }
            members
        }
        // TERMINAL. No amount of gossip makes a non-address resolve — the
        // commitment has to be reissued naming a real roster.
        RosterEvidence::Unaddressable => {
            return Err(refuse(
                RefusalReason::QuorumUnmet,
                format!("roster {} is not an address", ev.roster_cid),
            ));
        }
        // C4 applied to the ROSTER: the conductor's answer of absence, not our
        // failure to read (that is `Unreachable` above, refusing as
        // `conductor_unavailable`). A quorum this peer cannot check is not a
        // quorum it may assume — so it refuses, and self-heals the moment the
        // roster gossips here.
        RosterEvidence::NotFound => {
            return Err(refuse(
                RefusalReason::QuorumUnmet,
                format!("roster {} not found", ev.roster_cid),
            ));
        }
    };

    for signer in &ev.signers {
        if !members.iter().any(|m| m == signer) {
            return Err(refuse(
                RefusalReason::QuorumUnmet,
                format!("signer {} is not on roster {}", signer, ev.roster_cid),
            ));
        }
    }
    // The rule the refusal above is only the loud half of: an off-roster
    // signature NEVER counts toward `required_signatures`. Kept as its own
    // check because it is the invariant — the loop is one policy over it (any
    // stranger at all refuses), and a body whose `signatures` array carries
    // more elements than it does readable `agent`s reaches here with a
    // headcount the roster cannot back.
    //
    // DEDUPED, mirroring `mishpat::validate_lineage_signatures`'s own
    // duplicate-signer refusal: one key signing twice is one signer, and
    // `["A", "A"]` against `required_signatures: 2` must not read as a
    // two-of-two quorum on the peer that receives it just because it did not
    // on the peer that wrote it.
    let on_roster: std::collections::BTreeSet<&str> = ev
        .signers
        .iter()
        .map(String::as_str)
        .filter(|s| members.iter().any(|m| m == *s))
        .collect();
    if on_roster.len() < required_signatures {
        return Err(refuse(
            RefusalReason::QuorumUnmet,
            format!(
                "{} of {} distinct signatures from roster {}",
                on_roster.len(),
                required_signatures,
                ev.roster_cid
            ),
        ));
    }

    for (role, binding) in &manifest.applies_to.roles {
        let Some(inst) = installed.roles.get(role) else {
            // Already refused as RoleNotInstalled by verify_envelope, which
            // runs before this in `verify`. Nothing further to say here.
            continue;
        };
        if ev.from_dna_hash != inst.dna_hash || ev.to_dna_hash != binding.dna_hash {
            return Err(refuse(
                RefusalReason::PathNotNotarized,
                format!(
                    "path {} names {}→{}, release is {}→{}",
                    ev.commitment_cid,
                    ev.from_dna_hash,
                    ev.to_dna_hash,
                    inst.dna_hash,
                    binding.dna_hash
                ),
            ));
        }
        // **Task 17b.** Which root this crossing is checked against, and
        // where it came from — see [`root_to_check_against`] for the
        // precedence and why an undeclared root is reported rather than
        // silently passed.
        match root_to_check_against(inst, binding) {
            RootSource::Installed(root) | RootSource::Declared(root) => {
                if root != ev.constitution_root {
                    return Err(refuse(
                        RefusalReason::RootMismatch,
                        format!(
                            "path {} is notarized under root {}, but role '{role}' is {} root {}",
                            ev.commitment_cid,
                            if ev.constitution_root.is_empty() {
                                "none"
                            } else {
                                ev.constitution_root.as_str()
                            },
                            root_to_check_against(inst, binding).origin(),
                            root
                        ),
                    ));
                }
            }
            RootSource::Undeclared => {
                tracing::info!(
                    role = %role,
                    commitment_cid = %ev.commitment_cid,
                    "release-adoption: root: undeclared — neither the installed cell nor the \
                     manifest names a constitution for this role, so the root check is SKIPPED \
                     (it is not a pass)"
                );
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Threshold — read through T5, never re-derived
// ---------------------------------------------------------------------------

/// Verify the attestation threshold the manifest's own `adoptionDiscipline`
/// declares.
///
/// `evidence` is `None` when the count could not be taken at all — the reader
/// refused, or T5's rail was unavailable. That is `threshold_unchecked`, and
/// **it is not a pass**: a conductor that cannot answer must never be read as
/// consent.
///
/// C1 is not re-derived here. The builder exclusion is a construction
/// obligation on `AdoptionDiscipline` (only `ChannelAdoptionDiscipline::for_signed_release`
/// mints one, from the authenticated version), so by the time evidence exists the
/// builder's own attestation has already been excluded by type.
pub fn verify_threshold(
    manifest: &ReleaseManifest,
    evidence: Option<&QualifyingEvidence>,
) -> Result<(), AdoptionRefusal> {
    let Some(evidence) = evidence else {
        return Err(refuse(
            RefusalReason::ThresholdUnchecked,
            format!(
                "adoptionDiscipline requires {} qualifying attestation(s); this peer could not \
                 read the count. Unchecked is NOT a pass.",
                manifest.adoption_discipline.attestation_threshold
            ),
        ));
    };
    if evidence.is_degraded() {
        return Err(refuse(
            RefusalReason::ThresholdEvidenceDegraded,
            format!(
                "{} qualifying attestation(s) of {} required, and some could not be counted ({} \
                 provenance-mismatched, {} unresolved) — a reason to sweep again, never to promote",
                evidence.qualifying,
                evidence.threshold,
                evidence.provenance_mismatched,
                evidence.unresolved
            ),
        ));
    }
    if let Some(refused) = evidence.refused.as_deref() {
        return Err(refuse(
            RefusalReason::ThresholdUnmet,
            format!(
                "the attestation count was refused ({refused}): no record can be shown not to \
                 be the builder's, so nothing counts toward the {} required",
                evidence.threshold
            ),
        ));
    }
    if !evidence.threshold_met() {
        return Err(refuse(
            RefusalReason::ThresholdUnmet,
            format!(
                "{} qualifying attestation(s) of {} required ({} total seen, {} builder-excluded, \
                 {} failed soak)",
                evidence.qualifying,
                evidence.threshold,
                evidence.total,
                evidence.builder_excluded,
                evidence.failed
            ),
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Artifacts — byte-exact, and the two failure stories kept apart
// ---------------------------------------------------------------------------

/// One artifact's bytes, as a source produced them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchedArtifact {
    /// The address the source was asked for.
    pub blob_cid: String,
    /// Where the verified bytes now live.
    pub path: PathBuf,
    /// Actual byte length.
    pub bytes: u64,
    /// The byte CID recomputed over the served bytes.
    pub served_cid: ByteCid,
}

/// Match fetched bytes to the manifest, in manifest order.
///
/// Length and digest are separate refusals on purpose: a length mismatch is a
/// truncation or a wrong object, a digest mismatch at the right length is
/// corruption or substitution, and one bucket for both loses the only signal
/// that tells those apart.
pub fn verify_artifacts(
    manifest: &ReleaseManifest,
    fetched: &[FetchedArtifact],
) -> Result<Vec<PathBuf>, AdoptionRefusal> {
    let mut paths = Vec::with_capacity(manifest.artifacts.len());
    for declared in &manifest.artifacts {
        let Some(actual) = fetched.iter().find(|f| f.blob_cid == declared.blob_cid) else {
            return Err(refuse(
                RefusalReason::ArtifactUnavailable,
                format!(
                    "no source served bytes for '{}' ({}) — the bytes may simply not have \
                     replicated yet; this is not absence",
                    declared.filename, declared.blob_cid
                ),
            ));
        };
        if actual.bytes != declared.bytes {
            return Err(refuse(
                RefusalReason::ArtifactLengthMismatch,
                format!(
                    "'{}' ({}): manifest declares {} bytes, source served {} — a different \
                     length is a typed refusal, never a retry",
                    declared.filename, declared.blob_cid, declared.bytes, actual.bytes
                ),
            ));
        }
        if ByteCid::parse(&declared.blob_cid).ok() != Some(actual.served_cid) {
            return Err(refuse(
                RefusalReason::ArtifactDigestMismatch,
                format!(
                    "'{}': manifest declares {}, the served bytes hash to {}",
                    declared.filename, declared.blob_cid, actual.served_cid
                ),
            ));
        }
        paths.push(actual.path.clone());
    }
    Ok(paths)
}

// ---------------------------------------------------------------------------
// App bundle — the browser zips must boot (slice 2)
// ---------------------------------------------------------------------------

/// One app's BROWSER zip, as the caller read it out of the staged,
/// digest-checked bytes (`watch::app_bundle_entries`; this module does no I/O).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrowserZip {
    /// The `(name, bytes)` list
    /// [`crate::app_deliverability::judge_deliverability`] reads. Only the
    /// `index.html` entries need their bytes; every other entry may carry an
    /// empty body, because the judge reads names for everything else.
    Entries(Vec<(String, Vec<u8>)>),
    /// The bytes proved out against the manifest's digest and are not a
    /// readable zip. A fact about the release — `invalid-zip`, never "not
    /// judged".
    NotAZip,
}

/// Each app's browser zip, keyed by app slug.
pub type AppBundleEntries = BTreeMap<String, BrowserZip>;

/// **Slice 2.** Every browser zip an app-bundle release carries must boot.
///
/// The same verdict the serving path computes for a head it already holds
/// (`app_deliverability::judge_deliverability`, spec 2026-09-05 §2), moved to
/// VERIFY time: a release whose shell names an asset its zip does not hold is
/// refused on every peer before any row moves, instead of being served as a
/// blank page and judged broken afterwards.
///
/// - `Answer::Present` — judged per app; the first broken app refuses
///   `app_bundle_cannot_boot` (terminal) naming the slug and the reason.
/// - `Answer::Absent` / `Unreachable`, or an app whose entries are missing —
///   `app_bundle_not_judged` (transient). Unjudged is never a pass.
///
/// A no-op for every other artifact class.
pub fn verify_app_bundle_boots(
    manifest: &ReleaseManifest,
    entries: &Answer<AppBundleEntries>,
) -> Result<(), AdoptionRefusal> {
    use crate::app_deliverability::{judge_deliverability, BrokenReason, DeliverabilityVerdict};

    if manifest.artifact_class != ArtifactClass::AppBundle {
        return Ok(());
    }
    let Answer::Present(entries) = entries else {
        return Err(refuse(
            RefusalReason::AppBundleNotJudged,
            "the release's browser zips could not be read as entries on this peer — unjudged \
             is never a pass",
        ));
    };
    for (slug, binding) in &manifest.applies_to.apps {
        if !binding.kinds.contains(&AppArtifactKind::Browser) {
            continue;
        }
        let verdict = match entries.get(slug) {
            Some(BrowserZip::Entries(app_entries)) => judge_deliverability(app_entries),
            Some(BrowserZip::NotAZip) => DeliverabilityVerdict::Broken(BrokenReason::InvalidZip),
            None => {
                return Err(refuse(
                    RefusalReason::AppBundleNotJudged,
                    format!("the browser zip for '{slug}' was not read as entries on this peer"),
                ));
            }
        };
        let reason = || {
            verdict
                .reason_value()
                .unwrap_or_else(|| verdict.header_value().to_string())
        };
        match &verdict {
            DeliverabilityVerdict::Boots => {}
            DeliverabilityVerdict::NotJudged(_) => {
                return Err(refuse(
                    RefusalReason::AppBundleNotJudged,
                    format!(
                        "the browser zip for '{slug}' could not be judged ({})",
                        reason()
                    ),
                ));
            }
            DeliverabilityVerdict::Broken(_) => {
                return Err(refuse(
                    RefusalReason::AppBundleCannotBoot,
                    format!(
                        "the browser zip for '{slug}' cannot boot ({}) — its shell would be \
                         served as a blank page; no row moves on any peer",
                        reason()
                    ),
                ));
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// The composed floor
// ---------------------------------------------------------------------------

/// Everything a verify needs, assembled by the caller.
pub struct VerifyInput<'a> {
    /// The channel we resolved this manifest from.
    pub channel_id: &'a str,
    /// The winning version's action hash (base64).
    pub release_cid: &'a str,
    /// The `manifest` object out of the head's `metadata_json` envelope.
    pub body: &'a serde_json::Value,
    pub installed: &'a Answer<InstalledReality>,
    pub lineage: &'a Answer<LineageEvidence>,
    pub artifacts: &'a [FetchedArtifact],
    /// `None` when the attestation count could not be taken.
    pub attestations: Option<&'a QualifyingEvidence>,
    /// **Design 2026-09-01 (canary-first adoption).** The election tier
    /// behind the head this manifest rode in on. Gates WHETHER the threshold
    /// is enforced: `Earned` (and `None`, unchanged from before this design)
    /// enforce it exactly as `verify_threshold` always has; `Staging` does
    /// not — the threshold gates PROMOTION, never staging adoption, so a
    /// canary soaking a staging head must be able to verify it with zero
    /// qualifying attestations.
    pub tier: HeadTier,
    /// **The by-bytes evidence (2026-09-04).** What the STAGED artifact would
    /// install, per role — `Answer::Absent` for an artifact class that installs
    /// no coordinators, `Answer::Unreachable` when the bytes could not be read.
    /// Read only by [`already_runs_target`]; absence never takes the exit.
    pub target_coordinators: &'a Answer<TargetCoordinators>,
    /// **The artifact's own DNA line (2026-09-06).** Per-role DNA hash read out
    /// of the STAGED bytes, from the same unpack as `target_coordinators`.
    /// Read only by [`verify_artifact_dna_line`]; `Answer::Absent` for artifact
    /// classes that carry no bundle, and absence never refuses.
    pub bundle_dna_hashes: &'a Answer<BundleDnaHashes>,
    /// **Rung 6 (2026-09-04).** Caller-fetched evidence for the manifest's
    /// `adoptionDiscipline.path` commitment — this module does no I/O (module
    /// docs), so the fetch lives entirely on the caller's side. Read only by
    /// [`verify_path`], and only when `manifest.artifactClass` is
    /// `happ-lineage`; every other class ignores it. `Answer::Absent` for
    /// every existing caller today (the fetch site is a later task's), which
    /// is exactly what `verify_path` needs to be a no-op for the four
    /// existing artifact classes.
    pub path: Answer<PathEvidence>,
    /// **Slice 2.** Each app's BROWSER zip, unzipped from the staged bytes
    /// (`watch::app_bundle_entries`). Read only by [`verify_app_bundle_boots`],
    /// and only for `app-bundle`; `Answer::Absent` for every other class.
    pub app_bundle_entries: &'a Answer<AppBundleEntries>,
}

/// What the floor decided. Two ways to pass, and they are not the same fact.
#[derive(Debug, Clone, PartialEq)]
pub enum VerifyOutcome {
    /// The release passed the whole floor and is ready for a vehicle.
    Verified(Box<VerifiedRelease>),
    /// This peer ALREADY runs exactly what the release would install, for every
    /// role it touches ([`already_runs_target`]). Convergence, reached without
    /// spending a vehicle — and never a refusal, however the manifest was
    /// authored. The roles are carried for the report.
    AlreadyCurrent { roles: Vec<String> },
}

/// Run the whole floor. The ONLY constructor of a [`VerifiedRelease`].
///
/// Order matters for cost, not correctness: shape and channel identity are free
/// and reject the largest class of garbage before any installed-reality read.
///
/// **The one place order is load-bearing** is the tail. The by-bytes exit
/// ([`already_runs_target`]) sits AFTER [`verify_artifacts`] and BEFORE
/// [`verify_coordinator_lineage`]:
///
/// - after the artifacts, because the target hashes are read out of the staged
///   bytes, and trusting bytes whose length and digest have not been checked
///   would move the floor from "verify then apply" to "believe what is on disk";
/// - before the supersedes check, because a peer that already runs the target
///   is exactly the peer the supersedes check reports as running neither.
pub fn verify(input: VerifyInput<'_>) -> Result<VerifyOutcome, AdoptionRefusal> {
    let manifest = verify_shape(input.body)?;

    if manifest.channel_id != input.channel_id {
        return Err(refuse(
            RefusalReason::ChannelIdMismatch,
            format!(
                "manifest declares channel '{}' but was resolved from '{}' — a release found \
                 on the wrong channel is laundered, whatever else is true about it",
                manifest.channel_id, input.channel_id
            ),
        ));
    }

    verify_envelope(&manifest, input.installed)?;
    verify_lineage(&manifest, input.lineage)?;

    let app_bundle = manifest.artifact_class == ArtifactClass::AppBundle;

    // **Rung 6.** `verify_envelope` above already required `input.installed`
    // to be `Answer::Present` for every class that binds a conductor cell (any
    // other answer is a refusal it already returned), so this match is
    // exhaustive-but-unreachable on the other two arms for those classes. An
    // app bundle binds no cell — `verify_envelope` returned before reading
    // installed reality — and `verify_path` is a no-op for it anyway.
    match input.installed {
        Answer::Present(reality) => verify_path(&manifest, reality, &input.path)?,
        Answer::Absent | Answer::Unreachable if app_bundle => {}
        Answer::Absent | Answer::Unreachable => {
            unreachable!("verify_envelope already required Answer::Present or returned Err")
        }
    }

    // The threshold gates PROMOTION (an EARNED head), never staging adoption
    // — a STAGING head's evidence is read and reported elsewhere (the
    // sweep's `attestations` field on `/admin/adoption`), never enforced
    // here. `None` is UNCHANGED from before this design: it enforces exactly
    // as `Earned` does.
    if input.tier != HeadTier::Staging {
        verify_threshold(&manifest, input.attestations)?;
    }
    let artifact_paths = verify_artifacts(&manifest, input.artifacts)?;

    // **Slice 2.** An app bundle's floor ends here: the bytes proved out, and
    // every browser zip must boot. It binds no cell, so the DNA line, the
    // by-bytes exit and the coordinator lineage below have nothing to say
    // about it — the vehicle's idempotent receipt is its convergence exit.
    if app_bundle {
        verify_app_bundle_boots(&manifest, input.app_bundle_entries)?;
        return Ok(VerifyOutcome::Verified(Box::new(VerifiedRelease {
            channel_id: input.channel_id.to_string(),
            release_cid: input.release_cid.to_string(),
            manifest,
            artifact_paths,
        })));
    }

    // THE ARTIFACT'S OWN DNA LINE — after the digest check (so the bytes the
    // line was read out of are the bytes the manifest declares) and BEFORE the
    // by-bytes exit. Before, because a peer whose installed reality contradicts
    // the artifact for even one role must never record convergence on it: the
    // exit stops work, and stopping work on a poisoned artifact is how the
    // mixture becomes permanent.
    verify_artifact_dna_line(&manifest, input.installed, input.bundle_dna_hashes)?;

    // ALREADY CURRENT BY BYTES — decided from bytes that just proved out, and
    // decided BEFORE the supersedes check that would otherwise refuse exactly
    // the peers this exit is about.
    if already_runs_target(
        &manifest,
        input.installed,
        input.target_coordinators,
        input.bundle_dna_hashes,
    ) {
        return Ok(VerifyOutcome::AlreadyCurrent {
            roles: manifest.applies_to.roles.keys().cloned().collect(),
        });
    }

    verify_coordinator_lineage(&manifest, input.installed)?;

    Ok(VerifyOutcome::Verified(Box::new(VerifiedRelease {
        channel_id: input.channel_id.to_string(),
        release_cid: input.release_cid.to_string(),
        manifest,
        artifact_paths,
    })))
}

#[cfg(test)]
mod tests {
    use super::super::{AppliesTo, RoleBinding};
    use super::*;
    use crate::runtime_passport::{HappPassport, HappRolePassport};
    use crate::services::release_attestation::PathRef;
    use std::path::Path;

    const FIXTURE_DIR: &str = "../../genesis/a2o/scripts/__tests__/fixtures";
    const SCHEMA_PATH: &str = "../rakia/schemas/v1/release-manifest.schema.json";
    const APP_BUNDLE_FIXTURE: &str = "release-manifest-app-bundle.json";

    /// The schema the mirror is measured against: the pinned rakia checkout,
    /// or — with `ELOHIM_RAKIA_ROOT` set — another rakia tree, so a schema
    /// change on a rakia branch can be proven against this mirror BEFORE the
    /// pin moves (the attested pin gate forbids moving it to find out).
    fn schema_path() -> std::path::PathBuf {
        match std::env::var("ELOHIM_RAKIA_ROOT") {
            Ok(root) if !root.trim().is_empty() => {
                Path::new(&root).join("schemas/v1/release-manifest.schema.json")
            }
            _ => std::path::PathBuf::from(SCHEMA_PATH),
        }
    }

    fn fixture(name: &str) -> serde_json::Value {
        let path = Path::new(FIXTURE_DIR).join(name);
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("fixture {} unreadable: {e}", path.display()));
        serde_json::from_str(&text).expect("fixture is JSON")
    }

    fn all_fixtures() -> Vec<(&'static str, serde_json::Value)> {
        [
            "release-manifest-coordinator-bundle.json",
            "release-manifest-config-epr.json",
            "release-manifest-storage-binary.json",
            "release-manifest-happ-bundle.json",
            "release-manifest-envelope-broken.json",
            // **Task 17b.** The lineage shape, and the ONLY fixture carrying
            // `roleBinding.constitutionRoot` — without it the mirror-vs-schema
            // test would agree about a field neither side ever saw.
            "release-manifest-happ-lineage.json",
        ]
        .into_iter()
        .map(|n| (n, fixture(n)))
        .collect()
    }

    /// Unwrap the floor's PASS outcome. `AlreadyCurrent` is a pass too, but a
    /// different fact — a test that meant to exercise the vehicle path must
    /// fail loudly rather than silently measure the by-bytes exit.
    fn expect_verified(outcome: VerifyOutcome) -> VerifiedRelease {
        match outcome {
            VerifyOutcome::Verified(v) => *v,
            VerifyOutcome::AlreadyCurrent { roles } => {
                panic!("expected a verified release; the by-bytes exit fired for roles {roles:?}")
            }
        }
    }

    fn installed_from(role: &str, dna: &str, zome: &str, wasm: &str) -> Answer<InstalledReality> {
        InstalledReality::from_happ_passport(&HappPassport {
            app_id: "elohim".to_string(),
            roles: vec![HappRolePassport {
                role: role.to_string(),
                dna_hash: dna.to_string(),
                coordinator_wasm_hashes: [(zome.to_string(), wasm.to_string())]
                    .into_iter()
                    .collect(),
                error: None,
                lineage: None,
                constitution_root: None,
            }],
            error: None,
            lineage_apps: Vec::new(),
        })
    }

    /// **Task 14b.** A CROSSED role's installed reality is the AUTHORING
    /// cell's — hash, zomes and root together, from one cell.
    ///
    /// This is what makes `RootSource::Installed` live on a crossed role. The
    /// passport walks the BASE app, so before this the root of a v2 cell that
    /// `install_lineage` minted was invisible and the root check silently fell
    /// through to the roster's.
    #[test]
    fn a_crossed_role_reports_the_authoring_cells_identity() {
        use crate::runtime_passport::{BackwardCarry, RoleLineageView};

        let view = |closed: bool, authoring_dna: &str| RoleLineageView {
            reading_app_id: "elohim".to_string(),
            authoring_app_id: "elohim@SIDE".to_string(),
            reading_dna_hash: "uhC0k-v1".to_string(),
            authoring_dna_hash: authoring_dna.to_string(),
            authoring_constitution_root: Some("root-v2".to_string()),
            authoring_coordinator_wasm_hashes: [(
                "node_registry_coordinator".to_string(),
                "uhCok-v2".to_string(),
            )]
            .into_iter()
            .collect(),
            closed,
            backward_carry: BackwardCarry::Unavailable,
            sweep: Vec::new(),
        };
        let passport = |lineage: Option<RoleLineageView>| HappPassport {
            app_id: "elohim".to_string(),
            roles: vec![HappRolePassport {
                role: "node_registry".to_string(),
                dna_hash: "uhC0k-v1".to_string(),
                coordinator_wasm_hashes: [(
                    "node_registry_coordinator".to_string(),
                    "uhCok-v1".to_string(),
                )]
                .into_iter()
                .collect(),
                error: None,
                lineage,
                constitution_root: Some("root-v1".to_string()),
            }],
            error: None,
            lineage_apps: Vec::new(),
        };

        // An OPEN window, and a SUNSET one, both read the authoring cell.
        for closed in [false, true] {
            let Answer::Present(reality) =
                InstalledReality::from_happ_passport(&passport(Some(view(closed, "uhC0k-v2"))))
            else {
                panic!("a crossed role is still an installed reality");
            };
            let role = &reality.roles["node_registry"];
            assert_eq!(role.dna_hash, "uhC0k-v2", "closed={closed}");
            assert_eq!(
                role.constitution_root.as_deref(),
                Some("root-v2"),
                "the root install_lineage minted into v2 — this is what makes \
                 RootSource::Installed live on a crossed role"
            );
            assert_eq!(role.wasm_hashes(), ["uhCok-v2"].into_iter().collect());
        }

        // An UNCROSSED role is untouched — the base cell, exactly as before.
        let Answer::Present(reality) = InstalledReality::from_happ_passport(&passport(None)) else {
            panic!("an uncrossed role is an installed reality");
        };
        let role = &reality.roles["node_registry"];
        assert_eq!(role.dna_hash, "uhC0k-v1");
        assert_eq!(role.constitution_root.as_deref(), Some("root-v1"));
        assert_eq!(role.wasm_hashes(), ["uhCok-v1"].into_iter().collect());

        // An authoring lookup that FAILED demotes the role rather than
        // reporting v1's identity for a role that authors on v2.
        assert_eq!(
            InstalledReality::from_happ_passport(&passport(Some(view(false, "unknown")))),
            Answer::Unreachable,
            "the only role was demoted, so nothing about this peer's roles could be read"
        );
    }

    /// The vendored mirror accepts every manifest T2's packager actually
    /// produces. Reads the committed fixtures from disk, so the mirror is
    /// measured against an independent artifact rather than against itself.
    #[test]
    fn release_manifest_mirror_accepts_every_committed_fixture() {
        let app_bundle = (APP_BUNDLE_FIXTURE, fixture(APP_BUNDLE_FIXTURE));
        for (name, body) in all_fixtures().into_iter().chain([app_bundle]) {
            let manifest = verify_shape(&body)
                .unwrap_or_else(|e| panic!("fixture {name} refused by the shape floor: {e}"));
            assert_eq!(manifest.kind, RELEASE_MANIFEST_KIND, "{name}");
            assert!(!manifest.artifacts.is_empty(), "{name}");
        }
    }

    /// Every manifest signed before the graduation fields existed reads as it did, and is written
    /// back without them.
    #[test]
    fn a_manifest_signed_before_the_graduation_fields_reads_and_writes_without_them() {
        for (name, body) in all_fixtures() {
            let manifest = verify_shape(&body).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(manifest.declaration, None, "{name}");
            assert!(manifest.artifacts.iter().all(|a| a.derivation.is_none()));
            let written = serde_json::to_value(&manifest).expect("a manifest is JSON");
            assert!(written.get("declaration").is_none(), "{name}");
            assert!(written["artifacts"][0].get("derivation").is_none());
        }
    }

    /// The graduation fields are carried as they came, in the shape a graduation reads strictly.
    /// No shape of either one stops an adoption: a derivation without its input, one of another
    /// JSON type, and a declaration that is an object all adopt, and are written back unchanged.
    #[test]
    fn the_graduation_fields_are_carried_and_never_decide_adoption() {
        let method = elohim_epr::address::compute_bytes_cid(b"method").to_string();
        let input = elohim_epr::address::compute_bytes_cid(b"input").to_string();
        let whole =
            serde_json::json!({ "method": method, "input": { "form": "raw", "cid": input } });
        let strict: eprfs_core::DerivationKey =
            serde_json::from_value(whole.clone()).expect("one shape on both sides");
        assert_eq!(strict.method.to_string(), method);
        assert_eq!(strict.input.cid().to_string(), input);

        let named = serde_json::json!("uhCkkDeclaration");
        for (declaration, derivation) in [
            (named.clone(), whole.clone()),
            (named.clone(), serde_json::json!({ "method": method })),
            (
                named.clone(),
                serde_json::json!({ "method": method, "input": input }),
            ),
            (named, serde_json::json!("a derivation of a later form")),
            (serde_json::json!({ "action": "uhCkkDeclaration" }), whole),
        ] {
            let mut body = fixture("release-manifest-coordinator-bundle.json");
            body["declaration"] = declaration.clone();
            body["artifacts"][0]["derivation"] = derivation.clone();
            let manifest = verify_shape(&body)
                .unwrap_or_else(|e| panic!("{declaration} and {derivation} stopped it: {e}"));
            let written = serde_json::to_value(&manifest).expect("a manifest is JSON");
            assert_eq!(written["declaration"], declaration);
            assert_eq!(written["artifacts"][0]["derivation"], derivation);
        }
    }

    /// The mirror and T1's schema agree on the same fixtures. Two genuinely
    /// independent sources — the schema is loaded from disk and applied by a
    /// real JSON-Schema validator — so neither can be measuring the other.
    #[test]
    fn release_manifest_mirror_agrees_with_the_rakia_schema() {
        let schema_path = schema_path();
        let schema_text = std::fs::read_to_string(&schema_path)
            .unwrap_or_else(|e| panic!("T1 schema unreadable at {}: {e}", schema_path.display()));
        let schema: serde_json::Value =
            serde_json::from_str(&schema_text).expect("T1 schema is JSON");
        let validator = jsonschema::validator_for(&schema).expect("T1 schema compiles");

        for (name, body) in all_fixtures() {
            assert!(
                validator.is_valid(&body),
                "fixture {name} does not satisfy T1's schema"
            );
            let manifest = verify_shape(&body).unwrap_or_else(|e| {
                panic!(
                    "fixture {name} satisfies the schema but the Rust mirror refused it ({e}) — \
                     the mirror has drifted from \
                     `elohim/rakia/schemas/v1/release-manifest.schema.json`"
                )
            });

            // **Task 17b.** Agreement is not just "both sides accept the
            // bytes" — the field has to LAND. A `#[serde(default)]` Option
            // deserializes to `None` just as happily from a document that
            // omits it as from one that spells it wrong, so the lineage
            // fixture asserts the value actually arrived on the binding.
            if name == "release-manifest-happ-lineage.json" {
                let binding = &manifest.applies_to.roles["node_registry"];
                assert_eq!(
                    binding.constitution_root.as_deref(),
                    body["appliesTo"]["roles"]["node_registry"]["constitutionRoot"].as_str(),
                    "roleBinding.constitutionRoot must deserialize onto RoleBinding — a silent \
                     None here is exactly the drift this test exists to catch"
                );
                assert!(binding.constitution_root.is_some());
                assert!(binding.migrate_from.is_some());
                assert!(binding.lineage.as_ref().is_some_and(|l| !l.is_empty()));
            }
        }
    }

    /// The schema is OPEN by design: a peer one build behind must still read a
    /// release that ADDED a field within the lineage window. If this ever
    /// fails, someone has closed the mirror and broken the mixed-version floor.
    #[test]
    fn an_unknown_property_is_tolerated_because_the_wire_floor_is_additive() {
        let mut body = fixture("release-manifest-coordinator-bundle.json");
        body["someFieldFromANewerRelease"] = serde_json::json!({"nested": true});
        body["artifacts"][0]["futureHint"] = serde_json::json!("ok");
        assert!(
            verify_shape(&body).is_ok(),
            "the mirror must tolerate unknown properties (spec §8.2 additive floor)"
        );
    }

    /// A `sha256-<hex>` in a `cid` field is the legacy-address confusion the
    /// addressing canon exists to refuse. Serde would accept it happily.
    #[test]
    fn a_sha2_citation_cid_and_padding_are_not_byte_cids() {
        let cite = elohim_epr::address::compute_raw_sha2_cid(b"hello world").to_string();
        assert!(cite.starts_with("bafkrei"));
        assert!(!is_blob_cid(&cite));
        let byte = elohim_epr::address::compute_bytes_cid(b"hello world").to_string();
        assert!(is_blob_cid(&byte));
        assert!(!is_blob_cid(&format!("{byte}=")));
        assert!(!is_blob_cid(&byte.to_uppercase()));
    }

    #[test]
    fn a_legacy_sha256_address_is_not_a_blob_cid() {
        let mut body = fixture("release-manifest-coordinator-bundle.json");
        body["artifacts"][0]["blobCid"] = serde_json::json!(
            "sha256-fdecf95c65d9aa4d4f87da0813d7134ec4552388d6e621f7019563b64021ac90"
        );
        let refusal = verify_shape(&body).expect_err("a legacy address is not a CID");
        assert_eq!(refusal.reason_code(), RefusalReason::ManifestSchemaInvalid);
    }

    /// The additive `coordinatorZomes` map is DETAIL over the normative array.
    /// A map naming a hash the array omits is two declarations of one fact that
    /// disagree.
    #[test]
    fn coordinator_zomes_may_not_contradict_the_normative_array() {
        let mut body = fixture("release-manifest-coordinator-bundle.json");
        body["appliesTo"]["roles"]["lamad"]["coordinatorZomes"]["content_store"] =
            serde_json::json!("uhCokZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZ");
        let refusal = verify_shape(&body).expect_err("contradiction must refuse");
        assert_eq!(refusal.reason_code(), RefusalReason::ManifestSchemaInvalid);
    }

    /// **DoD arm 1 — envelope mismatch.** T2's deliberately-broken fixture
    /// binds a DNA hash no peer runs. This is the refusal that makes crossing
    /// the DNA line structurally impossible on this rung.
    #[test]
    fn the_envelope_broken_fixture_refuses_on_the_dna_line() {
        let body = fixture("release-manifest-envelope-broken.json");
        let manifest = verify_shape(&body).expect("the broken fixture is well-SHAPED");
        let installed = installed_from(
            "lamad",
            "uhC0kSCgQh19oJMsMmZpirEuCK2NvtW0ULJYQ_Rmpx6AzH8H2Saco",
            "content_store",
            "uhCokJ38rRzUyb_lejmSZVryqTqJ8xqccMhErjIMB22210eSKRcNd",
        );
        let refusal =
            verify_envelope(&manifest, &installed).expect_err("a foreign DNA must be refused");
        assert_eq!(refusal.reason_code(), RefusalReason::DnaLineageMismatch);
        assert!(
            !refusal.transient,
            "the DNA line is terminal, not transient"
        );
    }

    /// Packaging is not verification: the same bytes verify on the peer they
    /// were cut for. Without this the DNA-line test above would only prove that
    /// verify refuses everything.
    #[test]
    fn the_matching_peer_accepts_the_same_envelope() {
        let body = fixture("release-manifest-coordinator-bundle.json");
        let manifest = verify_shape(&body).unwrap();
        let binding = &manifest.applies_to.roles["lamad"];
        let installed = installed_from(
            "lamad",
            &binding.dna_hash,
            "content_store",
            &binding.coordinator_wasm_hashes[0],
        );
        verify_envelope(&manifest, &installed).expect("the peer this release was cut for");
    }

    // -------------------------------------------------------------------
    // Rung 6 — the happ-lineage positive branch and verify_path (Task 4)
    //
    // No `happ-lineage` fixture is committed on disk (Task 3 landed the
    // schema, not a packager fixture for it), so `manifest_for` is the one
    // builder in this module that returns a struct literal rather than a
    // disk fixture — it still starts from a REAL fixture (the coordinator-
    // bundle one) so every field this suite does not care about
    // (provenance, envelope, artifacts) stays schema-legal.
    // -------------------------------------------------------------------

    /// A DNA hash this peer runs before crossing. Distinct from [`V2_NR`].
    const INSTALLED_NR: &str = "uhC0kiK2ZWeqhFWCEPyYngFb51yBMWXaSCrUZoL8g5ubbbPIa84yR";
    /// The DNA hash a `happ-lineage` release crosses TO.
    const V2_NR: &str = "uhC0knBUbHoWC8FJowoRoWD8s7bA16J7PglOU3shVv5UTG79BG16Q";
    /// The one notarized commitment [`lineage_manifest`]'s path names.
    /// `uhCEk`, not `uhCkk`: a commitment's CID is its ENTRY hash, and this
    /// fixture spelled it with an ACTION-hash prefix. Harmless here (nothing
    /// in `verify_path` decodes it) but a fixture that does not look like the
    /// thing it stands for is how the next reader learns the wrong shape —
    /// `path_evidence`'s own fixture had to become a real entry hash for
    /// exactly this reason.
    const LINEAGE_PATH_CID: &str = "uhCEkLineagePathCommitment";
    /// The constitutional root both [`lineage_manifest`]'s installed role and
    /// [`path_evidence_ok`] agree on by default.
    const LINEAGE_ROOT: &str = "bafyLineageConstitutionRoot";

    /// A manifest of `class`, with one role (`node_registry`) bound to
    /// [`V2_NR`] and no `migrateFrom`/`lineage` declared yet — the caller
    /// mutates those for the case under test, exactly as
    /// `m.applies_to.roles.get_mut("node_registry")` does in the tests below.
    fn manifest_for(class: ArtifactClass) -> ReleaseManifest {
        let body = fixture("release-manifest-coordinator-bundle.json");
        let mut m = verify_shape(&body).unwrap();
        m.artifact_class = class;
        let mut roles = BTreeMap::new();
        roles.insert(
            "node_registry".to_string(),
            RoleBinding {
                dna_hash: V2_NR.to_string(),
                coordinator_wasm_hashes: vec![TARGET_WASM.to_string()],
                coordinator_zomes: None,
                migrate_from: None,
                lineage: None,
                constitution_root: None,
            },
        );
        m.applies_to = AppliesTo {
            roles,
            ..AppliesTo::default()
        };
        m
    }

    /// A `happ-lineage` manifest whose `node_registry` binding declares the
    /// crossing FROM [`INSTALLED_NR`] (both `migrateFrom` and `lineage`) TO
    /// [`V2_NR`], with `adoptionDiscipline.path` naming [`LINEAGE_PATH_CID`]
    /// — exactly the manifest [`path_evidence_ok`] is evidence FOR.
    fn lineage_manifest() -> ReleaseManifest {
        let mut m = manifest_for(ArtifactClass::HappLineage);
        {
            let binding = m.applies_to.roles.get_mut("node_registry").unwrap();
            binding.migrate_from = Some(INSTALLED_NR.to_string());
            binding.lineage = Some(vec![INSTALLED_NR.to_string()]);
        }
        m.adoption_discipline.path = Some(PathRef {
            commitment_cid: LINEAGE_PATH_CID.to_string(),
        });
        m
    }

    /// This peer's installed reality for one `role`, running DNA `dna` —
    /// built directly (not through [`installed_from`]'s `HappPassport`
    /// round-trip) because [`verify_path`]'s root check needs an installed
    /// role that DOES declare a `constitutionRoot`, which the runtime
    /// passport does not expose yet (see [`InstalledRole::constitution_root`]
    /// docs). Returns the unwrapped reality — [`verify_path`] takes
    /// `&InstalledReality`, never an `Answer`.
    fn installed_with(role: &str, dna: &str) -> InstalledReality {
        let mut roles = BTreeMap::new();
        roles.insert(
            role.to_string(),
            InstalledRole {
                role: role.to_string(),
                dna_hash: dna.to_string(),
                coordinator_zomes: [("node_registry_zome".to_string(), TARGET_WASM.to_string())]
                    .into_iter()
                    .collect(),
                constitution_root: Some(LINEAGE_ROOT.to_string()),
            },
        );
        InstalledReality {
            app_id: "elohim".to_string(),
            roles,
        }
    }

    /// Evidence that makes [`verify_path`] PASS for [`lineage_manifest`]
    /// against `installed_with("node_registry", INSTALLED_NR)` — the same
    /// commitment, active, unrevoked, quorum exactly met (1 of 1, so a single
    /// mutation to `signatures` alone can swing the quorum check), and the
    /// crossing/root the manifest and installed reality actually declare.
    fn path_evidence_ok() -> PathEvidence {
        PathEvidence {
            commitment_cid: LINEAGE_PATH_CID.to_string(),
            state: "active".to_string(),
            revoked_at: None,
            from_dna_hash: INSTALLED_NR.to_string(),
            to_dna_hash: V2_NR.to_string(),
            constitution_root: LINEAGE_ROOT.to_string(),
            signatures: 1,
            required_signatures: 1,
            roster_cid: LINEAGE_ROSTER_CID.to_string(),
            signers: vec![ROSTER_MEMBER.to_string()],
            roster: RosterEvidence::Read {
                members: vec![ROSTER_MEMBER.to_string()],
                constitution_root: Some(LINEAGE_ROOT.to_string()),
            },
        }
    }

    /// The roster as this peer read it, with `members` swapped. Keeps the
    /// roster's ROOT agreeing with the path's, so a members-only test cannot
    /// accidentally be measuring the root arm instead.
    fn roster_of(members: &[&str]) -> RosterEvidence {
        RosterEvidence::Read {
            members: members.iter().map(|m| m.to_string()).collect(),
            constitution_root: Some(LINEAGE_ROOT.to_string()),
        }
    }

    /// The roster the lineage path names, and the one key on it — a declared
    /// 1-of-1 progenitor roster, exactly the household-rehearsal shape epic
    /// §4.1 describes.
    const LINEAGE_ROSTER_CID: &str = "uhCEkLineageCouncilRoster";
    const ROSTER_MEMBER: &str = "uhCAkBootstrapStewardKey";
    /// A household peer's key — a real agent, a real signature, and on no
    /// roster. This is the agent the live Station 10 run notarized a path
    /// through, and every peer accepted it.
    const OFF_ROSTER_SIGNER: &str = "uhCAkJessicaHouseholdKey";

    /// **Task 16 deliverable.** A commitment signed by an agent who is not on
    /// the earned roster is `quorum_unmet` — even though the COUNT is
    /// satisfied, which is precisely what the mesh accepted before this check
    /// existed. The refusal names the signer and the roster, so an operator
    /// can go and look at both.
    #[test]
    fn verify_path_refuses_a_signer_who_is_not_on_the_roster() {
        let m = lineage_manifest();
        let inst = installed_with("node_registry", INSTALLED_NR);

        let mut ev = path_evidence_ok();
        ev.signers = vec![OFF_ROSTER_SIGNER.to_string()];
        // The count is MET — one signature, one required. Only the roster
        // makes this a refusal.
        assert_eq!(ev.signatures, 1);
        assert_eq!(ev.required_signatures, 1);

        let r = verify_path(&m, &inst, &Answer::Present(ev)).unwrap_err();
        assert_eq!(r.reason_code(), RefusalReason::QuorumUnmet);
        assert!(
            r.detail.contains(OFF_ROSTER_SIGNER) && r.detail.contains(LINEAGE_ROSTER_CID),
            "the refusal must name the stranger AND the roster they are absent from; got {:?}",
            r.detail
        );
    }

    /// An off-roster signature never COUNTS, which is the invariant the
    /// stranger-refusal above is one policy over. Here the quorum needs two
    /// and the body carries two — one member, one stranger — so a check that
    /// counted signatures rather than members would pass.
    #[test]
    fn only_roster_members_count_toward_the_quorum() {
        let m = lineage_manifest();
        let inst = installed_with("node_registry", INSTALLED_NR);

        let mut ev = path_evidence_ok();
        ev.required_signatures = 2;
        ev.signatures = 2;
        ev.signers = vec![ROSTER_MEMBER.to_string(), OFF_ROSTER_SIGNER.to_string()];
        let r = verify_path(&m, &inst, &Answer::Present(ev.clone())).unwrap_err();
        assert_eq!(
            r.reason_code(),
            RefusalReason::QuorumUnmet,
            "2 of 2 signatures, but only 1 of them from the roster"
        );

        // …and the same commitment with the SECOND signer on the roster
        // passes, so what is pinned is the membership rule and not a blanket
        // refusal of every two-signature path.
        ev.roster = roster_of(&[ROSTER_MEMBER, OFF_ROSTER_SIGNER]);
        verify_path(&m, &inst, &Answer::Present(ev)).expect("both signers on the roster");
    }

    /// **Hardening 1.** A roster minted under a DIFFERENT constitution — or
    /// under none at all — is not this constitution's electorate. Without
    /// this, a forger needed only to mint ANY roster naming themselves; with
    /// it the roster has to at least agree with the root the path claims.
    #[test]
    fn a_roster_under_another_root_is_not_this_constitutions_electorate() {
        let m = lineage_manifest();
        let inst = installed_with("node_registry", INSTALLED_NR);

        let mut ev = path_evidence_ok();
        ev.roster = RosterEvidence::Read {
            members: vec![ROSTER_MEMBER.to_string()],
            constitution_root: Some("bafyANOTHERConstitutionRoot".to_string()),
        };
        let r = verify_path(&m, &inst, &Answer::Present(ev.clone())).unwrap_err();
        assert_eq!(r.reason_code(), RefusalReason::RootMismatch);
        assert!(
            r.detail.contains("bafyANOTHERConstitutionRoot") && r.detail.contains(LINEAGE_ROOT),
            "the refusal must name BOTH roots; got {:?}",
            r.detail
        );

        // A roster declaring NO root is refused the same way — silence is not
        // agreement.
        ev.roster = RosterEvidence::Read {
            members: vec![ROSTER_MEMBER.to_string()],
            constitution_root: None,
        };
        assert_eq!(
            verify_path(&m, &inst, &Answer::Present(ev))
                .unwrap_err()
                .reason_code(),
            RefusalReason::RootMismatch
        );
    }

    /// **Hardening 2.** One key signing twice is ONE signer. `mishpat`'s own
    /// `validate_lineage_signatures` refuses a duplicate signer at commit
    /// time; a receiving peer must not read `["A", "A"]` as a two-of-two
    /// quorum merely because it did not write the commitment itself.
    #[test]
    fn a_key_signing_twice_is_one_signer() {
        let m = lineage_manifest();
        let inst = installed_with("node_registry", INSTALLED_NR);

        let mut ev = path_evidence_ok();
        ev.required_signatures = 2;
        ev.signatures = 2;
        ev.signers = vec![ROSTER_MEMBER.to_string(), ROSTER_MEMBER.to_string()];
        // Both signers ARE on the roster, so the stranger arm cannot be what
        // refuses this — only the dedupe can.
        let r = verify_path(&m, &inst, &Answer::Present(ev)).unwrap_err();
        assert_eq!(r.reason_code(), RefusalReason::QuorumUnmet);
        assert!(
            r.detail.contains("1 of 2 distinct"),
            "the refusal must report DISTINCT signers, not the headcount; got {:?}",
            r.detail
        );
    }

    /// **Hardening 3.** A body declaring `required_signatures: 0` must not be
    /// able to mint a path that needs no signature: `0 of 0` satisfies every
    /// comparison here. The floor is applied at parse time
    /// (`path_evidence::evidence_from`), and this pins that the floor is what
    /// `verify_path` then enforces.
    #[test]
    fn a_zero_quorum_body_still_needs_the_floor() {
        use super::super::path_evidence::evidence_from;
        let body = serde_json::json!({
            "roster_cid": "uhCEkZeroQuorumRoster",
            "signatures": [],
            "required_signatures": 0,
        });
        let ev = evidence_from(
            "uhCEkZeroQuorumPath",
            &body,
            "active".to_string(),
            None,
            RosterEvidence::Read {
                members: vec![],
                constitution_root: None,
            },
        );
        assert_eq!(ev.required_signatures, 1, "an explicit zero floors to one");
        assert!(ev.signatures < ev.required_signatures);

        // …and it refuses on the count arm rather than sailing through.
        let mut m = lineage_manifest();
        m.adoption_discipline.path = Some(crate::services::release_attestation::PathRef {
            commitment_cid: "uhCEkZeroQuorumPath".to_string(),
        });
        assert_eq!(
            verify_path(
                &m,
                &installed_with("node_registry", INSTALLED_NR),
                &Answer::Present(ev)
            )
            .unwrap_err()
            .reason_code(),
            RefusalReason::QuorumUnmet
        );
    }

    /// **Task 17b.** The root precedence, at the level it is decided.
    ///
    /// The INSTALLED root wins because it is a fact about THIS peer; the
    /// manifest's declaration is the fallback for every cell that predates the
    /// property; nobody declaring one is `Undeclared`, which is skipped and
    /// SAID, never silently passed.
    #[test]
    fn the_installed_root_wins_over_the_declared_one() {
        let mut inst = InstalledRole {
            role: "node_registry".to_string(),
            dna_hash: INSTALLED_NR.to_string(),
            coordinator_zomes: BTreeMap::new(),
            constitution_root: Some(LINEAGE_ROOT.to_string()),
        };
        let mut binding = lineage_manifest().applies_to.roles["node_registry"].clone();
        binding.constitution_root = Some("bafyTHE-RELEASES-OWN-CLAIM".to_string());

        assert_eq!(
            root_to_check_against(&inst, &binding),
            RootSource::Installed(LINEAGE_ROOT),
            "a release must never use its own declaration to escape the root this peer runs under"
        );

        // A cell installed before the property existed declares nothing — the
        // manifest's declaration is what keeps the crossing checked at all.
        inst.constitution_root = None;
        assert_eq!(
            root_to_check_against(&inst, &binding),
            RootSource::Declared("bafyTHE-RELEASES-OWN-CLAIM")
        );

        // Nobody declares one: skipped, and reported as `root: undeclared`.
        binding.constitution_root = None;
        assert_eq!(
            root_to_check_against(&inst, &binding),
            RootSource::Undeclared
        );

        // An EMPTY root on either side is undeclared, never a root nothing can
        // equal — which would refuse every crossing under it.
        inst.constitution_root = Some(String::new());
        binding.constitution_root = Some(String::new());
        assert_eq!(
            root_to_check_against(&inst, &binding),
            RootSource::Undeclared
        );
    }

    /// **Task 17b, through the floor.** The declared root fires `RootMismatch`
    /// on a peer whose installed cell declares nothing — which is every peer
    /// today, and the whole reason the fallback exists.
    #[test]
    fn a_declared_root_is_checked_when_the_installed_cell_declares_none() {
        let mut m = lineage_manifest();
        m.applies_to
            .roles
            .get_mut("node_registry")
            .unwrap()
            .constitution_root = Some("bafyDECLAREDConstitutionRoot".to_string());

        let mut inst = installed_with("node_registry", INSTALLED_NR);
        inst.roles
            .get_mut("node_registry")
            .unwrap()
            .constitution_root = None;

        // The path is notarized under LINEAGE_ROOT; the manifest declares a
        // different one. Nothing installed declares anything, so before the
        // fallback this crossing went unchecked.
        let r = verify_path(&m, &inst, &Answer::Present(path_evidence_ok())).unwrap_err();
        assert_eq!(r.reason_code(), RefusalReason::RootMismatch);
        assert!(
            r.detail.contains("bafyDECLAREDConstitutionRoot")
                && r.detail.contains("declared under"),
            "the refusal must name the declared root AND say it was declared, not installed; \
             got {:?}",
            r.detail
        );

        // Declaring the SAME root the path carries passes.
        m.applies_to
            .roles
            .get_mut("node_registry")
            .unwrap()
            .constitution_root = Some(LINEAGE_ROOT.to_string());
        verify_path(&m, &inst, &Answer::Present(path_evidence_ok()))
            .expect("a declared root that agrees with the path is a pass");

        // …and with NOBODY declaring a root, the check is skipped: the path's
        // root goes unverified, which is honest and reported, not a refusal.
        m.applies_to
            .roles
            .get_mut("node_registry")
            .unwrap()
            .constitution_root = None;
        verify_path(&m, &inst, &Answer::Present(path_evidence_ok()))
            .expect("root: undeclared skips the check rather than refusing");
    }

    /// **C4 on the roster.** A roster this peer's conductor answered "no such
    /// entry" for refuses `quorum_unmet` — a quorum we cannot check is not a
    /// quorum we may assume. (A roster we could not READ never reaches
    /// `verify_path` at all: that is `Answer::Unreachable` on the whole
    /// evidence, pinned in `path_evidence`.)
    #[test]
    fn a_roster_this_peer_cannot_find_refuses_rather_than_assuming_a_quorum() {
        let m = lineage_manifest();
        let inst = installed_with("node_registry", INSTALLED_NR);

        let mut ev = path_evidence_ok();
        ev.roster = RosterEvidence::NotFound;
        let r = verify_path(&m, &inst, &Answer::Present(ev.clone())).unwrap_err();
        assert_eq!(r.reason_code(), RefusalReason::QuorumUnmet);
        assert!(
            r.detail.contains(LINEAGE_ROSTER_CID) && r.detail.contains("not found"),
            "the refusal must name the roster that could not be found; got {:?}",
            r.detail
        );

        // …and the TERMINAL sibling reads differently on purpose. "Not found"
        // may still gossip here; "is not an address" never will, and an
        // operator's next move is a reissued commitment, not patience.
        ev.roster = RosterEvidence::Unaddressable;
        let r = verify_path(&m, &inst, &Answer::Present(ev)).unwrap_err();
        assert_eq!(r.reason_code(), RefusalReason::QuorumUnmet);
        assert!(
            r.detail.contains("is not an address"),
            "an unaddressable roster must not read as one that might still arrive; got {:?}",
            r.detail
        );
    }

    /// **Task 4 deliverable, positive half.** A `happ-lineage` release whose
    /// binding names the installed hash as both `migrateFrom` and a member of
    /// `lineage` is NOT a `dna_lineage_mismatch` — the declaration alone is
    /// enough for `verify_envelope` to let it through; the notarized evidence
    /// is [`verify_path`]'s job, checked separately.
    #[test]
    fn happ_lineage_positive_branch_accepts_migrate_from_equal_to_installed() {
        let mut m = manifest_for(ArtifactClass::HappLineage);
        {
            let binding = m.applies_to.roles.get_mut("node_registry").unwrap();
            binding.migrate_from = Some(INSTALLED_NR.to_string());
            binding.dna_hash = V2_NR.to_string();
            binding.lineage = Some(vec![INSTALLED_NR.to_string()]);
        }
        let installed = installed_with("node_registry", INSTALLED_NR);
        assert!(verify_envelope(&m, &Answer::Present(installed)).is_ok());
    }

    /// **Task 4 deliverable, negative half.** `migrateFrom` naming a hash
    /// this peer does NOT run is the ordinary DNA-line refusal — a
    /// `happ-lineage` release does not get a free pass, it gets a NARROWER
    /// one.
    #[test]
    fn happ_lineage_refuses_when_migrate_from_is_not_installed() {
        let mut m = manifest_for(ArtifactClass::HappLineage);
        m.applies_to
            .roles
            .get_mut("node_registry")
            .unwrap()
            .migrate_from =
            Some("uhC0kNotTheInstalledHashAtAll00000000000000000000000".to_string());
        let r = verify_envelope(
            &m,
            &Answer::Present(installed_with("node_registry", INSTALLED_NR)),
        )
        .unwrap_err();
        assert_eq!(r.reason_code(), RefusalReason::DnaLineageMismatch);
    }

    // `coordinator_bundle_still_refuses_dna_line`: the existing
    // `the_envelope_broken_fixture_refuses_on_the_dna_line` test above is
    // exactly this case (a `coordinator-bundle` release with a foreign DNA
    // hash, still refused) — `crossing_ok` is `false` by construction for
    // any class but `HappLineage`, so it needed no change and is left
    // unchanged per the brief.

    /// No evidence at all is `path_not_notarized`, never absence read as
    /// "refused" — C4: the commitment may simply not have replicated yet.
    #[test]
    fn verify_path_absent_is_path_not_notarized() {
        let m = lineage_manifest();
        let r = verify_path(
            &m,
            &installed_with("node_registry", INSTALLED_NR),
            &Answer::Absent,
        )
        .unwrap_err();
        assert_eq!(r.reason_code(), RefusalReason::PathNotNotarized);
    }

    /// One evidence value, mutated one field at a time: revoked (terminal),
    /// quorum unmet (substrate lag), root mismatch (a declaration only a new
    /// release cures). Each assertion checks the NAMED reason, not merely
    /// `is_err()` — a wrong reason here would still turn the test green.
    #[test]
    fn verify_path_revoked_quorum_root() {
        let m = lineage_manifest();
        let inst = installed_with("node_registry", INSTALLED_NR);

        let mut ev = path_evidence_ok();
        ev.revoked_at = Some("2026-09-04T00:00:00Z".to_string());
        assert_eq!(
            verify_path(&m, &inst, &Answer::Present(ev.clone()))
                .unwrap_err()
                .reason_code(),
            RefusalReason::PathRevoked
        );

        ev.revoked_at = None;
        ev.signatures = 0;
        assert_eq!(
            verify_path(&m, &inst, &Answer::Present(ev.clone()))
                .unwrap_err()
                .reason_code(),
            RefusalReason::QuorumUnmet
        );

        // The ROOT arm, measured on the INSTALLED comparison — which is what
        // this test used to claim and did not do. Mutating only
        // `ev.constitution_root` makes the ROSTER's root disagree first, and
        // the roster arm runs earlier, so the refusal came from the roster
        // while the assertion said `RootMismatch` either way. Moving the
        // roster's root along with the path's leaves the per-role installed
        // comparison as the only thing left to refuse.
        ev.signatures = 1;
        ev.constitution_root = "bafyOTHERConstitutionRoot".to_string();
        ev.roster = RosterEvidence::Read {
            members: vec![ROSTER_MEMBER.to_string()],
            constitution_root: Some("bafyOTHERConstitutionRoot".to_string()),
        };
        let r = verify_path(&m, &inst, &Answer::Present(ev)).unwrap_err();
        assert_eq!(r.reason_code(), RefusalReason::RootMismatch);
        assert!(
            r.detail.contains("running under installed") && r.detail.contains(LINEAGE_ROOT),
            "the refusal must come from the INSTALLED root comparison and say so — otherwise \
             this test is measuring the roster arm; got {:?}",
            r.detail
        );
    }

    /// **The roster-root arm, kept separate on purpose.** Same mutation, but
    /// with the roster left on the ORIGINAL root — so what refuses is the
    /// electorate disagreeing with the path, before the installed comparison
    /// is ever reached. Two arms, two tests: a single test mutating one field
    /// cannot tell you which one fired.
    #[test]
    fn the_roster_root_arm_refuses_before_the_installed_one() {
        let m = lineage_manifest();
        let inst = installed_with("node_registry", INSTALLED_NR);

        let mut ev = path_evidence_ok();
        ev.constitution_root = "bafyOTHERConstitutionRoot".to_string();
        // `path_evidence_ok`'s roster still declares LINEAGE_ROOT.
        let r = verify_path(&m, &inst, &Answer::Present(ev)).unwrap_err();
        assert_eq!(r.reason_code(), RefusalReason::RootMismatch);
        assert!(
            r.detail.contains(&format!("roster {LINEAGE_ROSTER_CID}")),
            "the roster arm must name the ROSTER, not the installed role; got {:?}",
            r.detail
        );
        assert!(
            !r.detail.contains("running under installed"),
            "the roster arm runs FIRST — reaching the installed comparison here would mean the \
             electorate check was skipped; got {:?}",
            r.detail
        );
    }

    /// **Item 4 — the floor at the USE site.** `evidence_from` floors what it
    /// parses, but a `PathEvidence` can also arrive DESERIALIZED (an older
    /// peer, a cached verdict) having never passed through that parser. This
    /// hand-builds exactly such a value: `required_signatures: 0` with zero
    /// signatures, which `0 of 0` would otherwise sail straight through.
    #[test]
    fn a_hand_built_zero_quorum_is_floored_at_the_use_site() {
        let m = lineage_manifest();
        let inst = installed_with("node_registry", INSTALLED_NR);

        let ev = PathEvidence {
            commitment_cid: LINEAGE_PATH_CID.to_string(),
            state: "active".to_string(),
            revoked_at: None,
            from_dna_hash: INSTALLED_NR.to_string(),
            to_dna_hash: V2_NR.to_string(),
            constitution_root: LINEAGE_ROOT.to_string(),
            signatures: 0,
            // NEVER floored by any parser — this value was deserialized, not
            // built by `evidence_from`.
            required_signatures: 0,
            roster_cid: LINEAGE_ROSTER_CID.to_string(),
            signers: vec![],
            roster: RosterEvidence::Read {
                members: vec![ROSTER_MEMBER.to_string()],
                constitution_root: Some(LINEAGE_ROOT.to_string()),
            },
        };
        let r = verify_path(&m, &inst, &Answer::Present(ev)).unwrap_err();
        assert_eq!(r.reason_code(), RefusalReason::QuorumUnmet);
        assert!(
            r.detail.contains("0 of 1 signatures"),
            "the use site must report the FLOOR, not the body's zero; got {:?}",
            r.detail
        );
    }

    /// The baseline evidence actually PASSES — without this, the four
    /// refusal tests above would only prove that `verify_path` refuses
    /// everything, the same packaging-is-not-verification gap
    /// `the_matching_peer_accepts_the_same_envelope` exists to close for the
    /// envelope check.
    #[test]
    fn verify_path_accepts_the_matching_evidence() {
        let m = lineage_manifest();
        let inst = installed_with("node_registry", INSTALLED_NR);
        verify_path(&m, &inst, &Answer::Present(path_evidence_ok()))
            .expect("evidence cut for exactly this crossing");
    }

    /// A `happ-lineage` manifest whose `adoptionDiscipline.path` is absent is
    /// not a legal manifest — refused at `verify_path` time (the vendored
    /// schema mirror is OPEN by design and does not itself pin this).
    #[test]
    fn happ_lineage_without_a_declared_path_is_schema_invalid() {
        let m = manifest_for(ArtifactClass::HappLineage);
        // `manifest_for` does not set `adoptionDiscipline.path` — confirm the
        // fixture matches the assumption this test is making.
        assert!(m.adoption_discipline.path.is_none());
        let r = verify_path(
            &m,
            &installed_with("node_registry", INSTALLED_NR),
            &Answer::Absent,
        )
        .unwrap_err();
        assert_eq!(r.reason_code(), RefusalReason::ManifestSchemaInvalid);
    }

    /// **The cross-field check `verify_shape` enforces (the brief's "enforce
    /// in Rust what the schema cannot").** A `happ-lineage` binding whose
    /// `migrateFrom` names a hash absent from its own `lineage` chain is
    /// refused at shape time, naming the role — never silently accepted only
    /// to fail `crossing_ok` later with no hint why.
    #[test]
    fn migrate_from_must_be_a_member_of_its_own_lineage() {
        let mut m = manifest_for(ArtifactClass::HappLineage);
        {
            let binding = m.applies_to.roles.get_mut("node_registry").unwrap();
            binding.migrate_from = Some(INSTALLED_NR.to_string());
            binding.lineage = Some(vec![V2_NR.to_string()]); // does NOT contain INSTALLED_NR
        }
        let body = serde_json::to_value(&m).expect("manifest re-serializes");
        let r = verify_shape(&body).unwrap_err();
        assert_eq!(r.reason_code(), RefusalReason::ManifestSchemaInvalid);
    }

    /// **C4 / DoD arm 4 — honest absence.** An unreadable passport is
    /// `installed_reality_unknown`, never `dna_lineage_mismatch`. Reading a
    /// failed conductor inventory as a mismatch is a claim we have no evidence
    /// for, in the direction that looks like diligence.
    #[test]
    fn an_unreadable_passport_is_unknown_reality_never_a_mismatch() {
        let body = fixture("release-manifest-coordinator-bundle.json");
        let manifest = verify_shape(&body).unwrap();

        let errored = InstalledReality::from_happ_passport(&HappPassport {
            app_id: "elohim".to_string(),
            roles: Vec::new(),
            error: Some("conductor admin connection unavailable".to_string()),
            lineage_apps: Vec::new(),
        });
        assert!(matches!(errored, Answer::Unreachable));
        let refusal = verify_envelope(&manifest, &errored).expect_err("unknown reality refuses");
        assert_eq!(
            refusal.reason_code(),
            RefusalReason::InstalledRealityUnknown
        );
        assert!(refusal.transient, "a conductor that comes back cures this");

        // A role whose get_dna_definition failed demotes THAT role, and when it
        // is the only one the whole answer is unreachable — never a silent
        // "this peer runs nothing".
        let role_errored = InstalledReality::from_happ_passport(&HappPassport {
            app_id: "elohim".to_string(),
            roles: vec![HappRolePassport {
                role: "lamad".to_string(),
                dna_hash: "uhC0kSCgQh19oJMsMmZpirEuCK2NvtW0ULJYQ_Rmpx6AzH8H2Saco".to_string(),
                coordinator_wasm_hashes: BTreeMap::new(),
                error: Some("get_dna_definition failed".to_string()),
                lineage: None,
                constitution_root: None,
            }],
            error: None,
            lineage_apps: Vec::new(),
        });
        assert!(matches!(role_errored, Answer::Unreachable));
    }

    /// A peer that does not run the role at all is its own refusal — distinct
    /// from running it on a different lineage.
    #[test]
    fn a_role_this_peer_does_not_run_is_not_a_lineage_mismatch() {
        let body = fixture("release-manifest-coordinator-bundle.json");
        let manifest = verify_shape(&body).unwrap();
        let installed = installed_from(
            "imagodei",
            "uhC0kSCgQh19oJMsMmZpirEuCK2NvtW0ULJYQ_Rmpx6AzH8H2Saco",
            "identity",
            "uhCokJ38rRzUyb_lejmSZVryqTqJ8xqccMhErjIMB22210eSKRcNd",
        );
        let refusal = verify_envelope(&manifest, &installed).expect_err("role absent");
        assert_eq!(refusal.reason_code(), RefusalReason::RoleNotInstalled);
    }

    /// The right DNA on the wrong coordinator generation. Kept distinct from
    /// the DNA line because the cures are different: this one a hot-swap can
    /// reach, the DNA line only a rung-6 migration can.
    ///
    /// Lives on [`verify_coordinator_lineage`] rather than [`verify_envelope`]
    /// since 2026-09-04: the supersedes leg runs after the artifact bytes are
    /// staged, so the by-bytes exit gets to answer first.
    #[test]
    fn a_superseded_coordinator_this_peer_does_not_run_refuses_separately() {
        let body = fixture("release-manifest-coordinator-bundle.json");
        let manifest = verify_shape(&body).unwrap();
        let binding = &manifest.applies_to.roles["lamad"];
        let installed = installed_from(
            "lamad",
            &binding.dna_hash,
            "content_store",
            "uhCokQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQ",
        );
        // The envelope proper no longer carries this leg — the DNA line and
        // the epoch/role checks pass, and only the supersedes check refuses.
        verify_envelope(&manifest, &installed)
            .expect("the envelope's own checks pass on this peer");
        let refusal =
            verify_coordinator_lineage(&manifest, &installed).expect_err("wrong generation");
        assert_eq!(
            refusal.reason_code(),
            RefusalReason::CoordinatorLineageMismatch
        );
    }

    // -----------------------------------------------------------------------
    // The ARTIFACT's own DNA line (2026-09-06) — the live james mixture
    // -----------------------------------------------------------------------

    /// Installed reality for several roles at once. `installed_from` covers the
    /// one-role case; the whole 2026-09-06 defect is about a peer whose roles
    /// disagree with each other, so it cannot be measured one role at a time.
    fn installed_roles(roles: &[(&str, &str, &str, &str)]) -> Answer<InstalledReality> {
        InstalledReality::from_happ_passport(&HappPassport {
            app_id: "elohim".to_string(),
            roles: roles
                .iter()
                .map(|(role, dna, zome, wasm)| HappRolePassport {
                    role: role.to_string(),
                    dna_hash: dna.to_string(),
                    coordinator_wasm_hashes: [(zome.to_string(), wasm.to_string())]
                        .into_iter()
                        .collect(),
                    error: None,
                    lineage: None,
                    constitution_root: None,
                })
                .collect(),
            error: None,
            lineage_apps: Vec::new(),
        })
    }

    fn bundle_dnas(entries: &[(&str, &str)]) -> Answer<BundleDnaHashes> {
        Answer::Present(
            entries
                .iter()
                .map(|(r, d)| (r.to_string(), d.to_string()))
                .collect(),
        )
    }

    const INSTALLED_IMAGODEI_DNA: &str = "uhC0kIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIII";
    const INSTALLED_MISHPAT_DNA: &str = "uhC0kMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMM";
    const WORKSPACE_IMAGODEI_DNA: &str = "uhC0kWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWW";
    const WORKSPACE_MISHPAT_DNA: &str = "uhC0kVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVV";
    const WORKSPACE_INFRA_DNA: &str = "uhC0kFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF";

    /// **THE MEASURED INCIDENT (alpha, 2026-09-06).** The manifest's `appliesTo`
    /// dnaHashes matched the fleet exactly — so the envelope passed — while the
    /// staged ARTIFACT carried a different integrity line for the roles
    /// `appliesTo` never named. Two independent claims; only one was checked.
    ///
    /// The refusal must name EVERY mismatching role with both hashes, must not
    /// name the role that agrees, and must not name a bundle role this peer
    /// does not run at all.
    #[test]
    fn the_artifacts_own_dna_line_is_checked_not_only_the_manifests() {
        let body = fixture("release-manifest-coordinator-bundle.json");
        let manifest = verify_shape(&body).unwrap();
        let lamad_dna = manifest.applies_to.roles["lamad"].dna_hash.clone();

        let installed = installed_roles(&[
            ("lamad", &lamad_dna, "content_store", TARGET_WASM),
            (
                "imagodei",
                INSTALLED_IMAGODEI_DNA,
                "identity",
                "uhCokIdentityBaseline",
            ),
            (
                "mishpat",
                INSTALLED_MISHPAT_DNA,
                "governance",
                "uhCokGovernanceBaseline",
            ),
        ]);

        // The envelope is HAPPY: `appliesTo` names only lamad, and lamad's
        // declared dnaHash is exactly what this peer runs. This is the check
        // that passed on james.
        verify_envelope(&manifest, &installed)
            .expect("the manifest's own DNA claim matches the fleet — as it did on alpha");

        // The bundle carries five roles. Four of them were built by a workspace
        // toolchain that moved integrity bytes.
        let bundle = bundle_dnas(&[
            ("lamad", &lamad_dna),
            ("imagodei", WORKSPACE_IMAGODEI_DNA),
            ("mishpat", WORKSPACE_MISHPAT_DNA),
            ("infrastructure", WORKSPACE_INFRA_DNA),
        ]);

        let refusal = verify_artifact_dna_line(&manifest, &installed, &bundle)
            .expect_err("the ARTIFACT contradicts installed reality");
        assert_eq!(refusal.reason_code(), RefusalReason::DnaLineageMismatch);
        assert!(
            !refusal.transient,
            "only a new release changes an artifact's integrity line"
        );

        let d = &refusal.detail;
        assert!(d.contains("imagodei"), "detail was: {d}");
        assert!(d.contains("mishpat"), "detail was: {d}");
        assert!(d.contains(INSTALLED_IMAGODEI_DNA), "detail was: {d}");
        assert!(d.contains(WORKSPACE_IMAGODEI_DNA), "detail was: {d}");
        assert!(d.contains(INSTALLED_MISHPAT_DNA), "detail was: {d}");
        assert!(d.contains(WORKSPACE_MISHPAT_DNA), "detail was: {d}");
        assert!(
            d.contains("2 role(s)"),
            "every mismatching role in ONE refusal, counted: {d}"
        );
        assert!(
            !d.contains("infrastructure"),
            "a bundle role this peer does not run cannot be corrupted by a hot-swap: {d}"
        );
        assert!(
            !d.contains("lamad"),
            "the role whose line agrees is not part of the refusal: {d}"
        );
    }

    /// The same artifact, honestly packaged: every bundle role's line equals
    /// this peer's. No refusal — the check must not become a tax on correct
    /// releases.
    #[test]
    fn an_artifact_whose_dna_line_agrees_passes() {
        let body = fixture("release-manifest-coordinator-bundle.json");
        let manifest = verify_shape(&body).unwrap();
        let lamad_dna = manifest.applies_to.roles["lamad"].dna_hash.clone();
        let installed = installed_roles(&[
            ("lamad", &lamad_dna, "content_store", TARGET_WASM),
            (
                "imagodei",
                INSTALLED_IMAGODEI_DNA,
                "identity",
                "uhCokIdentityBaseline",
            ),
        ]);
        let bundle = bundle_dnas(&[
            ("lamad", &lamad_dna),
            ("imagodei", INSTALLED_IMAGODEI_DNA),
            // A bundle role this peer does not run — skipped, not refused.
            ("infrastructure", WORKSPACE_INFRA_DNA),
        ]);
        verify_artifact_dna_line(&manifest, &installed, &bundle)
            .expect("every role in both sets agrees");
    }

    /// Honest absence never refuses, in either direction: a `config-epr`
    /// release carries no bundle, and an unreadable one is already covered by
    /// the per-role guard the vehicle runs. Refusing on absence would ground
    /// every non-bundle class.
    #[test]
    fn absent_bundle_evidence_never_refuses_the_dna_line() {
        let body = fixture("release-manifest-coordinator-bundle.json");
        let manifest = verify_shape(&body).unwrap();
        let installed = installed_roles(&[(
            "lamad",
            &manifest.applies_to.roles["lamad"].dna_hash.clone(),
            "content_store",
            TARGET_WASM,
        )]);
        verify_artifact_dna_line(&manifest, &installed, &Answer::Absent).expect("absent");
        verify_artifact_dna_line(&manifest, &installed, &Answer::Unreachable).expect("unreachable");
        // And an unreadable installed reality is `installed_reality_unknown`'s
        // business (verify_envelope), never this check's.
        verify_artifact_dna_line(
            &manifest,
            &Answer::Unreachable,
            &bundle_dnas(&[("lamad", WORKSPACE_INFRA_DNA)]),
        )
        .expect("unknown reality");
    }

    /// **Rung 6 exemption.** Crossing the DNA line is the whole point of a
    /// `happ-lineage` release; `verify_envelope`'s `crossing_ok` arm and
    /// `verify_path`'s notarized commitment govern it. This check must not
    /// re-refuse what that ceremony exists to permit.
    #[test]
    fn a_happ_lineage_release_is_exempt_from_the_artifact_dna_line() {
        let body = fixture("release-manifest-happ-lineage.json");
        let manifest = verify_shape(&body).unwrap();
        assert_eq!(manifest.artifact_class, ArtifactClass::HappLineage);
        let role = manifest
            .applies_to
            .roles
            .keys()
            .next()
            .expect("the lineage fixture binds a role")
            .clone();
        let installed =
            installed_roles(&[(&role, INSTALLED_IMAGODEI_DNA, "content_store", TARGET_WASM)]);
        // A different line — which is exactly what a crossing IS.
        let bundle = bundle_dnas(&[(&role, WORKSPACE_IMAGODEI_DNA)]);
        verify_artifact_dna_line(&manifest, &installed, &bundle)
            .expect("a lineage crossing is governed by verify_path, not by this check");
    }

    // -----------------------------------------------------------------------
    // Already current BY BYTES (2026-09-04) — the live james refusal
    // -----------------------------------------------------------------------

    /// Target evidence for one role, in the shape
    /// `happ_manager::bundle_coordinator_wasm_hashes` returns.
    fn target_of(role: &str, zome: &str, wasm: &str) -> Answer<TargetCoordinators> {
        Answer::Present(
            [(
                role.to_string(),
                [(zome.to_string(), wasm.to_string())]
                    .into_iter()
                    .collect::<BTreeMap<String, String>>(),
            )]
            .into_iter()
            .collect(),
        )
    }

    const TARGET_WASM: &str = "uhCokomHUyeMYCMYlWYPFzsepfRjgOi50RXulOl5MQ4STwULXJ7Wb";
    const THIRD_WASM: &str = "uhCokZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZ";

    /// **The measured case.** A channel re-authored over the SAME bytes mints a
    /// new release CID, so the CID-equality idempotence exit cannot see it —
    /// and the peer that already adopted those bytes no longer runs what the
    /// manifest says it supersedes. Refusing that peer forever is the bug;
    /// running the target bytes IS being current.
    #[test]
    fn a_peer_running_the_target_bytes_is_already_current() {
        let body = fixture("release-manifest-coordinator-bundle.json");
        let manifest = verify_shape(&body).unwrap();
        let binding = &manifest.applies_to.roles["lamad"];
        let installed = installed_from("lamad", &binding.dna_hash, "content_store", TARGET_WASM);
        let target = target_of("lamad", "content_store", TARGET_WASM);

        assert!(already_runs_target(
            &manifest,
            &installed,
            &target,
            &Answer::Absent
        ));
        // And the supersedes check ALONE would have refused exactly this peer.
        assert_eq!(
            verify_coordinator_lineage(&manifest, &installed)
                .expect_err("the supersedes check cannot see convergence")
                .reason_code(),
            RefusalReason::CoordinatorLineageMismatch
        );
    }

    /// The peer the release WAS cut for still proceeds: it runs the superseded
    /// bytes, not the target ones, so there is nothing already-current about
    /// it and the floor must hand it to a vehicle.
    #[test]
    fn a_peer_running_the_superseded_bytes_proceeds() {
        let body = fixture("release-manifest-coordinator-bundle.json");
        let manifest = verify_shape(&body).unwrap();
        let binding = &manifest.applies_to.roles["lamad"];
        let installed = installed_from(
            "lamad",
            &binding.dna_hash,
            "content_store",
            &binding.coordinator_wasm_hashes[0],
        );
        let target = target_of("lamad", "content_store", TARGET_WASM);

        assert!(!already_runs_target(
            &manifest,
            &installed,
            &target,
            &Answer::Absent
        ));
        verify_coordinator_lineage(&manifest, &installed)
            .expect("the peer this release was cut for");
    }

    /// Running NEITHER is still `coordinator_lineage_mismatch`. The exit must
    /// not become a way for any peer to claim convergence.
    #[test]
    fn a_peer_running_neither_is_still_a_coordinator_lineage_mismatch() {
        let body = fixture("release-manifest-coordinator-bundle.json");
        let manifest = verify_shape(&body).unwrap();
        let binding = &manifest.applies_to.roles["lamad"];
        let installed = installed_from("lamad", &binding.dna_hash, "content_store", THIRD_WASM);
        let target = target_of("lamad", "content_store", TARGET_WASM);

        assert!(!already_runs_target(
            &manifest,
            &installed,
            &target,
            &Answer::Absent
        ));
        assert_eq!(
            verify_coordinator_lineage(&manifest, &installed)
                .expect_err("runs neither")
                .reason_code(),
            RefusalReason::CoordinatorLineageMismatch
        );
    }

    /// Add a second bound role to the coordinator-bundle fixture's manifest,
    /// so the multi-role refusal shape can be measured. The fixture binds one
    /// role, which is exactly why a first-role-wins refusal went unnoticed.
    fn manifest_binding_two_roles(second: &str, dna: &str, superseded: &str) -> ReleaseManifest {
        let body = fixture("release-manifest-coordinator-bundle.json");
        let mut manifest = verify_shape(&body).unwrap();
        manifest.applies_to.roles.insert(
            second.to_string(),
            RoleBinding {
                dna_hash: dna.to_string(),
                coordinator_wasm_hashes: vec![superseded.to_string()],
                coordinator_zomes: None,
                migrate_from: None,
                lineage: None,
                constitution_root: None,
            },
        );
        manifest
    }

    /// **One refusal, whole truth.** Two roles diverge; the detail names BOTH.
    /// Returning on the first divergent role made the refusal a keyhole — on
    /// alpha the peer left running a five-role mixture reported one role name
    /// and the shape of the problem was invisible from the verdict.
    #[test]
    fn every_divergent_role_is_named_in_one_coordinator_lineage_refusal() {
        let manifest = manifest_binding_two_roles(
            "imagodei",
            INSTALLED_IMAGODEI_DNA,
            "uhCokImagodeiSuperseded",
        );
        let lamad_dna = manifest.applies_to.roles["lamad"].dna_hash.clone();
        // Neither role runs what the release supersedes.
        let installed = installed_roles(&[
            ("lamad", &lamad_dna, "content_store", THIRD_WASM),
            (
                "imagodei",
                INSTALLED_IMAGODEI_DNA,
                "identity",
                "uhCokSomethingElseEntirely",
            ),
        ]);

        let refusal = verify_coordinator_lineage(&manifest, &installed)
            .expect_err("both roles run neither the superseded nor the target bytes");
        assert_eq!(
            refusal.reason_code(),
            RefusalReason::CoordinatorLineageMismatch,
            "behaviour-identical: still ONE coordinator_lineage_mismatch"
        );
        let d = &refusal.detail;
        assert!(d.contains("lamad"), "detail was: {d}");
        assert!(d.contains("imagodei"), "detail was: {d}");
        assert!(d.contains("2 role(s)"), "detail was: {d}");
    }

    /// The MIXTURE, as verify sees it today: lamad already at the release
    /// target, imagodei still at the superseded generation. The by-bytes exit
    /// cannot fire (imagodei is not at target), and the supersedes check
    /// refuses naming ONLY lamad — because imagodei is a peer this release was
    /// legitimately cut for. That asymmetry is the trap `verify_artifact_dna_line`
    /// now prevents a peer from entering in the first place.
    #[test]
    fn a_mixed_peer_is_refused_naming_only_the_role_that_moved_ahead() {
        let superseded_imagodei = "uhCokImagodeiSuperseded";
        let manifest =
            manifest_binding_two_roles("imagodei", INSTALLED_IMAGODEI_DNA, superseded_imagodei);
        let lamad_dna = manifest.applies_to.roles["lamad"].dna_hash.clone();
        let installed = installed_roles(&[
            // Hot-swapped by the partial apply.
            ("lamad", &lamad_dna, "content_store", TARGET_WASM),
            // Left at baseline by the four lineage refusals.
            (
                "imagodei",
                INSTALLED_IMAGODEI_DNA,
                "identity",
                superseded_imagodei,
            ),
        ]);
        let target = target_of("lamad", "content_store", TARGET_WASM);

        assert!(
            !already_runs_target(&manifest, &installed, &target, &Answer::Absent),
            "a mixture can never take the convergence exit — imagodei is not at target"
        );
        let refusal = verify_coordinator_lineage(&manifest, &installed)
            .expect_err("lamad no longer runs what the release supersedes");
        assert_eq!(
            refusal.reason_code(),
            RefusalReason::CoordinatorLineageMismatch
        );
        let d = &refusal.detail;
        assert!(d.contains("lamad"), "detail was: {d}");
        assert!(
            d.contains("1 role(s)"),
            "imagodei still runs the superseded bytes, so it is not divergent: {d}"
        );
    }

    /// Absence of target evidence never takes an exit that stops work: an
    /// unreadable bundle, an artifact class that installs no coordinators, and
    /// an unreadable passport all fall through to the supersedes check.
    #[test]
    fn unknown_evidence_never_takes_the_by_bytes_exit() {
        let body = fixture("release-manifest-coordinator-bundle.json");
        let manifest = verify_shape(&body).unwrap();
        let binding = &manifest.applies_to.roles["lamad"];
        let installed = installed_from("lamad", &binding.dna_hash, "content_store", TARGET_WASM);
        let target = target_of("lamad", "content_store", TARGET_WASM);

        assert!(!already_runs_target(
            &manifest,
            &installed,
            &Answer::Absent,
            &Answer::Absent
        ));
        assert!(!already_runs_target(
            &manifest,
            &installed,
            &Answer::Unreachable,
            &Answer::Absent
        ));
        assert!(!already_runs_target(
            &manifest,
            &Answer::Unreachable,
            &target,
            &Answer::Absent
        ));
        // An empty per-role target map is not equality evidence either.
        let empty_role: Answer<TargetCoordinators> = Answer::Present(
            [("lamad".to_string(), BTreeMap::new())]
                .into_iter()
                .collect(),
        );
        assert!(!already_runs_target(
            &manifest,
            &installed,
            &empty_role,
            &Answer::Absent
        ));
    }

    /// EVERY touched role must match. A release that touches two roles and
    /// finds one of them drifted is not already current — applying it would
    /// still change something.
    #[test]
    fn every_touched_role_must_equal_the_target() {
        let body = fixture("release-manifest-coordinator-bundle.json");
        let mut manifest = verify_shape(&body).unwrap();
        let lamad = manifest.applies_to.roles["lamad"].clone();
        manifest
            .applies_to
            .roles
            .insert("imagodei".to_string(), lamad.clone());

        let installed = Answer::Present(InstalledReality {
            app_id: "elohim".to_string(),
            roles: [
                (
                    "lamad".to_string(),
                    InstalledRole {
                        role: "lamad".to_string(),
                        dna_hash: lamad.dna_hash.clone(),
                        coordinator_zomes: [("content_store".to_string(), TARGET_WASM.to_string())]
                            .into_iter()
                            .collect(),
                        constitution_root: None,
                    },
                ),
                (
                    "imagodei".to_string(),
                    InstalledRole {
                        role: "imagodei".to_string(),
                        dna_hash: lamad.dna_hash.clone(),
                        coordinator_zomes: [("identity".to_string(), THIRD_WASM.to_string())]
                            .into_iter()
                            .collect(),
                        constitution_root: None,
                    },
                ),
            ]
            .into_iter()
            .collect(),
        });

        let target: Answer<TargetCoordinators> = Answer::Present(
            [
                (
                    "lamad".to_string(),
                    [("content_store".to_string(), TARGET_WASM.to_string())]
                        .into_iter()
                        .collect::<BTreeMap<String, String>>(),
                ),
                (
                    "imagodei".to_string(),
                    [("identity".to_string(), TARGET_WASM.to_string())]
                        .into_iter()
                        .collect::<BTreeMap<String, String>>(),
                ),
            ]
            .into_iter()
            .collect(),
        );

        assert!(
            !already_runs_target(&manifest, &installed, &target, &Answer::Absent),
            "one drifted role means the release still has work to do"
        );
    }

    // -----------------------------------------------------------------------
    // ROLE SCOPE + INTEGRITY LINE (Opus review of 2529226) — two false-
    // positive paths through `already_runs_target` itself, closed here.
    // -----------------------------------------------------------------------

    /// **ROLE SCOPE.** `appliesTo` names only `lamad`; the bundle also carries
    /// `imagodei`, exactly as alpha 2026-09-06's four poisoned roles were
    /// carried by the bundle without being named in `appliesTo` at all. The
    /// named role matches the target byte-for-byte, but `imagodei`'s installed
    /// coordinators diverge from what the bundle would install — so the apply
    /// vehicle (`sync_coordinators_for_app_info`, which iterates every role
    /// the bundle carries) would still change something. Comparing only the
    /// named subset would have reported this peer current; it is not.
    #[test]
    fn a_bundle_role_beyond_applies_to_with_differing_coordinators_is_not_current() {
        let body = fixture("release-manifest-coordinator-bundle.json");
        let manifest = verify_shape(&body).unwrap();
        let binding = &manifest.applies_to.roles["lamad"];
        let installed = installed_roles(&[
            ("lamad", &binding.dna_hash, "content_store", TARGET_WASM),
            ("imagodei", INSTALLED_IMAGODEI_DNA, "identity", THIRD_WASM),
        ]);
        let target: Answer<TargetCoordinators> = Answer::Present(
            [
                (
                    "lamad".to_string(),
                    [("content_store".to_string(), TARGET_WASM.to_string())]
                        .into_iter()
                        .collect::<BTreeMap<String, String>>(),
                ),
                (
                    "imagodei".to_string(),
                    [("identity".to_string(), TARGET_WASM.to_string())]
                        .into_iter()
                        .collect::<BTreeMap<String, String>>(),
                ),
            ]
            .into_iter()
            .collect(),
        );

        assert!(
            !already_runs_target(&manifest, &installed, &target, &Answer::Absent),
            "appliesTo names only lamad, but the bundle also carries imagodei \
             — its coordinators diverge, so applying would still change \
             something"
        );
    }

    /// Same shape as above, but the un-named bundle role ALSO already matches
    /// — a true byte-for-byte no-op across the whole bundle, not just the
    /// named subset.
    #[test]
    fn a_bundle_role_beyond_applies_to_with_matching_coordinators_is_current() {
        let body = fixture("release-manifest-coordinator-bundle.json");
        let manifest = verify_shape(&body).unwrap();
        let binding = &manifest.applies_to.roles["lamad"];
        let installed = installed_roles(&[
            ("lamad", &binding.dna_hash, "content_store", TARGET_WASM),
            ("imagodei", INSTALLED_IMAGODEI_DNA, "identity", TARGET_WASM),
        ]);
        let target: Answer<TargetCoordinators> = Answer::Present(
            [
                (
                    "lamad".to_string(),
                    [("content_store".to_string(), TARGET_WASM.to_string())]
                        .into_iter()
                        .collect::<BTreeMap<String, String>>(),
                ),
                (
                    "imagodei".to_string(),
                    [("identity".to_string(), TARGET_WASM.to_string())]
                        .into_iter()
                        .collect::<BTreeMap<String, String>>(),
                ),
            ]
            .into_iter()
            .collect(),
        );

        assert!(
            already_runs_target(&manifest, &installed, &target, &Answer::Absent),
            "every role in (bundle ∩ installed) agrees — named or not, this \
             peer is byte-for-byte current"
        );
    }

    /// **THE INTEGRITY LINE.** Coordinators already match the target
    /// byte-for-byte, but the STAGED BUNDLE carries a different DNA line for
    /// that role — exactly the shape an integrity-only `happ-lineage`
    /// crossing takes when its coordinator wasm did not change.
    /// `verify_artifact_dna_line` exempts `happ-lineage` releases by design
    /// (crossing the DNA line is the entire point of that class), so this is
    /// the ONLY check standing between an uncrossed peer and a false "runs
    /// the target bytes" verdict.
    #[test]
    fn an_integrity_only_crossing_with_matching_coordinators_is_not_current() {
        let body = fixture("release-manifest-coordinator-bundle.json");
        let manifest = verify_shape(&body).unwrap();
        let binding = &manifest.applies_to.roles["lamad"];
        let installed = installed_from("lamad", &binding.dna_hash, "content_store", TARGET_WASM);
        let target = target_of("lamad", "content_store", TARGET_WASM);
        let bundle_dna = bundle_dnas(&[("lamad", WORKSPACE_IMAGODEI_DNA)]);

        assert!(
            !already_runs_target(&manifest, &installed, &target, &bundle_dna),
            "the installed DNA hash disagrees with the bundle's for 'lamad' \
             — a lineage crossing is never 'already running the bytes', \
             whatever the coordinator wasm says"
        );
    }

    #[test]
    fn a_release_speaking_no_epoch_this_build_speaks_is_refused() {
        let body = fixture("release-manifest-coordinator-bundle.json");
        let mut manifest = verify_shape(&body).unwrap();
        manifest.envelope.wire_epochs = vec![97, 98];
        let installed = installed_from(
            "lamad",
            &manifest.applies_to.roles["lamad"].dna_hash,
            "content_store",
            &manifest.applies_to.roles["lamad"].coordinator_wasm_hashes[0],
        );
        let refusal = verify_envelope(&manifest, &installed).expect_err("no common epoch");
        assert_eq!(refusal.reason_code(), RefusalReason::WireEpochUnsupported);
    }

    #[test]
    fn a_broken_additive_floor_is_refused_before_anything_else() {
        let body = fixture("release-manifest-coordinator-bundle.json");
        let mut manifest = verify_shape(&body).unwrap();
        manifest.envelope.additive_only = false;
        let refusal =
            verify_envelope(&manifest, &Answer::Unreachable).expect_err("floor break refuses");
        assert_eq!(refusal.reason_code(), RefusalReason::AdditiveFloorBroken);
        assert!(!refusal.transient);
    }

    /// **DoD arm 2 — lineage-hint mismatch.** The body field is a hint; the L2
    /// chain is the authority.
    #[test]
    fn a_lineage_hint_that_disagrees_with_the_l2_chain_is_refused() {
        let body = fixture("release-manifest-coordinator-bundle.json");
        let manifest = verify_shape(&body).unwrap();
        // The fixture declares a FIRST release (null parent). A chain that says
        // otherwise must refuse, not be overwritten by the body's claim.
        let chain = Answer::Present(LineageEvidence {
            supersedes: Some("uhCkkSomeEarlierRelease".to_string()),
        });
        let refusal = verify_lineage(&manifest, &chain).expect_err("hint must match the chain");
        assert_eq!(refusal.reason_code(), RefusalReason::LineageParentMismatch);
        assert!(!refusal.transient);

        // And the agreeing case passes, so the test is not just asserting that
        // lineage always refuses.
        verify_lineage(
            &manifest,
            &Answer::Present(LineageEvidence { supersedes: None }),
        )
        .expect("a first release with a null parent agrees with an empty chain");
    }

    /// The first-release defect, at the verify boundary: a fresh channel's
    /// first release declares a null parent, and the L2 chain evidence for a
    /// first release is ALSO `supersedes: None` — never the channel root's
    /// cid — so the two agree and the release is not refused.
    #[test]
    fn a_first_release_with_no_prior_release_evidence_passes() {
        let body = fixture("release-manifest-coordinator-bundle.json");
        let manifest = verify_shape(&body).unwrap();
        verify_lineage(
            &manifest,
            &Answer::Present(LineageEvidence { supersedes: None }),
        )
        .expect("a first release agrees with L2 evidence that names no prior release");
    }

    /// **C5.** An unreadable chain establishes nothing in either direction.
    #[test]
    fn an_unreadable_lineage_chain_is_unverifiable_never_a_pass() {
        let body = fixture("release-manifest-coordinator-bundle.json");
        let manifest = verify_shape(&body).unwrap();
        let refusal =
            verify_lineage(&manifest, &Answer::Unreachable).expect_err("unreadable refuses");
        assert_eq!(refusal.reason_code(), RefusalReason::LineageUnverifiable);
        assert!(refusal.transient);
    }

    /// **DoD arm 3 — threshold-unchecked.** An unreadable count is NOT a pass.
    #[test]
    fn an_unreadable_attestation_count_is_unchecked_never_a_pass() {
        let body = fixture("release-manifest-coordinator-bundle.json");
        let manifest = verify_shape(&body).unwrap();
        let refusal = verify_threshold(&manifest, None).expect_err("unchecked is not a pass");
        assert_eq!(refusal.reason_code(), RefusalReason::ThresholdUnchecked);
        assert!(refusal.transient, "a working reader cures this");
    }

    #[test]
    fn threshold_unmet_degraded_and_met_are_three_different_answers() {
        let body = fixture("release-manifest-coordinator-bundle.json");
        let manifest = verify_shape(&body).unwrap();

        let unmet = QualifyingEvidence {
            qualifying: 1,
            threshold: 2,
            total: 1,
            ..Default::default()
        };
        assert_eq!(
            verify_threshold(&manifest, Some(&unmet))
                .expect_err("1 < 2")
                .reason_code(),
            RefusalReason::ThresholdUnmet
        );

        let degraded = QualifyingEvidence {
            qualifying: 1,
            threshold: 2,
            total: 2,
            unresolved: 1,
            ..Default::default()
        };
        assert_eq!(
            verify_threshold(&manifest, Some(&degraded))
                .expect_err("short, and possibly incomplete")
                .reason_code(),
            RefusalReason::ThresholdEvidenceDegraded
        );

        let met = QualifyingEvidence {
            qualifying: 2,
            threshold: 2,
            total: 2,
            ..Default::default()
        };
        verify_threshold(&manifest, Some(&met)).expect("met is met");

        // An unproven link beside enough proven ones leaves the count met.
        let met_beside_an_unproven_link = QualifyingEvidence {
            total: 3,
            unresolved: 1,
            ..met
        };
        verify_threshold(&manifest, Some(&met_beside_an_unproven_link)).expect("met is still met");

        // An unresolved builder refuses the whole count (F6-k1, S9): never a
        // pass, even where the counted number would meet the threshold.
        let refused = QualifyingEvidence {
            qualifying: 2,
            threshold: 2,
            total: 2,
            refused: Some("builder-unresolved:no-agent-binding".to_string()),
            ..Default::default()
        };
        let refusal =
            verify_threshold(&manifest, Some(&refused)).expect_err("a refused count never passes");
        assert_eq!(refusal.reason_code(), RefusalReason::ThresholdUnmet);
    }

    #[test]
    fn artifact_length_and_digest_mismatches_are_different_stories() {
        let body = fixture("release-manifest-coordinator-bundle.json");
        let manifest = verify_shape(&body).unwrap();
        let declared = &manifest.artifacts[0];

        let missing = verify_artifacts(&manifest, &[]).expect_err("nothing served");
        assert_eq!(missing.reason_code(), RefusalReason::ArtifactUnavailable);
        assert!(missing.transient, "bytes may not have replicated yet");

        let wrong_len = verify_artifacts(
            &manifest,
            &[FetchedArtifact {
                blob_cid: declared.blob_cid.clone(),
                path: PathBuf::from("/tmp/a"),
                bytes: declared.bytes - 1,
                served_cid: ByteCid::parse(&declared.blob_cid).unwrap(),
            }],
        )
        .expect_err("short read");
        assert_eq!(
            wrong_len.reason_code(),
            RefusalReason::ArtifactLengthMismatch
        );

        let wrong_digest = verify_artifacts(
            &manifest,
            &[FetchedArtifact {
                blob_cid: declared.blob_cid.clone(),
                path: PathBuf::from("/tmp/a"),
                bytes: declared.bytes,
                served_cid: elohim_epr::address::compute_bytes_cid(b"substituted bytes"),
            }],
        )
        .expect_err("substituted bytes");
        assert_eq!(
            wrong_digest.reason_code(),
            RefusalReason::ArtifactDigestMismatch
        );

        let ok = verify_artifacts(
            &manifest,
            &[FetchedArtifact {
                blob_cid: declared.blob_cid.clone(),
                path: PathBuf::from("/tmp/a"),
                bytes: declared.bytes,
                served_cid: ByteCid::parse(&declared.blob_cid).unwrap(),
            }],
        )
        .expect("the served bytes hash to the declared byte CID");
        assert_eq!(ok, vec![PathBuf::from("/tmp/a")]);
    }

    /// A release resolved from the wrong channel is laundered.
    #[test]
    fn a_manifest_resolved_from_another_channel_is_refused() {
        let body = fixture("release-manifest-coordinator-bundle.json");
        let installed = Answer::Unreachable;
        let lineage = Answer::Present(LineageEvidence { supersedes: None });
        let refusal = verify(VerifyInput {
            channel_id: "runtime:coordinators:elohim:commons",
            release_cid: "uhCkkWhatever",
            body: &body,
            installed: &installed,
            lineage: &lineage,
            artifacts: &[],
            attestations: None,
            tier: HeadTier::Earned,
            target_coordinators: &Answer::Absent,
            bundle_dna_hashes: &Answer::Absent,
            app_bundle_entries: &Answer::Absent,
            path: Answer::Absent,
        })
        .expect_err("wrong channel");
        assert_eq!(refusal.reason_code(), RefusalReason::ChannelIdMismatch);
    }

    /// The whole floor, end to end, on a peer the release was cut for.
    #[test]
    fn the_composed_floor_mints_a_verified_release_only_when_every_arm_passes() {
        let body = fixture("release-manifest-coordinator-bundle.json");
        let manifest = verify_shape(&body).unwrap();
        let binding = &manifest.applies_to.roles["lamad"];
        let installed = installed_from(
            "lamad",
            &binding.dna_hash,
            "content_store",
            &binding.coordinator_wasm_hashes[0],
        );
        let lineage = Answer::Present(LineageEvidence { supersedes: None });
        let declared = &manifest.artifacts[0];
        let artifacts = vec![FetchedArtifact {
            blob_cid: declared.blob_cid.clone(),
            path: PathBuf::from("/var/lib/elohim/release-staging/x/content_store.wasm"),
            bytes: declared.bytes,
            served_cid: ByteCid::parse(&declared.blob_cid).unwrap(),
        }];
        let evidence = QualifyingEvidence {
            qualifying: 2,
            threshold: 2,
            total: 2,
            ..Default::default()
        };
        let verified = verify(VerifyInput {
            channel_id: &manifest.channel_id,
            release_cid: "uhCkkTheWinningVersion",
            body: &body,
            installed: &installed,
            lineage: &lineage,
            artifacts: &artifacts,
            attestations: Some(&evidence),
            tier: HeadTier::Earned,
            target_coordinators: &Answer::Absent,
            bundle_dna_hashes: &Answer::Absent,
            app_bundle_entries: &Answer::Absent,
            path: Answer::Absent,
        })
        .expect("every arm passes");
        let verified = expect_verified(verified);
        assert_eq!(verified.channel_id, manifest.channel_id);
        assert_eq!(verified.release_cid, "uhCkkTheWinningVersion");
        assert_eq!(verified.artifact_paths.len(), manifest.artifacts.len());
    }

    /// The whole floor, on the alpha 2026-09-06 evidence: an envelope that
    /// passes, artifacts whose digests prove out, and a bundle whose own
    /// integrity line contradicts installed reality for roles `appliesTo`
    /// never named. Before this check the floor VERIFIED that release and
    /// handed it to a vehicle that hot-swapped one of five roles.
    #[test]
    fn the_composed_floor_refuses_an_artifact_that_contradicts_installed_reality() {
        let body = fixture("release-manifest-coordinator-bundle.json");
        let manifest = verify_shape(&body).unwrap();
        let binding = &manifest.applies_to.roles["lamad"];
        let installed = installed_roles(&[
            (
                "lamad",
                &binding.dna_hash,
                "content_store",
                &binding.coordinator_wasm_hashes[0],
            ),
            (
                "imagodei",
                INSTALLED_IMAGODEI_DNA,
                "identity",
                "uhCokIdentityBaseline",
            ),
        ]);
        let lineage = Answer::Present(LineageEvidence { supersedes: None });
        let declared = &manifest.artifacts[0];
        let artifacts = vec![FetchedArtifact {
            blob_cid: declared.blob_cid.clone(),
            path: PathBuf::from("/var/lib/elohim/release-staging/x/content_store.wasm"),
            bytes: declared.bytes,
            served_cid: ByteCid::parse(&declared.blob_cid).unwrap(),
        }];
        let evidence = QualifyingEvidence {
            qualifying: 2,
            threshold: 2,
            total: 2,
            ..Default::default()
        };
        let poisoned = bundle_dnas(&[
            ("lamad", &binding.dna_hash),
            ("imagodei", WORKSPACE_IMAGODEI_DNA),
        ]);

        let refusal = verify(VerifyInput {
            channel_id: &manifest.channel_id,
            release_cid: "uhCkkTheWorkspaceCut",
            body: &body,
            installed: &installed,
            lineage: &lineage,
            artifacts: &artifacts,
            attestations: Some(&evidence),
            tier: HeadTier::Earned,
            target_coordinators: &Answer::Absent,
            bundle_dna_hashes: &poisoned,
            app_bundle_entries: &Answer::Absent,
            path: Answer::Absent,
        })
        .expect_err("the artifact contradicts installed reality for imagodei");
        assert_eq!(refusal.reason_code(), RefusalReason::DnaLineageMismatch);
        assert!(refusal.detail.contains("imagodei"));

        // The same release, honestly packaged, still verifies — the new arm
        // must not be a tax on the peers a release WAS cut for.
        let honest = bundle_dnas(&[
            ("lamad", &binding.dna_hash),
            ("imagodei", INSTALLED_IMAGODEI_DNA),
        ]);
        let verified = verify(VerifyInput {
            channel_id: &manifest.channel_id,
            release_cid: "uhCkkTheHonestCut",
            body: &body,
            installed: &installed,
            lineage: &lineage,
            artifacts: &artifacts,
            attestations: Some(&evidence),
            tier: HeadTier::Earned,
            target_coordinators: &Answer::Absent,
            bundle_dna_hashes: &honest,
            app_bundle_entries: &Answer::Absent,
            path: Answer::Absent,
        })
        .expect("an artifact whose line agrees passes the floor as before");
        assert_eq!(expect_verified(verified).release_cid, "uhCkkTheHonestCut");
    }

    /// **Design 2026-09-01 (canary-first adoption) — the defect this fixes.**
    /// An EARNED head still enforces the threshold through the full
    /// `verify()` composition (unchanged); a STAGING head with the exact
    /// same unmet evidence verifies anyway — the threshold gates PROMOTION,
    /// never staging adoption, so a canary in observe of its own soak must be
    /// able to verify a staging head with zero qualifying attestations.
    #[test]
    fn the_threshold_gates_earned_adoption_only_not_staging() {
        let body = fixture("release-manifest-coordinator-bundle.json");
        let manifest = verify_shape(&body).unwrap();
        let binding = &manifest.applies_to.roles["lamad"];
        let installed = installed_from(
            "lamad",
            &binding.dna_hash,
            "content_store",
            &binding.coordinator_wasm_hashes[0],
        );
        let lineage = Answer::Present(LineageEvidence { supersedes: None });
        let declared = &manifest.artifacts[0];
        let artifacts = vec![FetchedArtifact {
            blob_cid: declared.blob_cid.clone(),
            path: PathBuf::from("/var/lib/elohim/release-staging/x/content_store.wasm"),
            bytes: declared.bytes,
            served_cid: ByteCid::parse(&declared.blob_cid).unwrap(),
        }];
        let unmet = QualifyingEvidence {
            qualifying: 0,
            threshold: 1,
            total: 0,
            ..Default::default()
        };

        let earned_refused = verify(VerifyInput {
            channel_id: &manifest.channel_id,
            release_cid: "uhCkkEarnedButUnmet",
            body: &body,
            installed: &installed,
            lineage: &lineage,
            artifacts: &artifacts,
            attestations: Some(&unmet),
            tier: HeadTier::Earned,
            target_coordinators: &Answer::Absent,
            bundle_dna_hashes: &Answer::Absent,
            app_bundle_entries: &Answer::Absent,
            path: Answer::Absent,
        })
        .expect_err("an EARNED head with an unmet threshold is still refused");
        assert_eq!(earned_refused.reason_code(), RefusalReason::ThresholdUnmet);

        let staging_verified = verify(VerifyInput {
            channel_id: &manifest.channel_id,
            release_cid: "uhCkkStagingUnmet",
            body: &body,
            installed: &installed,
            lineage: &lineage,
            artifacts: &artifacts,
            attestations: Some(&unmet),
            tier: HeadTier::Staging,
            target_coordinators: &Answer::Absent,
            bundle_dna_hashes: &Answer::Absent,
            app_bundle_entries: &Answer::Absent,
            path: Answer::Absent,
        })
        .expect("the SAME unmet evidence never refuses a STAGING head");
        assert_eq!(
            expect_verified(staging_verified).release_cid,
            "uhCkkStagingUnmet"
        );

        // And with no evidence at all (`threshold_unchecked` on a real read
        // failure): still refused on Earned, still verified on Staging.
        let earned_unchecked = verify(VerifyInput {
            channel_id: &manifest.channel_id,
            release_cid: "uhCkkEarnedUnchecked",
            body: &body,
            installed: &installed,
            lineage: &lineage,
            artifacts: &artifacts,
            attestations: None,
            tier: HeadTier::Earned,
            target_coordinators: &Answer::Absent,
            bundle_dna_hashes: &Answer::Absent,
            app_bundle_entries: &Answer::Absent,
            path: Answer::Absent,
        })
        .expect_err("unchecked is not a pass on an EARNED head");
        assert_eq!(
            earned_unchecked.reason_code(),
            RefusalReason::ThresholdUnchecked
        );

        verify(VerifyInput {
            channel_id: &manifest.channel_id,
            release_cid: "uhCkkStagingUnchecked",
            body: &body,
            installed: &installed,
            lineage: &lineage,
            artifacts: &artifacts,
            attestations: None,
            tier: HeadTier::Staging,
            target_coordinators: &Answer::Absent,
            bundle_dna_hashes: &Answer::Absent,
            app_bundle_entries: &Answer::Absent,
            path: Answer::Absent,
        })
        .expect("an unread threshold never gates a STAGING head either");
    }

    // ── slice 2: the app bundle as elected content ──────────────────────────

    fn app_bundle_manifest() -> (serde_json::Value, ReleaseManifest) {
        let body = fixture(APP_BUNDLE_FIXTURE);
        let manifest = verify_shape(&body).expect("the app-bundle fixture is a legal manifest");
        (body, manifest)
    }

    /// A browser zip's entries as `judge_deliverability` reads them: a shell
    /// naming `main-OK.js`, and the bundle holding (or not holding) it.
    fn browser_entries(holds_main: bool) -> Vec<(String, Vec<u8>)> {
        let mut entries = vec![(
            "index.html".to_string(),
            br#"<html><body><script src="main-OK.js" type="module"></script></body></html>"#
                .to_vec(),
        )];
        if holds_main {
            entries.push(("main-OK.js".to_string(), b"console.log(1)".to_vec()));
        }
        entries
    }

    fn entries_for(manifest: &ReleaseManifest, holds_main: bool) -> Answer<AppBundleEntries> {
        Answer::Present(
            manifest
                .applies_to
                .apps
                .keys()
                .map(|slug| {
                    (
                        slug.clone(),
                        BrowserZip::Entries(browser_entries(holds_main)),
                    )
                })
                .collect(),
        )
    }

    /// The fixture's mirror and the schema agree ONCE the pin carries the
    /// class. Until then the pinned schema must REFUSE it — which is exactly
    /// what an old controller does (`manifest_schema_invalid`), and why the
    /// fleet follows an app-bundle channel only after the binary carrying the
    /// class is deployed. Either way the test measures the schema on disk;
    /// it never skips.
    #[test]
    fn the_app_bundle_fixture_agrees_with_the_schema_once_the_pin_carries_the_class() {
        let schema_path = schema_path();
        let schema: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&schema_path).unwrap()).unwrap();
        let validator = jsonschema::validator_for(&schema).expect("schema compiles");
        let knows_class = schema["properties"]["artifactClass"]["enum"]
            .as_array()
            .is_some_and(|e| e.iter().any(|v| v == "app-bundle"));
        let (body, _) = app_bundle_manifest();
        if knows_class {
            assert!(
                validator.is_valid(&body),
                "the schema at {} declares app-bundle but refuses the fixture",
                schema_path.display()
            );
        } else {
            assert!(
                !validator.is_valid(&body),
                "the schema at {} predates app-bundle yet accepts it",
                schema_path.display()
            );
            eprintln!(
                "NOTE: {} predates the app-bundle class — the rakia pin bump \
                 (feat/app-bundle-class) is what makes this fixture schema-valid; \
                 run with ELOHIM_RAKIA_ROOT=<that tree> to measure it",
                schema_path.display()
            );
        }
    }

    #[test]
    fn an_app_bundle_binds_apps_not_roles() {
        let (_, manifest) = app_bundle_manifest();
        assert_eq!(manifest.artifact_class, ArtifactClass::AppBundle);
        assert!(manifest.applies_to.roles.is_empty());
        assert_eq!(
            manifest.applies_to.apps.keys().collect::<Vec<_>>(),
            ["elohim-host-landing", "lamad-spa"]
        );
        assert!(manifest
            .artifacts
            .iter()
            .all(|a| a.app.is_some() && a.kind.is_some()));
    }

    /// The shape floor's app-bundle half: one artifact per declared (app,
    /// kind), each naming a declared pair, and an `apps` map to declare them.
    #[test]
    fn the_app_bundle_shape_refuses_every_ambiguous_pairing() {
        let (body, _) = app_bundle_manifest();
        let refuses = |mutate: &dyn Fn(&mut serde_json::Value), why: &str| {
            let mut b = body.clone();
            mutate(&mut b);
            let err = verify_shape(&b).expect_err(why);
            assert_eq!(
                err.reason_code(),
                RefusalReason::ManifestSchemaInvalid,
                "{why}"
            );
        };
        refuses(
            &|b| b["appliesTo"] = serde_json::json!({}),
            "no apps at all",
        );
        refuses(
            &|b| {
                b["artifacts"][0].as_object_mut().unwrap().remove("kind");
            },
            "an artifact without its kind",
        );
        refuses(
            &|b| b["artifacts"][0]["app"] = serde_json::json!("not-declared"),
            "an artifact naming an undeclared app",
        );
        refuses(
            &|b| b["artifacts"][1]["kind"] = serde_json::json!("browser"),
            "two browser zips for one slug",
        );
        refuses(
            &|b| {
                b["artifacts"].as_array_mut().unwrap().remove(3);
            },
            "a declared kind with no artifact",
        );
        refuses(
            &|b| b["appliesTo"]["apps"]["lamad-spa"]["mount"] = serde_json::json!("lamad"),
            "a mount that is not a path",
        );
        refuses(
            &|b| b["artifacts"][1]["filename"] = b["artifacts"][0]["filename"].clone(),
            "two artifacts staged under one filename",
        );
        // A coordinator-bundle still needs roles — the per-class rule cuts
        // both ways.
        let mut coord = fixture("release-manifest-coordinator-bundle.json");
        coord["appliesTo"] = serde_json::json!({ "apps": body["appliesTo"]["apps"].clone() });
        assert_eq!(
            verify_shape(&coord).unwrap_err().reason_code(),
            RefusalReason::ManifestSchemaInvalid
        );
    }

    /// An app bundle binds no conductor cell, so an unreadable installed
    /// reality is not a refusal for it — while the additive floor and the
    /// wire epochs still bind it like every other class.
    #[test]
    fn the_app_bundle_envelope_skips_installed_reality_only() {
        let (_, mut manifest) = app_bundle_manifest();
        verify_envelope(&manifest, &Answer::Unreachable)
            .expect("no installed-reality leg for an app bundle");
        manifest.envelope.additive_only = false;
        assert_eq!(
            verify_envelope(&manifest, &Answer::Unreachable)
                .unwrap_err()
                .reason_code(),
            RefusalReason::AdditiveFloorBroken
        );
    }

    #[test]
    fn a_bootable_bundle_passes_and_a_broken_one_is_terminal() {
        let (_, manifest) = app_bundle_manifest();
        verify_app_bundle_boots(&manifest, &entries_for(&manifest, true)).expect("boots");

        let broken = verify_app_bundle_boots(&manifest, &entries_for(&manifest, false))
            .expect_err("a shell naming a missing main-*.js cannot boot");
        assert_eq!(broken.reason_code(), RefusalReason::AppBundleCannotBoot);
        assert!(!broken.transient);
        assert!(
            broken.detail.contains("missing-asset:main-OK.js"),
            "{}",
            broken.detail
        );

        // Digest-verified bytes that are not a zip are a fact about the
        // release too.
        let not_a_zip = Answer::Present(
            manifest
                .applies_to
                .apps
                .keys()
                .map(|slug| (slug.clone(), BrowserZip::NotAZip))
                .collect(),
        );
        let r = verify_app_bundle_boots(&manifest, &not_a_zip).unwrap_err();
        assert_eq!(r.reason_code(), RefusalReason::AppBundleCannotBoot);
        assert!(r.detail.contains("invalid-zip"), "{}", r.detail);
    }

    #[test]
    fn an_unjudged_bundle_is_never_a_pass() {
        let (_, manifest) = app_bundle_manifest();
        for entries in [Answer::Absent, Answer::Unreachable] {
            let r = verify_app_bundle_boots(&manifest, &entries).unwrap_err();
            assert_eq!(r.reason_code(), RefusalReason::AppBundleNotJudged);
            assert!(r.transient);
        }
        // One app judged, the other missing: still not a pass.
        let mut partial = AppBundleEntries::new();
        partial.insert(
            "lamad-spa".to_string(),
            BrowserZip::Entries(browser_entries(true)),
        );
        let r = verify_app_bundle_boots(&manifest, &Answer::Present(partial)).unwrap_err();
        assert_eq!(r.reason_code(), RefusalReason::AppBundleNotJudged);
        assert!(r.detail.contains("elohim-host-landing"));

        // And every other class ignores the arm entirely.
        let coord = verify_shape(&fixture("release-manifest-coordinator-bundle.json")).unwrap();
        verify_app_bundle_boots(&coord, &Answer::Absent).expect("not an app bundle");
    }

    fn fetched_for(manifest: &ReleaseManifest) -> Vec<FetchedArtifact> {
        manifest
            .artifacts
            .iter()
            .map(|a| FetchedArtifact {
                blob_cid: a.blob_cid.clone(),
                path: PathBuf::from(format!("/var/lib/elohim/release-staging/x/{}", a.filename)),
                bytes: a.bytes,
                served_cid: ByteCid::parse(&a.blob_cid).unwrap(),
            })
            .collect()
    }

    /// The composed floor, end to end, for an app bundle on a peer whose
    /// conductor inventory could not be read: the bytes prove out, the shells
    /// boot, and a verified release is minted — one path per artifact, in
    /// manifest order. A shell that cannot boot refuses before any vehicle.
    #[test]
    fn the_composed_floor_verifies_an_app_bundle_on_its_bytes_alone() {
        let (body, manifest) = app_bundle_manifest();
        let lineage = Answer::Present(LineageEvidence { supersedes: None });
        let fetched = fetched_for(&manifest);
        let run = |entries: &Answer<AppBundleEntries>| {
            verify(VerifyInput {
                channel_id: &manifest.channel_id,
                release_cid: "uhCkkAppRelease",
                body: &body,
                installed: &Answer::Unreachable,
                lineage: &lineage,
                artifacts: &fetched,
                attestations: None,
                tier: HeadTier::Staging,
                target_coordinators: &Answer::Absent,
                bundle_dna_hashes: &Answer::Absent,
                app_bundle_entries: entries,
                path: Answer::Absent,
            })
        };
        let verified = expect_verified(run(&entries_for(&manifest, true)).expect("boots"));
        assert_eq!(verified.artifact_paths.len(), 4);
        assert_eq!(
            verified.manifest.artifact_class,
            ArtifactClass::AppBundle,
            "the class survives into the vehicle's currency"
        );
        assert_eq!(
            run(&entries_for(&manifest, false))
                .unwrap_err()
                .reason_code(),
            RefusalReason::AppBundleCannotBoot
        );
    }
}
