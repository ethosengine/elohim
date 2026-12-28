//! Session CLI: bind the device-private envelope and join each facet at its authority.
use crate::flow::ledger_view::LocalFlowStore;
use crate::{
    actor, covenant, device_key,
    flow::{memory::recall, note},
    git, session,
};
use elohim_device_runtime::{
    bin_store,
    envelope::{self, Envelope, Store},
};
use elohim_epr_rea::{FlowRecord, FlowStore};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

type Result<T> = std::result::Result<T, String>;
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// The P1 key shared by all facets. No private fallback identity is minted.
pub fn current_id() -> Result<String> {
    session::resolve().session.ok_or_else(|| {
        "no P1 session: run inside a registered runtime or declare ELOHIM_SESSION_ID".into()
    })
}
fn home() -> Result<PathBuf> {
    device_key::resolve_path().map_err(err)
}
fn persistent_home() -> Result<PathBuf> {
    resolve_persistence_with(&|name: &str| std::env::var_os(name)).map(|p| p.key)
}

/// Environment markers of a platform whose `$HOME` is wiped on restart (Eclipse Che and
/// DevWorkspace pods). Any one set and non-empty makes a home key ephemeral, declared or not.
pub(crate) const EPHEMERAL_HOME_MARKERS: [&str; 3] = [
    "DEVWORKSPACE_ID",
    "CHE_WORKSPACE_ID",
    "DEVWORKSPACE_NAMESPACE",
];

/// Whether this process runs on a platform that announces a home wiped on restart (a workspace
/// container). Read from the process environment; the same markers the persistence basis uses.
pub(crate) fn on_ephemeral_home_platform() -> bool {
    EPHEMERAL_HOME_MARKERS
        .iter()
        .any(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()))
}

/// The refusal of an open whose standing read met a device actor store it cannot read; a lazy
/// open warns on it and continues.
const ACTOR_STORE_UNREADABLE: &str = "envelope-actor-store-unreadable";

const PERSISTENT_CONFIG_REQUIRED: &str = "envelope-persistent-config-required: set XDG_CONFIG_HOME to an absolute persistent config directory outside $HOME";

/// The named basis on which this device's envelope store is accepted as persistent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PersistenceBasis {
    /// An absolute `XDG_CONFIG_HOME` or `ELOHIM_DEVICE_KEY_FILE` places the key outside `$HOME`.
    ExplicitMount,
    /// The key lives under `$HOME` on a host with no ephemeral-home marker, and its directory
    /// holds a `persistence.json` the key itself signed for that directory.
    DeclaredDurableHome { declared_at: String },
}

impl PersistenceBasis {
    /// The basis's stable wire name.
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::ExplicitMount => "explicit-mount",
            Self::DeclaredDurableHome { .. } => "declared-durable-home",
        }
    }
}

/// A key path accepted as persistent, with the basis that accepted it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Persistence {
    key: PathBuf,
    basis: PersistenceBasis,
}

impl Persistence {
    /// The key path as the device-key module resolves it (unresolved symlinks kept, so every
    /// store opened from it names the same path `home()` does).
    pub(crate) fn key(&self) -> &Path {
        &self.key
    }
    /// Why the key's directory counts as persistent.
    pub(crate) fn basis(&self) -> &PersistenceBasis {
        &self.basis
    }
}

/// Where the device key resolves, and the facts the persistence decision reads about it.
#[derive(Debug, Clone)]
pub(crate) struct KeyPlacement {
    /// The key path as `device_key::resolve_path_with` names it.
    pub(crate) key: PathBuf,
    /// The key's directory with every existing ancestor symlink-resolved.
    pub(crate) dir: PathBuf,
    /// Whether that resolved directory lies under the resolved `$HOME`.
    pub(crate) under_home: bool,
    /// Whether an absolute `XDG_CONFIG_HOME` or `ELOHIM_DEVICE_KEY_FILE` is set.
    pub(crate) absolute_override: bool,
    /// The first ephemeral-home platform marker set, if any.
    pub(crate) ephemeral_marker: Option<&'static str>,
}

/// Resolve the key and decide whether it is home storage, from an environment lookup.
pub(crate) fn key_placement_with<F>(lookup: &F) -> Result<KeyPlacement>
where
    F: Fn(&str) -> Option<std::ffi::OsString>,
{
    let non_empty = |name: &str| lookup(name).filter(|v| !v.is_empty());
    let absolute_override = ["XDG_CONFIG_HOME", device_key::DEVICE_KEY_ENV]
        .iter()
        .any(|k| non_empty(k).is_some_and(|v| Path::new(&v).is_absolute()));
    let ephemeral_marker = EPHEMERAL_HOME_MARKERS
        .into_iter()
        .find(|k| non_empty(k).is_some());
    // A relative or in-repository key override is refused here, never resolved against the cwd.
    let key = device_key::resolve_path_with(|name| lookup(name)).map_err(err)?;
    // Resolve symlinks as well as lexical .. before deciding whether this is home storage.
    let resolved = resolved_prefix(&key)?;
    let dir = resolved
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| format!("device key path {} has no directory", key.display()))?;
    let under_home = non_empty("HOME")
        .map(PathBuf::from)
        .map(|p| resolved_prefix(&p))
        .transpose()?
        .is_some_and(|p| resolved.starts_with(p));
    Ok(KeyPlacement {
        key,
        dir,
        under_home,
        absolute_override,
        ephemeral_marker,
    })
}

/// The refusal for a key with no accepted basis; the remedy it names depends on the host.
fn persistent_config_required(placement: &KeyPlacement) -> String {
    match (placement.under_home, placement.ephemeral_marker) {
        (true, Some(marker)) => format!(
            "{PERSISTENT_CONFIG_REQUIRED} ({marker} is set: this host's $HOME is wiped on restart)"
        ),
        (true, None) => format!(
            "{PERSISTENT_CONFIG_REQUIRED}; or, when this device's $HOME survives restarts (a \
             laptop, not a container workspace), declare it once with `epr actor device \
             persistence --declare durable-home`"
        ),
        (false, _) => PERSISTENT_CONFIG_REQUIRED.to_string(),
    }
}

/// The one persistence resolver: accept the key on a named basis or refuse with the reason.
///
/// 1. `ExplicitMount` — an absolute override is set and the resolved key is outside `$HOME`.
/// 2. `DeclaredDurableHome` — the resolved key is under `$HOME`, no ephemeral-home marker is
///    set, and the key's directory holds a declaration that verifies against the loaded key and
///    that directory.
/// 3. Anything else refuses, before any envelope state can be created.
pub(crate) fn resolve_persistence_with<F>(lookup: &F) -> Result<Persistence>
where
    F: Fn(&str) -> Option<std::ffi::OsString>,
{
    let placement = key_placement_with(lookup)?;
    if !placement.under_home {
        if placement.absolute_override {
            return Ok(Persistence {
                key: placement.key,
                basis: PersistenceBasis::ExplicitMount,
            });
        }
        return Err(persistent_config_required(&placement));
    }
    let declaration = device_key::persistence_path(&placement.dir);
    if !declaration.try_exists().map_err(err)? {
        return Err(persistent_config_required(&placement));
    }
    if let Some(marker) = placement.ephemeral_marker {
        return Err(format!(
            "envelope-home-ephemeral-platform: {marker} is set, so this host's $HOME is wiped on \
             restart and {} cannot make it durable; set XDG_CONFIG_HOME to an absolute \
             persistent config directory outside $HOME",
            declaration.display()
        ));
    }
    let key = device_key::DeviceKey::load(&placement.key).map_err(|e| {
        format!(
            "envelope-persistence-declaration-invalid: the device key at {} cannot be loaded: {e}",
            placement.key.display()
        )
    })?;
    match device_key::read_persistence_declaration(&placement.dir, &key.did_key()) {
        Ok(Some(Ok(verified))) => Ok(Persistence {
            key: placement.key,
            basis: PersistenceBasis::DeclaredDurableHome {
                declared_at: verified.declared_at,
            },
        }),
        Ok(Some(Err(why))) => Err(format!("envelope-persistence-declaration-invalid: {why}")),
        Ok(None) => Err(persistent_config_required(&placement)),
        Err(e) => Err(format!(
            "envelope-persistence-declaration-invalid: {}: {e}",
            declaration.display()
        )),
    }
}

// Canonicalize existing ancestors too: an absent key under a home symlink must still
// produce the persistent-directory remedy before any state can be created.
pub(crate) fn resolved_prefix(path: &Path) -> Result<PathBuf> {
    match path.canonicalize() {
        Ok(path) => Ok(path),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let parent = path.parent().ok_or_else(|| err(&e))?;
            let name = path.file_name().ok_or_else(|| err(&e))?;
            Ok(resolved_prefix(parent)?.join(name))
        }
        Err(e) => Err(err(e)),
    }
}
fn root() -> Result<PathBuf> {
    git::discover_root(&std::env::current_dir().map_err(err)?)
        .map_err(err)?
        .canonicalize()
        .map_err(err)
}

/// The CID of the executable actually running: the pinned release record when it is the
/// session pin (no rehash), else the running bytes (an explicit candidate or a cargo build).
pub fn executor_cid() -> Result<String> {
    let registry = match bin_store::Registry::discover() {
        Ok(registry) => registry,
        Err(_) => return bin_store::file_cid(&std::env::current_exe().map_err(err)?).map_err(err),
    };
    let store = bin_store::Store::from_environment("epr", &registry).map_err(err)?;
    let identity = session::resolve();
    let status = store
        .status(&identity, None, false, &|k| std::env::var(k).ok())
        .map_err(err)?;
    if let Some(cid) = status.session_cid {
        let running = std::env::current_exe()
            .map_err(err)?
            .canonicalize()
            .map_err(err)?;
        let pinned = store
            .root()
            .join(&cid)
            .join("epr")
            .canonicalize()
            .map_err(err)?;
        if running != pinned {
            // An explicit candidate or a cargo build is still a real executor: name its bytes.
            // A later change surfaces as recall's own "executor bytes changed" refusal.
            return bin_store::file_cid(&running).map_err(err);
        }
        // A release may be a closure CID. Recall names the executable's raw CID.
        let release = status
            .candidates
            .iter()
            .find(|r| r.cid == cid)
            .ok_or("pinned release record is absent")?;
        return release
            .bins
            .get("epr")
            .cloned()
            .ok_or_else(|| "pinned release has no epr executor".into());
    }
    bin_store::file_cid(&std::env::current_exe().map_err(err)?).map_err(err)
}

/// Bind once per generation and initialize recall under the same runtime id.
/// Succession requires a closed predecessor and proven-dead owner. RuntimeAncestor guards
/// against accidental takeover by stray declarations, not same-principal children.
/// Safety comes from inheriting no authority: re-offer clauses and transfer no berth facets.
pub fn open(model: Option<&str>) -> Result<Envelope> {
    open_envelope(model, false)
}

// A lazy verb needs the envelope, not a second recall packet. Only an explicit
// open judges an existing receipt or repairs an interrupted first attempt.
fn open_envelope(model: Option<&str>, lazy: bool) -> Result<Envelope> {
    let root = root()?;
    let key_path = persistent_home()?;
    let key = device_key::DeviceKey::load(&key_path).map_err(err)?;
    let steward = match actor::device_state_read_only(&root, &key_path) {
        actor::DeviceState::Standing(s) => s.subject,
        // Standing reads an actor store it cannot read as no standing: say which it was.
        _ => match actor::actor_store_unreadable(&root) {
            Some(why) => {
                return Err(format!(
                    "{ACTOR_STORE_UNREADABLE}: the device actor store cannot be read ({why}), so \
                     this device's standing is unknown"
                ))
            }
            None => {
                return Err(
                    "device has no standing human; epr device arrive names the enrollment cure"
                        .into(),
                )
            }
        },
    };
    let identity = session::resolve();
    // A model the caller names on this call (`--model`), as opposed to one a runtime export
    // supplies on every lazy open.
    let declared = model
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let model = envelope::model(model, &identity, &session::registry(), &|k| {
        std::env::var(k).ok()
    });
    let proc_root = proc_root();
    let (owner_pid_namespace, owner_boot_id) = envelope::owner_context(&proc_root);
    let proposed = Envelope {
        generation: 1,
        predecessor: None,
        identity,
        owner_pid_namespace,
        owner_boot_id,
        device: key.did_key(),
        steward,
        model,
        repository: root.clone(),
        berth_store: None,
        opened_at: envelope::now(),
        closed_at: None,
        covenant_seal: None,
        witness: None,
        owner_holder: None,
        release_receipt: None,
        retirement: None,
    };
    proposed.validate_proposed(&proc_root).map_err(err)?;
    // Reentrant facet subprocesses (berth fold emission) may already hold a shared
    // lifecycle guard. A fully initialized lazy open is a read, never a lock upgrade; only an
    // unarmed holder asks for the exclusive guard, without waiting, and otherwise stays a read.
    //
    // A model the owner declares now and the record does not carry is a write, not a read: it
    // goes to `open_armed` under the exclusive guard, which sets it once or refuses a different
    // one. Returning the record here dropped the declaration and left every later commit
    // unmeasured (2026-11-16, both devices).
    let recall_present = |id: &str| -> Result<bool> {
        if lazy {
            return Ok(root
                .join(recall::RECALL_DIR_REL)
                .join(id)
                .join("continuation.json")
                .is_file());
        }
        recall::initialized(&root, id)
            .map_err(|e| format!("recall for {id} (continuation.json): {e}"))
    };
    let mut unarmed = None;
    {
        let store = Store::shared(&key_path).map_err(err)?;
        if let Some(record) = store.existing(&proposed, &proc_root).map_err(err)? {
            let declares_model = declared.is_some() && declared != record.model;
            if recall_present(record.id())? && !declares_model {
                if record.holder_held() {
                    return Ok(record);
                }
                unarmed = Some(record);
            }
        }
    }
    let store = match unarmed {
        Some(record) => match Store::try_lock(&key_path) {
            Ok(store) => store,
            Err(_) => {
                let shared = Store::shared(&key_path).map_err(err)?;
                let current = shared
                    .existing(&proposed, &proc_root)
                    .map_err(err)?
                    .ok_or("session disappeared while rechecking its holder")?;
                Store::require_live(&current).map_err(err)?;
                if current.generation != record.generation {
                    return Err("session changed while rechecking its holder".into());
                }
                return Ok(current);
            }
        },
        None => Store::lock(&key_path).map_err(err)?,
    };
    let exe = std::env::current_exe().ok();
    let record = store
        .open_armed(proposed, &proc_root, &|store, record| {
            envelope::arm_holder(store, record, exe.as_deref()?)
        })
        .map_err(err)?;
    if recall_present(record.id())? {
        return Ok(record);
    }
    // Resolution can hash an unpinned executable and fold a large ledger. Neither
    // read needs the device lock. Revalidate before publishing anything derived.
    drop(store);
    let executor = executor_cid()?;
    let prepared = match recall::prepare_open(&root, record.id(), &record.covenant_session()) {
        Ok(prepared) => Some(prepared),
        Err(error) if lazy => {
            eprintln!("epr session: recall not initialized: {error}");
            None
        }
        Err(error) => return Err(err(error)),
    };
    let store = Store::lock(&key_path).map_err(err)?;
    let current = store
        .binding(record.id(), &session::resolve(), &proc_root)
        .map_err(err)?
        .ok_or("session disappeared while preparing recall")?;
    Store::require_live(&current).map_err(err)?;
    if current.generation != record.generation || current.repository != record.repository {
        return Err("session changed while preparing recall".into());
    }
    if lazy && recall_present(current.id())? {
        return Ok(current);
    }
    if let Some(prepared) = prepared {
        if let Err(error) = recall::initialize(prepared, &current.covenant_session(), &executor) {
            if !lazy {
                return Err(err(error));
            }
            eprintln!("epr session: recall not initialized: {error}");
        }
    }
    Ok(current)
}

/// A normalized facet destination and the lifecycle lock that protects its writes.
pub struct FacetGuard {
    pub root: PathBuf,
    _store: Option<Store>,
}

/// Read the current authority namespace (covenant clauses and actor claims) under a shared guard.
/// Mutations also use live_guard; closure holds the exclusive store and passes its namespace.
pub fn covenant_scope(id: &str) -> Result<(String, Option<Store>)> {
    if !envelope::is_envelope_id(id) {
        return Err(format!("session-invalid: {id}"));
    }
    let key = home()?;
    if !key.parent().is_some_and(|p| p.join("sessions").is_dir()) {
        return Ok((id.to_owned(), None));
    }
    let store = Store::shared(&key).map_err(err)?;
    let scope = store
        .read(id)
        .map_err(err)?
        .map_or_else(|| id.to_owned(), |record| record.covenant_session());
    Ok((scope, Some(store)))
}

/// The model `id`'s envelope declares on this device, read under the shared guard the authority
/// reads take ([`covenant_scope`]). `None` where the device keeps no envelopes, the session has
/// none, or it names no model: a caller prints a placeholder and says so, never another model.
pub(crate) fn envelope_model(id: &str) -> Option<String> {
    let id = covenant_envelope_id(id)?;
    let key = home().ok()?;
    if !key.parent().is_some_and(|p| p.join("sessions").is_dir()) {
        return None;
    }
    let store = Store::shared(&key).ok()?;
    store
        .read(id)
        .ok()
        .flatten()?
        .model
        .filter(|model| !model.trim().is_empty())
}

/// The current binding of `id` in this device's persistent envelope store, live or closed.
///
/// Carry grants deliberately outlive the recording session. This read therefore checks durable
/// existence and device identity without applying [`Store::require_live`], and preserves the
/// recording runtime after berth no longer lists the ended session.
pub(crate) fn grant_envelope_on_this_device(id: &str) -> Result<Option<Envelope>> {
    let Some(id) = covenant_envelope_id(id) else {
        return Ok(None);
    };
    let key_path = home()?;
    if !key_path
        .parent()
        .is_some_and(|parent| parent.join("sessions").is_dir())
    {
        return Ok(None);
    }
    let device = device_key::DeviceKey::load(&key_path)
        .map_err(err)?
        .did_key();
    let store = Store::shared(&key_path).map_err(err)?;
    Ok(store
        .read(id)
        .map_err(err)?
        .filter(|record| record.device == device))
}

/// Read the single durable session binding as published, without acquiring a lifecycle guard.
pub(crate) fn inspect_grant_envelope(id: &str, device: &str) -> Result<Option<Envelope>> {
    use std::os::unix::fs::OpenOptionsExt;

    let Some(id) = covenant_envelope_id(id) else {
        return Ok(None);
    };
    let key = home()?;
    let parent = key.parent().ok_or("device key has no parent")?;
    let path = parent.join("sessions").join(format!("{id}.json"));
    // A lifecycle guard creates a lock. This private read only observes the published binding.
    let file = match std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
    {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(err(e)),
    };
    if !file.metadata().map_err(err)?.is_file() {
        return Err("session-invalid: envelope must be a regular file".into());
    }
    let record: Envelope = serde_json::from_reader(file).map_err(err)?;
    if record.id() != id {
        return Err("session-invalid: record key differs".into());
    }
    Ok((record.device == device).then_some(record))
}

/// Require an explicit live envelope on this device without creating or taking over any state.
/// Returns the device DID so a machine-authored effect can name its runner without claiming the
/// session's actor identity.
pub(crate) fn require_live_on_this_device(id: &str) -> Result<String> {
    let id = covenant_envelope_id(id).ok_or_else(|| format!("session-invalid: {id}"))?;
    let key_path = home()?;
    if !key_path
        .parent()
        .is_some_and(|parent| parent.join("sessions").is_dir())
    {
        return Err(format!(
            "session-envelope-absent: {id}: no sessions directory"
        ));
    }
    let device = device_key::DeviceKey::load(&key_path)
        .map_err(err)?
        .did_key();
    let store = Store::shared(&key_path).map_err(err)?;
    let record = store
        .read(id)
        .map_err(err)?
        .ok_or_else(|| format!("session-envelope-absent: {id}"))?;
    Store::require_live(&record).map_err(err)?;
    if record.device != device {
        return Err(format!(
            "session-conflict: {id}: bound to another device key"
        ));
    }
    Ok(device)
}

/// The envelope id behind a covenant namespace. Successor generations store clauses under
/// `<id>/generations/N`, while the durable envelope remains keyed by `<id>`.
pub(crate) fn covenant_envelope_id(scope: &str) -> Option<&str> {
    if envelope::is_envelope_id(scope) {
        return Some(scope);
    }
    let (id, generation) = scope.rsplit_once("/generations/")?;
    (envelope::is_envelope_id(id)
        && generation
            .parse::<u32>()
            .is_ok_and(|generation| generation >= 2))
    .then_some(id)
}

/// Whether two session labels name one session, compared the way the envelope compares them: a
/// successor generation's covenant namespace (`<id>/generations/N`) is the session `<id>`. Labels
/// that are neither form compare as written.
pub(crate) fn same_session(a: &str, b: &str) -> bool {
    match (covenant_envelope_id(a), covenant_envelope_id(b)) {
        (Some(a), Some(b)) => a == b,
        _ => a == b,
    }
}

/// The label `id`'s live generation records its claims under on this device, for the arrival
/// reader (`flow::arrival`): `<id>` for a first generation, `<id>/generations/N` for a successor.
/// `None` when the newest generation's record is no longer live (closed or sealed) or its owner
/// is dead, so its successor has not opened yet and every row of this session is an earlier
/// generation's. A dead owner counts even unclosed: after a workspace restart nothing runs
/// `session gc` before SessionStart, and the resumed session must not read the dead generation's
/// claims as its own. A label already in the generation form
/// names itself. Where the device keeps no envelopes, or the record cannot be read, the session
/// is taken as written: no row is ever called a predecessor's on an unread record.
pub(crate) fn arrival_generation(id: &str) -> Option<String> {
    if id.contains("/generations/") && covenant_envelope_id(id).is_some() {
        return Some(id.to_owned());
    }
    if !envelope::is_envelope_id(id) {
        return Some(id.to_owned());
    }
    let Ok(key) = home() else {
        return Some(id.to_owned());
    };
    if !key.parent().is_some_and(|p| p.join("sessions").is_dir()) {
        return Some(id.to_owned());
    }
    match Store::shared(&key).and_then(|store| store.read(id)) {
        Ok(Some(record)) if !record.is_live() || record.owner_dead(&proc_root()) => None,
        Ok(Some(record)) => Some(record.covenant_session()),
        _ => Some(id.to_owned()),
    }
}

/// Resolve once, validate that destination, and retain it for the facet writer.
/// Existing standalone facet stores remain usable without an envelope.
pub fn live_guard(id: Option<&str>, destination: &Path) -> Result<FacetGuard> {
    let root = git::discover_root(destination)
        .map_err(err)?
        .canonicalize()
        .map_err(err)?;
    let mut guard = FacetGuard { root, _store: None };
    let Some(id) = id else {
        return Ok(guard);
    };
    // Facet stores key records by this label (brit's covenant refs nest a `/` under another
    // session's prefix), so a label an envelope could never have is refused on every device.
    if !envelope::is_envelope_id(id) {
        return Err(format!(
            "session-invalid: {id}: a session id is a simple local name (1–96 characters)"
        ));
    }
    let key = home()?;
    if !key.parent().is_some_and(|p| p.join("sessions").is_dir()) {
        return Ok(guard);
    }
    let store = Store::shared(&key).map_err(err)?;
    if let Some(record) = store
        .binding(id, &session::resolve(), &proc_root())
        .map_err(err)?
    {
        Store::require_live(&record).map_err(err)?;
        if guard.root != record.repository {
            return Err(format!(
                "envelope-checkout-mismatch: {id}: {}",
                guard.root.display()
            ));
        }
    }
    guard._store = Some(store);
    Ok(guard)
}

/// Owner, liveness and device of a binding, for a facet whose store is device-scoped (berth).
/// Unlike [`live_guard`] it never compares checkouts. A device with no envelope directory is a
/// standalone store and reads as unbound.
fn device_scoped_binding(id: &str) -> Result<Option<Envelope>> {
    let key = home()?;
    if !key.parent().is_some_and(|p| p.join("sessions").is_dir()) {
        return Ok(None);
    }
    let store = Store::shared(&key).map_err(err)?;
    let Some(record) = store
        .binding(id, &session::resolve(), &proc_root())
        .map_err(err)?
    else {
        return Ok(None);
    };
    Store::require_live(&record).map_err(err)?;
    // The device key is the one fact `open` re-proposed that is not tied to a checkout.
    if device_key::DeviceKey::load(&persistent_home()?)
        .map_err(err)?
        .did_key()
        != record.device
    {
        return Err(format!(
            "session-conflict: {id}: bound to another device key"
        ));
    }
    Ok(Some(record))
}

fn pins(record: &Envelope) -> Result<BTreeMap<String, String>> {
    let registry = bin_store::Registry::discover().map_err(err)?;
    let mut pins = BTreeMap::new();
    for tool in registry.tools.keys() {
        let store = bin_store::Store::from_environment(tool, &registry).map_err(err)?;
        let status = store
            .status(&record.identity, None, false, &|_| None)
            .map_err(err)?;
        if let Some(cid) = status.session_cid {
            pins.insert(tool.clone(), cid);
        }
    }
    Ok(pins)
}
fn proc_root() -> PathBuf {
    session::proc_root()
}

// Resolve and validate the reference without ever recreating a lost authority store.
fn berth_path(record: &Envelope) -> Result<Option<PathBuf>> {
    let Some(path) = &record.berth_store else {
        return Ok(None);
    };
    let resolved = path.canonicalize().map_err(|e| {
        format!(
            "envelope-berth-unreachable: {}: {}: {e}",
            record.id(),
            path.display()
        )
    })?;
    if resolved != *path || !resolved.is_dir() || std::fs::read_dir(&resolved).is_err() {
        return Err(format!(
            "envelope-berth-unreachable: {}: {}",
            record.id(),
            path.display()
        ));
    }
    Ok(Some(resolved))
}

/// The launcher's lazy open, for a runtime with no start hook. In the bound checkout (or for an
/// unbound session) this is `open`, which also repairs a missing recall continuation. From any
/// other checkout a bound session is left as it is: re-proposing it there would read that
/// repository's roster and refuse a session that is already open.
pub fn open_lazily() -> Result<()> {
    let id = current_id()?;
    let key = home()?;
    let closed = if key.parent().is_some_and(|p| p.join("sessions").is_dir()) {
        Store::shared(&key)
            .map_err(err)?
            .read(&id)
            .map_err(err)?
            .is_some_and(|record| !record.is_live())
    } else {
        false
    };
    // A closed record needs the exclusive opener's successor admission. Ordinary facet
    // validation never performs a takeover and continues to require the current owner.
    if closed {
        return lazily(open_envelope(None, true));
    }
    if let Some(record) = device_scoped_binding(&id)? {
        if root().ok().as_deref() != Some(record.repository.as_path()) {
            return Ok(());
        }
    }
    lazily(open_envelope(None, true))
}

/// A lazy open refused only because the device actor store cannot be read warns and lets the
/// command run: a command that needs no identity is never stopped by it. `epr session open`
/// stays strict, and so does every other failure here.
fn lazily(opened: Result<Envelope>) -> Result<()> {
    match opened {
        Ok(_) => Ok(()),
        Err(error) if error.starts_with(ACTOR_STORE_UNREADABLE) => {
            eprintln!(
                "epr session: warning: this session's envelope was not opened: {error}; \
                 continuing, and epr session open refuses until the store reads"
            );
            Ok(())
        }
        Err(error) => Err(error),
    }
}

/// Berth's store is device-scoped: a lease taken from any checkout, the main one or a linked
/// worktree, belongs to the same envelope. Only an unbound session is opened here, because
/// `open` proposes the current checkout and would refuse a bound one called from a worktree.
// Called before any shared mutation guard: lazy creation and reference binding both
// need the exclusive lock. The caller then takes the shared lock and revalidates.
fn prepare_berth(id: &str, path: &Path) -> Result<u32> {
    if current_id()? != id {
        return Err(format!("envelope-owner-mismatch: {id}"));
    }
    // Refuse an unusable destination before lazy opening can publish a successor.
    let path = path
        .canonicalize()
        .map_err(|e| format!("envelope-berth-unreachable: {id}: {}: {e}", path.display()))?;
    if !path.is_dir() || std::fs::read_dir(&path).is_err() {
        return Err(format!(
            "envelope-berth-unreachable: {id}: {}",
            path.display()
        ));
    }
    open_lazily()?;
    let store = Store::lock(&home()?).map_err(err)?;
    let mut record = store
        .binding(id, &session::resolve(), &proc_root())
        .map_err(err)?
        .ok_or("session is not open")?;
    Store::require_live(&record).map_err(err)?;
    if let Some(original) = berth_path(&record)? {
        if original != path {
            return Err(format!(
                "envelope-berth-mismatch: {id}: {}",
                original.display()
            ));
        }
    } else {
        record.berth_store = Some(path);
        store.save(&record).map_err(err)?;
    }
    Ok(record.generation)
}

/// The checkout a record's shared state is read from: the one it names, or, once that worktree is
/// deleted, the main checkout that held it.
///
/// Covenant notes, the flow log and the berth script belong to the repository, not to one of its
/// worktrees. Only a path under `<main checkout>/.worktrees/` with no `.git` left is read this way
/// (the folder may be gone, or remain with leftover files). Any other missing checkout stays as
/// recorded, so its close still fails and names it.
fn state_root(record: &Envelope) -> PathBuf {
    let recorded = &record.repository;
    let absent = |path: &Path| {
        std::fs::symlink_metadata(path)
            .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
    };
    if absent(&recorded.join(".git")) {
        let main = recorded
            .ancestors()
            .skip(1)
            .find(|path| path.file_name().is_some_and(|name| name == ".worktrees"))
            .and_then(Path::parent)
            .filter(|main| main.join(".git").is_dir());
        if let Some(main) = main {
            return main.to_path_buf();
        }
    }
    recorded.clone()
}

fn berth(record: &Envelope, verb: &str) -> Result<Value> {
    let Some(path) = berth_path(record)? else {
        // No mooring or lease was ever acquired through this envelope.
        return Ok(json!({}));
    };
    let mut command = Command::new("python3");
    let script = state_root(record).join("genesis/agentic/bin/berth");
    if verb == "unmoor" {
        // Close/GC already holds the exclusive lifecycle lock and validated the owner
        // (or proved it dead). Cleanup must not re-enter the live-only public adapter.
        command
            .args([
                "-c",
                "import runpy,sys; b=runpy.run_path(sys.argv[1])['Berth'](); b._unmoor(sys.argv[2]); failures=b.take_release_fold_failures(); print(failures, file=sys.stderr) if failures else None; sys.exit(bool(failures))",
            ])
            .arg(script)
            .arg(record.id());
    } else {
        command.arg(script).args([verb, "--session", record.id()]);
    }
    let output = command
        .env("BERTH_DIR", path)
        // Facet observers must not recursively open while closure holds the lock.
        .env("EPR_BIN", std::env::current_exe().map_err(err)?)
        .env_remove("EPR_SESSION_LAZY")
        .output()
        .map_err(err)?;
    if !output.status.success() {
        return Err(format!(
            "envelope-berth-release: {}: {}{}",
            record.id(),
            String::from_utf8_lossy(&output.stderr),
            if verb == "verify-released" {
                String::from_utf8_lossy(&output.stdout).into_owned()
            } else {
                String::new()
            }
        ));
    }
    if verb == "session-show" {
        serde_json::from_slice(&output.stdout).map_err(err)
    } else {
        Ok(Value::Null)
    }
}
fn claims(record: &Envelope) -> Result<Vec<Value>> {
    if !crate::flow::plane::flows_present(&record.repository) {
        return Ok(vec![]);
    }
    let store = LocalFlowStore::open(&record.repository).map_err(err)?;
    let key = format!("session:{}", record.covenant_session());
    store
        .records()
        .map_err(err)?
        .into_iter()
        .filter_map(|(cid, r)| match r {
            FlowRecord::Commitment(c) if c.resource_spec.classified_as.contains(&key) => Some(
                serde_json::to_value(c)
                    .map(|c| json!({"cid": cid.to_string(), "commitment": c}))
                    .map_err(err),
            ),
            _ => None,
        })
        .collect()
}
/// Read model only: facet data is neither copied into the binding nor treated as new authority.
pub fn view(record: &Envelope) -> Result<Value> {
    let mut current = actor::current_on_device_scoped(
        &record.repository,
        &record.covenant_session(),
        Some(&home()?),
    )
    .map_err(err)?;
    current.session = Some(record.id().to_owned());
    let tier = current
        .claim
        .as_ref()
        .and_then(|c| {
            if c.claimed.starts_with("human:") {
                Some("human".into())
            } else {
                c.claimed.split_once('@').map(|(_, m)| m.to_owned())
            }
        })
        .unwrap_or_else(|| "unknown".into());
    let covenant = covenant::show(&record.repository, record.id(), &record.covenant_session())?;
    Ok(
        json!({"live": record.is_live(), "envelope": record, "berth": berth(record, "session-show")?,
        "claims": claims(record)?, "covenant": covenant, "standing": current,
        "capabilityTier": tier, "recallSession": record.id(), "pinnedTools": pins(record)?}),
    )
}
/// Verify the berth facet is released and save the receipt beside the archive.
fn verify_release(store: &Store, record: &mut Envelope) -> Result<()> {
    if record.release_receipt.is_some() {
        return Ok(());
    }
    // An envelope that never bound a berth store acquired nothing through it.
    if berth_path(record)?.is_some() {
        berth(record, "verify-released")?;
    }
    let receipt = json!({
        "session": record.id(),
        "generation": record.generation,
        "berthStore": record.berth_store,
        "verifiedAt": envelope::now(),
        "verifier": "berth verify-released",
    });
    record.release_receipt = Some(
        store
            .save_record(record.id(), record.generation, "release", &receipt)
            .map_err(err)?,
    );
    store.save(record).map_err(err)?;
    Ok(())
}
mod cleanup;
/// Predecessor history for a restart successor's offer: the sealed view's held clauses,
/// labelled as history. Absent for a first generation or a predecessor that never sealed.
pub(crate) fn predecessor_history(id: &str) -> Result<Option<Value>> {
    let key = home()?;
    if !key.parent().is_some_and(|p| p.join("sessions").is_dir()) {
        return Ok(None);
    }
    let store = Store::shared(&key).map_err(err)?;
    let Some(record) = store.read(id).map_err(err)? else {
        return Ok(None);
    };
    let Some(seal) = record
        .predecessor
        .as_ref()
        .and_then(|p| p.covenant_seal.clone())
    else {
        return Ok(None);
    };
    if record.generation < 2 {
        return Ok(None);
    }
    let view = store
        .read_seal(&seal)
        .ok_or_else(|| format!("envelope-seal-unreadable: {id}: {seal}"))?;
    let clauses: Vec<Value> = view["clauses"]
        .as_array()
        .map(|all| {
            all.iter()
                .filter(|c| c["honoured"] == true)
                .map(|c| json!({"kind": c["kind"], "quote": c["quote"], "cid": c["cid"]}))
                .collect()
        })
        .unwrap_or_default();
    Ok(Some(json!({
        "generation": record.generation - 1,
        "sealCid": seal,
        "clauses": clauses,
    })))
}

/// Hidden verb spawned by `open`: hold one generation's owner lock until its owner is gone.
fn hold(args: &[String]) -> Result<ExitCode> {
    let (mut session, mut generation, mut pid, mut start) = (None, None, None, None);
    let mut i = 0;
    while i < args.len() {
        let value = args.get(i + 1).ok_or("flag needs a value")?;
        match args[i].as_str() {
            "--session" => session = Some(value.clone()),
            "--generation" => generation = Some(value.parse::<u32>().map_err(err)?),
            "--owner-pid" => pid = Some(value.parse::<u32>().map_err(err)?),
            "--owner-start" => start = Some(value.parse::<u64>().map_err(err)?),
            other => return Err(format!("unexpected hold argument {other}")),
        }
        i += 2;
    }
    let session = session.ok_or("--session is required")?;
    if !envelope::is_envelope_id(&session) {
        return Err(format!("session-invalid: {session}"));
    }
    let sessions = Store::sessions_directory(&home()?).map_err(err)?;
    let lock = envelope::holder_lock(
        &sessions,
        &session,
        generation.ok_or("--generation is required")?,
    );
    envelope::hold_owner(
        &lock,
        pid.ok_or("--owner-pid is required")?,
        start.ok_or("--owner-start is required")?,
        &proc_root(),
    )
    .map_err(err)?;
    Ok(ExitCode::SUCCESS)
}

/// Explicit steward retirement of a stranded session, then the ordinary close. It records
/// authorization, never death: `owner_dead` is untouched.
fn retire(args: &[String]) -> Result<ExitCode> {
    let (mut session, mut generation, mut record_cid) = (None, None, None);
    let (mut party, mut quote, mut admit) = (None, None, false);
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--admit-successor" {
            admit = true;
            i += 1;
            continue;
        }
        let value = args.get(i + 1).ok_or("flag needs a value")?.clone();
        match args[i].as_str() {
            "--session" => session = Some(value),
            "--expect-generation" => generation = Some(value.parse::<u32>().map_err(err)?),
            "--expect-record" => record_cid = Some(value),
            "--party" => party = Some(value),
            "--quote" => quote = Some(value),
            other => return Err(format!("unexpected retire argument {other}")),
        }
        i += 2;
    }
    let id = session.ok_or("--session is required")?;
    let generation = generation.ok_or("--expect-generation is required")?;
    let record_cid = record_cid.ok_or("--expect-record is required")?;
    let party = party.ok_or("--party is required")?;
    let quote = quote.ok_or("--quote is required")?;
    if !envelope::is_envelope_id(&id) {
        return Err(format!("session-invalid: {id}"));
    }
    if quote.trim().is_empty() {
        return Err("retire-quote-blank: the steward's words are required".into());
    }
    let key = home()?;
    if !key.parent().is_some_and(|p| p.join("sessions").is_dir()) {
        return Err(format!("session is not open: {id}"));
    }
    // Never lazy-opens the target: only the exclusive lifecycle guard and a plain read.
    let store = Store::lock(&key).map_err(err)?;
    let mut record = store
        .read(&id)
        .map_err(err)?
        .ok_or_else(|| format!("session is not open: {id}"))?;
    if record.generation != generation {
        return Err(format!(
            "envelope-generation-mismatch: {id}: record is generation {}",
            record.generation
        ));
    }
    if store.record_cid(&id).map_err(err)?.as_deref() != Some(record_cid.as_str()) {
        return Err(format!("envelope-record-mismatch: {id}"));
    }
    let actor = current_id()?;
    // The acting session speaks in ITS covenant namespace (its own generation), read under the
    // lifecycle guard already held: a generation-one claim never authorizes a generation-two actor.
    let actor_scope = store
        .read(&actor)
        .map_err(err)?
        .map_or_else(|| actor.clone(), |acting| acting.covenant_session());
    let standing = covenant::steward_standing(&root()?, &actor_scope)?;
    if party != record.steward || standing.as_deref() != Some(party.as_str()) {
        return Err(format!(
            "retire-party-refused: {party} is not the steward of record with standing here \
             (steward {}, standing {})",
            record.steward,
            standing.as_deref().unwrap_or("none")
        ));
    }
    let observed = envelope::admission_proc_root(&proc_root());
    let dead = record.owner_dead(&observed);
    if !dead && record.owner_observably_alive(&observed) {
        return Err(format!(
            "envelope-owner-live: {id}: the owner is alive in this namespace"
        ));
    }
    let (namespace, boot) = envelope::owner_context(&observed);
    let liveness = if dead {
        "dead"
    } else if record.owner_pid_namespace.is_none() || record.owner_boot_id.is_none() {
        "absent"
    } else if namespace != record.owner_pid_namespace || boot != record.owner_boot_id {
        "foreign-namespace"
    } else {
        "unknown"
    };
    let prior = record
        .retirement
        .as_deref()
        .and_then(|cid| store.read_record(&id, generation, "retirement", cid));
    // A recorded retirement that already admits (or was not asked to) stands; otherwise supersede.
    let reuse = prior
        .as_ref()
        .is_some_and(|p| p["party"] == party.as_str() && (!admit || p["admitSuccessor"] == true));
    if !reuse {
        let retirement = json!({
            "session": id,
            "generation": generation,
            "recordCid": record_cid,
            "party": party,
            "quote": quote,
            "actorSession": actor,
            "observedLiveness": liveness,
            "admitSuccessor": admit,
            "supersedes": record.retirement,
            "at": envelope::now(),
        });
        record.retirement = Some(
            store
                .save_record(&id, generation, "retirement", &retirement)
                .map_err(err)?,
        );
        store.save(&record).map_err(err)?;
    }
    let closed = cleanup::close(store, record)?;
    println!("{}", serde_json::to_string_pretty(&closed).map_err(err)?);
    Ok(ExitCode::SUCCESS)
}
/// Command entry point, including observed-owner collection through the explicit close path.
pub fn run(args: &[String]) -> Result<ExitCode> {
    // `epr session stasis ...` is the dialogue-stasis fold; it renders its own output and exits.
    if args.first().map(String::as_str) == Some("stasis") {
        return Ok(crate::session_stasis::run(&args[1..]));
    }
    let verb = args.first().map(String::as_str).unwrap_or("help");
    if args.iter().any(|s| s == "--help") || verb == "help" {
        println!(
            "epr session id|open [--model MODEL]|show|commit-trailers|close [--expect-session ID]|retire|gc [--json]|stasis fold|decide|status"
        );
        return Ok(ExitCode::SUCCESS);
    }
    if verb == "hold" {
        return hold(&args[1..]);
    }
    if verb == "retire" {
        return retire(&args[1..]);
    }
    let mut model = None;
    let mut explicit_session = None;
    let mut berth_store = None;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => {}
            "--session" if matches!(verb, "validate" | "prepare-berth") => {
                i += 1;
                explicit_session = Some(args.get(i).ok_or("--session needs a value")?.clone());
            }
            "--expect-session" if verb == "close" => {
                i += 1;
                explicit_session =
                    Some(args.get(i).ok_or("--expect-session needs a value")?.clone());
            }
            "--store" if verb == "prepare-berth" => {
                i += 1;
                berth_store = Some(PathBuf::from(args.get(i).ok_or("--store needs a value")?));
            }
            "--model" if verb == "open" => {
                i += 1;
                model = Some(args.get(i).ok_or("--model needs a value")?.as_str());
            }
            other => return Err(format!("unexpected session argument {other}")),
        }
        i += 1;
    }
    if verb == "prepare-berth" {
        let generation = prepare_berth(
            &explicit_session.map(Ok).unwrap_or_else(current_id)?,
            &berth_store.ok_or("--store is required")?,
        )?;
        println!("{}", json!({"generation": generation}));
        return Ok(ExitCode::SUCCESS);
    }
    // Internal, output-free validation used by the Python adapter while it holds the
    // same shared lifecycle flock. All owner and seal decisions stay in this lookup.
    if verb == "validate" {
        device_scoped_binding(&explicit_session.map(Ok).unwrap_or_else(current_id)?)?;
        return Ok(ExitCode::SUCCESS);
    }
    if verb == "commit-trailers" {
        let identity = session::resolve();
        let registry = session::registry();
        if registry.runtimes.is_empty() {
            return Err("session attribution unmeasured: runtime registry unavailable".into());
        }
        if matches!(
            identity.source,
            session::Source::None | session::Source::TtyLeader
        ) {
            println!("{}", json!({"status": "not-applicable", "trailers": []}));
            return Ok(ExitCode::SUCCESS);
        }
        let record = device_scoped_binding(&current_id()?)?
            .ok_or("session attribution unmeasured: no mounted envelope")?;
        let trailers = crate::session_attribution::decorate(&record, &registry)?;
        println!("{}", json!({"status": "measured", "trailers": trailers}));
        return Ok(ExitCode::SUCCESS);
    }
    let value = match verb {
        "open" => serde_json::to_value(open(model)?).map_err(err)?,
        "gc" => return cleanup::collect(&home()?, &proc_root()),
        "close" | "show" => {
            let id = current_id()?;
            if explicit_session
                .as_ref()
                .is_some_and(|expected| expected != &id)
            {
                return Err("session close: expected session differs from mounted owner".into());
            }
            let key = home()?;
            let store = if verb == "show" {
                Store::shared(&key)
            } else {
                Store::lock(&key)
            }
            .map_err(err)?;
            let record = store
                .binding(&id, &session::resolve(), &proc_root())
                .map_err(err)?
                .ok_or("session is not open; run epr session open")?;
            if verb == "close" {
                serde_json::to_value(cleanup::close(store, record)?).map_err(err)?
            } else {
                // Joining the ledger and berth can take longer than a lifecycle timeout.
                // Withhold a mixed view if the envelope changed during those reads.
                let before = store.record_cid(&id).map_err(err)?;
                drop(store);
                let value = view(&record)?;
                if Store::shared(&key)
                    .map_err(err)?
                    .record_cid(&id)
                    .map_err(err)?
                    != before
                {
                    return Err("session changed during show; retry session show".into());
                }
                value
            }
        }
        _ => return Err(format!("unknown session command {verb}")),
    };
    println!("{}", serde_json::to_string_pretty(&value).map_err(err)?);
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::ffi::OsString;

    #[test]
    fn successor_covenant_scope_resolves_to_its_envelope() {
        assert_eq!(covenant_envelope_id("session-a"), Some("session-a"));
        assert_eq!(
            covenant_envelope_id("session-a/generations/2"),
            Some("session-a")
        );
        assert_eq!(covenant_envelope_id("session-a/generations/1"), None);
        assert_eq!(covenant_envelope_id("session-a/generations/nope"), None);
    }

    fn env(pairs: &[(&str, &Path)]) -> impl Fn(&str) -> Option<OsString> {
        let map: HashMap<String, OsString> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.as_os_str().to_owned()))
            .collect();
        move |name| map.get(name).cloned()
    }

    /// A laptop-shaped home: `<base>/home/.config/elohim/device/ed25519.seed`, key minted.
    fn laptop() -> (tempfile::TempDir, PathBuf, device_key::DeviceKey) {
        let base = tempfile::tempdir().unwrap();
        let home = base.path().join("home");
        let key_path = home.join(".config/elohim/device/ed25519.seed");
        let key = device_key::DeviceKey::load_or_generate(&key_path).unwrap();
        (base, home, key)
    }

    fn canonical_dir(key: &device_key::DeviceKey) -> PathBuf {
        key.path().parent().unwrap().canonicalize().unwrap()
    }

    fn declare(key: &device_key::DeviceKey, dir: &Path, into: &Path) {
        let declaration =
            device_key::PersistenceDeclaration::sign(key, dir, "2026-11-16T00:00:00Z").unwrap();
        device_key::write_persistence_declaration(into, &declaration).unwrap();
    }

    #[test]
    fn a_durable_home_with_its_own_declaration_is_accepted() {
        let (_base, home, key) = laptop();
        let dir = canonical_dir(&key);
        declare(&key, &dir, &dir);
        let persistence = resolve_persistence_with(&env(&[("HOME", &home)])).unwrap();
        assert_eq!(
            persistence.basis(),
            &PersistenceBasis::DeclaredDurableHome {
                declared_at: "2026-11-16T00:00:00Z".into()
            }
        );
        assert_eq!(persistence.basis().name(), "declared-durable-home");
        assert_eq!(persistence.key(), key.path());
    }

    #[test]
    fn a_home_key_without_a_declaration_names_the_declare_act() {
        let (_base, home, _key) = laptop();
        let refusal = resolve_persistence_with(&env(&[("HOME", &home)])).unwrap_err();
        assert!(
            refusal.starts_with("envelope-persistent-config-required: set XDG_CONFIG_HOME"),
            "{refusal}"
        );
        assert!(
            refusal.contains("epr actor device persistence --declare durable-home"),
            "{refusal}"
        );
    }

    #[test]
    fn an_ephemeral_home_platform_refuses_even_a_valid_declaration() {
        let (_base, home, key) = laptop();
        let id = Path::new("workspace-1234");
        for marker in EPHEMERAL_HOME_MARKERS {
            // Without a declaration: the long-standing remedy, and no declare suggestion.
            let refusal =
                resolve_persistence_with(&env(&[("HOME", &home), (marker, id)])).unwrap_err();
            assert!(
                refusal.starts_with("envelope-persistent-config-required:"),
                "{refusal}"
            );
            assert!(refusal.contains(marker), "{refusal}");
            assert!(!refusal.contains("--declare"), "{refusal}");
        }
        let dir = canonical_dir(&key);
        declare(&key, &dir, &dir);
        for marker in EPHEMERAL_HOME_MARKERS {
            let refusal =
                resolve_persistence_with(&env(&[("HOME", &home), (marker, id)])).unwrap_err();
            assert!(
                refusal.starts_with("envelope-home-ephemeral-platform:"),
                "{refusal}"
            );
        }
        // An empty marker is not a marker.
        let empty = Path::new("");
        assert!(
            resolve_persistence_with(&env(&[("HOME", &home), ("DEVWORKSPACE_ID", empty)])).is_ok()
        );
    }

    #[test]
    fn a_declaration_from_another_device_is_refused() {
        let (_base, home, key) = laptop();
        let (_other_base, _other_home, other) = laptop();
        let dir = canonical_dir(&key);
        // Signed by another device, even naming this directory.
        declare(&other, &dir, &dir);
        let refusal = resolve_persistence_with(&env(&[("HOME", &home)])).unwrap_err();
        assert!(
            refusal.starts_with("envelope-persistence-declaration-invalid:"),
            "{refusal}"
        );
        assert!(refusal.contains("device mismatch"), "{refusal}");
    }

    #[test]
    fn a_declaration_copied_to_another_directory_is_refused() {
        let (base, _home, key) = laptop();
        let original = canonical_dir(&key);
        declare(&key, &original, &original);
        // The same key and its declaration copied into a second home.
        let second = base.path().join("second");
        let copy = second.join(".config/elohim/device");
        std::fs::create_dir_all(&copy).unwrap();
        for name in ["ed25519.seed", device_key::PERSISTENCE_FILE] {
            std::fs::copy(original.join(name), copy.join(name)).unwrap();
        }
        let refusal = resolve_persistence_with(&env(&[("HOME", &second)])).unwrap_err();
        assert!(
            refusal.starts_with("envelope-persistence-declaration-invalid:"),
            "{refusal}"
        );
        assert!(refusal.contains("directory mismatch"), "{refusal}");
    }

    #[test]
    fn a_tampered_declaration_is_refused() {
        let (_base, home, key) = laptop();
        let dir = canonical_dir(&key);
        declare(&key, &dir, &dir);
        let path = device_key::persistence_path(&dir);
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::write(
            &path,
            text.replace("2026-11-16T00:00:00Z", "2020-01-01T00:00:00Z"),
        )
        .unwrap();
        let refusal = resolve_persistence_with(&env(&[("HOME", &home)])).unwrap_err();
        assert!(
            refusal.starts_with("envelope-persistence-declaration-invalid:")
                && refusal.contains("signature does not verify"),
            "{refusal}"
        );
        // An added field is tampering too, and so is a file that does not parse.
        std::fs::write(&path, text.replacen('{', "{\"extra\":1,", 1)).unwrap();
        let refusal = resolve_persistence_with(&env(&[("HOME", &home)])).unwrap_err();
        assert!(refusal.contains("does not parse"), "{refusal}");
    }

    #[test]
    fn an_explicit_mount_outside_home_keeps_its_basis() {
        let (base, home, _key) = laptop();
        let xdg = base.path().join("persistent-config");
        let persistence =
            resolve_persistence_with(&env(&[("HOME", &home), ("XDG_CONFIG_HOME", &xdg)])).unwrap();
        assert_eq!(persistence.basis(), &PersistenceBasis::ExplicitMount);
        assert_eq!(persistence.basis().name(), "explicit-mount");
        assert_eq!(
            persistence.key(),
            xdg.join("elohim/device/ed25519.seed").as_path()
        );
        let seed = base.path().join("mounted/ed25519.seed");
        let persistence = resolve_persistence_with(&env(&[
            ("HOME", &home),
            (device_key::DEVICE_KEY_ENV, &seed),
        ]))
        .unwrap();
        assert_eq!(persistence.basis(), &PersistenceBasis::ExplicitMount);
        assert_eq!(persistence.key(), seed.as_path());
        // A relative XDG_CONFIG_HOME is ignored: the key falls back under $HOME and refuses.
        let refusal = resolve_persistence_with(&env(&[
            ("HOME", &home),
            ("XDG_CONFIG_HOME", Path::new("relative/config")),
        ]))
        .unwrap_err();
        assert!(refusal.starts_with("envelope-persistent-config-required:"));
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_homes_and_keys_resolve_before_the_home_decision() {
        let (base, home, _key) = laptop();
        // An absolute override that is a symlink INTO $HOME is still home storage.
        let alias = base.path().join("alias");
        std::os::unix::fs::symlink(home.join(".config"), &alias).unwrap();
        let refusal =
            resolve_persistence_with(&env(&[("HOME", &home), ("XDG_CONFIG_HOME", &alias)]))
                .unwrap_err();
        assert!(
            refusal.starts_with("envelope-persistent-config-required:"),
            "{refusal}"
        );
        // A $HOME that is itself a symlink resolves too.
        let home_link = base.path().join("home-link");
        std::os::unix::fs::symlink(&home, &home_link).unwrap();
        let refusal = resolve_persistence_with(&env(&[
            ("HOME", &home_link),
            ("XDG_CONFIG_HOME", &home.join(".config")),
        ]))
        .unwrap_err();
        assert!(
            refusal.starts_with("envelope-persistent-config-required:"),
            "{refusal}"
        );
        // An absent key under a home symlink refuses before any state is created.
        let missing = home_link.join("missing/ed25519.seed");
        let refusal = resolve_persistence_with(&env(&[
            ("HOME", &home),
            (device_key::DEVICE_KEY_ENV, &missing),
        ]))
        .unwrap_err();
        assert!(
            refusal.starts_with("envelope-persistent-config-required:"),
            "{refusal}"
        );
        assert!(!home.join("missing").exists());
        // A declaration is read from the RESOLVED directory, so one reached through the alias
        // verifies against the canonical directory it was signed for.
        let key = device_key::DeviceKey::load(&alias.join("elohim/device/ed25519.seed")).unwrap();
        let dir = home.join(".config/elohim/device").canonicalize().unwrap();
        declare(&key, &dir, &dir);
        let persistence =
            resolve_persistence_with(&env(&[("HOME", &home), ("XDG_CONFIG_HOME", &alias)]))
                .unwrap();
        assert!(matches!(
            persistence.basis(),
            PersistenceBasis::DeclaredDurableHome { .. }
        ));
    }
}
