//! Private manifest chain and its projections. This is the only runtime-config writer.
//! Immutable versions precede atomic head replacement; boot can replay a committed head.
use crate::bin_store::{files, Refusal, Registry, Result};
use ark_core::{
    declaration::{self, ManifestAct},
    ChildSpec, RuntimeManifest,
};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

/// The offline workspace default is carried with the executable.
pub const WORKSPACE_BASE: &str = include_str!(
    "../../../../genesis/orchestrator/manifests/runtime/workspace-device.manifest.json"
);

fn invalid(error: impl std::fmt::Display) -> Refusal {
    Refusal::new("manifest-invalid", error.to_string())
}
fn unknown_measure(manifest: &RuntimeManifest) -> bool {
    manifest
        .envelope
        .as_ref()
        .is_some_and(|e| e.measure == ark_core::manifest::Measure::Unknown)
}
/// Parse the committed base, without creating device state.
pub fn workspace_base() -> Result<RuntimeManifest> {
    RuntimeManifest::from_json(WORKSPACE_BASE).map_err(invalid)
}

/// Destinations explicitly owned by this device, never inferred from another checkout.
#[derive(Debug, Clone)]
pub struct Projections {
    /// Watched node-config file; None for a device without a storage node.
    pub runtime_config: Option<PathBuf>,
    /// Registry beside the launchers; None for a fleet node without CLI tools.
    pub bin_tools: Option<PathBuf>,
}
// Both values are chain state: committing an act also acknowledges its deployment base.
#[derive(serde::Serialize, serde::Deserialize)]
struct Head {
    cid: String,
    base: String,
}
/// What a follow does to the pin already declared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PinEdit {
    /// Leave it as declared.
    Keep,
    /// Require this release.
    Set(String),
    /// Remove it. Refused on a channel this device does not follow.
    Clear,
}
/// One steward device's declaration store.
#[derive(Debug, Clone)]
pub struct ManifestStore {
    root: PathBuf,
    base: RuntimeManifest,
    explicit_base: bool,
    replace_processes: bool,
    projections: Projections,
}
impl ManifestStore {
    /// Bind a private directory, a committed base and explicit projection paths.
    pub fn new(
        root: impl Into<PathBuf>,
        base: RuntimeManifest,
        projections: Projections,
    ) -> Result<Self> {
        base.validate().map_err(invalid)?;
        validate_secrets(&base)?;
        Ok(Self {
            root: root.into(),
            base,
            explicit_base: true,
            replace_processes: false,
            projections,
        })
    }
    /// Adopt an explicit base's process list exactly, dropping the processes this device
    /// declared itself. Without it, adoption carries them forward (see `carry_processes`).
    pub fn replace_processes(mut self, replace: bool) -> Self {
        self.replace_processes = replace;
        self
    }
    /// Construct a workspace declaration store without network or live-store access.
    pub fn workspace(root: impl Into<PathBuf>, projections: Projections) -> Result<Self> {
        Self::new(root, workspace_base()?, projections)
    }
    /// Bind an explicit upgrade, or recover the chain's own verified base. A saved
    /// projection supplies a default only before the chain has a head.
    pub fn from_source(
        root: impl Into<PathBuf>,
        source: Option<&Path>,
        projections: Projections,
    ) -> Result<Self> {
        let root = root.into();
        if let Some(path) = source {
            return Self::new(
                root,
                RuntimeManifest::from_json(&fs::read_to_string(path)?).map_err(invalid)?,
                projections,
            );
        }
        let mut store = Self::workspace(root, projections)?;
        store.explicit_base = false;
        store.base = store.base()?;
        Ok(store)
    }
    fn base(&self) -> Result<RuntimeManifest> {
        if !self.explicit_base {
            if let Some(head) = self.head()? {
                return self.version(&head.base);
            }
            return self.saved_base();
        }
        Ok(self.base.clone())
    }
    // The headless default: the saved projection, else the carried workspace base.
    fn saved_base(&self) -> Result<RuntimeManifest> {
        let base = match fs::read_to_string(self.root.join("runtime-manifest.json")) {
            Ok(text) => RuntimeManifest::from_json(&text).map_err(invalid)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => workspace_base()?,
            Err(e) => return Err(e.into()),
        };
        base.validate().map_err(invalid)?;
        validate_secrets(&base)?;
        Ok(base)
    }
    // The one reading of what the device already declared, for the grace bound (AY, AZ): the
    // stored head, else the saved base, which is what `read()` returns on a chain without an
    // explicit base. An explicit base is never read here: until it is the head or the saved base
    // its children are newly declared. Two calls judge against it: `commit`, for every manifest
    // that becomes the head (an act, an adoption), and `reconcile`, for an explicit base on a
    // chain with no head, before `project` saves it (an apply, the first act). The comparison is
    // of whole child declarations: a child whose grace is above the bound is refused unless it
    // equals, field for field, the prior's child of that name. So an adopted, a first-head or a
    // headless-applied base is refused for a new child above the bound and for any change to
    // such a child, including a grace lowered but still above the bound or a changed argv; one
    // carrying a saved child unchanged is accepted.
    // BA3: with no head, a saved base that cannot be read, parsed or validated is no prior, for
    // both calls: every child of the judged manifest counts as newly declared and only a grace
    // above the bound refuses, as before AY for an act, which never read that file. An absent
    // file still falls back to the workspace base (`saved_base`). Only this reading tolerates
    // the unreadable file: `base`, `read`, `project` and `preview` of a store without an
    // explicit base still refuse it, because there it is that store's base.
    fn grace_prior(&self) -> Result<Option<RuntimeManifest>> {
        match self.head()? {
            Some(head) => self.version(&head.cid).map(Some),
            None => Ok(self.saved_base().ok()),
        }
    }
    fn chain(&self) -> PathBuf {
        self.root.join("manifest")
    }
    /// Read and verify the current immutable version; only an absent head uses the base.
    pub fn read(&self) -> Result<RuntimeManifest> {
        let Some(head) = self.head()? else {
            return self.base();
        };
        self.version(&head.cid)
    }
    fn version(&self, cid: &str) -> Result<RuntimeManifest> {
        let bytes = fs::read(self.chain().join(format!("{cid}.cbor")))?;
        let manifest: RuntimeManifest = RuntimeManifest::from_cbor(&bytes).map_err(invalid)?;
        manifest.validate().map_err(invalid)?;
        validate_secrets(&manifest)?;
        if manifest.cid().map_err(invalid)? != cid {
            return Err(Refusal::new("manifest-cid-mismatch", cid));
        }
        Ok(manifest)
    }
    fn head(&self) -> Result<Option<Head>> {
        match fs::read(self.chain().join("head")) {
            Ok(bytes) => {
                let head: Head = serde_json::from_slice(&bytes).map_err(invalid)?;
                files::require_cid(&head.cid)?;
                files::require_cid(&head.base)?;
                Ok(Some(head))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
    /// Serialize an act and its projections under the same chain lock.
    pub fn act(&self, act: ManifestAct) -> Result<RuntimeManifest> {
        let _lock = files::Lock::acquire(&self.chain(), Duration::from_secs(30))?;
        self.write_act(act, None)
    }
    fn write_act(&self, act: ManifestAct, payload: Option<&str>) -> Result<RuntimeManifest> {
        let head = self.reconcile_base()?;
        let next = declaration::supersede(&head, act).map_err(invalid)?;
        validate_secrets(&next)?;
        self.carry_config(&next, payload)?;
        self.commit(&next)?;
        self.project(&next)?;
        Ok(next)
    }
    /// Follow a channel, keeping the mode and pin the caller does not name; a new channel
    /// starts in the default mode. Read and written under one lock, as the declaration stands
    /// once any new base is adopted, so neither a concurrent act nor a replaced base is undone
    /// by an older reading. The read adopts nothing: a refused `Clear` leaves the chain alone.
    pub fn follow(
        &self,
        channel: String,
        mode: Option<declaration::FollowMode>,
        pin: PinEdit,
    ) -> Result<RuntimeManifest> {
        let _lock = files::Lock::acquire(&self.chain(), Duration::from_secs(30))?;
        let current = self.read()?;
        let standing = match self.adoption(&current)? {
            Some(adoption) => adoption.manifest,
            None => current,
        };
        let mut follows = standing.follows.into_iter();
        let declared = follows.find(|f| f.channel == channel);
        if pin == PinEdit::Clear && declared.is_none() {
            return Err(Refusal::new("not-followed", channel));
        }
        let mode = mode
            .or(declared.as_ref().map(|f| f.mode))
            .unwrap_or_default();
        let pin = match pin {
            PinEdit::Keep => declared.and_then(|f| f.pin),
            PinEdit::Set(cid) => Some(cid),
            PinEdit::Clear => None,
        };
        let mode = Some(mode);
        self.write_act(ManifestAct::Follow { channel, mode, pin }, None)
    }
    /// Legacy callers can change a mode but cannot express removal of a pin.
    pub fn follow_mode(
        &self,
        channel: String,
        mode: Option<declaration::FollowMode>,
    ) -> Result<RuntimeManifest> {
        let _lock = files::Lock::acquire(&self.chain(), Duration::from_secs(30))?;
        let pin = self
            .reconcile_base()?
            .follows
            .into_iter()
            .find(|f| f.channel == channel)
            .and_then(|f| f.pin);
        self.write_act(ManifestAct::Follow { channel, mode, pin }, None)
    }
    fn commit(&self, manifest: &RuntimeManifest) -> Result<()> {
        // AV, AY: the one place a manifest becomes the head refuses a child it introduces or
        // changes above the grace bound, judged against `grace_prior` (the stored head, else
        // the saved base). A child carried forward unchanged stays, with or without a head, so
        // it can still be stopped and declared again. A base saved without a head is checked
        // in `reconcile` (AZ). An unreadable saved base with no head is no prior (BA3).
        let prior = self.grace_prior()?;
        manifest
            .check_declared_shutdown_grace(prior.as_ref())
            .map_err(invalid)?;
        // BC6: the envelope by the same rule, against the same prior.
        manifest
            .check_declared_envelope(prior.as_ref())
            .map_err(invalid)?;
        let base = self.base()?;
        let base_cid = base.cid().map_err(invalid)?;
        files::atomic_bytes(
            &self.chain().join(format!("{base_cid}.cbor")),
            &base.canonical_bytes().map_err(invalid)?,
            0o600,
        )?;
        let cid = manifest.cid().map_err(invalid)?;
        files::atomic_bytes(
            &self.chain().join(format!("{cid}.cbor")),
            &manifest.canonical_bytes().map_err(invalid)?,
            0o600,
        )?;
        files::atomic_json(
            &self.chain().join("head"),
            &Head {
                cid,
                base: base_cid,
            },
        )
    }
    /// Repair projections after a crash or boot; an explicitly changed base is an act.
    pub fn apply(&self) -> Result<RuntimeManifest> {
        self.apply_carrying().map(|applied| applied.manifest)
    }
    /// `apply`, also naming the device-owned processes an adoption carried onto the base.
    pub fn apply_carrying(&self) -> Result<Applied> {
        let _lock = files::Lock::acquire(&self.chain(), Duration::from_secs(30))?;
        let (manifest, carried) = self.reconcile()?;
        self.project(&manifest)?;
        Ok(Applied { manifest, carried })
    }
    fn reconcile_base(&self) -> Result<RuntimeManifest> {
        self.reconcile().map(|(manifest, _)| manifest)
    }
    // An explicit base will be serialized again, even when the chain has no head.
    // The fallback cannot reproduce a newer writer's measure or its content address.
    fn check_base_measure(&self) -> Result<()> {
        if self.explicit_base && unknown_measure(&self.base) {
            return Err(invalid(
                "the base declares an unknown memory measure. Use an ark that knows that measure before applying it",
            ));
        }
        Ok(())
    }
    fn reconcile(&self) -> Result<(RuntimeManifest, Vec<String>)> {
        self.check_base_measure()?;
        // AZ: with no head, `project` saves an explicit base as runtime-manifest.json and no
        // `commit` runs, so the base is checked here as the declaration it is, against the saved
        // base it would replace, before the store writes any of its files (the chain directory
        // and its lock file already exist: the caller's lock creates them, as before AZ).
        // BA1, BA3: a saved base that cannot be read, parsed or validated is no prior (that
        // rule lives in `grace_prior`), so every child of the applied base counts as newly
        // declared and only a grace above the bound refuses; anything else is projected over
        // the unreadable file, as before AZ.
        if self.explicit_base && self.head()?.is_none() {
            let prior = self.grace_prior()?;
            self.base
                .check_declared_shutdown_grace(prior.as_ref())
                .map_err(invalid)?;
            // BC6: the envelope by the same rule, against the same prior.
            self.base
                .check_declared_envelope(prior.as_ref())
                .map_err(invalid)?;
        }
        self.claim_projections()?;
        let manifest = self.read()?;
        let Some(adoption) = self.adoption(&manifest)? else {
            return Ok((manifest, Vec::new()));
        };
        if !adoption.conflicts.is_empty() {
            return Err(conflict_refusal(&adoption.conflicts));
        }
        self.carry_config(&adoption.manifest, None)?;
        self.commit(&adoption.manifest)?;
        Ok((adoption.manifest, adoption.carried))
    }
    // An explicitly supplied deployment base is a new declaration, not an edit of the
    // projection. Retain the private head in its supersedes chain on upgrade. Pure: reads
    // the chain, writes nothing, so preview and apply share one answer. A non-empty
    // `conflicts` is a refusal for every writer; preview reports it instead.
    fn adoption(&self, current: &RuntimeManifest) -> Result<Option<Adoption>> {
        let Some(head) = self.head()? else {
            return Ok(None);
        };
        if !self.explicit_base || head.base == self.base.cid().map_err(invalid)? {
            return Ok(None);
        }
        let mut manifest = self.base.clone();
        manifest.supersedes = Some(head.cid);
        let mut adoption = Adoption {
            manifest,
            carried: Vec::new(),
            conflicts: Vec::new(),
        };
        if !self.replace_processes {
            let prior = self
                .version(&head.base)
                .map_err(|e| base_unreadable(&head.base, &e))?;
            let carry = carry_processes(&prior, current, &self.base);
            adoption.manifest.processes = carry.processes;
            adoption.carried = carry.carried;
            adoption.conflicts = carry.conflicts;
            if adoption.conflicts.is_empty() {
                adoption.manifest.validate().map_err(invalid)?;
                validate_secrets(&adoption.manifest)?;
            }
        }
        Ok(Some(adoption))
    }
    /// What `apply` would commit, computed without the chain lock and without writing a
    /// head, a version, a projection or an owner marker. `current` is the head (or, for a
    /// headless chain, the saved default); `next` equals `current` when apply changes nothing
    /// and when apply would refuse a conflict, which `conflicts` then names.
    ///
    /// Ownership is checked read-only where apply's claim would refuse (another chain's
    /// owner marker on a projection). The one gap: a projection parent that cannot be
    /// created fails apply but passes preview, because checking it would mean creating it.
    pub fn preview(&self) -> Result<ManifestPreview> {
        self.check_base_measure()?;
        self.check_projections()?;
        if self.head()?.is_none() {
            return ManifestPreview::between(&self.saved_base()?, &self.base()?);
        }
        let current = self.read()?;
        let Some(adoption) = self.adoption(&current)? else {
            return ManifestPreview::between(&current, &current);
        };
        if !adoption.conflicts.is_empty() {
            let mut preview = ManifestPreview::between(&current, &current)?;
            preview.conflicts = adoption.conflicts;
            return Ok(preview);
        }
        let mut preview = ManifestPreview::between(&current, &adoption.manifest)?;
        preview.carried = adoption.carried;
        Ok(preview)
    }
    // The same store without its explicit base: the chain's own recorded base.
    fn without_base(&self) -> Result<Self> {
        Self::from_source(self.root.clone(), None, self.projections.clone())
    }
    /// Seed missing settings and reconcile explicitly changed deployment settings.
    /// An unchanged seed preserves private config releases; follows always come from head.
    pub fn seed_settings(&self, payload: &str) -> Result<()> {
        validate_config_secrets(payload)?;
        let _lock = files::Lock::acquire(&self.chain(), Duration::from_secs(30))?;
        let head = self.reconcile_base()?;
        let seed = self.root.join("runtime-config-seed.toml");
        let previous = match fs::read_to_string(&seed) {
            Ok(previous) => Some(previous),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        if previous
            .as_deref()
            .is_some_and(|previous| previous != payload)
        {
            self.write_act(ManifestAct::ReplaceFollows(head.follows), Some(payload))?;
            return files::atomic_bytes(&seed, payload.as_bytes(), 0o600);
        }
        let replay = self
            .chain()
            .join(format!("{}.runtime-config", head.cid().map_err(invalid)?));
        if !replay.exists()
            && !self
                .projections
                .runtime_config
                .as_ref()
                .is_some_and(|path| path.exists())
        {
            files::atomic_bytes(&replay, payload.as_bytes(), 0o600)?;
        }
        files::atomic_bytes(&seed, payload.as_bytes(), 0o600)
    }

    /// Replace the declared set using the shared legacy grammar; refuse partial imports.
    pub fn follow_list(&self, raw: &str) -> Result<RuntimeManifest> {
        let mut parsed = declaration::parse_followed_channels(raw);
        if !parsed.refused.is_empty() {
            return Err(invalid(format!("invalid follows: {:?}", parsed.refused)));
        }
        let _lock = files::Lock::acquire(&self.chain(), Duration::from_secs(30))?;
        self.retain_pins(&mut parsed.follows)?;
        self.write_act(ManifestAct::ReplaceFollows(parsed.follows), None)
    }
    fn retain_pins(&self, follows: &mut [declaration::Follow]) -> Result<()> {
        let head = self.reconcile_base()?;
        for follow in follows {
            follow.pin = head
                .follows
                .iter()
                .find(|old| old.channel == follow.channel)
                .and_then(|old| old.pin.clone());
        }
        Ok(())
    }

    /// Apply a verified config document through the same chain writer. Non-follow settings
    /// retain their elohim-settings home; the manifest is authoritative for its follow set.
    pub fn config_release(&self, payload: &str) -> Result<RuntimeManifest> {
        validate_config_secrets(payload)?;
        let _lock = files::Lock::acquire(&self.chain(), Duration::from_secs(30))?;
        let parsed = elohim_settings::runtime_config::parse(payload);
        let raw = parsed
            .get(declaration::RELEASE_CHANNELS_KEY)
            .map(String::as_str)
            .unwrap_or("");
        let mut follows = declaration::parse_followed_channels(raw);
        if !follows.refused.is_empty() {
            return Err(invalid(format!(
                "invalid follow entries: {:?}",
                follows.refused
            )));
        }
        self.retain_pins(&mut follows.follows)?;
        self.write_act(ManifestAct::ReplaceFollows(follows.follows), Some(payload))
    }
    // Settings retain their existing authority. This private replay input is durable before
    // head advancement so an interrupted config release can finish at boot.
    fn carry_config(&self, next: &RuntimeManifest, payload: Option<&str>) -> Result<()> {
        let prior = next
            .supersedes
            .as_ref()
            .map(|cid| self.chain().join(format!("{cid}.runtime-config")));
        let inherited = match prior {
            Some(path) => match fs::read_to_string(path) {
                Ok(s) => Some(s),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => return Err(e.into()),
            },
            None => None,
        };
        if let Some(text) = payload.or(inherited.as_deref()) {
            validate_config_secrets(text)?;
            files::atomic_bytes(
                &self
                    .chain()
                    .join(format!("{}.runtime-config", next.cid().map_err(invalid)?)),
                text.as_bytes(),
                0o600,
            )?;
        }
        Ok(())
    }
    fn claim_projections(&self) -> Result<()> {
        fs::create_dir_all(self.chain())?;
        let owner = fs::canonicalize(self.chain())?;
        for path in self.projection_paths() {
            claim_projection(&path, &owner)?;
        }
        Ok(())
    }
    // Read-only twin of claim_projections: refuses exactly where an existing owner marker
    // names another chain, and creates no directory, lock or marker.
    fn check_projections(&self) -> Result<()> {
        let owner = match fs::canonicalize(self.chain()) {
            Ok(owner) => owner,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                match fs::canonicalize(&self.root) {
                    Ok(root) => root.join("manifest"),
                    // Nothing exists yet, so no marker can name another chain.
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
                    Err(e) => return Err(e.into()),
                }
            }
            Err(e) => return Err(e.into()),
        };
        for path in self.projection_paths() {
            match fs::read_to_string(owner_marker(&path)) {
                Ok(existing) if Path::new(&existing) == owner => {}
                Ok(existing) => return Err(owner_conflict(&path, &existing, &owner)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }
    fn projection_paths(&self) -> impl Iterator<Item = PathBuf> {
        [
            Some(self.root.join("runtime-manifest.json")),
            self.projections.runtime_config.clone(),
            self.projections.bin_tools.clone(),
        ]
        .into_iter()
        .flatten()
    }
    fn project(&self, manifest: &RuntimeManifest) -> Result<()> {
        self.claim_projections()?;
        // A headless replay reads this file as its own source. Keep its exact bytes
        // when we cannot render the measure, but still repair the other projections.
        let base = self.base()?;
        if !unknown_measure(&base) {
            files::atomic_bytes(
                &self.root.join("runtime-manifest.json"),
                declaration::render_manifest(&base)
                    .map_err(invalid)?
                    .as_bytes(),
                0o600,
            )?;
        }
        if let Some(path) = &self.projections.runtime_config {
            let replay = self.chain().join(format!(
                "{}.runtime-config",
                manifest.cid().map_err(invalid)?
            ));
            let old = match fs::read_to_string(replay) {
                Ok(s) => s,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    match fs::read_to_string(path) {
                        Ok(s) => s,
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
                        Err(e) => return Err(e.into()),
                    }
                }
                Err(e) => return Err(e.into()),
            };
            let next = elohim_settings::runtime_config::rewrite_key_line(
                &old,
                declaration::RELEASE_CHANNELS_KEY,
                Some(&declaration::render_channels(&manifest.follows)),
            );
            files::atomic_bytes(path, next.as_bytes(), 0o600)?;
        }
        if let Some(path) = &self.projections.bin_tools {
            write_registry(path, &registry(manifest)?)?;
        }
        Ok(())
    }
}
/// Processes an adopted base carries.
///
/// Decision (slice 2 S2c): adoption CARRIES the device's own declarations forward rather than
/// refusing by default. A refusal's second cure, re-declaring after `--replace-processes`,
/// commits a head without the process first, and a supervisor that reconciles in between
/// stops the resident (the peer daemon) only to start it again; carrying never opens that
/// window. Adoption stays deterministic: the result is a pure function of three
/// content-addressed versions already in the chain (the new base, the head, and the base the
/// head was built on), so the adopted manifest's CID is well defined, exactly as `supersedes`
/// already makes it head-dependent.
///
/// A head process the head's own base declares identically is the base's: it follows the new
/// base, so a deployment can still remove or change it (a fleet base removing `ws-proxy` is
/// adopted as before). Every other head process is the device's own. The result is the new
/// base's processes, in order, then the device's own processes the new base does not name, in
/// head order. A device declaration the new base names identically has converged; one the new
/// base names differently is a conflict, refused naming each process, because neither side
/// can be dropped silently.
fn carry_processes(
    prior_base: &RuntimeManifest,
    head: &RuntimeManifest,
    base: &RuntimeManifest,
) -> Carry {
    let mut carry = Carry {
        processes: base.processes.clone(),
        carried: Vec::new(),
        conflicts: Vec::new(),
    };
    for process in &head.processes {
        if prior_base.processes.contains(process) {
            continue;
        }
        match base.processes.iter().find(|p| p.name == process.name) {
            None => {
                carry.processes.push(process.clone());
                carry.carried.push(process.name.clone());
            }
            Some(declared) if declared == process => {}
            Some(_) => carry.conflicts.push(process.name.clone()),
        }
    }
    carry
}
struct Carry {
    processes: Vec<ChildSpec>,
    carried: Vec<String>,
    conflicts: Vec<String>,
}
// One adoption: the manifest it would commit, the device processes it carries, and the
// device processes the new base names differently (any one refuses the adoption).
struct Adoption {
    manifest: RuntimeManifest,
    carried: Vec<String>,
    conflicts: Vec<String>,
}
/// What `apply` committed or repaired.
#[derive(Debug, Clone, PartialEq)]
pub struct Applied {
    /// The resulting declaration.
    pub manifest: RuntimeManifest,
    /// Device-owned processes an adoption carried onto the new base, in head order.
    pub carried: Vec<String>,
}
fn conflict_refusal(conflicts: &[String]) -> Refusal {
    Refusal::new(
        "manifest-process-conflict",
        format!(
            "the base declares {} differently than this device does, so adopting it would \
             drop the device's declaration. Rerun with --replace-processes to accept the \
             base's processes, or re-declare them after apply with `epr device run`",
            conflicts.join(", ")
        ),
    )
}
fn base_unreadable(cid: &str, error: &Refusal) -> Refusal {
    Refusal::new(
        "manifest-base-unreadable",
        format!(
            "the base {cid} this head was built on cannot be read ({error}), so the \
             processes this device declared cannot be told from the base's. Rerun with \
             --replace-processes to adopt the new base's processes exactly, then re-declare \
             the device's own with `epr device run`"
        ),
    )
}

/// Read-only diff between the current declaration and what `apply` would commit.
///
/// Its own plain JSON shape, deliberately not a change to the `runtime-declaration` view:
/// `{currentCid, nextCid, changed, follows, tools, processes, carried, conflicts}`, where
/// follows, tools and processes are each
/// `{added: [...], removed: [...], changed: [{name, fields: [...]}]}`. `carried` names the
/// device-owned processes adoption keeps although the base does not declare them;
/// `conflicts` names device processes the base declares differently, in which case apply
/// refuses and `nextCid` equals `currentCid`. Follows are keyed by
/// channel, tools by name, processes by name. `fields` names each differing field in that
/// item's own wire spelling (`mode`, `pin`; `bins`, `aliases`, `candidateEnv`,
/// `longRunning`, `source`; `argv`, `env`, `readiness`, `policy`, ...).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ManifestPreview {
    /// CID of the current declaration.
    pub current_cid: String,
    /// CID apply would leave as the declaration; equal to `current_cid` when nothing moves.
    pub next_cid: String,
    /// Whether apply would commit a different declaration.
    pub changed: bool,
    /// Channel follows by channel.
    pub follows: SetDiff,
    /// Tool registry entries by tool name.
    pub tools: SetDiff,
    /// Declared processes by process name.
    pub processes: SetDiff,
    /// Device-owned processes carried onto the base (not in it), in head order.
    pub carried: Vec<String>,
    /// Device processes the base declares differently; non-empty means apply refuses.
    pub conflicts: Vec<String>,
}
/// Added, removed and changed members of one keyed collection.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct SetDiff {
    /// Keys only the next declaration has.
    pub added: Vec<String>,
    /// Keys only the current declaration has.
    pub removed: Vec<String>,
    /// Keys both have, with the fields that differ.
    pub changed: Vec<FieldChange>,
}
/// One member present on both sides whose fields differ.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FieldChange {
    /// The member's key.
    pub name: String,
    /// Differing field names, in the member's wire spelling.
    pub fields: Vec<String>,
}
impl ManifestPreview {
    /// Diff two declarations without I/O.
    pub fn between(current: &RuntimeManifest, next: &RuntimeManifest) -> Result<Self> {
        let current_cid = current.cid().map_err(invalid)?;
        let next_cid = next.cid().map_err(invalid)?;
        Ok(Self {
            changed: current_cid != next_cid,
            current_cid,
            next_cid,
            follows: SetDiff::keyed(
                current.follows.iter().map(|f| (f.channel.clone(), f)),
                next.follows.iter().map(|f| (f.channel.clone(), f)),
            )?,
            tools: SetDiff::keyed(
                current.tools.iter().map(|(k, v)| (k.clone(), v)),
                next.tools.iter().map(|(k, v)| (k.clone(), v)),
            )?,
            processes: SetDiff::keyed(
                current.processes.iter().map(|p| (p.name.clone(), p)),
                next.processes.iter().map(|p| (p.name.clone(), p)),
            )?,
            carried: Vec::new(),
            conflicts: Vec::new(),
        })
    }
}
impl SetDiff {
    fn keyed<'a, T: serde::Serialize + 'a>(
        current: impl Iterator<Item = (String, &'a T)>,
        next: impl Iterator<Item = (String, &'a T)>,
    ) -> Result<Self> {
        let fields = |item: &T| match serde_json::to_value(item) {
            Ok(serde_json::Value::Object(map)) => Ok(map),
            Ok(other) => Err(invalid(format!("expected an object, found {other}"))),
            Err(e) => Err(invalid(e)),
        };
        let current: Vec<_> = current.collect();
        let next: Vec<_> = next.collect();
        let mut diff = Self::default();
        for (key, item) in &next {
            match current.iter().find(|(k, _)| k == key) {
                None => diff.added.push(key.clone()),
                Some((_, old)) => {
                    let (old, new) = (fields(old)?, fields(item)?);
                    let mut names: Vec<String> = old
                        .keys()
                        .chain(new.keys())
                        .filter(|name| old.get(*name) != new.get(*name))
                        .cloned()
                        .collect();
                    names.sort();
                    names.dedup();
                    if !names.is_empty() {
                        diff.changed.push(FieldChange {
                            name: key.clone(),
                            fields: names,
                        });
                    }
                }
            }
        }
        diff.removed = current
            .iter()
            .filter(|(key, _)| !next.iter().any(|(k, _)| k == key))
            .map(|(key, _)| key.clone())
            .collect();
        Ok(diff)
    }
}
// ChildSpec.env has no by-name reference form. Do not persist literal secrets in a chain.
fn validate_secrets(manifest: &RuntimeManifest) -> Result<()> {
    for process in &manifest.processes {
        for key in process.env.keys() {
            validate_env_key(key)?;
            if declaration::loader_env_key(key) {
                return Err(invalid(format!(
                    "{key}: loader keys would run code the passport never hashed"
                )));
            }
        }
    }
    Ok(())
}
fn validate_config_secrets(payload: &str) -> Result<()> {
    for key in elohim_settings::runtime_config::parse(payload).keys() {
        validate_env_key(key)?;
    }
    Ok(())
}
fn validate_env_key(key: &str) -> Result<()> {
    if declaration::secret_env_key(key) {
        return Err(invalid(format!(
            "{key}: secrets are referenced by name only"
        )));
    }
    Ok(())
}
fn owner_marker(path: &Path) -> PathBuf {
    let mut marker = path.as_os_str().to_owned();
    marker.push(".owner");
    marker.into()
}
fn owner_conflict(path: &Path, existing: &str, owner: &Path) -> Refusal {
    Refusal::new(
        "projection-owner-conflict",
        format!(
            "{} is owned by chain {}; writer {} refused",
            path.display(),
            existing,
            owner.display()
        ),
    )
}
fn claim_projection(path: &Path, owner: &Path) -> Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| invalid("projection has no parent"))?;
    fs::create_dir_all(parent)?;
    let _lock = files::Lock::acquire(parent, Duration::from_secs(30))?;
    let marker = owner_marker(path);
    match fs::read_to_string(&marker) {
        Ok(existing) if Path::new(&existing) == owner => Ok(()),
        Ok(existing) => Err(owner_conflict(path, &existing, owner)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            files::atomic_bytes(&marker, owner.as_os_str().as_encoded_bytes(), 0o600)
        }
        Err(e) => Err(e.into()),
    }
}
/// Storage boot decision, shared with boot regression tests. A declaration needs a watcher;
/// a watcher with private chain ownership repairs even when its head has been deleted.
/// A deferred adoption is warned on stderr, never a boot failure (see
/// `repair_runtime_config_reporting`).
pub fn boot_runtime_config(
    path: Option<&Path>,
    base: Option<&Path>,
    seed: Option<&str>,
) -> Result<()> {
    warn_deferred(boot_runtime_config_reporting(path, base, seed)?);
    Ok(())
}
/// `boot_runtime_config`, returning the adoption it deferred instead of printing it.
pub fn boot_runtime_config_reporting(
    path: Option<&Path>,
    base: Option<&Path>,
    seed: Option<&str>,
) -> Result<Option<Refusal>> {
    match path {
        Some(path) => repair_runtime_config_reporting(path, base, seed),
        None if base.is_some() => Err(invalid(
            "declared runtime requires ELOHIM_RUNTIME_CONFIG_PATH",
        )),
        None => Ok(None),
    }
}
/// Repair a watched projection if a chain or an explicit deployment declaration exists.
pub fn repair_runtime_config(path: &Path, base: Option<&Path>, seed: Option<&str>) -> Result<()> {
    warn_deferred(repair_runtime_config_reporting(path, base, seed)?);
    Ok(())
}
/// Boot repair that never fails on adoption. Interactive apply, follow and run refuse a
/// process conflict or an unreadable prior base, because the person can pass
/// `--replace-processes`; a booting node cannot. Here the node keeps its previous head,
/// repairs its projections from it, and returns the deferred adoption naming the cure.
pub fn repair_runtime_config_reporting(
    path: &Path,
    base: Option<&Path>,
    seed: Option<&str>,
) -> Result<Option<Refusal>> {
    let Some(store) = discover_runtime_config(path, base)? else {
        return Ok(None);
    };
    let repair = |store: &ManifestStore| -> Result<()> {
        if let Some(seed) = seed {
            store.seed_settings(seed)?;
        }
        store.apply().map(|_| ())
    };
    match repair(&store) {
        Ok(()) => Ok(None),
        Err(refused)
            if store.explicit_base
                && matches!(
                    refused.kind.as_str(),
                    "manifest-process-conflict" | "manifest-base-unreadable"
                ) =>
        {
            let previous = store.without_base()?;
            repair(&previous)?;
            let head = previous.read()?.cid().map_err(invalid)?;
            let base = base.map_or_else(|| "<base>".into(), |b| b.display().to_string());
            Ok(Some(Refusal::new(
                "manifest-adoption-deferred",
                format!(
                    "{refused}. Boot kept the previous head {head} and continued. Operator \
                     cure: `epr device apply --base {base} --replace-processes`, or \
                     re-declare the processes after apply with `epr device run`"
                ),
            )))
        }
        Err(e) => Err(e),
    }
}
fn warn_deferred(deferred: Option<Refusal>) {
    if let Some(deferred) = deferred {
        eprintln!("WARNING {deferred}");
    }
}
/// Discover the declaration boot and adoption share, including an external projection's owner.
/// Absence is a legacy unowned config; a declared but unreadable owner must refuse.
pub fn discover_runtime_config(path: &Path, base: Option<&Path>) -> Result<Option<ManifestStore>> {
    let declared = base.is_some()
        || owner_marker(path).exists()
        || path.parent().is_some_and(|root| {
            root.join("manifest").is_dir() || root.join("runtime-manifest.json").is_file()
        });
    declared
        .then(|| for_runtime_config_with_base(path, base))
        .transpose()
}
/// Adapt the declared tool specs to the existing validated registry reader.
pub fn registry(manifest: &RuntimeManifest) -> Result<Registry> {
    serde_json::from_str(&declaration::render_bin_tools(manifest).map_err(invalid)?)
        .map_err(Into::into)
}
/// The registry projection writer; launcher installation never rolls this authority back.
pub fn write_registry(path: &Path, registry: &Registry) -> Result<()> {
    files::atomic_json(path, registry)
}
/// A node-local caller binds the chain beside its watched file, not to a developer's device.
pub fn for_runtime_config(path: &Path) -> Result<ManifestStore> {
    let base = std::env::var_os("ELOHIM_RUNTIME_MANIFEST_PATH")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from);
    for_runtime_config_with_base(path, base.as_deref())
}
/// Explicit fixture/node constructor: never consult ambient runtime manifest authority.
pub fn for_runtime_config_with_base(path: &Path, base: Option<&Path>) -> Result<ManifestStore> {
    let marker = owner_marker(path);
    let root = match fs::read_to_string(marker) {
        Ok(owner) => PathBuf::from(owner)
            .parent()
            .ok_or_else(|| invalid("owner chain has no parent"))?
            .to_owned(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => path
            .parent()
            .ok_or_else(|| invalid("runtime config has no parent"))?
            .to_owned(),
        Err(e) => return Err(e.into()),
    };
    let base_path = base
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("runtime-manifest.json"));
    if base.is_none() && !base_path.exists() {
        // A node with existing configuration cannot guess that it is a workspace device.
        // The harness/render path must install its committed base before its first act.
        if path.is_file() && !root.join("manifest/head").is_file() {
            return Err(Refusal::new(
                "manifest-base-absent",
                format!(
                    "declare {} before changing the node follow set",
                    base_path.display()
                ),
            ));
        }
    }
    ManifestStore::from_source(
        root,
        base,
        Projections {
            runtime_config: Some(path.into()),
            bin_tools: None,
        },
    )
}

pub use ark_core::declaration::{view, ManifestView, ProcessView};

/// Reconstruct applied tools from verified custody. A remote runtime's unknown application
/// remains null; callers with observed channel receipts can supply them explicitly.
pub fn observe(
    manifest: &RuntimeManifest,
    bin_root: &Path,
    applied: &std::collections::BTreeMap<String, String>,
) -> Result<ark_core::passport::RuntimeObservation> {
    let registry = registry(manifest)?;
    observe_with(manifest, applied, |tool| {
        crate::bin_store::Store::new(bin_root.join(tool), tool, &registry)
    })
}

/// Observe the same selected custody used by the native driver, including explicit
/// per-tool store overrides. This is for a running runtime, never an explicit-root view.
pub fn observe_local(manifest: &RuntimeManifest) -> Result<ark_core::passport::RuntimeObservation> {
    let registry = Registry::discover();
    observe_with(manifest, &Default::default(), |tool| match &registry {
        Ok(registry) => crate::bin_store::Store::from_environment(tool, registry),
        Err(error) => Err(error.clone()),
    })
}

fn observe_with(
    manifest: &RuntimeManifest,
    applied: &std::collections::BTreeMap<String, String>,
    store: impl Fn(&str) -> Result<crate::bin_store::Store>,
) -> Result<ark_core::passport::RuntimeObservation> {
    use ark_core::passport::{FollowPassport, RuntimeObservation, ToolPassport};
    let tools: Vec<_> = manifest
        .tools
        .keys()
        .map(|tool| {
            let current = store(tool)
                .and_then(|store| store.current_artifact())
                .ok()
                .map(|(cid, _)| cid);
            ToolPassport {
                tool: tool.clone(),
                applied_release: current,
            }
        })
        .collect();
    let follows = manifest
        .follows
        .iter()
        .map(|f| FollowPassport {
            channel: f.channel.clone(),
            mode: f.mode,
            applied_release: f
                .channel
                .strip_prefix("bin:")
                .and_then(|name| tools.iter().find(|t| t.tool == name))
                .and_then(|t| t.applied_release.clone())
                .or_else(|| applied.get(&f.channel).cloned()),
        })
        .collect();
    Ok(RuntimeObservation { follows, tools })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ark_core::declaration::FollowMode;

    #[test]
    fn replay_keeps_an_unknown_measure_in_the_saved_base() {
        let dir = tempfile::tempdir().unwrap();
        let saved = dir.path().join("runtime-manifest.json");
        let mut base: serde_json::Value = serde_json::from_str(WORKSPACE_BASE).unwrap();
        base["envelope"] = serde_json::json!({"measure": "working_set"});
        let original = base.to_string();
        fs::write(&saved, &original).unwrap();
        let store = ManifestStore::from_source(
            dir.path(),
            None,
            Projections {
                runtime_config: None,
                bin_tools: None,
            },
        )
        .unwrap();
        store.apply().unwrap();
        assert_eq!(fs::read_to_string(saved).unwrap(), original);
    }

    #[test]
    fn applying_an_unrecognized_measure_cannot_save_the_fallback() {
        let dir = tempfile::tempdir().unwrap();
        let mut base = workspace_base().unwrap();
        base.envelope = Some(serde_json::from_str(r#"{"measure":"working_set"}"#).unwrap());
        let store = ManifestStore::new(
            dir.path(),
            base,
            Projections {
                runtime_config: None,
                bin_tools: None,
            },
        )
        .unwrap();
        assert!(store.preview().is_err());
        let error = store.apply().unwrap_err();
        assert!(error.to_string().contains("unknown memory measure"));
        assert!(!dir.path().join("runtime-manifest.json").exists());
    }

    #[test]
    fn committed_base_survives_a_failed_projection_after_an_act() {
        let dir = tempfile::tempdir().unwrap();
        let projections = Projections {
            runtime_config: None,
            bin_tools: None,
        };
        let a = ManifestStore::workspace(dir.path(), projections.clone()).unwrap();
        a.act(ManifestAct::Follow {
            channel: "bin:old".into(),
            mode: Some(FollowMode::Observe),
            pin: None,
        })
        .unwrap();
        let saved = dir.path().join("runtime-manifest.json");
        let saved_a = fs::read(&saved).unwrap();
        let mut base = workspace_base().unwrap();
        base.follows[0].mode = FollowMode::Canary;
        let b = ManifestStore::new(dir.path(), base.clone(), projections).unwrap();
        let committed;
        let head;
        {
            let _lock = files::Lock::acquire(&b.chain(), Duration::from_secs(30)).unwrap();
            // Drive the act's commit boundary with saved A still readable throughout
            // reconciliation. This lets the test stop exactly before project().
            committed = declaration::supersede(
                &b.reconcile_base().unwrap(),
                ManifestAct::Follow {
                    channel: "bin:new".into(),
                    mode: Some(FollowMode::Observe),
                    pin: None,
                },
            )
            .unwrap();
            b.commit(&committed).unwrap();
            head = fs::read(b.chain().join("head")).unwrap();
            assert_eq!(fs::read(&saved).unwrap(), saved_a);
            assert_eq!(committed.follows[0].mode, FollowMode::Canary);
            assert!(committed.follows.iter().any(|f| f.channel == "bin:new"));
            // The projection's rename fails even under root. No runtime failure switch.
            fs::remove_file(&saved).unwrap();
            fs::create_dir(&saved).unwrap();
            assert!(b.project(&committed).is_err());
            fs::remove_dir(&saved).unwrap();
            fs::write(&saved, saved_a).unwrap();
        }
        assert_eq!(b.apply().unwrap(), committed);
        assert_eq!(fs::read(b.chain().join("head")).unwrap(), head);
        let record: serde_json::Value = serde_json::from_slice(&head).unwrap();
        assert_eq!(record["base"], base.cid().unwrap());
    }
}
