//! `ark` — run a RuntimeManifest in a Berth and inspect its local evidence.

mod admit_shadow;
mod brit_index;
mod declared_trust;
mod derivation_notes;
mod host;
mod material;
mod source_view;
mod task;
mod task_files;
mod task_native;

use std::{
    collections::BTreeMap,
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::ExitCode,
    ptr,
    sync::{
        atomic::{AtomicBool, AtomicPtr, Ordering},
        Arc, LazyLock, Mutex, PoisonError,
    },
};

use ark_core::{Berth, LogLevel, RuntimeManifest, RuntimeScope, WitnessSink};
use ark_supervisor::{
    native::ENFORCEMENT_VAR,
    sha256_file,
    spool::{Spool, SpoolError, WitnessSummary},
    supervisor::{StateObserver, Supervisor, SupervisorError, SystemClock},
    unbounded::UnboundedDriver,
    Driver, DriverError,
};
use cid::Cid;
use clap::{error::ErrorKind, Parser, Subcommand};
use nix::{
    libc,
    sys::signal::{sigaction, SaFlags, SigAction, SigHandler, SigSet, Signal},
};
use serde_json::{json, Value};

const EXIT_OK: u8 = 0;
const EXIT_USAGE: u8 = 64;
const EXIT_DATA: u8 = 65;
const EXIT_ARTIFACT: u8 = 66;
const EXIT_SPOOL: u8 = 67;

/// What `ark --version` prints: the package version, then the source commit this binary was
/// built from. The build that makes a release names the commit in `ARK_SOURCE_COMMIT`; any other
/// build says `unknown`, which the bin store refuses for a named commit. The commit is passed in
/// rather than found by a build script, so an ordinary build's bytes do not change with every
/// commit.
static VERSION: LazyLock<String> = LazyLock::new(|| {
    format!(
        "{}\nsource HEAD: {}",
        env!("CARGO_PKG_VERSION"),
        option_env!("ARK_SOURCE_COMMIT").unwrap_or("unknown")
    )
});

/// Process-lifetime signal bridge. Its pointer owns a deliberately retained strong `Arc`, so a
/// signal arriving after `Supervisor::run` returns can never dereference freed storage.
static ACTIVE_SHUTDOWN: AtomicPtr<AtomicBool> = AtomicPtr::new(ptr::null_mut());

#[derive(Parser, Debug)]
#[command(
    name = "ark",
    about = "Run a RuntimeManifest in a Berth and witness what dies",
    version = VERSION.as_str()
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Inspect this device locally; observations are never written to ark records.
    Host {
        #[command(subcommand)]
        command: HostCommand,
    },
    /// Supervise the manifest's processes in the given berth until they stop.
    Run {
        /// Path to the RuntimeManifest JSON.
        #[arg(long)]
        manifest: PathBuf,
        /// Path to the Berth JSON.
        #[arg(long)]
        berth: PathBuf,
        /// Override the ark's own diagnostic verbosity.
        #[arg(long)]
        log_level: Option<LogLevel>,
    },
    /// Print the berth's passport as JSON.
    Describe {
        /// Path to the Berth JSON.
        #[arg(long)]
        berth: PathBuf,
    },
    /// Read the berth's death witnesses out of the amber-local spool.
    Witness {
        #[command(subcommand)]
        command: WitnessCommand,
    },
    /// Print the SHA-256 of a file.
    Hash {
        /// Path to the artifact file.
        file: PathBuf,
    },
    /// Inspect a runtime manifest.
    Manifest {
        #[command(subcommand)]
        command: ManifestCommand,
    },
    /// Place a device's own task (a local gate) in its own envelope.
    Task {
        #[command(subcommand)]
        command: Box<TaskCommand>,
    },
}

#[derive(Subcommand, Debug)]
enum HostCommand {
    /// Print freshly observed host compatibility axes (local diagnostic only).
    Provides,
    /// Admit verified output bytes through the local artifact record.
    /// Unmeasured gaps exit 0: nothing was admitted and nothing was refused.
    Admit {
        /// Diagnostic only: no own-build rule, no record provenance.
        #[arg(long, conflicts_with_all = ["binary", "output"], required_unless_present = "output")]
        requires: Option<PathBuf>,
        #[arg(long, default_value = "binary")]
        name: String,
        /// Verify the binary against the output CID before resolving the record.
        #[arg(long, requires = "output")]
        binary: Option<PathBuf>,
        #[arg(long, requires = "binary")]
        output: Option<String>,
    },
}

#[derive(Subcommand, Debug)]
enum TaskCommand {
    /// Print the TaskSpec for a request over a closure material (CIDs are computed here).
    Spec {
        /// Path to the task request JSON: the method's identity, the child and its outputs.
        #[arg(long)]
        request: PathBuf,
        /// Path to the closure material: canonical JSON, the task's input.
        #[arg(long, conflicts_with_all = ["root", "store"], required_unless_present = "root")]
        material: Option<PathBuf>,
        #[arg(long, requires = "store")]
        root: Option<String>,
        #[arg(long, requires = "root")]
        store: Option<PathBuf>,
    },
    /// Print the projected root of concrete source files captured from a checkout (a shadow
    /// candidate input; nothing decides on it).
    SourceRoot {
        /// The checkout the listed paths are relative to.
        #[arg(long)]
        checkout: PathBuf,
        /// A JSON array of repository-relative file paths (regular files or literal symlinks).
        #[arg(long)]
        files: PathBuf,
        /// The directory store captured objects go to; it must not lie inside the checkout.
        #[arg(long)]
        store: PathBuf,
        /// A path the projection keeps (repeatable); none keeps the whole captured tree.
        #[arg(long)]
        view: Vec<String>,
    },
    /// Validate, place, look up and run a task; append its status lines to --status.
    Run(Box<TaskRunArgs>),
}

#[derive(clap::Args, Debug)]
struct TaskRunArgs {
    /// Path to the TaskSpec JSON (`ark task spec`).
    #[arg(long, conflicts_with = "request", required_unless_present = "request")]
    spec: Option<PathBuf>,
    #[arg(long, requires_all = ["root", "store", "run_dir"])]
    request: Option<PathBuf>,
    /// Path to the closure material the spec's input root addresses.
    #[arg(long, conflicts_with_all = ["root", "store", "run_dir", "request"], required_unless_present = "store")]
    material: Option<PathBuf>,
    #[arg(long, requires_all = ["store", "run_dir"], conflicts_with_all = ["reuse", "repo", "data_root"])]
    root: Option<String>,
    #[arg(long, requires = "run_dir", conflicts_with_all = ["reuse", "repo", "data_root"])]
    store: Option<PathBuf>,
    #[arg(long, requires = "store", conflicts_with_all = ["reuse", "repo", "data_root", "status"])]
    run_dir: Option<PathBuf>,
    /// The local file the child's pinned artifact resolves to.
    #[arg(long)]
    artifact: PathBuf,
    /// Where PendingStatus JSON lines are appended.
    #[arg(long, required_unless_present = "run_dir")]
    status: Option<PathBuf>,
    /// The reuse context JSON (mode, enabled, selfId, dirty, commit); absent reuses nothing.
    #[arg(long)]
    reuse: Option<PathBuf>,
    /// The repository brit attests in (default: the current directory).
    #[arg(long)]
    repo: Option<PathBuf>,
    /// The berth's data root, the child's working directory (default: the repository).
    #[arg(long)]
    data_root: Option<PathBuf>,
    /// The device's agent key, named in a local completion.
    #[arg(long)]
    device: Option<String>,
    /// Append a signed derivation for a successful native output to this device's Brit ref.
    #[arg(long, requires_all = ["store", "device"])]
    record_for: Option<String>,
}

#[derive(Subcommand, Debug)]
enum WitnessCommand {
    /// List deaths in the berth's spool, newest first.
    Ls {
        /// Path to the Berth JSON.
        #[arg(long)]
        berth: PathBuf,
    },
    /// Show one witness by its CID.
    Show {
        /// Path to the Berth JSON.
        #[arg(long)]
        berth: PathBuf,
        /// The witness CID string.
        cid: String,
    },
}

#[derive(Subcommand, Debug)]
enum ManifestCommand {
    /// Print the manifest's canonical CID.
    Cid {
        /// Path to the RuntimeManifest JSON.
        #[arg(long)]
        manifest: PathBuf,
    },
}

#[derive(Debug)]
struct Failure {
    code: u8,
    message: String,
}

impl Failure {
    fn data(message: impl Into<String>) -> Self {
        Self {
            code: EXIT_DATA,
            message: message.into(),
        }
    }

    fn spool(message: impl Into<String>) -> Self {
        Self {
            code: EXIT_SPOOL,
            message: message.into(),
        }
    }
}

fn main() -> ExitCode {
    // First, before anything is spawned: an ignored SIGCHLD inherited across exec would have
    // the kernel reap every child the moment it dies, and the supervisor, `ark task` and the
    // artifact reader would each lose the exit they exist to observe. ark is its own process
    // image, so nothing here relies on the disposition it inherited and nothing restores it.
    if let Err(error) = ark_supervisor::default_sigchld() {
        eprintln!("ark: setting SIGCHLD to its default: {error}");
        return ExitCode::from(EXIT_DATA);
    }
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(error) => {
            let code = match error.kind() {
                ErrorKind::DisplayHelp | ErrorKind::DisplayVersion => EXIT_OK,
                _ => EXIT_USAGE,
            };
            let _ = error.print();
            return ExitCode::from(code);
        }
    };

    match execute(cli.command) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("ark: {}", error.message);
            ExitCode::from(error.code)
        }
    }
}

fn execute(command: Command) -> Result<u8, Failure> {
    match command {
        Command::Host {
            command: HostCommand::Provides,
        } => {
            print!(
                "{}",
                ark_supervisor::host::print_provides(&ark_supervisor::host::observe_host())
            );
            Ok(EXIT_OK)
        }
        Command::Host {
            command:
                HostCommand::Admit {
                    requires,
                    name,
                    binary,
                    output,
                },
        } => Ok(host::admit(
            requires.as_deref(),
            &name,
            binary.as_deref().zip(output.as_deref()),
        )),
        Command::Run {
            manifest,
            berth,
            log_level,
        } => run(&manifest, &berth, log_level),
        Command::Describe { berth } => describe(&berth),
        Command::Witness { command } => match command {
            WitnessCommand::Ls { berth } => witness_ls(&berth),
            WitnessCommand::Show { berth, cid } => witness_show(&berth, &cid),
        },
        Command::Hash { file } => hash(&file),
        Command::Manifest { command } => match command {
            ManifestCommand::Cid { manifest } => manifest_cid(&manifest),
        },
        Command::Task { command } => match *command {
            TaskCommand::Spec {
                request,
                material,
                root,
                store,
            } => match (material, root, store) {
                (Some(material), None, None) => task::spec(&request, &material),
                (None, Some(root), Some(store)) => task_native::spec(&request, &root, &store),
                _ => Err(Failure::data(
                    "select material or a whole-tree root and store",
                )),
            },
            TaskCommand::SourceRoot {
                checkout,
                files,
                store,
                view,
            } => source_view::source_root(&checkout, &files, &store, &view),
            TaskCommand::Run(args) => {
                let TaskRunArgs {
                    spec,
                    request,
                    material,
                    root,
                    store,
                    run_dir,
                    artifact,
                    status,
                    reuse,
                    repo,
                    data_root,
                    device,
                    record_for,
                } = *args;
                if let (Some(store), Some(run_dir)) = (store, run_dir) {
                    return task_native::run(task_native::RunArgs {
                        spec,
                        request,
                        root,
                        store,
                        run_dir,
                        artifact,
                        device,
                        record_for,
                    });
                }
                let repo = match repo {
                    Some(repo) => repo,
                    None => env::current_dir()
                        .map_err(|error| Failure::data(format!("current directory: {error}")))?,
                };
                task::run(task::RunArgs {
                    spec: spec.ok_or_else(|| Failure::data("material run needs --spec"))?,
                    material: material
                        .ok_or_else(|| Failure::data("material run needs --material"))?,
                    artifact,
                    status: status.ok_or_else(|| Failure::data("material run needs --status"))?,
                    reuse,
                    data_root: data_root.unwrap_or_else(|| repo.clone()),
                    repo,
                    device,
                })
            }
        },
    }
}

fn run(
    manifest_path: &Path,
    berth_path: &Path,
    command_log_level: Option<LogLevel>,
) -> Result<u8, Failure> {
    let manifest = read_manifest(manifest_path)?;
    let berth = read_berth(berth_path)?;
    let log_level = effective_log_level(command_log_level, &berth)?;
    if log_level >= LogLevel::Info {
        eprintln!(
            "{}",
            json!({
                "ark": "log_level",
                "level": log_level.as_str(),
            })
        );
    }
    let scope = Supervisor::scope_for(&manifest, &berth).map_err(supervisor_validation)?;
    let spool = Spool::open(&berth.data_root, scope).map_err(spool_failure)?;
    let driver = run_driver(
        enforcement_setting(env::var_os(ENFORCEMENT_VAR).as_deref()),
        &berth,
        &manifest,
    );
    let supervisor = Supervisor::new(
        manifest,
        berth,
        driver,
        Box::new(spool),
        Box::new(SystemClock),
    )
    .map_err(supervisor_validation)?
    .with_observer(Arc::new(JsonStateObserver::new(log_level)));

    let shutdown = supervisor.shutdown_flag();
    publish_shutdown_bridge(&shutdown);
    install_signal_handlers()?;
    let outcome = supervisor.run().map_err(supervisor_run_failure)?;
    Ok(outcome.exit_code as u8)
}

/// What the operator asked of enforcement for this `ark run`.
#[derive(Debug, PartialEq, Eq)]
enum EnforcementSetting {
    /// Unset: the bounding driver.
    On,
    /// `off`: the operator declined enforcement.
    Off,
    /// Any other value: named once, then read as unset. Never read as off.
    Unknown(String),
}

fn enforcement_setting(value: Option<&std::ffi::OsStr>) -> EnforcementSetting {
    match value {
        None => EnforcementSetting::On,
        Some(value) if value == "off" => EnforcementSetting::Off,
        Some(value) => EnforcementSetting::Unknown(value.to_string_lossy().into_owned()),
    }
}

/// The driver `ark run` supervises with. Enforcement is on unless the operator set
/// `ARK_ENFORCEMENT=off`; the code every gate builds is the code that runs (no cargo feature).
fn run_driver(
    setting: EnforcementSetting,
    berth: &Berth,
    manifest: &RuntimeManifest,
) -> Box<dyn Driver> {
    match setting {
        EnforcementSetting::Off => {
            eprintln!(
                "ark: enforcement declined by the operator ({ENFORCEMENT_VAR}=off): every child runs as the native driver starts it, a declared bound is recorded at tier None, and a child that requires a tier is refused"
            );
            return Box::new(UnboundedDriver::declined_by_operator(
                manifest.envelope.clone(),
            ));
        }
        EnforcementSetting::Unknown(value) => eprintln!(
            "ark: {ENFORCEMENT_VAR}={value:?} is not a setting (only \"off\" declines enforcement); enforcement stays on"
        ),
        EnforcementSetting::On => {}
    }
    bounding_driver(berth, manifest)
}

#[cfg(target_os = "linux")]
fn bounding_driver(berth: &Berth, manifest: &RuntimeManifest) -> Box<dyn Driver> {
    use ark_supervisor::enforce::{BerthLock, BoundingDriver};
    // Another ark holding the lock (`take` names its pid), or a lock that errs, never stops
    // supervision: ark supervises with no leaf, and the sensed enclosure says so.
    let lock = match BerthLock::take(berth) {
        Ok(lock) => lock,
        Err(error) => {
            eprintln!(
                "ark: the berth's enclosure lock was refused ({error}); children get no leaf of their own"
            );
            None
        }
    };
    Box::new(BoundingDriver::sense(
        berth,
        manifest.envelope.clone(),
        lock,
    ))
}

#[cfg(not(target_os = "linux"))]
fn bounding_driver(berth: &Berth, manifest: &RuntimeManifest) -> Box<dyn Driver> {
    Box::new(UnboundedDriver::sense(berth, manifest.envelope.clone()))
}

fn effective_log_level(
    command_log_level: Option<LogLevel>,
    berth: &Berth,
) -> Result<LogLevel, Failure> {
    if let Some(level) = command_log_level {
        return Ok(level);
    }
    let Some(value) = env::var_os("ARK_LOG") else {
        return Ok(berth.log_level);
    };
    let value = value
        .into_string()
        .map_err(|_| Failure::data("ARK_LOG is not valid Unicode"))?;
    value
        .parse()
        .map_err(|error| Failure::data(format!("ARK_LOG: {error}")))
}

fn describe(berth_path: &Path) -> Result<u8, Failure> {
    let berth = read_berth(berth_path)?;
    let spool = open_berth_spool(&berth)?;
    let passport = WitnessSink::load_passport(&spool)
        .map_err(|error| Failure::spool(error.to_string()))?
        .ok_or_else(|| Failure::data("the berth has no passport"))?;
    print_json(serde_json::to_value(passport).map_err(json_failure)?)?;
    Ok(EXIT_OK)
}

fn witness_ls(berth_path: &Path) -> Result<u8, Failure> {
    let berth = read_berth(berth_path)?;
    let spool = open_berth_spool(&berth)?;
    let summaries = spool.list_witnesses().map_err(spool_failure)?;
    print_json(Value::Array(pair_witnesses(summaries)?))?;
    Ok(EXIT_OK)
}

fn witness_show(berth_path: &Path, witness_cid: &str) -> Result<u8, Failure> {
    let berth = read_berth(berth_path)?;
    let spool = open_berth_spool(&berth)?;
    let witness = spool.read_witness(witness_cid).map_err(spool_failure)?;
    print_json(serde_json::to_value(witness).map_err(json_failure)?)?;
    Ok(EXIT_OK)
}

fn hash(file: &Path) -> Result<u8, Failure> {
    let digest = sha256_file(file)
        .map_err(|error| Failure::data(format!("hashing {}: {error}", file.display())))?;
    println!("{digest}");
    Ok(EXIT_OK)
}

fn manifest_cid(path: &Path) -> Result<u8, Failure> {
    let manifest = read_manifest(path)?;
    let cid = manifest
        .cid()
        .map_err(|error| Failure::data(error.to_string()))?;
    println!("{cid}");
    Ok(EXIT_OK)
}

fn read_manifest(path: &Path) -> Result<RuntimeManifest, Failure> {
    let json = read_text(path, "manifest")?;
    RuntimeManifest::from_json(&json).map_err(|error| Failure::data(error.to_string()))
}

fn read_berth(path: &Path) -> Result<Berth, Failure> {
    let json = read_text(path, "berth")?;
    Berth::from_json(&json).map_err(|error| Failure::data(error.to_string()))
}

fn read_text(path: &Path, kind: &str) -> Result<String, Failure> {
    fs::read_to_string(path)
        .map_err(|error| Failure::data(format!("reading {kind} {}: {error}", path.display())))
}

fn open_berth_spool(berth: &Berth) -> Result<Spool, Failure> {
    if berth.data_root.as_os_str().is_empty() {
        return Err(Failure::data(
            "berth declares no data_root: the spool has nowhere to live",
        ));
    }
    let manifest_cid = berth.manifest.parse::<Cid>().map_err(|error| {
        Failure::data(format!(
            "berth manifest {} is not a CID: {error}",
            berth.manifest
        ))
    })?;
    let scope = if berth.node.is_some() {
        RuntimeScope::from_berth(berth).map_err(|error| Failure::data(error.to_string()))?
    } else {
        RuntimeScope::new(manifest_cid)
    };
    Spool::open(&berth.data_root, scope).map_err(spool_failure)
}

fn pair_witnesses(summaries: Vec<WitnessSummary>) -> Result<Vec<Value>, Failure> {
    type DeathKey = (String, u32, u64);
    type Pair = (Option<WitnessSummary>, Option<WitnessSummary>);
    let mut deaths: BTreeMap<DeathKey, Pair> = BTreeMap::new();

    for summary in summaries {
        let key = (
            summary.incident.clone(),
            summary.pid,
            summary.died_at_epoch_ms,
        );
        let pair = deaths.entry(key).or_default();
        let slot = if summary.verdict.is_some() {
            &mut pair.1
        } else {
            &mut pair.0
        };
        if slot
            .as_ref()
            .is_none_or(|existing| summary.cid < existing.cid)
        {
            *slot = Some(summary);
        }
    }

    let mut rows = deaths
        .into_values()
        .map(|(write_ahead, decided)| {
            let representative = decided
                .as_ref()
                .or(write_ahead.as_ref())
                .expect("a pair is created from at least one summary");
            Ok(json!({
                "cid": representative.cid,
                "blob_cid": representative.blob_cid,
                "write_ahead_cid": write_ahead.as_ref().map(|summary| &summary.cid),
                "verdict_cid": decided.as_ref().map(|summary| &summary.cid),
                "incident": representative.incident,
                "process": representative.process,
                "pid": representative.pid,
                "died_at_epoch_ms": representative.died_at_epoch_ms,
                "exit": serde_json::to_value(representative.exit).map_err(json_failure)?,
                "verdict": decided.as_ref().and_then(|summary| summary.verdict.as_ref()),
            }))
        })
        .collect::<Result<Vec<_>, Failure>>()?;
    rows.sort_by(|left, right| {
        right["died_at_epoch_ms"]
            .as_u64()
            .cmp(&left["died_at_epoch_ms"].as_u64())
            .then_with(|| right["cid"].as_str().cmp(&left["cid"].as_str()))
    });
    Ok(rows)
}

fn print_json(value: Value) -> Result<(), Failure> {
    let stdout = io::stdout();
    let mut output = stdout.lock();
    serde_json::to_writer_pretty(&mut output, &value).map_err(json_failure)?;
    writeln!(output).map_err(|error| Failure::spool(format!("writing JSON: {error}")))
}

fn json_failure(error: serde_json::Error) -> Failure {
    Failure::spool(format!("JSON: {error}"))
}

fn spool_failure(error: SpoolError) -> Failure {
    Failure::spool(error.to_string())
}

fn supervisor_validation(error: SupervisorError) -> Failure {
    Failure::data(error.to_string())
}

fn supervisor_run_failure(error: SupervisorError) -> Failure {
    let code = match &error {
        SupervisorError::Driver {
            source: DriverError::ArtifactHashMismatch { .. },
            ..
        } => EXIT_ARTIFACT,
        SupervisorError::Sink(_) => EXIT_SPOOL,
        _ => EXIT_DATA,
    };
    Failure {
        code,
        message: error.to_string(),
    }
}

extern "C" fn request_shutdown(_signal: libc::c_int) {
    let shutdown = ACTIVE_SHUTDOWN.load(Ordering::SeqCst);
    if shutdown.is_null() {
        return;
    }
    // SAFETY: `publish_shutdown_bridge` stores a strong `Arc` that is retained for the
    // process lifetime, so this pointee remains allocated after the supervisor exits.
    unsafe { &*shutdown }.store(true, Ordering::SeqCst);
}

fn publish_shutdown_bridge(shutdown: &Arc<AtomicBool>) {
    let retained = Arc::into_raw(Arc::clone(shutdown)).cast_mut();
    ACTIVE_SHUTDOWN.store(retained, Ordering::SeqCst);
}

fn install_signal_handlers() -> Result<(), Failure> {
    let action = SigAction::new(
        SigHandler::Handler(request_shutdown),
        SaFlags::empty(),
        SigSet::empty(),
    );
    // SAFETY: the installed handler has C linkage and performs only atomic operations.
    let installed = unsafe {
        sigaction(Signal::SIGTERM, &action).and_then(|_| sigaction(Signal::SIGINT, &action))
    };
    installed.map_err(|error| Failure::data(format!("installing signal handlers: {error}")))?;
    Ok(())
}

struct JsonStateObserver {
    log_level: LogLevel,
    states: Mutex<BTreeMap<String, String>>,
}

impl JsonStateObserver {
    fn new(log_level: LogLevel) -> Self {
        Self {
            log_level,
            states: Mutex::new(BTreeMap::new()),
        }
    }

    /// Say a changed state on `out`. It runs inside the child's worker, where a panic would make
    /// ark stop every child, so a line that cannot be written (a full disk) is dropped.
    fn say(
        &self,
        out: &mut dyn Write,
        process: &str,
        state: &str,
        pid: Option<u32>,
        incarnation: u64,
    ) {
        if self.log_level < LogLevel::Info {
            return;
        }
        let mut states = self.states.lock().unwrap_or_else(PoisonError::into_inner);
        if states
            .get(process)
            .is_some_and(|previous| previous == state)
        {
            return;
        }
        states.insert(process.to_string(), state.to_string());
        let _ = writeln!(
            out,
            "{}",
            json!({
                "ark": "state",
                "process": process,
                "state": state,
                "pid": pid,
                "incarnation": incarnation,
            })
        );
    }
}

impl StateObserver for JsonStateObserver {
    fn on_state(&self, process: &str, state: &str, pid: Option<u32>, incarnation: u64) {
        self.say(&mut io::stderr().lock(), process, state, pid, incarnation);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A log on a full disk.
    struct Full;

    impl Write for Full {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::Error::from_raw_os_error(28))
        }
        fn flush(&mut self) -> io::Result<()> {
            Err(io::Error::from_raw_os_error(28))
        }
    }

    /// A state that cannot be logged, and one reported after another observer panicked, end no
    /// worker.
    #[test]
    fn a_state_that_cannot_be_written_panics_nowhere() {
        let observer = JsonStateObserver::new(LogLevel::Info);
        observer.say(&mut Full, "peer", "running", Some(7), 1);
        let poisoned = std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    let _held = observer.states.lock();
                    panic!("while the states are held");
                })
                .join()
        });
        assert!(poisoned.is_err() && observer.states.is_poisoned());

        let mut log = Vec::new();
        observer.say(&mut log, "peer", "ready", Some(7), 1);
        let line: Value = serde_json::from_slice(&log).unwrap();
        assert_eq!((&line["state"], &line["pid"]), (&json!("ready"), &json!(7)));
    }
}
