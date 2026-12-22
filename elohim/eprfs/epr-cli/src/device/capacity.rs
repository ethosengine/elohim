//! Bounded local capacity and build-role reporting for `epr device status`.
//!
//! The build role is device-local operational state. It is not part of a runtime manifest, does
//! not cross to peers, and confers no placement or carry authority.
//!
//! What this device offers to work carried for others is declared in its own file beside it,
//! `device-offer.json`: a share of the governing limit, in parts per thousand, and whether the
//! device is always on or sometimes on. It is a separate file, never a field of `build-role.json`,
//! so no `epr` that predates it reads it, and nothing in it can change whether this device builds
//! (`epr bin follow` reads `build-role.json` only). The declaration is device-private and never
//! crosses as a record; only its effect, the offered capacity (`ark_core::share::offer`), may later
//! reach a peer through the placement posture.

use super::arrival::ToolchainFact;
use ark_core::share::Share;
use elohim_device_runtime::layout::DeviceLayout;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, ExitCode, Output, Stdio},
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant},
};

const BUILD_ROLE_FILE: &str = "build-role.json";
const OFFER_FILE: &str = "device-offer.json";
const STATUS_BUDGET: Duration = Duration::from_secs(2);
const WOULD_BUDGET: Duration = Duration::from_secs(10);

#[cfg(test)]
const BUILD_ROLE_SCHEMA: &str = include_str!("build-role.schema.json");
#[cfg(test)]
const OFFER_SCHEMA: &str = include_str!("device-offer.schema.json");

/// This device's local participation declaration. Carry activation remains a separate expiring
/// switch; these values never elect the device to run work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BuildRole {
    Builder,
    Carrier,
    Neither,
}

/// Whether the device is always on or sometimes on: mechanical facts about the device, not ranks.
/// Undeclared is its own state and is never read as always-on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Availability {
    AlwaysOn,
    SometimesOn,
}

impl Availability {
    fn word(self) -> &'static str {
        match self {
            Self::AlwaysOn => "always-on",
            Self::SometimesOn => "sometimes-on",
        }
    }
}

/// The independently versioned record beside the device key and layout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BuildRoleRecord {
    pub version: u32,
    pub role: BuildRole,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<String>,
}

/// What this device offers to carried work, in its own file (`device-offer.json`) beside the
/// build role. Every field but the version is optional; an absent field is undeclared.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeviceOfferRecord {
    pub version: u32,
    /// The share of the governing limit offered to carried work, in parts per thousand (0 to
    /// 1000). Read wide so an out-of-range value is refused by validation with its own reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub share_per_mille: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub availability: Option<Availability>,
}

/// The offered capacity as status shows it on this device. `null` for a resource is unknown,
/// never zero. Display-only: `Serialize`, never read back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OfferView {
    pub memory_bytes: Option<u64>,
    pub cpu_millis: Option<u32>,
    pub pids: Option<u32>,
    /// A governing limit under the offer may hide a tighter one unseen.
    pub incomplete: bool,
}

/// The one local capacity reading attached to the capacity status line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Capacity {
    pub cargo_pool: Option<PathBuf>,
    pub cargo_pool_present: bool,
    pub cargo_pool_free_bytes: Option<u64>,
    pub toolchain_pin: Option<String>,
    pub toolchain_installed: Option<bool>,
    /// The GOVERNING processor count (the limit chain's tightest known cpu limit, whole cores);
    /// the machine's own count stays visible as `limits.hard.cores`.
    pub cores: Option<usize>,
    /// The GOVERNING memory limit in bytes; the machine's `MemTotal` is `limits.hard.memoryBytes`.
    pub memory_bytes: Option<u64>,
    /// The limit chain as shown on this device. Display-only: never read back (see
    /// `limits_view`), so a deserialized capacity carries none.
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub limits: Option<super::limits_view::LimitsView>,
    pub container_runtime: Option<String>,
    pub build_role: Option<BuildRole>,
    pub role_until: Option<String>,
    /// The declared share in parts per thousand; `null` is undeclared (which offers nothing).
    #[serde(default)]
    pub share_per_mille: Option<u16>,
    /// The declared availability; `null` is undeclared, never read as always-on.
    #[serde(default)]
    pub availability: Option<Availability>,
    /// What the declared share offers to carried work. Display-only, never read back; absent when
    /// the record could not be read or the reading timed out.
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub offer: Option<OfferView>,
    pub does_not_build: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timed_out: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role_error: Option<String>,
    /// Why `device-offer.json` could not be read; it is then read as nothing offered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offer_error: Option<String>,
}

impl Capacity {
    pub(super) fn line(&self) -> String {
        let pool = match (&self.cargo_pool, self.cargo_pool_free_bytes) {
            (Some(path), Some(free)) if self.cargo_pool_present => {
                format!("pool present {} free {free} bytes", path.display())
            }
            (Some(path), _) if self.cargo_pool_present => {
                format!("pool present {} free bytes unknown", path.display())
            }
            (Some(path), _) if self.timed_out.is_some() => {
                format!("pool {} presence and free bytes unknown", path.display())
            }
            (Some(path), _) => format!("pool absent {} free 0 bytes", path.display()),
            (None, _) => "pool absent (nothing names it) free 0 bytes".into(),
        };
        let rust = match (&self.toolchain_pin, self.toolchain_installed) {
            (None, _) => "rust pin absent".into(),
            (Some(pin), Some(true)) => format!("rust {pin} installed"),
            (Some(pin), Some(false)) => format!("rust {pin} not installed"),
            (Some(pin), None) => format!("rust {pin} installation unknown"),
        };
        let cores = self.cores.map_or_else(
            || "cores unknown".into(),
            |n| format!("governing {n} cores"),
        );
        let memory = self.memory_bytes.map_or_else(
            || "memory unknown".into(),
            |bytes| format!("governing memory {bytes} bytes"),
        );
        let runtime = self.container_runtime.as_ref().map_or_else(
            || "container runtime absent or unknown".into(),
            |name| format!("container runtime {name}"),
        );
        let role = if let Some(error) = &self.role_error {
            format!("role unreadable: {error}")
        } else {
            match (self.build_role, self.role_until.as_deref()) {
                (None, _) => "role undeclared".into(),
                (Some(BuildRole::Builder), Some(until)) => {
                    let expired = chrono::DateTime::parse_from_rfc3339(until)
                        .is_ok_and(|date| date <= chrono::Utc::now());
                    if expired {
                        format!("role builder, expired {until}: declare again")
                    } else {
                        format!("role builder until {until}")
                    }
                }
                (Some(BuildRole::Builder), None) => {
                    "role builder (invalid: no until): declare again".into()
                }
                (Some(BuildRole::Carrier), _) => {
                    "role carrier (eligibility only; expiring carry switch decides opt-in)".into()
                }
                (Some(BuildRole::Neither), _) => "role neither; does not build".into(),
            }
        };
        let mut fields = vec![pool, rust, cores, memory, runtime, role];
        if self.timed_out.is_none() {
            fields.push(self.offer_words());
            fields.push(
                self.availability
                    .map_or("availability undeclared", Availability::word)
                    .into(),
            );
        }
        if let Some(stage) = &self.timed_out {
            fields.push(format!("timed out after 2s while reading {stage}"));
        }
        fields.join(" · ")
    }

    /// The share and what it offers to carried work, in one field of the capacity line.
    fn offer_words(&self) -> String {
        if let Some(error) = &self.offer_error {
            return format!("offer unreadable: {error}; offers nothing to carried work");
        }
        let Some(share) = self.share_per_mille else {
            return "share undeclared; offers nothing to carried work".into();
        };
        if share == 0 {
            return "share 0/1000; offers nothing to carried work".into();
        }
        let Some(offer) = &self.offer else {
            return format!("share {share}/1000; offer unknown");
        };
        let amount = |value: Option<u64>, unit: &str| {
            value.map_or_else(|| "unknown".into(), |value| format!("{value}{unit}"))
        };
        let mut words = format!(
            "share {share}/1000 offers memory {}, cpu {}, pids {} to carried work",
            amount(offer.memory_bytes, " bytes"),
            amount(offer.cpu_millis.map(u64::from), " millis"),
            amount(offer.pids.map(u64::from), ""),
        );
        if offer.incomplete {
            words.push_str(" (incomplete: a tighter limit may exist unseen)");
        }
        words
    }

    fn timed_out(layout: Option<&DeviceLayout>, toolchain: &ToolchainFact, stage: String) -> Self {
        Self {
            cargo_pool: layout
                .and_then(DeviceLayout::cargo_pool)
                .map(Path::to_owned),
            cargo_pool_present: false,
            cargo_pool_free_bytes: None,
            toolchain_pin: toolchain.pin.clone(),
            toolchain_installed: toolchain.installed,
            cores: None,
            memory_bytes: None,
            limits: None,
            container_runtime: None,
            build_role: None,
            role_until: None,
            share_per_mille: None,
            availability: None,
            offer: None,
            does_not_build: false,
            timed_out: Some(stage),
            role_error: None,
            offer_error: None,
        }
    }
}

fn status_budget() -> Duration {
    test_budget("EPR_STATUS_TIMEOUT_MS", STATUS_BUDGET)
}

fn would_budget() -> Duration {
    test_budget("EPR_WOULD_TIMEOUT_MS", WOULD_BUDGET)
}

/// A budget as the forecast says it: whole seconds when it is whole (`10s`), else milliseconds.
fn budget_label(budget: Duration) -> String {
    if budget.subsec_millis() == 0 {
        format!("{}s", budget.as_secs())
    } else {
        format!("{}ms", budget.as_millis())
    }
}

fn test_budget(name: &str, default: Duration) -> Duration {
    if std::env::var_os("EPR_UNDER_TEST").is_none() {
        return default;
    }
    std::env::var(name)
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .map(Duration::from_millis)
        .unwrap_or(default)
}

/// Status owns one two-second budget for statvfs, proc reads, PATH checks and the role record.
/// Synchronous filesystem calls cannot be cancelled, so an expired worker is detached and its
/// late answer is discarded; the status reader itself returns at the deadline.
///
/// The limit chain is carried in its path-free summary form unless `detail` asks for the full
/// chain with each level's source path (only `epr device status --limits` does): `Capacity` is
/// `Serialize`, so a caller that forgets to reduce it must not publish a cgroup path.
pub(super) fn observe_bounded(
    layout: Option<&DeviceLayout>,
    toolchain: &ToolchainFact,
    detail: LimitsDetail,
) -> Capacity {
    observe_bounded_for(
        layout,
        toolchain,
        detail,
        status_budget(),
        #[cfg(test)]
        None,
    )
}

/// Whether status carries the limit chain's per-level detail, cgroup paths included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LimitsDetail {
    /// The path-free summary: where each limit sits by kind and enforcer only. The default.
    Summary,
    /// The full chain with each level's source path: device-local diagnostic detail.
    WithPaths,
}

fn observe_bounded_for(
    layout: Option<&DeviceLayout>,
    toolchain: &ToolchainFact,
    detail: LimitsDetail,
    budget: Duration,
    #[cfg(test)] stall_at: Option<&'static str>,
) -> Capacity {
    // The test measures the timeout at a named operation. Scheduling and earlier
    // filesystem reads must not consume its budget. Bound both rendezvous waits.
    #[cfg(test)]
    const SYNC_LIMIT: Duration = Duration::from_secs(10);
    #[cfg(test)]
    let (arrived, ready) = mpsc::channel();
    #[cfg(test)]
    let (release, resume) = mpsc::channel();
    let layout = layout.cloned();
    let toolchain = toolchain.clone();
    let fallback_layout = layout.clone();
    let fallback_toolchain = toolchain.clone();
    let host_root = host_root(&|name| std::env::var(name).ok());
    let path = std::env::var("PATH").ok();
    let stage = Arc::new(Mutex::new("capacity inputs"));
    let worker_stage = Arc::clone(&stage);
    let (send, receive) = mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("device-capacity".into())
        .spawn(move || {
            let set_stage = |name| {
                if let Ok(mut current) = worker_stage.lock() {
                    *current = name;
                }
                #[cfg(test)]
                if stall_at == Some(name) {
                    arrived.send(()).expect("capacity test is waiting");
                    resume
                        .recv_timeout(SYNC_LIMIT)
                        .expect("capacity test did not release the worker");
                }
            };
            let capacity = observe_values(
                layout.as_ref(),
                &toolchain,
                host_root.as_deref(),
                path.as_deref(),
                detail,
                &set_stage,
            );
            let _ = send.send(capacity);
        });
    if let Err(error) = spawned {
        return Capacity::timed_out(
            fallback_layout.as_ref(),
            &fallback_toolchain,
            format!("capacity worker: {error}"),
        );
    }
    #[cfg(test)]
    if stall_at.is_some() {
        ready
            .recv_timeout(SYNC_LIMIT)
            .expect("capacity worker did not reach the requested stage");
    }
    match receive.recv_timeout(budget) {
        Ok(capacity) => capacity,
        Err(_) => {
            let current = stage
                .lock()
                .map(|value| (*value).to_owned())
                .unwrap_or_else(|_| "capacity inputs".into());
            #[cfg(test)]
            if stall_at.is_some() {
                release
                    .send(())
                    .expect("capacity worker left before timeout");
            }
            Capacity::timed_out(fallback_layout.as_ref(), &fallback_toolchain, current)
        }
    }
}

/// A filesystem root the limit chain is sensed under, for fixture tests; otherwise `/`.
/// Admission sizes by these numbers, so a stray `EPR_HOST_ROOT` outside a test run is ignored
/// (the `EPR_UNDER_TEST=1` convention `device-runtime`'s `admission_proc_root` follows).
pub(super) fn host_root(env: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    if env("EPR_UNDER_TEST").as_deref() == Some("1") {
        env("EPR_HOST_ROOT")
    } else {
        None
    }
}

#[cfg(test)]
fn observe(
    layout: Option<&DeviceLayout>,
    toolchain: &ToolchainFact,
    env: &dyn Fn(&str) -> Option<String>,
) -> Capacity {
    observe_values(
        layout,
        toolchain,
        host_root(env).as_deref(),
        env("PATH").as_deref(),
        LimitsDetail::WithPaths,
        &|_| {},
    )
}

fn observe_values(
    layout: Option<&DeviceLayout>,
    toolchain: &ToolchainFact,
    host_root: Option<&str>,
    path: Option<&str>,
    detail: LimitsDetail,
    stage: &dyn Fn(&'static str),
) -> Capacity {
    let cargo_pool = layout
        .and_then(DeviceLayout::cargo_pool)
        .map(Path::to_owned);
    stage("statvfs");
    let cargo_pool_present = cargo_pool.as_deref().is_some_and(Path::is_dir);
    let cargo_pool_free_bytes = cargo_pool
        .as_deref()
        .filter(|_| cargo_pool_present)
        .and_then(|path| rustix::fs::statvfs(path).ok())
        .map(|stat| stat.f_bavail.saturating_mul(stat.f_frsize));

    stage("limit chain");
    // The one reader the ark supervisor shares: the machine's reported numbers stay visible as
    // `hard`, and admission reads the governing ones (the tightest known limit in the chain).
    let chain = match host_root {
        None => elohim_device_runtime::limits::sense(),
        Some(root) => {
            elohim_device_runtime::limits::sense_with(&elohim_device_runtime::limits::Probe {
                root: Path::new(root),
                env: &|_| None,
                parallelism: None,
            })
        }
    };
    let cores = chain
        .governing
        .cores()
        .and_then(|cores| usize::try_from(cores).ok());
    let memory_bytes = chain.governing.memory.map(|memory| memory.value);
    // Path-free unless the caller asked for the chain's detail (`--limits`).
    let view = super::limits_view::LimitsView::from(&chain);
    let limits = Some(match detail {
        LimitsDetail::Summary => view.into_summary(),
        LimitsDetail::WithPaths => view,
    });

    stage("PATH checks");
    let container_runtime = path.and_then(runtime_on_path);

    stage("build-role.json");
    let role = layout
        .and_then(|layout| layout.config_dir().ok())
        .map(read_build_role)
        .transpose()
        .map(Option::flatten);
    let (record, role_error) = match role {
        Ok(record) => (record, None),
        Err(error) => (None, Some(error)),
    };
    let build_role = record.as_ref().map(|record| record.role);

    stage("device-offer.json");
    // Independent of the role. An unreadable offer is read as nothing offered, and is said.
    let (declared, offer_error) = match layout.map(DeviceLayout::config_dir) {
        Some(Ok(config_dir)) => match read_offer(config_dir) {
            Ok(declared) => (declared, None),
            Err(error) => (None, Some(error)),
        },
        Some(Err(_)) | None => (None, None),
    };
    // Validation already refused an out-of-range share, so the conversion cannot fail here.
    let share = declared
        .as_ref()
        .and_then(|declared| declared.share_per_mille)
        .and_then(|share| Share::try_from(share).ok());
    let availability = declared.as_ref().and_then(|declared| declared.availability);
    let offered = ark_core::share::offer(&chain.governing, share);
    let offer = Some(OfferView {
        memory_bytes: offered.memory_bytes.map(|offered| offered.value),
        cpu_millis: offered.cpu_millis.map(|offered| offered.value),
        pids: offered.pids.map(|offered| offered.value),
        incomplete: offered.incomplete(),
    });
    let role_until = record.and_then(|record| record.until);
    Capacity {
        cargo_pool,
        cargo_pool_present,
        cargo_pool_free_bytes,
        toolchain_pin: toolchain.pin.clone(),
        toolchain_installed: toolchain.installed,
        cores,
        memory_bytes,
        limits,
        container_runtime,
        build_role,
        role_until,
        share_per_mille: share.map(Share::get),
        availability,
        offer,
        does_not_build: build_role == Some(BuildRole::Neither),
        timed_out: None,
        role_error,
        offer_error,
    }
}

fn runtime_on_path(path: &str) -> Option<String> {
    std::env::split_paths(path).find_map(|dir| {
        ["podman", "docker"].into_iter().find_map(|name| {
            let candidate = dir.join(name);
            is_executable(&candidate).then(|| name.to_owned())
        })
    })
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

fn validate_build_role(record: &BuildRoleRecord) -> Result<(), String> {
    if record.version != 1 {
        return Err(format!(
            "build role version {} is unsupported; expected 1",
            record.version
        ));
    }
    match (record.role, record.until.as_deref()) {
        (BuildRole::Builder, Some(until)) => {
            chrono::DateTime::parse_from_rfc3339(until)
                .map_err(|error| format!("build role until must be RFC3339: {error}"))?;
        }
        (BuildRole::Builder, None) => {
            return Err("builder is a standing commitment and needs an until time".into());
        }
        (BuildRole::Carrier, Some(_)) => {
            return Err(
                "carrier expiry belongs to the held-tool-watch carry switch, not build-role.json"
                    .into(),
            );
        }
        (BuildRole::Neither, Some(_)) => {
            return Err("neither carries no standing commitment".into());
        }
        (BuildRole::Carrier | BuildRole::Neither, None) => {}
    }
    Ok(())
}

/// The role `epr bin follow` acts on, read from the same record, with the same validation, that
/// `epr device status` reports. The error is the warning fragment for state that cannot currently
/// declare a role; callers preserve the historical build fallback in that case.
pub(crate) fn follow_build_role(bytes: &[u8]) -> Result<BuildRole, String> {
    let record: BuildRoleRecord =
        serde_json::from_slice(bytes).map_err(|error| format!("unreadable: {error}"))?;
    validate_build_role(&record).map_err(|error| format!("unreadable: {error}"))?;
    match (record.role, record.until.as_deref()) {
        (BuildRole::Builder, Some(until)) => {
            let current = chrono::DateTime::parse_from_rfc3339(until)
                .map_err(|error| format!("unreadable: {error}"))?;
            if current <= chrono::Utc::now() {
                Err(format!("builder expired {until}"))
            } else {
                Ok(BuildRole::Builder)
            }
        }
        (role, _) => Ok(role),
    }
}

/// The local build-role file's path under the device config directory.
pub(crate) fn build_role_path(config_dir: &Path) -> PathBuf {
    config_dir.join(BUILD_ROLE_FILE)
}

fn read_build_role(config_dir: &Path) -> Result<Option<BuildRoleRecord>, String> {
    let path = config_dir.join(BUILD_ROLE_FILE);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };
    let record: BuildRoleRecord =
        serde_json::from_slice(&bytes).map_err(|error| format!("{}: {error}", path.display()))?;
    validate_build_role(&record)?;
    Ok(Some(record))
}

fn write_build_role(config_dir: &Path, record: &BuildRoleRecord) -> Result<PathBuf, String> {
    validate_build_role(record)?;
    write_atomic(config_dir, BUILD_ROLE_FILE, "build role", record)
}

/// Write `record` to `config_dir/file`: a temporary file, fsync, rename, then the directory fsync.
pub(super) fn write_atomic(
    config_dir: &Path,
    file: &str,
    what: &str,
    record: &impl Serialize,
) -> Result<PathBuf, String> {
    fs::create_dir_all(config_dir)
        .map_err(|error| format!("create {}: {error}", config_dir.display()))?;
    let path = config_dir.join(file);
    let mut bytes = serde_json::to_vec_pretty(record).map_err(|error| error.to_string())?;
    bytes.push(b'\n');
    let mut temporary = tempfile::NamedTempFile::new_in(config_dir)
        .map_err(|error| format!("create temporary {what}: {error}"))?;
    temporary
        .write_all(&bytes)
        .and_then(|()| temporary.as_file().sync_all())
        .map_err(|error| format!("write temporary {what}: {error}"))?;
    temporary
        .persist(&path)
        .map_err(|error| format!("replace {}: {}", path.display(), error.error))?;
    fs::File::open(config_dir)
        .and_then(|directory| directory.sync_all())
        .map_err(|error| format!("fsync {}: {error}", config_dir.display()))?;
    Ok(path)
}

/// What is wrong with a record, without naming the file: each caller names it once.
fn validate_offer(record: &DeviceOfferRecord) -> Result<(), String> {
    if record.version != 1 {
        return Err(format!(
            "version {} is unsupported; expected 1",
            record.version
        ));
    }
    if let Some(share) = record.share_per_mille {
        Share::try_from(share).map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// The device's offer declaration; `Ok(None)` when it declared none. Every error names the file.
pub(crate) fn read_offer(config_dir: &Path) -> Result<Option<DeviceOfferRecord>, String> {
    let path = config_dir.join(OFFER_FILE);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };
    let record: DeviceOfferRecord =
        serde_json::from_slice(&bytes).map_err(|error| format!("{}: {error}", path.display()))?;
    validate_offer(&record).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(Some(record))
}

pub(crate) fn write_offer(
    config_dir: &Path,
    record: &DeviceOfferRecord,
) -> Result<PathBuf, String> {
    validate_offer(record).map_err(|error| format!("{OFFER_FILE}: {error}"))?;
    write_atomic(config_dir, OFFER_FILE, "device offer", record)
}

/// What one `offer` call names. A field left unnamed keeps the device's current value;
/// `Some(None)` is an explicit `undeclared`.
#[derive(Debug, Default, PartialEq, Eq)]
struct OfferDeclaring {
    share: Option<Option<u64>>,
    availability: Option<Option<Availability>>,
}

fn parse_offer(args: &[String]) -> Result<OfferDeclaring, String> {
    let mut declaring = OfferDeclaring::default();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--share" => {
                let value = iter
                    .next()
                    .ok_or("--share needs parts per thousand, 0 to 1000, or undeclared")?;
                declaring.share = Some(match value.as_str() {
                    "undeclared" => None,
                    number => {
                        let share = number.parse::<u64>().map_err(|_| {
                            format!(
                                "--share {number} is not a whole number of parts per thousand \
                                 (0 to 1000), or undeclared"
                            )
                        })?;
                        Share::try_from(share).map_err(|error| error.to_string())?;
                        Some(share)
                    }
                })
            }
            "--availability" => {
                let value = iter
                    .next()
                    .ok_or("--availability needs always-on, sometimes-on or undeclared")?;
                declaring.availability = Some(match value.as_str() {
                    "always-on" => Some(Availability::AlwaysOn),
                    "sometimes-on" => Some(Availability::SometimesOn),
                    "undeclared" => None,
                    other => {
                        return Err(format!(
                            "--availability {other} is unknown; always-on, sometimes-on or \
                             undeclared"
                        ))
                    }
                })
            }
            other => {
                return Err(format!(
                    "unexpected offer argument {other}; offer takes --share and --availability"
                ))
            }
        }
    }
    Ok(declaring)
}

/// The record a call writes: what it names, over what the device declared before.
fn declare_offer(
    current: Option<DeviceOfferRecord>,
    declaring: OfferDeclaring,
) -> DeviceOfferRecord {
    let current = current.unwrap_or_default();
    DeviceOfferRecord {
        version: 1,
        share_per_mille: declaring.share.unwrap_or(current.share_per_mille),
        availability: declaring.availability.unwrap_or(current.availability),
    }
}

/// The device config directory this device's own verbs write, after the same roster-standing
/// check `build-role` makes. There is deliberately no root argument.
fn standing_config_dir(what: &str) -> Result<PathBuf, String> {
    let here = std::env::current_dir().map_err(|error| error.to_string())?;
    let root = crate::git::checkout(&here).unwrap_or(here);
    let key = crate::device_key::resolve_path().map_err(|error| error.to_string())?;
    match crate::actor::device_state_read_only(&root, &key) {
        crate::actor::DeviceState::Standing(_) => {}
        crate::actor::DeviceState::RootContested(_) => {
            return Err(format!(
                "this device's roster standing is contested; {what} not written"
            ))
        }
        crate::actor::DeviceState::Unwitnessed => {
            return Err(format!(
                "this device has no roster standing in this checkout; bind it before declaring \
                 {what}"
            ))
        }
    }
    key.parent()
        .map(Path::to_owned)
        .ok_or_else(|| "device key has no parent config directory".into())
}

/// Declare this device's role. There is deliberately no root argument: the key and current
/// checkout's roster standing identify the only device this command may change.
pub(super) fn run_build_role(args: &[String]) -> Result<ExitCode, String> {
    let mut role = None;
    let mut until = None;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "builder" | "carrier" | "neither" if role.is_none() => role = Some(arg.as_str()),
            "--until" => {
                until = Some(
                    iter.next()
                        .ok_or("--until needs an RFC3339 time")?
                        .to_owned(),
                )
            }
            other => {
                return Err(format!(
                    "unexpected build-role argument {other}; no --root is accepted"
                ))
            }
        }
    }
    let role = match role {
        Some("builder") => BuildRole::Builder,
        Some("carrier") => BuildRole::Carrier,
        Some("neither") => BuildRole::Neither,
        _ => return Err("build-role needs builder, carrier or neither".into()),
    };
    let record = BuildRoleRecord {
        version: 1,
        role,
        until,
    };
    validate_build_role(&record)?;
    let config_dir = standing_config_dir("a build role")?;
    let path = write_build_role(&config_dir, &record)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&record).map_err(|error| error.to_string())?
    );
    eprintln!("build role written atomically to {}", path.display());
    Ok(ExitCode::SUCCESS)
}

/// Declare what this device offers to carried work, independent of its role. With no arguments it
/// prints the current declaration and writes nothing. A call that names both fields replaces an
/// unreadable file; one that keeps a field cannot, and says how to replace it.
pub(super) fn run_offer(args: &[String]) -> Result<ExitCode, String> {
    let declaring = parse_offer(args)?;
    if declaring == OfferDeclaring::default() {
        let key = crate::device_key::resolve_path().map_err(|error| error.to_string())?;
        let config_dir = key
            .parent()
            .ok_or("device key has no parent config directory")?;
        let current = read_offer(config_dir)?.unwrap_or(DeviceOfferRecord {
            version: 1,
            ..DeviceOfferRecord::default()
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&current).map_err(|error| error.to_string())?
        );
        return Ok(ExitCode::SUCCESS);
    }
    let config_dir = standing_config_dir("an offer")?;
    let current = match read_offer(&config_dir) {
        Ok(current) => current,
        Err(_) if declaring.share.is_some() && declaring.availability.is_some() => None,
        Err(error) => {
            return Err(format!(
                "the current offer is unreadable: {error}; name both --share and --availability \
                 to replace it"
            ))
        }
    };
    let record = declare_offer(current, declaring);
    let path = write_offer(&config_dir, &record)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&record).map_err(|error| error.to_string())?
    );
    eprintln!("device offer written atomically to {}", path.display());
    Ok(ExitCode::SUCCESS)
}

enum CommandAnswer {
    Done(Output),
    TimedOut,
}

fn command_until(command: &mut Command, deadline: Instant) -> Result<CommandAnswer, String> {
    match crate::host_link::bounded_output(command, deadline).map_err(|error| error.to_string())? {
        crate::host_link::Bounded::Done(output) => Ok(CommandAnswer::Done(output)),
        crate::host_link::Bounded::Expired => Ok(CommandAnswer::TimedOut),
        crate::host_link::Bounded::TooLarge => {
            Err("selection command wrote more than 4 MiB".into())
        }
    }
}

fn push_changed_files(
    root: &Path,
    target: &str,
    tip: &str,
    deadline: Instant,
) -> Result<CommandAnswer, String> {
    let script = root.join("genesis/orchestrator/push-changed-files.sh");
    let script = script
        .to_str()
        .ok_or_else(|| format!("{} is not UTF-8", script.display()))?;
    let mut command = crate::process::build_command("bash", &[script, target, tip], root, &[]);
    command.envs(crate::git::trust_env(root));
    command_until(&mut command, deadline)
}

fn gate_selection(
    root: &Path,
    changed: Vec<u8>,
    deadline: Instant,
) -> Result<CommandAnswer, String> {
    let root = root.to_owned();
    let stall_input = std::env::var_os("EPR_UNDER_TEST").is_some()
        && std::env::var_os("EPR_WOULD_STALL_INPUT").is_some();
    let (send, receive) = mpsc::channel();
    std::thread::Builder::new()
        .name("device-would-selection".into())
        .spawn(move || {
            let answer = (|| {
                if stall_input {
                    std::thread::sleep(WOULD_BUDGET);
                }
                let runner = root.join("genesis/orchestrator/gate-runner.mjs");
                let mut input = tempfile::NamedTempFile::new().map_err(|error| {
                    format!("forecast error creating changed-file input: {error}")
                })?;
                input
                    .write_all(&changed)
                    .and_then(|()| input.flush())
                    .map_err(|error| {
                        format!("forecast error writing changed-file input: {error}")
                    })?;
                let stdin = input.reopen().map_err(|error| {
                    format!("forecast error reopening changed-file input: {error}")
                })?;
                let runner_text = runner
                    .to_str()
                    .ok_or_else(|| format!("forecast error: {} is not UTF-8", runner.display()))?;
                let mut command = crate::process::build_command(
                    "node",
                    &[
                        runner_text,
                        "--changed-file-list",
                        "--names",
                        "--order",
                        "cost",
                    ],
                    &root,
                    &[],
                );
                command
                    .env("GATE_ROOT", &root)
                    .stdin(Stdio::from(stdin))
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped());
                command_until(&mut command, deadline)
            })();
            let _ = send.send(answer);
        })
        .map_err(|error| format!("forecast error starting gate selection worker: {error}"))?;

    match receive.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        Ok(answer) => answer,
        Err(mpsc::RecvTimeoutError::Timeout) => Ok(CommandAnswer::TimedOut),
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            Err("forecast error: gate selection worker stopped without an answer".into())
        }
    }
}

/// Forecast the gate names selected by the same changed-file range shape the pre-push hook uses:
/// destination-to-tip, with the merge-base form against origin/dev only when that cannot be read.
pub(super) fn would_run(
    root: &Path,
    tip: &str,
    target: &str,
    capacity: Option<&Capacity>,
) -> Vec<String> {
    // One deadline covers the changed-file read and gate selection together.
    let budget = would_budget();
    let deadline = Instant::now() + budget;
    let after = budget_label(budget);
    let mut lines = vec![
        "FORECAST".into(),
        "selection only; reuse, attestation and hand-over can change what runs".into(),
        capacity.map_or_else(
            || "capacity: unavailable".into(),
            |capacity| format!("capacity: {}", capacity.line()),
        ),
    ];
    if capacity.is_none() {
        lines.push("forecast error: device capacity could not be read".into());
        return lines;
    }
    let changed = match push_changed_files(root, target, tip, deadline) {
        Err(error) => {
            lines.push(format!(
                "forecast error while reading changed files: {error}"
            ));
            return lines;
        }
        Ok(CommandAnswer::TimedOut) => {
            lines.push(format!(
                "timed out after {after} while reading the push changed-file range"
            ));
            return lines;
        }
        Ok(CommandAnswer::Done(output))
            if output.status.success() || output.status.code() == Some(3) =>
        {
            output.stdout
        }
        Ok(CommandAnswer::Done(output)) => {
            let detail = String::from_utf8_lossy(&output.stderr);
            let detail = detail.trim();
            lines.push(if detail.is_empty() {
                format!(
                    "changed-file range unreadable (exit {})",
                    output
                        .status
                        .code()
                        .map_or_else(|| "signal".into(), |code| code.to_string())
                )
            } else {
                format!("changed-file range unreadable: {detail}")
            });
            return lines;
        }
    };

    match gate_selection(root, changed, deadline) {
        Err(error) => {
            lines.push(format!(
                "forecast error while running gate selection: {error}"
            ));
        }
        Ok(CommandAnswer::TimedOut) => {
            lines.push(format!(
                "timed out after {after} while running gate selection"
            ));
        }
        Ok(CommandAnswer::Done(output)) if output.status.success() => {
            lines.push("selected gates:".into());
            let gates: Vec<_> = String::from_utf8_lossy(&output.stdout)
                .lines()
                .filter(|line| !line.trim().is_empty())
                .map(|gate| format!("  {gate}"))
                .collect();
            if gates.is_empty() {
                lines.push("  (none)".into());
            } else {
                lines.extend(gates);
            }
        }
        Ok(CommandAnswer::Done(output)) => {
            let detail = String::from_utf8_lossy(&output.stderr);
            let detail = detail.trim();
            lines.push(if detail.is_empty() {
                format!(
                    "gate selection failed (exit {})",
                    output
                        .status
                        .code()
                        .map_or_else(|| "signal".into(), |code| code.to_string())
                )
            } else {
                format!("gate selection failed: {detail}")
            });
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// Admission sizes by these numbers, so a stray `EPR_HOST_ROOT` outside a test run must not
    /// point the limit chain at another tree.
    #[test]
    fn a_host_root_outside_a_test_run_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("proc")).unwrap();
        fs::write(dir.path().join("proc/meminfo"), "MemTotal: 2048 kB\n").unwrap();
        let root = dir.path().display().to_string();
        let toolchain = ToolchainFact {
            pin: None,
            installed: None,
            location: None,
            why_unknown: None,
        };
        let stray = observe(None, &toolchain, &|name| {
            (name == "EPR_HOST_ROOT").then(|| root.clone())
        });
        assert_ne!(
            stray.memory_bytes,
            Some(2 * 1024 * 1024),
            "without EPR_UNDER_TEST=1 the real host is sensed"
        );
        let fixture = observe(None, &toolchain, &|name| match name {
            "EPR_HOST_ROOT" => Some(root.clone()),
            "EPR_UNDER_TEST" => Some("1".into()),
            _ => None,
        });
        assert_eq!(fixture.memory_bytes, Some(2 * 1024 * 1024));
    }

    #[test]
    fn local_capacity_reads_the_limit_chain_path_and_statvfs_without_a_probe() {
        let dir = tempfile::tempdir().unwrap();
        let proc = dir.path().join("proc");
        let pool = dir.path().join("pool");
        let bin = dir.path().join("bin");
        fs::create_dir_all(proc.join("self")).unwrap();
        fs::create_dir(&pool).unwrap();
        fs::create_dir(&bin).unwrap();
        fs::write(proc.join("cpuinfo"), "processor: 0\nprocessor: 1\n").unwrap();
        fs::write(proc.join("meminfo"), "MemTotal: 2048 kB\n").unwrap();
        // A workload slice tighter than the machine: admission reads it, `hard` keeps the host.
        fs::write(proc.join("self/cgroup"), "0::/work.slice\n").unwrap();
        let cgroup = dir.path().join("sys/fs/cgroup");
        fs::create_dir_all(cgroup.join("work.slice")).unwrap();
        fs::write(cgroup.join("cgroup.controllers"), "cpu memory pids\n").unwrap();
        for (name, text) in [
            ("cgroup.controllers", "cpu memory pids\n"),
            ("memory.max", "1048576\n"),
            ("memory.high", "max\n"),
            ("cpu.max", "100000 100000\n"),
            ("pids.max", "max\n"),
        ] {
            fs::write(cgroup.join("work.slice").join(name), text).unwrap();
        }
        let docker = bin.join("docker");
        fs::write(&docker, "").unwrap();
        fs::set_permissions(&docker, fs::Permissions::from_mode(0o755)).unwrap();
        let mut layout =
            elohim_device_runtime::layout::resolve_with(&elohim_device_runtime::layout::Host {
                env: &|name| {
                    (name == "CARGO_TARGET_POOL_ROOT").then(|| pool.as_os_str().to_owned())
                },
                exists: &|path| path == Path::new("/projects"),
                cwd: None,
            })
            .unwrap();
        layout.cargo_pool.path = Some(pool.clone());
        let env = |name: &str| match name {
            "EPR_HOST_ROOT" => Some(dir.path().display().to_string()),
            "EPR_UNDER_TEST" => Some("1".into()),
            "PATH" => Some(bin.display().to_string()),
            _ => None,
        };
        let capacity = observe(
            Some(&layout),
            &ToolchainFact {
                pin: Some("1.100.0".into()),
                installed: Some(false),
                location: None,
                why_unknown: None,
            },
            &env,
        );
        assert!(capacity.cargo_pool_present);
        assert!(capacity.cargo_pool_free_bytes.is_some());
        assert_eq!(capacity.cores, Some(1), "cpu.max 1 core governs 2 cores");
        assert_eq!(
            capacity.memory_bytes,
            Some(1024 * 1024),
            "memory.max governs"
        );
        assert_eq!(capacity.container_runtime.as_deref(), Some("docker"));
        let limits = capacity.limits.as_ref().unwrap();
        assert_eq!(limits.hard.memory_bytes, Some(2 * 1024 * 1024));
        assert_eq!(limits.hard.cores, Some(2));
        let boundaries = limits.boundaries.as_ref().unwrap();
        assert_eq!(boundaries.len(), 1);
        assert_eq!(boundaries[0].kind, "service-manager-slice");
        let json = serde_json::to_value(&capacity).unwrap();
        assert_eq!(json["memoryBytes"], 1024 * 1024);
        assert_eq!(json["limits"]["hard"]["memoryBytes"], 2 * 1024 * 1024);
        assert_eq!(json["limits"]["governing"]["memory"]["knob"], "memory.max");
        assert_eq!(json["limits"]["boundaries"][0]["memoryHigh"], "max");
        let lines = limits.lines();
        assert!(lines[0].starts_with("  hard (reported by the kernel; virtual or not unknown)"));
        assert!(lines
            .last()
            .unwrap()
            .starts_with("  governing: memory 1048576 bytes at boundary:0 (memory.max"));
        // Display-only: a capacity read back from JSON carries no chain.
        let back: Capacity = serde_json::from_value(json).unwrap();
        assert_eq!(back.limits, None);

        // The summary: one line naming where each limit sits by kind, and no path.
        let summary = limits.clone().into_summary();
        assert_eq!(summary.boundaries, None);
        assert_eq!(summary.boundary_count, 1);
        let lines = summary.lines();
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(
            lines[0].contains("memory 1048576 bytes at a service-manager slice (service-manager)"),
            "{}",
            lines[0]
        );
        assert!(lines[0].contains("1 boundaries"), "{}", lines[0]);
        let dir_text = dir.path().display().to_string();
        assert!(!lines[0].contains(&dir_text), "{}", lines[0]);
        let json = serde_json::to_string(&summary).unwrap();
        assert!(
            !json.contains(&dir_text) && !json.contains("source"),
            "{json}"
        );
    }

    /// An incomplete answer says a tighter limit may exist unseen, and why the fold knows it.
    #[test]
    fn an_incomplete_limit_names_why_a_tighter_one_may_be_unseen() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("proc")).unwrap();
        fs::write(dir.path().join("proc/meminfo"), "MemTotal: 2048 kB\n").unwrap();
        let root = dir.path().display().to_string();
        let capacity = observe(
            None,
            &ToolchainFact {
                pin: None,
                installed: None,
                location: None,
                why_unknown: None,
            },
            &|name| match name {
                "EPR_HOST_ROOT" => Some(root.clone()),
                "EPR_UNDER_TEST" => Some("1".into()),
                _ => None,
            },
        );
        let limits = capacity.limits.unwrap();
        let memory = limits.governing.memory.as_ref().unwrap();
        assert!(memory.incomplete);
        assert!(
            memory.unseen.contains(&"no cgroup level was seen"),
            "{memory:?}"
        );
        let line = limits.into_summary().lines().remove(0);
        assert!(
            line.contains("a tighter limit may exist unseen: ")
                && line.contains("no cgroup level was seen"),
            "{line}"
        );
        assert!(!line.contains("unreadable"), "{line}");
    }

    #[test]
    fn build_role_record_has_its_own_schema_and_atomic_file() {
        let dir = tempfile::tempdir().unwrap();
        let record = BuildRoleRecord {
            version: 1,
            role: BuildRole::Builder,
            until: Some("2099-01-01T00:00:00Z".into()),
        };
        let path = write_build_role(dir.path(), &record).unwrap();
        assert_eq!(path, dir.path().join(BUILD_ROLE_FILE));
        assert_eq!(read_build_role(dir.path()).unwrap(), Some(record.clone()));
        let schema: serde_json::Value = serde_json::from_str(BUILD_ROLE_SCHEMA).unwrap();
        let value = serde_json::to_value(record).unwrap();
        assert!(jsonschema::validator_for(&schema).unwrap().is_valid(&value));
        assert_eq!(
            fs::read_dir(dir.path()).unwrap().count(),
            1,
            "the rename leaves no temporary sibling"
        );
    }

    #[test]
    fn status_capacity_deadline_names_the_operation_that_timed_out() {
        let capacity = observe_bounded_for(
            None,
            &ToolchainFact {
                pin: Some("1.100.0".into()),
                installed: Some(true),
                location: None,
                why_unknown: None,
            },
            LimitsDetail::Summary,
            Duration::from_millis(5),
            Some("PATH checks"),
        );
        assert_eq!(capacity.timed_out.as_deref(), Some("PATH checks"));
        assert!(capacity
            .line()
            .contains("timed out after 2s while reading PATH checks"));
    }

    #[test]
    fn expired_builder_is_evaluated_when_status_reads_it() {
        let capacity = Capacity {
            cargo_pool: None,
            cargo_pool_present: false,
            cargo_pool_free_bytes: None,
            toolchain_pin: None,
            toolchain_installed: None,
            cores: None,
            memory_bytes: None,
            limits: None,
            container_runtime: None,
            build_role: Some(BuildRole::Builder),
            role_until: Some("2000-01-01T00:00:00Z".into()),
            share_per_mille: None,
            availability: None,
            offer: None,
            does_not_build: false,
            timed_out: None,
            role_error: None,
            offer_error: None,
        };
        assert!(capacity
            .line()
            .contains("role builder, expired 2000-01-01T00:00:00Z: declare again"));
    }

    fn read_offer_bytes(bytes: &str) -> Result<Option<DeviceOfferRecord>, String> {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(OFFER_FILE), bytes).unwrap();
        read_offer(dir.path())
    }

    fn accepts(schema: &str, value: &serde_json::Value) -> bool {
        let schema: serde_json::Value = serde_json::from_str(schema).unwrap();
        jsonschema::validator_for(&schema).unwrap().is_valid(value)
    }

    /// The pre-S2 validation rules for `build-role.json`, written out on their own: version 1,
    /// role and `until` only, no other field.
    fn pre_share_rules_accept(bytes: &[u8]) -> bool {
        let Ok(serde_json::Value::Object(map)) = serde_json::from_slice(bytes) else {
            return false;
        };
        map.get("version") == Some(&serde_json::json!(1))
            && map.contains_key("role")
            && map
                .keys()
                .all(|key| ["version", "role", "until"].contains(&key.as_str()))
    }

    #[test]
    fn build_role_written_for_every_role_is_what_an_older_epr_reads() {
        for (role, until) in [
            (BuildRole::Builder, Some("2099-01-01T00:00:00Z".to_owned())),
            (BuildRole::Carrier, None),
            (BuildRole::Neither, None),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let record = BuildRoleRecord {
                version: 1,
                role,
                until,
            };
            write_build_role(dir.path(), &record).unwrap();
            let bytes = fs::read(dir.path().join(BUILD_ROLE_FILE)).unwrap();
            assert!(pre_share_rules_accept(&bytes), "{record:?}");
            assert!(accepts(
                BUILD_ROLE_SCHEMA,
                &serde_json::from_slice(&bytes).unwrap()
            ));
            assert_eq!(follow_build_role(&bytes), Ok(role));
        }
        // The record is version 1 only, as it was: a version 2 or a share field is unreadable.
        for bytes in [
            r#"{"version":2,"role":"neither"}"#,
            r#"{"version":1,"role":"neither","sharePerMille":500}"#,
        ] {
            assert!(follow_build_role(bytes.as_bytes()).is_err(), "{bytes}");
            assert!(!accepts(
                BUILD_ROLE_SCHEMA,
                &serde_json::from_str(bytes).unwrap()
            ));
        }
    }

    #[test]
    fn the_offer_round_trips_in_its_own_file_and_matches_its_schema() {
        let dir = tempfile::tempdir().unwrap();
        let record = DeviceOfferRecord {
            version: 1,
            share_per_mille: Some(500),
            availability: Some(Availability::AlwaysOn),
        };
        let path = write_offer(dir.path(), &record).unwrap();
        assert_eq!(path, dir.path().join(OFFER_FILE));
        assert!(
            !dir.path().join(BUILD_ROLE_FILE).exists(),
            "the role is untouched"
        );
        assert_eq!(read_offer(dir.path()).unwrap(), Some(record.clone()));
        let value = serde_json::to_value(&record).unwrap();
        assert_eq!(
            value,
            serde_json::json!({"version": 1, "sharePerMille": 500, "availability": "always-on"})
        );
        assert!(accepts(OFFER_SCHEMA, &value));
        // Each field is optional.
        for bytes in [r#"{"version":1}"#, r#"{"version":1,"sharePerMille":0}"#] {
            assert!(read_offer_bytes(bytes).unwrap().is_some(), "{bytes}");
            assert!(accepts(OFFER_SCHEMA, &serde_json::from_str(bytes).unwrap()));
        }
        assert_eq!(read_offer(tempfile::tempdir().unwrap().path()), Ok(None));
    }

    #[test]
    fn an_unreadable_offer_is_refused_on_read_naming_the_file() {
        for bytes in [
            r#"{"version":2,"sharePerMille":500}"#,
            r#"{"version":1,"sharePerMille":1001}"#,
            r#"{"version":1,"availability":"often-on"}"#,
            r#"{"version":1,"extra":true}"#,
            "garbage",
        ] {
            let error = read_offer_bytes(bytes).unwrap_err();
            // Named once: the status line that carries it must not repeat the file.
            assert_eq!(error.matches(OFFER_FILE).count(), 1, "{bytes}: {error}");
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(bytes) {
                assert!(!accepts(OFFER_SCHEMA, &value), "{bytes}");
            }
        }
        assert!(read_offer_bytes(r#"{"version":2}"#)
            .unwrap_err()
            .contains("version 2 is unsupported; expected 1"));
        let dir = tempfile::tempdir().unwrap();
        let out_of_range = DeviceOfferRecord {
            version: 1,
            share_per_mille: Some(1001),
            availability: None,
        };
        let error = write_offer(dir.path(), &out_of_range).unwrap_err();
        assert!(error.contains("share 1001 is out of range"), "{error}");
        assert_eq!(error.matches(OFFER_FILE).count(), 1, "{error}");
        assert!(!dir.path().join(OFFER_FILE).exists());
    }

    fn status_fixture(dir: &Path) -> (DeviceLayout, PathBuf) {
        fs::create_dir_all(dir.join("proc")).unwrap();
        fs::write(dir.join("proc/meminfo"), "MemTotal: 2048 kB\n").unwrap();
        fs::write(
            dir.join("proc/cpuinfo"),
            "processor: 0\nprocessor: 1\nprocessor: 2\n",
        )
        .unwrap();
        let config_home = dir.join("config");
        let layout =
            elohim_device_runtime::layout::resolve_with(&elohim_device_runtime::layout::Host {
                env: &|name| {
                    (name == "XDG_CONFIG_HOME").then(|| config_home.as_os_str().to_owned())
                },
                exists: &|_| false,
                cwd: None,
            })
            .unwrap();
        let config = dir.join("config/elohim/device");
        assert_eq!(layout.config_dir().unwrap(), config);
        (layout, config)
    }

    fn status_of(dir: &Path, layout: &DeviceLayout) -> Capacity {
        let root = dir.display().to_string();
        observe(
            Some(layout),
            &ToolchainFact {
                pin: None,
                installed: None,
                location: None,
                why_unknown: None,
            },
            &|name| match name {
                "EPR_HOST_ROOT" => Some(root.clone()),
                "EPR_UNDER_TEST" => Some("1".into()),
                _ => None,
            },
        )
    }

    #[test]
    fn status_reads_the_offer_beside_the_role_and_shows_what_it_offers() {
        let dir = tempfile::tempdir().unwrap();
        let (layout, config) = status_fixture(dir.path());
        write_offer(
            &config,
            &DeviceOfferRecord {
                version: 1,
                share_per_mille: Some(333),
                availability: Some(Availability::SometimesOn),
            },
        )
        .unwrap();
        // No role is declared: the offer is independent of it.
        let capacity = status_of(dir.path(), &layout);
        assert_eq!(capacity.build_role, None);
        assert_eq!(capacity.share_per_mille, Some(333));
        assert_eq!(capacity.availability, Some(Availability::SometimesOn));
        // 2 MiB * 0.333 = 698351.616; 3 cores = 3000 millis * 0.333 = 999; pids has no limit.
        let offer = capacity.offer.clone().unwrap();
        assert_eq!(
            (offer.memory_bytes, offer.cpu_millis, offer.pids),
            (Some(698_351), Some(999), None)
        );
        assert!(offer.incomplete, "no cgroup level was seen");
        let line = capacity.line();
        assert!(line.contains("role undeclared"), "{line}");
        assert!(
            line.contains(
                "share 333/1000 offers memory 698351 bytes, cpu 999 millis, pids unknown to \
                 carried work (incomplete: a tighter limit may exist unseen)"
            ),
            "{line}"
        );
        assert!(line.ends_with("· sometimes-on"), "{line}");
    }

    #[test]
    fn an_unreadable_offer_is_said_and_offers_nothing_whatever_the_role() {
        let dir = tempfile::tempdir().unwrap();
        let (layout, config) = status_fixture(dir.path());
        write_build_role(
            &config,
            &BuildRoleRecord {
                version: 1,
                role: BuildRole::Neither,
                until: None,
            },
        )
        .unwrap();
        fs::write(config.join(OFFER_FILE), r#"{"version":9}"#).unwrap();
        let capacity = status_of(dir.path(), &layout);
        assert_eq!(capacity.build_role, Some(BuildRole::Neither));
        assert!(capacity.does_not_build);
        assert_eq!(capacity.role_error, None);
        let error = capacity.offer_error.clone().unwrap();
        assert!(
            error.contains(OFFER_FILE) && error.contains("version 9"),
            "{error}"
        );
        assert_eq!(capacity.share_per_mille, None);
        let offer = capacity.offer.clone().unwrap();
        assert_eq!(
            (offer.memory_bytes, offer.cpu_millis, offer.pids),
            (Some(0), Some(0), Some(0)),
            "read as nothing offered"
        );
        let line = capacity.line();
        assert!(line.contains("offer unreadable: "), "{line}");
        assert!(line.contains("offers nothing to carried work"), "{line}");
    }

    #[test]
    fn an_offer_call_keeps_what_it_does_not_name() {
        let args = |list: &[&str]| -> Vec<String> { list.iter().map(|s| (*s).into()).collect() };
        let first = declare_offer(
            None,
            parse_offer(&args(&["--share", "250", "--availability", "always-on"])).unwrap(),
        );
        assert_eq!(
            first,
            DeviceOfferRecord {
                version: 1,
                share_per_mille: Some(250),
                availability: Some(Availability::AlwaysOn),
            }
        );
        let share_only = declare_offer(
            Some(first.clone()),
            parse_offer(&args(&["--share", "undeclared"])).unwrap(),
        );
        assert_eq!(share_only.share_per_mille, None);
        assert_eq!(share_only.availability, Some(Availability::AlwaysOn));
        let availability_only = declare_offer(
            Some(first),
            parse_offer(&args(&["--availability", "sometimes-on"])).unwrap(),
        );
        assert_eq!(availability_only.share_per_mille, Some(250));
        assert_eq!(parse_offer(&args(&[])), Ok(OfferDeclaring::default()));
        assert!(parse_offer(&args(&["--share", "1001"])).is_err());
        assert!(parse_offer(&args(&["--share", "-1"])).is_err());
        assert!(parse_offer(&args(&["--availability", "often-on"])).is_err());
        assert!(
            parse_offer(&args(&["carrier"])).is_err(),
            "the role is build-role's"
        );
    }

    #[test]
    fn neither_is_the_only_toolchain_exception() {
        let capacity = Capacity {
            cargo_pool: None,
            cargo_pool_present: false,
            cargo_pool_free_bytes: None,
            toolchain_pin: Some("1.100.0".into()),
            toolchain_installed: Some(false),
            cores: None,
            memory_bytes: None,
            limits: None,
            container_runtime: None,
            build_role: Some(BuildRole::Neither),
            role_until: None,
            share_per_mille: None,
            availability: None,
            offer: None,
            does_not_build: true,
            timed_out: None,
            role_error: None,
            offer_error: None,
        };
        assert!(capacity.line().contains("does not build"));
    }
}
