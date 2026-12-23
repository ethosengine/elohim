//! The supervision loop: one thread per declared child, every transition through `step`.
//!
//! The loop owns no policy. [`ark_core::lifecycle::step`] decides what a state and an event
//! become, and this module does exactly two things the pure machine cannot: it supplies the
//! events (a clock, a `/proc` read, a pipe, a `waitid`) and it performs the [`Action`]s the
//! machine asks for. Where `step` is deliberately clockless or policy-blind, the stamping
//! happens here and nowhere else — a `Dying` state gets its real `since_epoch_ms`, and a
//! `Stop` intent gets the grace period the child's own [`ChildPolicy`] declares.
//!
//! **Order is the contract.** A witness reaches disk BEFORE the governor is asked anything,
//! so a crash between the death and the decision still leaves the death witnessed. The tally
//! records the death BEFORE the governor reads it, because the governor's context is defined
//! to already contain the death being judged. An intent reaches disk BEFORE the action it
//! names. None of that is an optimisation to be reordered later; it is what makes the spool's
//! contents true after a crash rather than merely usual.
//!
//! **Sharing.** The sink lives behind an `Arc<Mutex<…>>` rather than a writer thread fed by
//! channels. [`WitnessSink::witness`] returns the CID its caller must have before it can
//! advance — the incident's witness list and the restart bookkeeping are both built from it —
//! so a channel would need a reply channel per write, which is a mutex with extra parts and
//! an extra failure mode. The lock is held for one small file write and never across a sleep,
//! a poll, or a spawn.

use std::{
    collections::{BTreeMap, VecDeque},
    fs::{DirBuilder, File, OpenOptions},
    net::{Ipv4Addr, SocketAddr, TcpStream},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    panic::{catch_unwind, resume_unwind, AssertUnwindSafe},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use ark_core::{
    berth::Berth,
    drift::must_stop,
    enforce::Withdrawal,
    lifecycle::{step, Action, ChildState, Event, IncidentCloseKind},
    manifest::{ChildSpec, ManifestError, Probe, ProcessKind, RuntimeManifest},
    rea::ReaProjectionError,
    shed::{
        band_of, shed_plan, Band, BandHold, HeldReading, Pressure, PressureUnknown, ShedBands,
        ShedCandidate, ShedLeaf, ShedRecord,
    },
    BoundedBy, Clock, DeathRecord, DeathTally, DeathWitness, ExitClass, GiveUpReason, Incident,
    IncidentClose, Intent, IntentAction, Passport, ProcessPassport, ProcessSample, RestartContext,
    RestartGovernor, RestartGrant, RestartRequest, RestartVerdict, RuntimeScope, SinkError,
    WitnessSink, PASSPORT_KIND, WITNESS_KIND,
};
use elohim_epr_rea::model::atom_cid;

use crate::{
    driver::{say, Driver, DriverError, LeafEnd},
    pipes::{spawn_line_reader, StreamTap},
    reaper::{
        become_subreaper, exits_within, proc_status_sample, wait_nowait, ExitWait, ReapError,
        WaitEvent,
    },
};

/// Schema version carried by the records this loop writes.
const RECORD_SCHEMA: u32 = 1;
/// Interval between readiness polls while a child climbs its boot ladder.
const BOOT_POLL: Duration = Duration::from_millis(100);
/// Interval between liveness polls once a child is ready.
const LIVE_POLL: Duration = Duration::from_millis(250);
/// Interval between polls while a child is expected to terminate.
const DYING_POLL: Duration = Duration::from_millis(100);
/// How often a running child's bound is looked at ([`Driver::recheck`]).
const WATCH_TICK: Duration = Duration::from_secs(2);
/// Granularity at which a backoff sleep re-checks the shutdown flag.
const SLEEP_TICK: Duration = Duration::from_millis(50);
/// How long a child that ark kills as it gives it up is waited for before it is reported unreaped
/// instead of waited on.
const KILLED_CHILD_REAP: Duration = Duration::from_secs(10);
/// Budget for one TCP readiness attempt against a declared local port.
const TCP_CONNECT_TIMEOUT: Duration = Duration::from_millis(200);
/// Grace given to the pipe readers to drain after a child dies, before its tail is read.
///
/// The readers are NOT joined: a child that forked a grandchild holding the write end would
/// keep the pipe open, and an unbounded join would hang the supervision of a dead process.
const PIPE_DRAIN_GRACE: Duration = Duration::from_millis(50);
/// Deadline used where a declared duration is too large for the monotonic clock to hold.
///
/// An hour rather than "forever": a manifest that declares an unrepresentable patience or
/// backoff has declared an error, and the loop's job is to keep supervising rather than to
/// honour the number or to die on it.
const OVERFLOW_DEADLINE: Duration = Duration::from_secs(3_600);
/// Band edge, as a percentage of the intensity ceiling, carried on the declared bound.
const INTENSITY_THRESHOLD_PCT: f64 = 80.0;
/// Directory and file modes for everything this loop creates.
const DIRECTORY_MODE: u32 = 0o700;
const FILE_MODE: u32 = 0o600;

type SharedSink = Arc<Mutex<Box<dyn WitnessSink + Send>>>;
type SharedClock = Arc<dyn Clock + Send + Sync>;
/// One worker's thread; its value says whether the child was permanently abandoned or withdrawn.
type WorkerThread = thread::JoinHandle<Result<bool, SupervisorError>>;

/// One child's handle on the pressure step: what it runs now, and a shed posted to it. The pressure
/// step only ever posts; the child's own thread takes the request, after its death check, and does
/// the signalling, so `pid` is always one it spawned and has not reaped.
#[derive(Default)]
struct ShedSlot {
    stopping: bool,
    running: Option<ShedCandidate>,
    request: Option<ShedRequest>,
    /// The child took a request: it is being shed or was shed, and is never planned again.
    taken: bool,
    /// BC5: how the leaf of the child's last death ended, set with `running` cleared.
    leaf_end: Option<LeafEnd>,
}

impl ShedSlot {
    fn post(&mut self, request: ShedRequest) -> bool {
        if self.stopping
            || self.taken
            || self.request.is_some()
            || self.running.as_ref().map(|child| child.pid) != Some(request.pid)
        {
            return false;
        }
        self.request = Some(request);
        true
    }
}

/// A shed posted for one pid; a request for any other pid is stale and dropped.
#[derive(Clone, Copy)]
struct ShedRequest {
    pid: u32,
    record: ShedRecord,
}

/// Every child's [`ShedSlot`], by name, under one lock.
type ShedBoard = Arc<Mutex<BTreeMap<String, ShedSlot>>>;

/// Receives the process state associated with every durable passport rewrite.
pub trait StateObserver: Send + Sync {
    /// Observes one process state after its passport has reached the sink.
    fn on_state(&self, process: &str, state: &str, pid: Option<u32>, incarnation: u64);
}

/// The host clock, which is the only clock outside tests.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_epoch_ms(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|since| since.as_millis() as u64)
            .unwrap_or_default()
    }
}

/// How a supervised run ended.
#[derive(Clone, Debug, PartialEq)]
pub struct RunOutcome {
    /// `0` when the run stopped cleanly; `3` when a declared process was permanently
    /// abandoned or withdrawn (it required a tier and lost it while running).
    /// [`Enforcement::withdrawn`](ark_core::enforce::Enforcement::withdrawn) on its passport entry
    /// says which.
    pub exit_code: i32,
    /// The berth passport as it stood when the last thread finished.
    pub passport: Passport,
}

/// A refusal or failure of supervision itself, as distinct from a child's death.
#[derive(thiserror::Error, Debug)]
pub enum SupervisorError {
    /// The berth names no `data_root`, so the spool has nowhere to live.
    #[error("berth declares no data_root: the spool has nowhere to live")]
    BerthWithoutDataRoot,
    /// The berth's manifest field is not a content address.
    #[error("berth manifest {manifest} is not a CID")]
    BerthManifestNotACid {
        /// The uninterpretable string the berth carried.
        manifest: String,
    },
    /// The berth is placed for a different manifest than the one supplied.
    #[error(
        "berth is placed for manifest {berth}, but the supplied manifest addresses to {manifest}"
    )]
    BerthManifestMismatch {
        /// The CID the berth declares.
        berth: String,
        /// The CID the supplied manifest actually has.
        manifest: String,
    },
    /// A declared process has no local artifact in the berth.
    #[error(
        "process {process} is declared by the manifest, but the berth places no artifact for it"
    )]
    ArtifactNotPlaced {
        /// The declared process with no placement.
        process: String,
    },
    /// The manifest could not be addressed.
    #[error("manifest identity: {0}")]
    Manifest(#[from] ManifestError),
    /// A record could not be projected into the substrate vocabulary.
    #[error("projection: {0}")]
    Projection(#[from] ReaProjectionError),
    /// The spool refused a write or a read.
    #[error("spool: {0}")]
    Sink(#[from] SinkError),
    /// A child could not be started.
    #[error("process {process}: {source}")]
    Driver {
        /// The process being started.
        process: String,
        /// The driver's refusal.
        source: DriverError,
    },
    /// A child's death could not be learned of or consumed.
    #[error("process {process}: {source}")]
    Reap {
        /// The process being waited on.
        process: String,
        /// The reaper's failure.
        source: ReapError,
    },
    /// This process could not claim its orphaned descendants.
    #[error("becoming a subreaper: {0}")]
    Subreaper(ReapError),
    /// A supervision file could not be created or opened.
    #[error("{path}: {message}")]
    Io {
        /// The path that failed.
        path: PathBuf,
        /// The underlying error text.
        message: String,
    },
    /// A supervision thread panicked, which leaves its child's state unknown.
    #[error("supervision of {process} panicked")]
    Panicked {
        /// The process whose thread panicked.
        process: String,
    },
}

/// Runs one [`RuntimeManifest`] in one [`Berth`] until its processes stop.
pub struct Supervisor {
    manifest: RuntimeManifest,
    berth: Berth,
    scope: RuntimeScope,
    driver: Arc<dyn Driver>,
    provides: host_contract::Provides,
    sink: SharedSink,
    clock: SharedClock,
    shutdown: Arc<AtomicBool>,
    observer: Option<Arc<dyn StateObserver>>,
}

impl std::fmt::Debug for Supervisor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Supervisor")
            .field("provides_axes", &self.provides)
            .finish_non_exhaustive()
    }
}

impl Supervisor {
    /// Validates a manifest/berth pairing and builds the one scope every record is
    /// accountable to.
    ///
    /// Called by [`Supervisor::new`], and callable BEFORE it by whoever opens the spool —
    /// the spool needs the same scope, and the refusals belong in one place rather than
    /// duplicated at every construction site.
    pub fn scope_for(
        manifest: &RuntimeManifest,
        berth: &Berth,
    ) -> Result<RuntimeScope, SupervisorError> {
        if berth.data_root.as_os_str().is_empty() {
            return Err(SupervisorError::BerthWithoutDataRoot);
        }

        let scope =
            RuntimeScope::from_berth(berth).map_err(|_| SupervisorError::BerthManifestNotACid {
                manifest: berth.manifest.clone(),
            })?;

        // AV: ark starts no manifest whose stop could outlast its waiters' bound.
        manifest.check_shutdown_grace()?;

        let declared = manifest.cid()?;
        if berth.manifest != declared {
            return Err(SupervisorError::BerthManifestMismatch {
                berth: berth.manifest.clone(),
                manifest: declared,
            });
        }

        for process in &manifest.processes {
            if process.kind == ProcessKind::Delegated {
                continue;
            }
            if !matches!(&process.artifact, ark_core::ArtifactRef::Channel { channel_id } if channel_id.starts_with("bin:"))
                && !berth.artifacts.contains_key(&process.name)
            {
                return Err(SupervisorError::ArtifactNotPlaced {
                    process: process.name.clone(),
                });
            }
        }

        Ok(scope)
    }

    /// Builds a supervisor, refusing any manifest/berth pairing that could not be run.
    pub fn new(
        manifest: RuntimeManifest,
        berth: Berth,
        driver: Box<dyn Driver>,
        sink: Box<dyn WitnessSink + Send>,
        clock: Box<dyn Clock + Send + Sync>,
    ) -> Result<Self, SupervisorError> {
        let scope = Self::scope_for(&manifest, &berth)?;
        Ok(Self {
            manifest,
            berth,
            scope,
            provides: driver.provides(),
            driver: Arc::from(driver),
            sink: Arc::new(Mutex::new(sink)),
            clock: Arc::from(clock),
            shutdown: Arc::new(AtomicBool::new(false)),
            observer: None,
        })
    }

    /// Startup observation retained in memory, never included in a record.
    pub fn provides(&self) -> &host_contract::Provides {
        &self.provides
    }

    /// Refresh after a kernel, driver or hardware change; replaces stale values.
    pub fn reobserve_host(&mut self) {
        self.provides = self.driver.provides();
    }

    /// Adds an observer for state-bearing passport rewrites.
    pub fn with_observer(mut self, observer: Arc<dyn StateObserver>) -> Self {
        self.observer = Some(observer);
        self
    }

    /// The flag a signal handler sets to ask every child to stop.
    pub fn shutdown_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.shutdown)
    }

    /// Supervises every declared process until each one stops, gives up, or is stopped.
    ///
    /// Every worker it started has ended before it returns, also when a later one could not be
    /// created.
    pub fn run(self) -> Result<RunOutcome, SupervisorError> {
        self.run_with(start_worker)
    }

    /// [`Self::run`], with the way a worker's thread is created.
    fn run_with(
        mut self,
        start: impl Fn(Worker) -> std::io::Result<WorkerThread>,
    ) -> Result<RunOutcome, SupervisorError> {
        // Claims this process's orphaned descendants, so a conductor's grandchildren are
        // re-parented HERE rather than to pid 1 and lost. It does not reap them: an adopted
        // orphan stays a zombie for the life of the run, because the only thing that would
        // harvest it is a blind `waitpid(-1)` — and a blind wait would consume a SUPERVISED
        // child's status ahead of `reap_with_rusage`, destroying the rusage its witness is
        // made of. One class is reaped (BD8): a process the bounding driver read from a leaf
        // before killing it is reaped at settle by its own pid. Any other orphan (an unbounded
        // child's, or one that left its leaf) still waits for the filtering reaper, S1 work.
        become_subreaper().map_err(SupervisorError::Subreaper)?;

        let incarnation = self.bump_incarnation()?;
        self.berth.incarnation = incarnation;
        let passport = Arc::new(Mutex::new(self.initial_passport(incarnation)?));
        write_passport(&self.sink, &passport)?;
        if let Some(observer) = &self.observer {
            for process in &self.manifest.processes {
                observer.on_state(&process.name, "idle", None, incarnation);
            }
        }

        let logs = self.berth.data_root.join("ark").join("logs");
        DirBuilder::new()
            .recursive(true)
            .mode(DIRECTORY_MODE)
            .create(&logs)
            .map_err(|error| SupervisorError::Io {
                path: logs.clone(),
                message: error.to_string(),
            })?;

        let board: ShedBoard = Arc::default();
        let finished = Arc::new(AtomicBool::new(false));
        let pressure = self.start_pressure_step(&board, &finished)?;

        let mut failure = None;
        let mut threads = Vec::with_capacity(self.manifest.processes.len());
        for spec in &self.manifest.processes {
            if spec.kind == ProcessKind::Delegated {
                say!(
                    "ark: delegated child {} is owned by another runtime; skipping local start",
                    spec.name
                );
                continue;
            }
            let worker = Worker {
                spec: spec.clone(),
                berth: self.berth.clone(),
                scope: self.scope.clone(),
                incarnation,
                driver: Arc::clone(&self.driver),
                sink: Arc::clone(&self.sink),
                clock: Arc::clone(&self.clock),
                shutdown: Arc::clone(&self.shutdown),
                observer: self.observer.clone(),
                passport: Arc::clone(&passport),
                logs: logs.clone(),
                state: ChildState::Idle,
                held: None,
                running: None,
                incident: None,
                tally: DeathTally::default(),
                last_intent: None,
                pending_death: None,
                pending_witness: None,
                last_give_up_reason: None,
                grace_expired: false,
                gave_up: false,
                last_watch: Instant::now(),
                withdraw_reason: None,
                shed_record: None,
                board: Arc::clone(&board),
                unwritten_intents: Vec::new(),
            };
            match start(worker) {
                Ok(handle) => threads.push((spec.name.clone(), handle)),
                Err(error) => {
                    // The workers already started hold live children: they are asked to stop and
                    // joined below, and this error is the one the run returns.
                    failure = Some(SupervisorError::Io {
                        path: PathBuf::from(format!("thread ark-{}", spec.name)),
                        message: error.to_string(),
                    });
                    self.shutdown.store(true, Ordering::SeqCst);
                    break;
                }
            }
        }

        let mut abandoned = false;
        for (name, handle) in threads {
            match handle.join() {
                Ok(Ok(gave_up)) => abandoned |= gave_up,
                Ok(Err(error)) => failure = failure.or(Some(error)),
                Err(_) => {
                    failure = failure.or(Some(SupervisorError::Panicked {
                        process: name.clone(),
                    }))
                }
            }
        }
        // Every child is down: the pressure step has nothing left to read for.
        finished.store(true, Ordering::SeqCst);
        if let Some(handle) = pressure {
            if handle.join().is_err() {
                failure = failure.or(Some(SupervisorError::Panicked {
                    process: PRESSURE_THREAD.to_string(),
                }));
            }
        }
        if let Some(error) = failure {
            return Err(error);
        }

        let passport = passport.lock().expect("passport lock").clone();
        Ok(RunOutcome {
            // 3 says the ark did not deliver the manifest: a declared process was permanently
            // abandoned or withdrawn below its required tier, and reporting 0 would tell the mesh
            // a dead conductor is fine.
            exit_code: if abandoned { 3 } else { 0 },
            passport,
        })
    }

    /// Starts the one place that reads memory pressure and plans sheds, when the manifest's
    /// envelope declares a shed order. A single thread, so one reading and one plan per tick
    /// cover every running child, and two children can never each shed "the first rung".
    fn start_pressure_step(
        &self,
        board: &ShedBoard,
        finished: &Arc<AtomicBool>,
    ) -> Result<Option<thread::JoinHandle<()>>, SupervisorError> {
        // A stored head may predate declaration checks. Keep serving, but never
        // act on an unusable shed order or a set of invalid thresholds.
        if let Err(error) = self.manifest.check_declared_envelope(None) {
            say(&format!(
                "ark: {error} — nothing is shed in this incarnation"
            ));
            return Ok(None);
        }
        let Some(envelope) = self
            .manifest
            .envelope
            .clone()
            .filter(|envelope| !envelope.shed_order.is_empty())
        else {
            return Ok(None);
        };
        match envelope.measure {
            ark_core::manifest::Measure::Committed => {}
            ark_core::manifest::Measure::Unknown => {
                say(
                    "ark: the envelope's memory measure is one this ark does not implement; \
                     nothing is shed in this incarnation",
                );
                return Ok(None);
            }
        }
        let step = PressureStep {
            bands: ShedBands::from_envelope(&envelope),
            envelope,
            graces: self
                .manifest
                .processes
                .iter()
                .map(|spec| (spec.name.clone(), spec.policy.shutdown.grace_ms))
                .collect(),
            board: Arc::clone(board),
            driver: Arc::clone(&self.driver),
            clock: Arc::clone(&self.clock),
            shutdown: Arc::clone(&self.shutdown),
            finished: Arc::clone(finished),
        };
        thread::Builder::new()
            .name(PRESSURE_THREAD.to_string())
            .spawn(move || step.run())
            .map(Some)
            .map_err(|error| SupervisorError::Io {
                path: PathBuf::from(format!("thread {PRESSURE_THREAD}")),
                message: error.to_string(),
            })
    }

    /// Reads the previous passport and returns the incarnation this run occupies.
    fn bump_incarnation(&self) -> Result<u64, SupervisorError> {
        let previous = self
            .sink
            .lock()
            .expect("sink lock")
            .load_passport()?
            .map(|passport| passport.incarnation)
            .unwrap_or_default();
        Ok(previous.max(self.berth.incarnation).saturating_add(1))
    }

    fn initial_passport(&self, incarnation: u64) -> Result<Passport, SupervisorError> {
        let tier = self.driver.fingerprint().effective_tier;
        let observation = elohim_device_runtime::manifest_store::observe_local(&self.manifest)
            .unwrap_or_default();
        Ok(Passport {
            schema: RECORD_SCHEMA,
            kind: PASSPORT_KIND.to_string(),
            manifest: self.berth.manifest.clone(),
            node: self.berth.node.clone(),
            incarnation,
            ark_version: env!("CARGO_PKG_VERSION").to_string(),
            processes: self
                .manifest
                .processes
                .iter()
                .map(|spec| ProcessPassport {
                    name: spec.name.clone(),
                    artifact_sha256: String::new(),
                    artifact_path: String::new(),
                    pid: None,
                    started_at_epoch_ms: None,
                    ready: false,
                    effective_tier: tier.clone(),
                    deaths_in_window: 0,
                    enforcement: None,
                    shed: None,
                })
                .collect(),
            follows: observation.follows,
            tools: observation.tools,
            last_verdict: None,
            updated_at_epoch_ms: self.clock.now_epoch_ms(),
        })
    }
}

fn start_worker(worker: Worker) -> std::io::Result<WorkerThread> {
    thread::Builder::new()
        .name(format!("ark-{}", worker.spec.name))
        .spawn(move || worker.run_to_end())
}

/// What one child's supervision loop should do after applying an action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Flow {
    Continue,
    Exit,
}

/// Raises the shutdown flag unless it is disarmed, including when its thread unwinds.
///
/// A supervision thread that panics leaves its child's state unknown, and the manifest is a
/// whole: siblings still running under an unknown half are worse than a runtime that stopped.
/// Without this, `run` would block forever joining siblings nobody had asked to stop.
struct PanicGuard {
    shutdown: Arc<AtomicBool>,
    armed: bool,
}

impl PanicGuard {
    fn new(shutdown: Arc<AtomicBool>) -> Self {
        Self {
            shutdown,
            armed: true,
        }
    }

    /// The clean-exit path: a thread that returned — `GaveUp` included — leaves siblings alone.
    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for PanicGuard {
    fn drop(&mut self) {
        if self.armed {
            self.shutdown.store(true, Ordering::SeqCst);
        }
    }
}

/// A deadline `after` from now, clamped rather than panicking.
///
/// `Instant + Duration` panics on overflow, and every duration reaching this function is
/// manifest-declared (`patience_ms`, backoff seconds). A number somebody wrote in a JSON file
/// must never be able to kill the loop whose whole job is to witness deaths.
fn deadline_after(after: Duration) -> Instant {
    let now = Instant::now();
    now.checked_add(after)
        .or_else(|| now.checked_add(OVERFLOW_DEADLINE))
        .unwrap_or(now)
}

/// A child that is currently running, with the taps reading its output.
struct Running {
    pid: u32,
    stdout: StreamTap,
    stderr: StreamTap,
    artifact_sha256: String,
    artifact_path: PathBuf,
    started_at_epoch_ms: u64,
}

/// A death that has been observed and consumed, awaiting its witness.
struct PendingDeath {
    pid: u32,
    class: ExitClass,
    sample: ProcessSample,
    passport: Passport,
    artifact_sha256: String,
    artifact_path: PathBuf,
    started_at_epoch_ms: u64,
    died_at_epoch_ms: u64,
    stdout_tail: Vec<String>,
    stderr_tail: Vec<String>,
    breach: Option<ark_core::enforce::Breach>,
}

/// The supervision of one declared child.
struct Worker {
    spec: ChildSpec,
    berth: Berth,
    scope: RuntimeScope,
    incarnation: u64,
    driver: Arc<dyn Driver>,
    sink: SharedSink,
    clock: SharedClock,
    shutdown: Arc<AtomicBool>,
    observer: Option<Arc<dyn StateObserver>>,
    passport: Arc<Mutex<Passport>>,
    logs: PathBuf,

    state: ChildState,
    /// The child this worker started and has not seen dead: set as soon as the driver returns it,
    /// cleared before it is reaped and settled. What a panic would leave to nobody.
    held: Option<u32>,
    running: Option<Running>,
    incident: Option<Incident>,
    tally: DeathTally,
    last_intent: Option<Intent>,
    pending_death: Option<PendingDeath>,
    pending_witness: Option<DeathWitness>,
    last_give_up_reason: Option<GiveUpReason>,
    grace_expired: bool,
    gave_up: bool,
    /// When the child's bound was last looked at ([`Worker::watch_bound`]).
    last_watch: Instant,
    /// Why the child is being withdrawn, once it is: it lost a tier it required.
    withdraw_reason: Option<String>,
    /// The record of the shed this child is under, once the pressure step asked for one.
    shed_record: Option<ShedRecord>,
    /// The pressure step's handles, this child's among them.
    board: ShedBoard,
    /// BD5: intents of a decided stop (a withdrawal's or a shed's) the sink refused, oldest
    /// first, written at the next state change that can write them.
    unwritten_intents: Vec<Intent>,
}

/// A child's start whose passport write failed.
struct UnwrittenStart {
    error: SupervisorError,
    /// The passport on disk names the child all the same, or could not be read to rule that out.
    may_name: bool,
}

impl Worker {
    /// The whole of a worker's thread. A supervision that panics leaves its child to nobody, so
    /// that child is ended here. A supervision that returns an error does not end a recorded child:
    /// only a later record failed, the child still does its work, and on a full disk nothing could
    /// start it again. This keeps up only a child WITHOUT a bound: the kernel kills a bounded one
    /// when this thread ends (`PR_SET_PDEATHSIG`, see [`crate::enforce`]).
    fn run_to_end(mut self) -> Result<bool, SupervisorError> {
        // Armed for the whole of `supervise`, including the unwind: `run` would otherwise block
        // forever joining siblings nobody has asked to stop.
        let mut guard = PanicGuard::new(Arc::clone(&self.shutdown));
        match catch_unwind(AssertUnwindSafe(|| self.supervise())) {
            Ok(outcome) => {
                // One child that cannot be supervised ends the run: the manifest is a whole, and
                // half a runtime is not a smaller success. A clean return disarms the guard:
                // `GaveUp` is a decision, not a failure, and it leaves the siblings running.
                if outcome.is_ok() {
                    guard.disarm();
                }
                // A shed child (`ChildState::Shed`) is not in this list: a shed is the envelope
                // doing what the manifest declared, and it leaves the ark's exit code as it would
                // have been without it.
                outcome.map(|()| self.gave_up || self.state == ChildState::Withdrawn)
            }
            Err(panic) => {
                // The siblings are asked to stop before this child is given its grace.
                drop(guard);
                if let Some(pid) = self.held {
                    self.end_child(pid, "its supervision panicked");
                }
                resume_unwind(panic)
            }
        }
    }

    /// Ends a child that would be left to nobody, as its planned stop would: its own signal, its
    /// declared grace, then a kill. It is reaped and settled within a bound, or named.
    fn end_child(&mut self, pid: u32, why: &str) {
        let stop = &self.spec.policy.shutdown;
        // Asked first whether it has exited: a pid already consumed is never signalled.
        let mut exit = exits_within(pid, Duration::ZERO);
        if exit == ExitWait::NotYet {
            let _ = self.driver.signal(pid, stop.signal);
            exit = exits_within(pid, Duration::from_millis(stop.grace_ms));
        }
        if exit == ExitWait::NotYet {
            self.kill_child(pid, why);
        } else if self.reap_exited(pid, exit) {
            self.note_ended(pid, why);
        }
    }

    /// Kills a child ark gives up; it is reaped and settled within a bound, or named.
    fn kill_child(&mut self, pid: u32, why: &str) {
        if self.kill_and_reap(pid) {
            self.note_ended(pid, why);
        } else {
            say!(
                "ark: {} (pid {pid}) was killed because {why}, but was not reaped within {} s: it \
                 may still be running",
                self.spec.name,
                KILLED_CHILD_REAP.as_secs()
            );
        }
    }

    /// Says that a child was ended, and takes its pid off the passport. Best effort, and never in
    /// place of the failure being returned: a panic may have poisoned the locks this takes.
    fn note_ended(&mut self, pid: u32, why: &str) {
        say!(
            "ark: {} (pid {pid}) was ended because {why}",
            self.spec.name
        );
        self.state = ChildState::Idle;
        let _ = catch_unwind(AssertUnwindSafe(|| {
            self.update_passport_or_say(|entry| {
                entry.pid = None;
                entry.ready = false;
            });
        }));
    }

    /// Kills an unreaped child through the driver, and by pid as a backstop, then reaps and
    /// settles it. `false`: it had not exited within [`KILLED_CHILD_REAP`], or was not reaped.
    fn kill_and_reap(&mut self, pid: u32) -> bool {
        let _ = self.driver.signal(pid, libc::SIGKILL);
        // SAFETY: plain integers; `pid` is this supervisor's own child, not yet reaped.
        unsafe { libc::kill(pid as libc::pid_t, libc::SIGKILL) };
        let exit = exits_within(pid, KILLED_CHILD_REAP);
        exit != ExitWait::NotYet && self.reap_exited(pid, exit)
    }

    /// Reaps and settles a child that has exited, unless somebody else reaped it: then its pid may
    /// be another process's, and is not waited on again. `false`: the reap failed, which is said.
    fn reap_exited(&mut self, pid: u32, exit: ExitWait) -> bool {
        self.held = None;
        if exit == ExitWait::NotOurs {
            return true;
        }
        match self.driver.reap_and_settle(pid) {
            Ok(_) | Err(ReapError::NoSuchChild { .. }) => true,
            Err(error) => {
                say!(
                    "ark: {} (pid {pid}) exited but was not reaped: {error}",
                    self.spec.name
                );
                false
            }
        }
    }

    /// Drives `step` until this child reaches a state with nothing left to observe.
    fn supervise(&mut self) -> Result<(), SupervisorError> {
        let mut events: VecDeque<Event> = VecDeque::from([Event::SpawnRequested]);
        loop {
            let event = match events.pop_front() {
                Some(event) => event,
                None => match self.poll()? {
                    Some(event) => event,
                    None => return Ok(()),
                },
            };

            let (next, actions) = step(self.state.clone(), event);
            if matches!(
                next,
                ChildState::Withdrawing { .. }
                    | ChildState::ReadinessFailed { .. }
                    | ChildState::Dying { .. }
            ) {
                if let Some(slot) = self
                    .board
                    .lock()
                    .expect("shed board lock")
                    .get_mut(&self.spec.name)
                {
                    slot.stopping = true;
                }
            }
            self.state = self.stamp(next);
            self.write_unwritten_intents();

            // One batch, one kill intent: `step` records the intent itself where it knows a
            // kill is coming (a rung that ran out of patience), and stays silent where the
            // kill is the grace period expiring. The write-ahead rule holds either way.
            let mut kill_recorded = actions
                .iter()
                .any(|action| matches!(action, Action::RecordIntent(IntentAction::Kill)));
            for action in actions {
                if self.apply(action, &mut events, &mut kill_recorded)? == Flow::Exit {
                    self.hold_open_while_shed();
                    return Ok(());
                }
            }
        }
    }

    /// BC2: a shed child whose restart policy is permanent was declared to run for as long as ark
    /// does, so a shed is not the end of the run: its thread stays until ark's stop is asked, and
    /// the run then ends by the ordinary shutdown with its ordinary exit code. A shed child that is
    /// not permanent ends its thread at once, as before (the split `epr device supervise` already
    /// makes when it waits only for permanent children).
    fn hold_open_while_shed(&self) {
        if !matches!(self.state, ChildState::Shed)
            || !matches!(
                self.spec.policy.restart,
                ark_core::manifest::Restart::Permanent
            )
        {
            return;
        }
        while !self.shutdown.load(Ordering::SeqCst) {
            thread::sleep(SLEEP_TICK);
        }
    }

    /// Stamps the wall-clock instant `step` deliberately does not know.
    fn stamp(&mut self, state: ChildState) -> ChildState {
        match state {
            ChildState::Dying {
                pid,
                since_epoch_ms: 0,
            } => {
                self.grace_expired = false;
                ChildState::Dying {
                    pid,
                    since_epoch_ms: self.now_ms(),
                }
            }
            ChildState::Withdrawing {
                pid,
                since_epoch_ms: 0,
            } => {
                self.grace_expired = false;
                ChildState::Withdrawing {
                    pid,
                    since_epoch_ms: self.now_ms(),
                }
            }
            ChildState::Shedding {
                pid,
                since_epoch_ms: 0,
            } => {
                self.grace_expired = false;
                ChildState::Shedding {
                    pid,
                    since_epoch_ms: self.now_ms(),
                }
            }
            ChildState::ReadinessFailed {
                pid,
                rung,
                since_epoch_ms: 0,
            } => {
                self.grace_expired = false;
                ChildState::ReadinessFailed {
                    pid,
                    rung,
                    since_epoch_ms: self.now_ms(),
                }
            }
            other => other,
        }
    }

    /// Observes the world until it yields the next event, or `None` when the child's
    /// supervision is over.
    fn poll(&mut self) -> Result<Option<Event>, SupervisorError> {
        match self.state.clone() {
            // Terminal: `Idle` is only re-entered after a stop, and `GaveUp` is permanent.
            ChildState::Idle | ChildState::GaveUp | ChildState::Withdrawn | ChildState::Shed => {
                Ok(None)
            }
            // Transient: the follow-up event is always enqueued by the action that made them.
            ChildState::Spawning { .. } | ChildState::Dead => Ok(None),
            ChildState::Booting { pid, rung } => self.poll_booting(pid, rung),
            ChildState::Live { pid } => self.poll_live(pid),
            ChildState::Dying {
                pid,
                since_epoch_ms,
            }
            | ChildState::Withdrawing {
                pid,
                since_epoch_ms,
            }
            | ChildState::Shedding {
                pid,
                since_epoch_ms,
            }
            | ChildState::ReadinessFailed {
                pid,
                since_epoch_ms,
                ..
            } => self.poll_dying(pid, since_epoch_ms),
        }
    }

    /// Climbs one rung, preferring an observed death over the rung's patience budget.
    fn poll_booting(&mut self, pid: u32, rung: usize) -> Result<Option<Event>, SupervisorError> {
        let of = self.spec.readiness.len();
        let Some(probe) = self.spec.readiness.get(rung).cloned() else {
            // A child that declares no readiness probe makes no readiness claim, so the ark
            // never asserts one on its behalf — and never resets its death window either.
            // It is supervised for death and for shutdown, and nothing else.
            return self.poll_live(pid);
        };

        let patience = Duration::from_millis(match &probe {
            Probe::StdoutLine { patience_ms, .. }
            | Probe::TcpListen { patience_ms, .. }
            | Probe::ExecutableIdentity { patience_ms } => *patience_ms,
        });
        let deadline = deadline_after(patience);

        loop {
            // Death BEFORE shutdown, always. A child that died while this thread slept is
            // dead however the flag now stands, and reading the flag first would launder that
            // death into a clean stop: no witness on disk, no verdict, and an incident closed
            // as if the ark had meant it. A stop we asked for can wait one more poll; a death
            // nobody witnessed is gone.
            if let Some(event) = self.check_death(pid)? {
                return Ok(Some(event));
            }
            if let Some(event) = self.shutdown_event() {
                return Ok(Some(event));
            }
            if let Some(event) = self.shed_event(pid)? {
                return Ok(Some(event));
            }
            if let Some(event) = self.watch_bound(pid)? {
                return Ok(Some(event));
            }
            if self.probe_satisfied(&probe) {
                return Ok(Some(Event::RungPassed { rung, of }));
            }
            if Instant::now() >= deadline {
                return Ok(Some(Event::RungTimedOut { rung }));
            }
            thread::sleep(BOOT_POLL);
        }
    }

    /// Watches a running child for its death or for a shutdown request.
    fn poll_live(&mut self, pid: u32) -> Result<Option<Event>, SupervisorError> {
        loop {
            // Death before shutdown, for the reason `poll_booting` states: the flag is a
            // request, the death already happened, and only one of the two can be lost.
            if let Some(event) = self.check_death(pid)? {
                return Ok(Some(event));
            }
            if let Some(event) = self.shutdown_event() {
                return Ok(Some(event));
            }
            if let Some(event) = self.shed_event(pid)? {
                return Ok(Some(event));
            }
            if let Some(event) = self.watch_bound(pid)? {
                return Ok(Some(event));
            }
            thread::sleep(LIVE_POLL);
        }
    }

    /// Waits out the grace period, then reports it expired exactly once.
    fn poll_dying(
        &mut self,
        pid: u32,
        since_epoch_ms: u64,
    ) -> Result<Option<Event>, SupervisorError> {
        let grace = self.spec.policy.shutdown.grace_ms;
        loop {
            if let Some(event) = self.check_death(pid)? {
                return Ok(Some(event));
            }
            if !self.grace_expired && self.now_ms().saturating_sub(since_epoch_ms) >= grace {
                self.grace_expired = true;
                return Ok(Some(Event::GraceExpired));
            }
            thread::sleep(DYING_POLL);
        }
    }

    /// Looks at the child's bound once per [`WATCH_TICK`], through the driver
    /// ([`Driver::recheck`]). Called only after `check_death` found the child alive and unreaped,
    /// from the one thread that reaps it, so `pid` names no other process. A lowering is written
    /// to the passport at once, at the tier the child now holds; a child that required a tier it
    /// no longer meets is withdrawn: the passport records the requirement it missed, and the
    /// returned event stops it with its own shutdown signal.
    fn watch_bound(&mut self, pid: u32) -> Result<Option<Event>, SupervisorError> {
        if self.last_watch.elapsed() < WATCH_TICK {
            return Ok(None);
        }
        self.last_watch = Instant::now();
        let Some(recheck) = self.driver.recheck(pid) else {
            return Ok(None);
        };
        let required = self
            .spec
            .quota
            .as_ref()
            .and_then(|quota| quota.require_tier.clone());
        let mut enforcement = recheck.enforcement;
        let withdraw = must_stop(&enforcement, required.as_ref());
        if withdraw {
            // A withdrawal is its own fact; `refused_below` stays the start-time refusal.
            enforcement.withdrawn = Some(Withdrawal {
                required: required.clone().unwrap_or_default(),
                held: enforcement.tier.clone(),
                why: recheck.why,
            });
        }
        let tier = enforcement.tier.clone();
        // A passport that cannot be written now never loses the withdrawal: the fact is held
        // in memory, the child is still stopped, and the next write (its death) carries it.
        self.update_passport_or_say(|entry| {
            entry.effective_tier = tier.clone();
            entry.enforcement = Some(enforcement);
        });
        if !withdraw {
            return Ok(None);
        }
        let reason = format!(
            "withdrawn: required tier {:?}, holds {tier:?} after {:?}",
            required.unwrap_or_default(),
            recheck.why
        );
        say!("ark: {} {reason}", self.spec.name);
        self.withdraw_reason = Some(reason);
        Ok(Some(Event::WithdrawRequested {
            signal: self.spec.policy.shutdown.signal,
        }))
    }

    /// Takes a shed the pressure step posted for this very pid. Called only after `check_death`
    /// found the child alive and unreaped, so a death that raced the request has already been
    /// judged as a death, and the request (for a pid now gone) is dropped there. The record is on
    /// the passport before the signal is sent.
    fn shed_event(&mut self, pid: u32) -> Result<Option<Event>, SupervisorError> {
        let request = {
            let mut board = self.board.lock().expect("shed board lock");
            let Some(slot) = board.get_mut(&self.spec.name) else {
                return Ok(None);
            };
            match slot.request.take() {
                Some(request) if request.pid == pid => {
                    slot.taken = true;
                    Some(request)
                }
                Some(stale) => {
                    say(&format!(
                        "ark: dropped the shed asked of {} for pid {}: it now runs pid {pid}",
                        self.spec.name, stale.pid
                    ));
                    None
                }
                None => None,
            }
        };
        let Some(request) = request else {
            return Ok(None);
        };
        say(&format!(
            "ark: {} (pid {pid}) is shed at {:?} (rung {}); its stop signal follows",
            self.spec.name, request.record.band, request.record.rung
        ));
        self.shed_record = Some(request.record);
        // As with a withdrawal: a failed write never loses the shed.
        self.update_passport_or_say(|entry| entry.shed = Some(request.record));
        Ok(Some(Event::ShedRequested {
            signal: self.spec.policy.shutdown.signal,
        }))
    }

    /// Learns of a death without consuming it, then consumes it with its accounting.
    fn check_death(&mut self, pid: u32) -> Result<Option<Event>, SupervisorError> {
        let observed = wait_nowait(pid).map_err(|source| SupervisorError::Reap {
            process: self.spec.name.clone(),
            source,
        })?;
        let WaitEvent::Exited { sample, .. } = observed else {
            return Ok(None);
        };

        // The zombie's `/proc` first, because `wait4` frees the pid for reuse the instant it
        // returns; `rusage` second, because a zombie has neither peak RSS nor CPU time.
        let live = proc_status_sample(pid).unwrap_or(sample);
        self.held = None;
        let (settled, accounted) =
            self.driver
                .reap_and_settle(pid)
                .map_err(|source| SupervisorError::Reap {
                    process: self.spec.name.clone(),
                    source,
                })?;
        let class = settled.class;
        let leaf_end = settled.leaf;
        // BC4: a shed child's record says what became of its leaf.
        if let Some(record) = self.shed_record.as_mut() {
            record.leaf = Some(shed_leaf(leaf_end));
        }
        let shed_now = self.shed_record;
        if let Some(killed) = settled
            .breach
            .as_ref()
            .and_then(|breach| breach.killed.as_ref())
        {
            say!(
                "ark: {} killed for its {:?} bound of {} at tier {:?}",
                self.spec.name,
                killed.resource,
                killed.limit,
                killed.tier
            );
        }

        thread::sleep(PIPE_DRAIN_GRACE);
        let tail = self.spec.listen.tail_lines;
        let (stdout_tail, stderr_tail) = match &self.running {
            Some(running) => (
                running
                    .stdout
                    .ring
                    .lock()
                    .expect("stdout ring")
                    .last_n(tail),
                running
                    .stderr
                    .ring
                    .lock()
                    .expect("stderr ring")
                    .last_n(tail),
            ),
            None => (Vec::new(), Vec::new()),
        };
        let (artifact_sha256, artifact_path, started_at_epoch_ms) = match &self.running {
            Some(running) => (
                running.artifact_sha256.clone(),
                running.artifact_path.clone(),
                running.started_at_epoch_ms,
            ),
            None => (String::new(), PathBuf::new(), 0),
        };

        let passport = self.passport.lock().expect("passport lock").clone();
        self.running = None;
        if let Some(slot) = self
            .board
            .lock()
            .expect("shed board lock")
            .get_mut(&self.spec.name)
        {
            slot.running = None;
            slot.leaf_end = Some(leaf_end);
            // A request for the pid that just died is stale: that death is judged as a death.
            if let Some(stale) = slot.request.take() {
                say(&format!(
                    "ark: dropped the shed asked of {} (pid {}): it died before taking it, and its \
                     death is judged as a death",
                    self.spec.name, stale.pid
                ));
            }
        }
        // The passport says what is true NOW, and what is true now is that nothing is
        // running under this name — on every death path, including a deliberate stop, which
        // writes no witness at all.
        let mark_dead = |entry: &mut ProcessPassport| {
            entry.pid = None;
            entry.ready = false;
            if shed_now.is_some() {
                entry.shed = shed_now;
            }
        };
        // BD6: the death of a child under a stop ark decided (a withdrawal or a shed) is
        // witnessed even when this write fails: the held passport keeps the fact, the failure is
        // said, and the next write carries it. Any other death keeps the write-ahead rule.
        if self.stop_is_decided() {
            self.update_passport_or_say(mark_dead);
        } else {
            self.update_passport(mark_dead)?;
        }
        self.pending_death = Some(PendingDeath {
            pid,
            class,
            sample: merge_samples(live, accounted),
            passport,
            artifact_sha256,
            artifact_path,
            started_at_epoch_ms,
            died_at_epoch_ms: self.now_ms(),
            stdout_tail,
            stderr_tail,
            breach: settled.breach,
        });
        Ok(Some(Event::Died { class }))
    }

    /// A restart (a spawn that follows a witnessed death, whose incident is still open) the
    /// raised stop flag cancels. A first start is not a restart and is left to the machine.
    fn restart_cancelled_by_stop(&self) -> bool {
        self.shutdown.load(Ordering::SeqCst)
            && self
                .incident
                .as_ref()
                .is_some_and(|incident| incident.is_open())
    }

    /// The stop request a raised shutdown flag becomes, carrying the child's own signal.
    fn shutdown_event(&self) -> Option<Event> {
        self.shutdown
            .load(Ordering::SeqCst)
            .then_some(Event::StopRequested {
                signal: self.spec.policy.shutdown.signal,
            })
    }

    fn probe_satisfied(&self, probe: &Probe) -> bool {
        match probe {
            Probe::ExecutableIdentity { .. } => self.running.as_ref().is_some_and(|running| {
                self.driver
                    .running_artifact_sha256(running.pid)
                    .is_some_and(|actual| actual == running.artifact_sha256)
            }),
            Probe::StdoutLine { contains, .. } => self.running.as_ref().is_some_and(|running| {
                running
                    .stdout
                    .matched
                    .lock()
                    .expect("stdout matcher")
                    .iter()
                    .any(|needle| needle == contains)
            }),
            Probe::TcpListen { port_key, .. } => {
                self.berth.ports.get(port_key).is_some_and(|port| {
                    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, *port));
                    TcpStream::connect_timeout(&address, TCP_CONNECT_TIMEOUT).is_ok()
                })
            }
        }
    }

    /// Performs one [`Action`], enqueuing whatever event it produces.
    fn apply(
        &mut self,
        action: Action,
        events: &mut VecDeque<Event>,
        kill_recorded: &mut bool,
    ) -> Result<Flow, SupervisorError> {
        match action {
            Action::RecordIntent(action) => self.record_intent(action)?,
            Action::Spawn => {
                // Once the ark's stop has been asked, a child that died is not started again.
                // The restart was decided (and its intent written) before the stop, or the stop
                // arrived during its backoff; either way the new child would only be stopped at
                // once, and the stop would wait out its whole grace. The death stays witnessed;
                // the incident it opened closes as stopped, as a stop's does.
                if self.restart_cancelled_by_stop() {
                    // AT: the restart this cancels never ran, so the incident it closes does not
                    // list it. Its intent was written ahead and stays in the intent log as the
                    // decision it was.
                    if let (Some(incident), Some(intent)) =
                        (self.incident.as_mut(), self.last_intent.as_ref())
                    {
                        if matches!(intent.action, IntentAction::Restart { .. }) {
                            incident.restarts.pop();
                        }
                    }
                    self.state = ChildState::Idle;
                    self.notify_state();
                    self.close_incident(IncidentCloseKind::Stopped)?;
                    return Ok(Flow::Exit);
                }
                // A refusal propagates: a child that never started is a supervision failure,
                // not a death (see `spawn`).
                let pid = self.spawn()?;
                events.push_back(Event::Spawned { pid });
            }
            Action::OpenIncident => self.open_incident(),
            Action::WriteWitness => self.write_witness()?,
            Action::Decide => {
                let verdict = self.decide()?;
                events.push_back(Event::VerdictReached { verdict });
            }
            Action::SleepThen(seconds) => self.sleep_then(seconds),
            Action::SendSignal(signal) => self.signal(signal),
            Action::Kill => {
                if !*kill_recorded {
                    if let Err(error) = self.record_intent(IntentAction::Kill) {
                        // Its grace is over: a stop already asked is finished, recorded or not.
                        if let Some(pid) = self.running.as_ref().map(|running| running.pid) {
                            self.kill_child(pid, "its stop ran out of grace");
                        }
                        return Err(error);
                    }
                    *kill_recorded = true;
                }
                self.signal(libc::SIGKILL);
            }
            Action::CloseIncident(kind) => self.close_incident(kind)?,
            Action::MarkReady => self.mark_ready()?,
            Action::Exit => return Ok(Flow::Exit),
        }
        Ok(Flow::Continue)
    }

    /// Writes the decision before the action it names, and remembers it for the next witness.
    fn record_intent(&mut self, action: IntentAction) -> Result<(), SupervisorError> {
        // `step` carries only the policy signal on a stop; the grace period is the child's
        // own policy and is stamped here, so the log says what will actually be waited out.
        let action = match action {
            IntentAction::Stop { signal, .. } => IntentAction::Stop {
                signal,
                grace_ms: self.spec.policy.shutdown.grace_ms,
            },
            other => other,
        };
        let intent = Intent {
            at_epoch_ms: self.now_ms(),
            incarnation: self.incarnation,
            process: self.spec.name.clone(),
            action: action.clone(),
            reason: self.reason_for(&action),
        };
        let written = self.sink.lock().expect("sink lock").intent(&intent);
        if let Err(error) = written {
            if !self.stop_is_decided() {
                // An ordinary stop, a restart or a first start: the write-ahead rule holds and
                // the run fails before the action (unchanged).
                return Err(error.into());
            }
            // BD5: a withdrawal or a shed was decided by ark itself; its signal is sent whether
            // or not the intent was written, and the intent is written at the next state change
            // if it can be. One line per failure; later failures while one is pending are not
            // repeated.
            if self.unwritten_intents.is_empty() {
                say(&format!(
                    "ark: {}'s stop intent could not be written ({error}); the signal is sent \
                     anyway, and the intent is written at the next state change if it can be",
                    self.spec.name
                ));
            }
            self.unwritten_intents.push(intent.clone());
            self.last_intent = Some(intent);
            return Ok(());
        }

        // A restart is an output of the incident it recovers from: the atom appended to the
        // flow sidecar is the same one named here, so the projection and the log agree.
        if matches!(action, IntentAction::Restart { .. }) {
            if let Some(incident) = self.incident.as_mut() {
                let atom = atom_cid(&intent.as_rea_intent(&self.scope))
                    .map_err(|error| ReaProjectionError::Encode(error.to_string()))?;
                incident.restarts.push(atom.to_string());
            }
        }

        self.last_intent = Some(intent);
        Ok(())
    }

    /// Whether the child is being stopped by ark's own decision (a withdrawal or a shed), whose
    /// stop is carried out even when its intent cannot be written (BD5).
    fn stop_is_decided(&self) -> bool {
        matches!(
            self.state,
            ChildState::Withdrawing { .. } | ChildState::Shedding { .. }
        )
    }

    /// BD5: writes the intents a decided stop could not write, in order, stopping at the first
    /// that still fails (said once, when it first failed).
    fn write_unwritten_intents(&mut self) {
        if self.unwritten_intents.is_empty() {
            return;
        }
        let mut sink = self.sink.lock().expect("sink lock");
        let mut written = 0;
        for intent in &self.unwritten_intents {
            if sink.intent(intent).is_err() {
                break;
            }
            written += 1;
        }
        drop(sink);
        self.unwritten_intents.drain(..written);
        if written > 0 && self.unwritten_intents.is_empty() {
            say(&format!(
                "ark: {}'s stop intent is now written ({written} late)",
                self.spec.name
            ));
        }
    }

    fn reason_for(&self, action: &IntentAction) -> String {
        match action {
            IntentAction::Spawn => format!("first start of {} in this incarnation", self.spec.name),
            IntentAction::Restart { attempt, after_s } => {
                format!("restart attempt {attempt} after {after_s}s of backoff")
            }
            IntentAction::Stop { signal, grace_ms } => match &self.withdraw_reason {
                Some(reason) => format!("{reason}: signal {signal}, then {grace_ms}ms of grace"),
                // The shed itself is recorded in the passport's and the witness's `shed` record,
                // never in this text.
                None if self.shed_record.is_some() => {
                    format!(
                        "stopped by the pressure step: signal {signal}, then {grace_ms}ms of grace"
                    )
                }
                None => format!("shutdown requested: signal {signal}, then {grace_ms}ms of grace"),
            },
            IntentAction::Kill => {
                if self.grace_expired {
                    "grace period expired".to_string()
                } else if let ChildState::ReadinessFailed { rung, .. } = self.state {
                    format!("readiness rung {rung} patience exhausted")
                } else {
                    "readiness patience exhausted".to_string()
                }
            }
            IntentAction::GiveUp => match &self.last_give_up_reason {
                Some(reason) => format!("restart policy gave up: {reason:?}"),
                None => "restart policy gave up".to_string(),
            },
        }
    }

    /// Starts the child, taps its output, and records what was actually executed.
    ///
    /// A driver refusal — at the first spawn or at a restart — is a supervision FAILURE and
    /// leaves as an `Err`, never as a death. Nothing ran, so there is no exit status to
    /// classify, no rusage to account, and no witness to write; calling it a death would put a
    /// fabricated exit in the spool. Judging a refusal the way a crash is judged (a restart
    /// policy that can give up on a child whose artifact has gone missing) needs `ExitClass` to
    /// grow a never-started `SpawnFailed { errno }` variant, which is S1 work.
    fn spawn(&mut self) -> Result<u32, SupervisorError> {
        // Opened before the start: a log that cannot be opened starts nothing. It stays a condition of
        // the start: opening one that exists takes no disk space.
        let stdout_log = self.log_file("stdout")?;
        let stderr_log = self.log_file("stderr")?;
        let started = match self.driver.start(&self.spec, &self.berth) {
            Ok(started) => started,
            Err(DriverError::TierRefused(enforcement)) => return self.refuse(enforcement),
            Err(source) => {
                return Err(SupervisorError::Driver {
                    process: self.spec.name.clone(),
                    source,
                })
            }
        };
        self.held = Some(started.pid);
        // The one choke point for a requirement: every driver checks it before it launches, and
        // the supervisor re-checks what the driver says it achieved. A driver that started a
        // child below its requirement has made a refused start: the child is killed through the
        // driver, reaped, and the refusal witnessed like any other.
        let required = self
            .spec
            .quota
            .as_ref()
            .and_then(|quota| quota.require_tier.as_ref());
        if required.is_some() {
            let achieved = started.enforcement.clone().unwrap_or_else(|| {
                ark_core::enforce::unbounded(
                    &ark_core::enforce::child_bound(None, self.spec.quota.as_ref()),
                    ark_core::enforce::NotApplied::NoBoundingDriver,
                )
            });
            if let Err(DriverError::TierRefused(mut enforcement)) =
                crate::driver::require_tier(required, achieved)
            {
                // The driver started a child below its requirement: it ran, so it is killed
                // (through the driver, and by pid as a backstop), reaped within a bound, and the
                // refusal says it ran. A child that cannot be reaped in the bound is reported,
                // never waited on.
                let pid = started.pid;
                drop(started);
                if !self.kill_and_reap(pid) {
                    say!(
                        "ark: {} (pid {pid}) was started below its required tier and killed, but was not reaped within {} s",
                        self.spec.name,
                        KILLED_CHILD_REAP.as_secs()
                    );
                }
                enforcement.started_then_killed = true;
                return self.refuse(enforcement);
            }
        }
        if let Some(enforcement) = &started.enforcement {
            say!(
                "ark: {} started at {}",
                self.spec.name,
                enforcement.summary()
            );
        }

        let needles: Vec<String> = self
            .spec
            .readiness
            .iter()
            .filter_map(|probe| match probe {
                Probe::StdoutLine { contains, .. } => Some(contains.clone()),
                Probe::TcpListen { .. } | Probe::ExecutableIdentity { .. } => None,
            })
            .collect();
        let ring_lines = self.spec.listen.ring_lines;

        let running = Running {
            pid: started.pid,
            stdout: spawn_line_reader(
                "stdout",
                started.stdout,
                ring_lines,
                Some(stdout_log),
                needles,
            ),
            stderr: spawn_line_reader(
                "stderr",
                started.stderr,
                ring_lines,
                Some(stderr_log),
                Vec::new(),
            ),
            artifact_sha256: started.artifact_sha256.clone(),
            artifact_path: started.artifact_path.clone(),
            started_at_epoch_ms: started.started_at_epoch_ms,
        };
        let pid = running.pid;
        self.board.lock().expect("shed board lock").insert(
            self.spec.name.clone(),
            ShedSlot {
                running: Some(ShedCandidate {
                    name: self.spec.name.clone(),
                    pid,
                    started_at_epoch_ms: running.started_at_epoch_ms,
                }),
                ..ShedSlot::default()
            },
        );
        self.running = Some(running);

        let recorded = self.record_start(pid, |entry| {
            entry.pid = Some(started.pid);
            entry.started_at_epoch_ms = Some(started.started_at_epoch_ms);
            entry.ready = false;
            entry.artifact_sha256 = started.artifact_sha256.clone();
            entry.artifact_path = started.artifact_path.display().to_string();
            // Computed from what happened at this start, never from what was asked.
            entry.effective_tier = started
                .enforcement
                .as_ref()
                .map(|enforcement| enforcement.tier.clone())
                .unwrap_or_default();
            entry.enforcement = started.enforcement.clone();
        });
        match recorded {
            Ok(()) => Ok(pid),
            Err(UnwrittenStart { error, may_name }) => {
                // No record names this child, so no one could find it: it is not left running.
                if !may_name {
                    self.end_child(pid, "its start could not be recorded");
                }
                Err(error)
            }
        }
    }

    fn log_file(&self, stream: &str) -> Result<File, SupervisorError> {
        let path = self.logs.join(format!("{}.{stream}.log", self.spec.name));
        OpenOptions::new()
            .create(true)
            .append(true)
            .mode(FILE_MODE)
            .open(&path)
            .map_err(|error| SupervisorError::Io {
                path,
                message: error.to_string(),
            })
    }

    /// Opens an incident only when this process has none open — repeated deaths inside one
    /// outage are one incident, which is what makes "gave up on the same cause" legible.
    fn open_incident(&mut self) {
        if self
            .incident
            .as_ref()
            .is_some_and(ark_core::Incident::is_open)
        {
            return;
        }
        self.incident = Some(Incident::open(
            &self.spec.name,
            self.now_ms(),
            self.incarnation,
        ));
    }

    /// The write-ahead witness: durable BEFORE anything is decided.
    fn write_witness(&mut self) -> Result<(), SupervisorError> {
        let Some(death) = self.pending_death.take() else {
            return Ok(());
        };
        let witness = self.build_witness(&death);
        let cid = self.sink.lock().expect("sink lock").witness(&witness)?;
        self.append_witness(cid)?;
        self.pending_witness = Some(witness);
        Ok(())
    }

    fn build_witness(&self, death: &PendingDeath) -> DeathWitness {
        DeathWitness {
            schema: RECORD_SCHEMA,
            kind: WITNESS_KIND.to_string(),
            incident: self
                .incident
                .as_ref()
                .map(|incident| incident.id.clone())
                .unwrap_or_default(),
            process: self.spec.name.clone(),
            incarnation: self.incarnation,
            pid: death.pid,
            artifact_sha256: death.artifact_sha256.clone(),
            artifact_path: death.artifact_path.display().to_string(),
            started_at_epoch_ms: death.started_at_epoch_ms,
            died_at_epoch_ms: death.died_at_epoch_ms,
            uptime_ms: death
                .died_at_epoch_ms
                .saturating_sub(death.started_at_epoch_ms),
            exit: death.class,
            last_stderr: death.stderr_tail.clone(),
            last_stdout: death.stdout_tail.clone(),
            sample: Some(death.sample.clone()),
            last_intent: self.last_intent.clone(),
            passport: death.passport.clone(),
            verdict: None,
            refusal: None,
            // S0 runs on manifest policy: no commitment bounds this runtime yet, and an
            // absent promise is recorded as absent rather than as a zero.
            bounded_by: None,
            pain: None,
            breach: death.breach.clone(),
            // Set only for a death the pressure step asked for: a shed child is never started
            // again in this incarnation, so no later death can carry it.
            shed: self.shed_record,
        }
    }

    fn append_witness(&mut self, cid: String) -> Result<(), SupervisorError> {
        let Some(incident) = self.incident.as_mut() else {
            return Ok(());
        };
        incident.witnesses.push(cid);
        let incident = incident.clone();
        self.sink.lock().expect("sink lock").incident(&incident)?;
        Ok(())
    }

    /// Records the death, asks the governor, then re-writes the witness with its verdict.
    fn decide(&mut self) -> Result<RestartVerdict, SupervisorError> {
        let mut witness = match self.pending_witness.take() {
            Some(witness) => witness,
            // No witness means no death to judge; the pure machine only reaches `Decide`
            // after `WriteWitness`, so this is a stop rather than a silent restart loop.
            None => return Ok(RestartVerdict::Stop),
        };

        let now_epoch_s = witness.died_at_epoch_ms / 1_000;
        let death = DeathRecord {
            at_epoch_s: now_epoch_s,
            class: witness.exit,
            uptime_ms: witness.uptime_ms,
            // The oldest RETAINED stderr line: for a child that dies fast the ring holds
            // everything it ever said, which is exactly the case same-cause coalescing is for.
            first_stderr_line: restart_cause(
                &self.spec.name,
                witness.exit,
                &witness.last_stdout,
                &witness.last_stderr,
            ),
        };

        // The governor's context is defined to already contain the death being judged.
        self.tally.record(death.clone());
        let tally = self.tally.clone();
        self.sink
            .lock()
            .expect("sink lock")
            .tally(&self.spec.name, &tally)?;

        let grant = RestartGrant {
            bounded_by: BoundedBy::ManifestPolicy,
            policy: self.spec.policy.clone(),
            bound: Some(self.spec.policy.intensity_bound(INTENSITY_THRESHOLD_PCT)?),
        };
        let request = RestartRequest {
            process: self.spec.name.clone(),
            death,
        };
        let (verdict, refusal) = RestartGovernor.verdict(
            &request,
            &grant,
            &RestartContext {
                now_epoch_s,
                tally: tally.clone(),
            },
        );

        if let RestartVerdict::GiveUp { reason } = &verdict {
            witness.pain = grant.pain(reason);
            self.last_give_up_reason = Some(reason.clone());
            self.gave_up = true;
        }
        witness.verdict = Some(verdict.clone());
        witness.refusal = refusal;

        let cid = self.sink.lock().expect("sink lock").witness(&witness)?;
        self.append_witness(cid)?;

        let deaths_in_window =
            tally.deaths_within(now_epoch_s, self.spec.policy.intensity.window_s);
        self.update_passport(|entry| entry.deaths_in_window = deaths_in_window)?;
        self.set_last_verdict(verdict.clone())?;
        Ok(verdict)
    }

    /// Waits out a backoff, waking early when a shutdown is requested.
    ///
    /// `step` emits `SleepThen` and `Spawn` as one batch; waking early hands over to that
    /// `Spawn`, which a raised stop flag cancels (`restart_cancelled_by_stop`), so a shutdown
    /// raised during a backoff, or after the verdict and before it, starts no new child.
    fn sleep_then(&self, seconds: u64) {
        let deadline = deadline_after(Duration::from_secs(seconds));
        while Instant::now() < deadline {
            if self.shutdown.load(Ordering::SeqCst) {
                return;
            }
            thread::sleep(SLEEP_TICK);
        }
    }

    /// Delivers a signal, tolerating a child that died between the decision and the delivery.
    ///
    /// A signal that cannot be delivered because the process is already gone is not a
    /// supervision failure: the death it was meant to cause has happened, and the next poll
    /// will observe it.
    fn signal(&self, signal: i32) {
        let Some(running) = self.running.as_ref() else {
            return;
        };
        let _ = self.driver.signal(running.pid, signal);
    }

    fn close_incident(&mut self, kind: IncidentCloseKind) -> Result<(), SupervisorError> {
        let at_epoch_ms = self.now_ms();
        let reason = self.last_give_up_reason.clone();
        let Some(incident) = self.incident.as_mut() else {
            return Ok(());
        };
        if !incident.is_open() {
            return Ok(());
        }
        incident.closed = Some(match kind {
            IncidentCloseKind::ReadyAgain => IncidentClose::ReadyAgain { at_epoch_ms },
            IncidentCloseKind::Stopped => IncidentClose::Stopped { at_epoch_ms },
            IncidentCloseKind::GaveUp => IncidentClose::GaveUp {
                at_epoch_ms,
                reason: reason.unwrap_or(GiveUpReason::PolicyTemporary),
            },
        });
        let incident = incident.clone();
        self.sink.lock().expect("sink lock").incident(&incident)?;
        Ok(())
    }

    /// Readiness is the claim that resets the death window: the child got all the way up.
    fn mark_ready(&mut self) -> Result<(), SupervisorError> {
        self.tally.reset_on_ready();
        let tally = self.tally.clone();
        self.sink
            .lock()
            .expect("sink lock")
            .tally(&self.spec.name, &tally)?;
        self.update_passport(|entry| {
            entry.ready = true;
            entry.deaths_in_window = 0;
        })
    }

    /// A refused start. Never weaker in silence: the refusal, its achieved tier and why, reach
    /// the passport on disk and the operator's terminal before the run fails.
    fn refuse(
        &self,
        enforcement: Box<ark_core::enforce::Enforcement>,
    ) -> Result<u32, SupervisorError> {
        say!("ark: {} {}", self.spec.name, enforcement.summary());
        let record = (*enforcement).clone();
        self.update_passport(|entry| {
            entry.effective_tier = record.tier.clone();
            entry.enforcement = Some(record.clone());
        })?;
        Err(SupervisorError::Driver {
            process: self.spec.name.clone(),
            source: DriverError::TierRefused(enforcement),
        })
    }

    /// [`Self::update_passport`] for a child's start. The change is made and written under the
    /// sink lock, and taken back there when the write fails, so no other worker's passport can
    /// name a child whose own start is then answered as unrecorded.
    fn record_start(
        &self,
        pid: u32,
        mutate: impl FnOnce(&mut ProcessPassport),
    ) -> Result<(), UnwrittenStart> {
        {
            let mut sink = self.sink.lock().expect("sink lock");
            let (at, before, snapshot) = {
                let mut passport = self.passport.lock().expect("passport lock");
                let at = passport
                    .processes
                    .iter()
                    .position(|entry| entry.name == self.spec.name)
                    .expect("every worker has a passport entry");
                let before = passport.processes[at].clone();
                mutate(&mut passport.processes[at]);
                passport.updated_at_epoch_ms = self.clock.now_epoch_ms();
                (at, before, passport.clone())
            };
            if let Err(error) = sink.passport(&snapshot) {
                // A write can fail after it replaced the file (the directory could not be synced):
                // what the disk says decides. One that cannot be read may name the child, so the
                // child is not taken for unrecorded, and its entry stays for the next write. If
                // the write had failed before that, no record names a child that is left running:
                // chosen, because ending a recorded peer by mistake costs more, and it is said.
                let started = snapshot.processes[at].started_at_epoch_ms;
                let may_name = match sink.load_passport() {
                    Ok(Some(written)) => {
                        written.incarnation == self.incarnation
                            && written.processes.iter().any(|entry| {
                                entry.name == self.spec.name
                                    && entry.pid == Some(pid)
                                    && entry.started_at_epoch_ms == started
                            })
                    }
                    Ok(None) => false,
                    Err(unread) => {
                        say!(
                            "ark: {} (pid {pid}) is left running: its start could not be written \
                             ({error}), and the passport could not be read to see whether it \
                             names it ({unread})",
                            self.spec.name
                        );
                        true
                    }
                };
                if !may_name {
                    self.passport.lock().expect("passport lock").processes[at] = before;
                }
                return Err(UnwrittenStart {
                    error: error.into(),
                    may_name,
                });
            }
        }
        self.notify_state();
        Ok(())
    }

    fn update_passport(
        &self,
        mutate: impl FnOnce(&mut ProcessPassport),
    ) -> Result<(), SupervisorError> {
        {
            let mut passport = self.passport.lock().expect("passport lock");
            if let Some(entry) = passport
                .processes
                .iter_mut()
                .find(|entry| entry.name == self.spec.name)
            {
                mutate(entry);
            }
            passport.updated_at_epoch_ms = self.clock.now_epoch_ms();
        }
        write_passport(&self.sink, &self.passport)?;
        self.notify_state();
        Ok(())
    }

    /// [`Self::update_passport`] for a fact that must never be lost to a write: the mutation
    /// always lands in the held passport, and a write that fails is reported and left for the
    /// next write to carry.
    fn update_passport_or_say(&self, mutate: impl FnOnce(&mut ProcessPassport)) {
        if let Err(error) = self.update_passport(mutate) {
            say(&format!(
                "ark: {}'s passport could not be written ({error}); the fact is kept and the \
                 next passport write carries it",
                self.spec.name
            ));
        }
    }

    fn set_last_verdict(&self, verdict: RestartVerdict) -> Result<(), SupervisorError> {
        {
            let mut passport = self.passport.lock().expect("passport lock");
            passport.last_verdict = Some(verdict);
            passport.updated_at_epoch_ms = self.clock.now_epoch_ms();
        }
        write_passport(&self.sink, &self.passport)?;
        self.notify_state();
        Ok(())
    }

    fn notify_state(&self) {
        let Some(observer) = &self.observer else {
            return;
        };
        let pid = match self.state {
            ChildState::Booting { pid, .. }
            | ChildState::Live { pid }
            | ChildState::ReadinessFailed { pid, .. }
            | ChildState::Dying { pid, .. }
            | ChildState::Withdrawing { pid, .. }
            | ChildState::Shedding { pid, .. } => Some(pid),
            ChildState::Idle
            | ChildState::Spawning { .. }
            | ChildState::Dead
            | ChildState::GaveUp
            | ChildState::Withdrawn
            | ChildState::Shed => None,
        };
        observer.on_state(
            &self.spec.name,
            child_state_name(&self.state),
            pid,
            self.incarnation,
        );
    }

    fn now_ms(&self) -> u64 {
        self.clock.now_epoch_ms()
    }
}

/// The pressure step's thread name.
const PRESSURE_THREAD: &str = "ark-pressure";

/// The one place that reads memory pressure and plans sheds ([`Supervisor::start_pressure_step`]).
/// Post at most one request per tick. Each request consumes both readings.
struct PressureStep {
    envelope: ark_core::manifest::RuntimeEnvelope,
    bands: ShedBands,
    graces: BTreeMap<String, u64>,
    board: ShedBoard,
    driver: Arc<dyn Driver>,
    clock: SharedClock,
    shutdown: Arc<AtomicBool>,
    finished: Arc<AtomicBool>,
}

/// What the pressure step has already said, so it says each thing once: one line per band change,
/// one on each change into unknown pressure (with its reason) and one on each return to a known reading.
#[derive(Default)]
struct PressureLines {
    /// BC3: the readings a band must hold on before a rung is shed.
    hold: BandHold,
    /// BC7: why pressure is unknown now, when it is; said on each change into unknown.
    unknown: Option<PressureUnknown>,
    band: Option<Band>,
    incomplete: Option<bool>,
}

impl PressureStep {
    fn stopping(&self) -> bool {
        self.shutdown.load(Ordering::SeqCst) || self.finished.load(Ordering::SeqCst)
    }

    fn run(self) {
        let mut lines = PressureLines::default();
        loop {
            let deadline = deadline_after(WATCH_TICK);
            while Instant::now() < deadline {
                if self.stopping() {
                    return;
                }
                thread::sleep(SLEEP_TICK);
            }
            self.tick(&mut lines);
        }
    }

    fn tick(&self, lines: &mut PressureLines) {
        if self.stopping()
            || self
                .board
                .lock()
                .expect("shed board lock")
                .values()
                .any(|slot| slot.taken && slot.running.is_some())
        {
            lines.hold.reset();
            return;
        }
        let reading = self.driver.memory_pressure();
        let (band, committed_bytes, limit_bytes, holder, incomplete) =
            match (band_of(&self.bands, &reading), reading) {
                (
                    Some(band),
                    Pressure::Known {
                        committed_bytes,
                        limit_bytes,
                        holder,
                        incomplete,
                    },
                ) => (band, committed_bytes, limit_bytes, holder, incomplete),
                (_, Pressure::Unknown(why)) => {
                    lines.hold.reset();
                    if lines.unknown != Some(why) {
                        say(&format!(
                            "ark: memory pressure is unknown ({why:?}); nothing is shed"
                        ));
                        lines.unknown = Some(why);
                    }
                    return;
                }
                (None, Pressure::Known { .. }) => return,
            };
        if let Some(was) = lines.unknown.take() {
            say(&format!(
                "ark: memory pressure is known again (was unknown: {was:?}): {committed_bytes} \
                     of {limit_bytes} bytes committed"
            ));
        }
        let visibility = if incomplete {
            "a tighter limit may be hidden"
        } else {
            "complete chain"
        };
        if lines.band != Some(band) || lines.incomplete != Some(incomplete) {
            lines.incomplete = Some(incomplete);
            say(&format!(
                    "ark: memory band {band:?}: {committed_bytes} of {limit_bytes} bytes committed, limit held by {holder:?}, {visibility}"
                ));
            lines.band = Some(band);
        }
        let Some(band) = lines.hold.observe(Some(HeldReading {
            incomplete,
            holder,
            band,
            committed_bytes,
            limit_bytes,
        })) else {
            return;
        };
        if band.rank() < Band::High.rank() {
            return;
        }
        let figures = lines
            .hold
            .readings()
            .iter()
            .map(|r| format!("{} of {}", r.committed_bytes, r.limit_bytes))
            .collect::<Vec<_>>()
            .join(" then ");
        // Keep planning and posting in one critical section, even across pid reuse.
        let at_epoch_ms = self.clock.now_epoch_ms();
        let mut board = self.board.lock().expect("shed board lock");
        let running: Vec<ShedCandidate> = board
            .values()
            .filter(|slot| !slot.stopping && !slot.taken && slot.request.is_none())
            .filter_map(|slot| slot.running.clone())
            .collect();
        let Some(next) = shed_plan(&self.envelope, band, &running).into_iter().next() else {
            return;
        };
        let record = ShedRecord {
            readings: Some(lines.hold.readings().try_into().expect("held pair")),
            incomplete: Some(incomplete),
            band,
            rung: next.rung,
            committed_bytes,
            limit_bytes,
            holder,
            at_epoch_ms,
            leaf: None,
        };
        let posted = board.get_mut(&next.name).is_some_and(|slot| {
            slot.post(ShedRequest {
                pid: next.pid,
                record,
            })
        });
        drop(board);
        if !posted {
            say(&format!(
                "ark: {} (pid {}) was already gone or stopping before the shed",
                next.name, next.pid
            ));
            return;
        }
        say(&format!(
                "ark: asked {} (pid {}) to shed (rung {}) at {band:?}, held on readings of {figures} bytes committed, limit held by {holder:?}, {visibility}",
                next.name, next.pid, next.rung
            ));
        lines.hold.reset();
        if !self.wait_for_death(&next.name, next.pid) {
            self.end_tick_unseen(&next.name, next.pid);
        }
    }

    /// BC5: whether the child was seen to stop running `pid`, with its leaf emptied (or no leaf at
    /// all), within its grace and drain bound. The death check settles the leaf before it clears
    /// `running`, so a cleared `running` carries how the leaf ended.
    fn wait_for_death(&self, name: &str, pid: u32) -> bool {
        let grace = self.graces.get(name).copied().unwrap_or(0);
        // Taking a request, observing grace expiry and kill, draining pipes,
        // reaping orphan helpers and finally removing the leaf each have a bound.
        let deadline = deadline_after(
            Duration::from_millis(grace)
                + LIVE_POLL.max(BOOT_POLL + TCP_CONNECT_TIMEOUT)
                + DYING_POLL * 2
                + PIPE_DRAIN_GRACE
                + crate::driver::LEAF_DRAIN * 2
                + SLEEP_TICK,
        );
        while Instant::now() < deadline && !self.stopping() {
            {
                let board = self.board.lock().expect("shed board lock");
                let Some(slot) = board.get(name) else {
                    return false;
                };
                if slot.running.as_ref().map(|running| running.pid) != Some(pid) {
                    return matches!(slot.leaf_end, Some(LeafEnd::NoLeaf | LeafEnd::Emptied));
                }
            }
            thread::sleep(SLEEP_TICK);
        }
        false
    }

    /// BC5: the death (or the empty leaf) was not seen in time. A request the child never took
    /// is withdrawn, so no request outlives the tick that posted it; one line says which.
    fn end_tick_unseen(&self, name: &str, pid: u32) {
        let withdrawn = {
            let mut board = self.board.lock().expect("shed board lock");
            board.get_mut(name).is_some_and(|slot| {
                let posted = slot
                    .request
                    .as_ref()
                    .is_some_and(|request| request.pid == pid);
                if posted {
                    slot.request = None;
                }
                posted
            })
        };
        if self.stopping() {
            return;
        }
        if withdrawn {
            say(&format!(
                "ark: withdrew the shed asked of {name} (pid {pid}): its thread did not take it \
                 within its grace and drain bound; nothing more is shed this tick"
            ));
        } else {
            say(&format!(
                "ark: {name} (pid {pid}) was not seen to die with its leaf empty within its grace \
                 and drain bound; nothing more is shed this tick"
            ));
        }
    }
}

/// BC4: the record's word for how a shed child's leaf ended.
fn shed_leaf(end: LeafEnd) -> ShedLeaf {
    match end {
        LeafEnd::NoLeaf => ShedLeaf::Absent,
        LeafEnd::Emptied => ShedLeaf::Emptied,
        LeafEnd::Left => ShedLeaf::Left,
        LeafEnd::Gone => ShedLeaf::Gone,
    }
}

fn child_state_name(state: &ChildState) -> &'static str {
    match state {
        ChildState::Idle => "idle",
        ChildState::Spawning { .. } => "spawning",
        ChildState::Booting { .. } => "booting",
        ChildState::Live { .. } => "live",
        ChildState::Dying { .. } => "dying",
        ChildState::ReadinessFailed { .. } => "readiness_failed",
        ChildState::Dead => "dead",
        ChildState::GaveUp => "give_up",
        ChildState::Withdrawing { .. } => "withdrawing",
        ChildState::Withdrawn => "withdrawn",
        ChildState::Shedding { .. } => "shedding",
        ChildState::Shed => "shed",
    }
}

/// Writes the passport as it stands once the sink is held. Lock order: the sink, then the passport.
/// A snapshot taken before the sink could wait there while a newer one is written, and then land
/// over it. Nothing may take the sink while holding the passport lock.
fn write_passport(
    sink: &SharedSink,
    passport: &Arc<Mutex<Passport>>,
) -> Result<(), SupervisorError> {
    let mut sink = sink.lock().expect("sink lock");
    let snapshot = passport.lock().expect("passport lock").clone();
    sink.passport(&snapshot)?;
    Ok(())
}

/// Prefers the kernel's accounting where it has an answer, and `/proc` where it does not.
///
/// `rusage` is authoritative for peak RSS and CPU time and knows nothing about descriptors,
/// threads, or I/O counters; a zombie's `/proc` is the reverse. Neither is completed with a
/// zero: an unread measurement stays absent.
fn merge_samples(live: ProcessSample, accounted: ProcessSample) -> ProcessSample {
    ProcessSample {
        max_rss_bytes: accounted.max_rss_bytes.or(live.max_rss_bytes),
        rss_bytes: accounted.rss_bytes.or(live.rss_bytes),
        user_us: accounted.user_us.or(live.user_us),
        system_us: accounted.system_us.or(live.system_us),
        fds: accounted.fds.or(live.fds),
        threads: accounted.threads.or(live.threads),
        io_read_bytes: accounted.io_read_bytes.or(live.io_read_bytes),
        io_write_bytes: accounted.io_write_bytes.or(live.io_write_bytes),
        oom_score_adj: accounted.oom_score_adj.or(live.oom_score_adj),
    }
}

// A probe-less carry watcher never resets its tally. Only its explicit refresh
// exit can substitute a generation for the invariant launcher banner.
fn restart_cause(
    name: &str,
    exit: ExitClass,
    stdout: &[String],
    stderr: &[String],
) -> Option<String> {
    if name == "carry-watch" && exit == (ExitClass::Exited { code: 4 }) {
        if let Some(line) = stdout.last() {
            if let Some((kind, id)) = line
                .strip_prefix("held-tool-watch carry-watch: refresh-generation ")
                .and_then(|s| s.split_once(' '))
            {
                if matches!(
                    (kind, id.len()),
                    ("root", 40 | 64) | ("tools" | "script", 64)
                ) && id.bytes().all(|b| b.is_ascii_hexdigit())
                {
                    return Some(line.clone());
                }
            }
        }
    }
    stderr.first().cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refresh_generations_separate_only_valid_watcher_restarts() {
        let mut tally = DeathTally::default();
        for (at, digit) in ["a", "b", "c", "c", "c"].iter().enumerate() {
            let stdout = [format!(
                "held-tool-watch carry-watch: refresh-generation root {}",
                digit.repeat(40)
            )];
            let stderr = ["launcher".to_string()];
            let class = ExitClass::Exited { code: 4 };
            let cause = restart_cause("carry-watch", class, &stdout, &stderr);
            tally.record(DeathRecord {
                at_epoch_s: at as u64,
                class,
                uptime_ms: 6000,
                first_stderr_line: cause,
            });
            assert_eq!(tally.same_cause_run(), [1, 1, 1, 2, 3][at]);
            assert_eq!(tally.deaths_within(5, 10), at as u32 + 1);
            for (name, code, lines) in [
                ("other", 4, &stdout),
                ("carry-watch", 1, &stdout),
                ("carry-watch", 4, &stderr),
            ] {
                assert_eq!(
                    restart_cause(name, ExitClass::Exited { code }, lines, &stderr),
                    Some(stderr[0].clone())
                );
            }
        }
    }

    #[test]
    fn a_departed_or_replaced_child_cannot_take_a_stale_request() {
        let record = ShedRecord {
            readings: None,
            incomplete: None,
            band: Band::Hard,
            rung: 0,
            committed_bytes: 9,
            limit_bytes: 10,
            holder: ark_core::shed::LimitHolder::Machine,
            at_epoch_ms: 1,
            leaf: None,
        };
        let request = ShedRequest { pid: 12, record };
        let mut slot = ShedSlot::default();
        assert!(!slot.post(request));
        slot.running = Some(ShedCandidate {
            name: "child".into(),
            pid: 13,
            started_at_epoch_ms: 0,
        });
        assert!(!slot.post(request));
        slot.stopping = true;
        assert!(!slot.post(ShedRequest { pid: 13, record }));
        assert!(slot.request.is_none());
        slot.stopping = false;
        assert!(slot.post(ShedRequest { pid: 13, record }));
    }

    #[test]
    fn merged_samples_prefer_the_kernels_accounting_and_never_invent_a_zero() {
        let live = ProcessSample {
            rss_bytes: Some(512),
            threads: Some(4),
            fds: Some(3),
            ..ProcessSample::default()
        };
        let accounted = ProcessSample {
            max_rss_bytes: Some(2048),
            user_us: Some(10),
            system_us: Some(20),
            ..ProcessSample::default()
        };

        let merged = merge_samples(live, accounted);

        assert_eq!(merged.max_rss_bytes, Some(2048));
        assert_eq!(merged.rss_bytes, Some(512));
        assert_eq!(merged.threads, Some(4));
        assert_eq!(merged.user_us, Some(10));
        assert_eq!(
            merged.io_read_bytes, None,
            "a measurement nobody read stays absent"
        );
    }

    #[test]
    fn a_declared_duration_no_instant_can_hold_is_clamped_rather_than_fatal() {
        // The shape a manifest can actually produce: a backoff declared as u64::MAX seconds,
        // which no monotonic `Instant` can name. Before this clamp it panicked the loop whose
        // whole job is to witness deaths.
        let before = Instant::now();
        let clamped = deadline_after(Duration::from_secs(u64::MAX));
        assert!(clamped > before, "the clamp is still a future deadline");
        assert!(
            clamped <= Instant::now() + OVERFLOW_DEADLINE,
            "an unrepresentable backoff falls back to the hour, not to forever"
        );

        // `patience_ms` of u64::MAX IS representable (some 584 million years), so it is
        // honoured rather than clamped: an absurd budget is a rung that never times out, and
        // the loop still leaves it on the child's death or on a shutdown.
        assert!(
            deadline_after(Duration::from_millis(u64::MAX)) > Instant::now() + OVERFLOW_DEADLINE
        );
    }

    #[test]
    fn a_representable_duration_is_honoured_exactly() {
        let now = Instant::now();
        let deadline = deadline_after(Duration::from_secs(10));
        assert!(deadline >= now + Duration::from_secs(10));
        assert!(
            deadline < now + OVERFLOW_DEADLINE,
            "nothing clamps a real budget"
        );
    }

    #[test]
    fn a_panicking_supervision_thread_raises_the_shutdown_flag() {
        let flag = Arc::new(AtomicBool::new(false));
        let unwound = Arc::clone(&flag);
        // A panic on the thread is the only way this guard is ever left armed in production.
        let _ = thread::spawn(move || {
            let _guard = PanicGuard::new(unwound);
            panic!("supervision of a child panicked");
        })
        .join();
        assert!(
            flag.load(Ordering::SeqCst),
            "siblings must be asked to stop"
        );

        let clean = Arc::new(AtomicBool::new(false));
        {
            let mut guard = PanicGuard::new(Arc::clone(&clean));
            guard.disarm();
        }
        assert!(
            !clean.load(Ordering::SeqCst),
            "a clean return — GaveUp included — leaves the siblings running"
        );
    }

    /// A manifest of shells running `script`, and the berth that runs it under `root`.
    fn shells(root: &std::path::Path, names: &[&str], script: &str) -> (RuntimeManifest, Berth) {
        let shell = PathBuf::from("/bin/sh");
        let spec = |name: &&str| {
            let mut spec = ChildSpec {
                name: name.to_string(),
                kind: ProcessKind::Native,
                artifact: ark_core::manifest::ArtifactRef::Pinned {
                    cid: None,
                    sha256: crate::sha256_file(&shell).unwrap(),
                    bytes: None,
                },
                argv: vec!["{artifact}".into(), "-c".into(), script.to_string()],
                ..ChildSpec::default()
            };
            spec.policy.shutdown.grace_ms = 2_000;
            spec
        };
        let manifest = RuntimeManifest {
            processes: names.iter().map(spec).collect(),
            ..RuntimeManifest::default()
        };
        let berth = Berth {
            manifest: manifest.cid().unwrap(),
            data_root: root.join("data"),
            artifacts: names
                .iter()
                .map(|name| (name.to_string(), shell.clone()))
                .collect(),
            ..Berth::default()
        };
        (manifest, berth)
    }

    /// The native driver, whose start says the child's pid and returns when it is told to.
    struct PausedStart {
        started: Mutex<std::sync::mpsc::Sender<u32>>,
        go: Mutex<std::sync::mpsc::Receiver<()>>,
    }

    impl Driver for PausedStart {
        fn fingerprint(&self) -> crate::Fingerprint {
            crate::NativeDriver.fingerprint()
        }
        fn start(&self, spec: &ChildSpec, berth: &Berth) -> Result<crate::Started, DriverError> {
            let started = crate::NativeDriver.start(spec, berth)?;
            self.started.lock().unwrap().send(started.pid).unwrap();
            self.go.lock().unwrap().recv().unwrap();
            Ok(started)
        }
        fn signal(&self, pid: u32, signal: i32) -> Result<(), DriverError> {
            crate::NativeDriver.signal(pid, signal)
        }
        fn stats(&self, pid: u32) -> Option<ProcessSample> {
            crate::NativeDriver.stats(pid)
        }
    }

    /// A spool that refuses the first passport by which the child's own worker names its pid.
    /// `renamed`: that passport is on disk before it is refused, as when the directory cannot be
    /// synced after the rename.
    struct RefusedStart {
        spool: crate::spool::Spool,
        renamed: bool,
        /// Once it was refused, the passport cannot be read back.
        unreadable: bool,
        refused: bool,
    }

    impl WitnessSink for RefusedStart {
        fn intent(&mut self, i: &Intent) -> Result<(), ark_core::SinkError> {
            self.spool.intent(i)
        }
        fn witness(&mut self, w: &DeathWitness) -> Result<String, ark_core::SinkError> {
            self.spool.witness(w)
        }
        fn incident(&mut self, i: &Incident) -> Result<(), ark_core::SinkError> {
            self.spool.incident(i)
        }
        fn passport(&mut self, p: &Passport) -> Result<(), ark_core::SinkError> {
            let own = thread::current().name() == Some("ark-child");
            if own && !self.refused && p.processes[0].pid.is_some() {
                self.refused = true;
                if self.renamed {
                    self.spool.passport(p)?;
                }
                return Err(ark_core::SinkError::Io("injected: refused".into()));
            }
            self.spool.passport(p)
        }
        fn tally(&mut self, process: &str, t: &DeathTally) -> Result<(), ark_core::SinkError> {
            self.spool.tally(process, t)
        }
        fn load_tally(&self, process: &str) -> Result<Option<DeathTally>, ark_core::SinkError> {
            self.spool.load_tally(process)
        }
        fn load_passport(&self) -> Result<Option<Passport>, ark_core::SinkError> {
            if self.unreadable && self.refused {
                return Err(ark_core::SinkError::Io("injected: unreadable".into()));
            }
            self.spool.load_passport()
        }
    }

    /// Runs one child whose start is refused by [`RefusedStart`]. While its worker is about to
    /// record it, another worker's passport write takes place: the sink is held from before the
    /// start returns until that write is done. Returns the child's pid, whether that other write
    /// named it, what the child's wait said when the run had returned, and the passports on disk
    /// and in memory.
    fn a_refused_start(
        renamed: bool,
        unreadable: bool,
    ) -> (u32, bool, Result<WaitEvent, ReapError>, Passport, Passport) {
        let root = tempfile::tempdir().unwrap();
        let (manifest, berth) = shells(root.path(), &["child"], "exec sleep 300");
        let scope = Supervisor::scope_for(&manifest, &berth).unwrap();
        let data_root = berth.data_root.clone();
        let spool = crate::spool::Spool::open(&data_root, scope.clone()).unwrap();
        let (started, pid) = std::sync::mpsc::channel();
        let (go, wait) = std::sync::mpsc::channel();
        let supervisor = Supervisor::new(
            manifest,
            berth,
            Box::new(PausedStart {
                started: Mutex::new(started),
                go: Mutex::new(wait),
            }),
            Box::new(RefusedStart {
                spool,
                renamed,
                unreadable,
                refused: false,
            }),
            Box::new(SystemClock),
        )
        .unwrap();

        let ends = std::cell::Cell::new(Some((pid, go)));
        let other = std::cell::Cell::new(None);
        let shared = std::cell::Cell::new(None);
        let result = supervisor.run_with(|worker| {
            let (sink, passport) = (Arc::clone(&worker.sink), Arc::clone(&worker.passport));
            shared.set(Some(Arc::clone(&passport)));
            let (pid, go) = ends.take().unwrap();
            other.set(Some(thread::spawn(move || {
                let pid = pid.recv().unwrap();
                let mut sink = sink.lock().unwrap();
                go.send(()).unwrap();
                // The child's worker changes the passport now, or waits for the sink first.
                let deadline = Instant::now() + Duration::from_secs(1);
                loop {
                    let snapshot = passport.lock().unwrap().clone();
                    let named = snapshot.processes[0].pid == Some(pid);
                    if named || Instant::now() > deadline {
                        sink.passport(&snapshot).unwrap();
                        return (pid, named);
                    }
                    thread::sleep(Duration::from_millis(5));
                }
            })));
            start_worker(worker)
        });
        let (pid, named) = other.take().unwrap().join().unwrap();
        let left = wait_nowait(pid);
        if left.is_ok() {
            // SAFETY: plain integers; this test's own child. Never leave it running.
            unsafe { libc::kill(pid as libc::pid_t, libc::SIGKILL) };
            assert_eq!(
                exits_within(pid, Duration::from_secs(10)),
                ExitWait::Unreaped
            );
            crate::reap_with_rusage(pid).unwrap();
        }
        assert!(
            matches!(&result, Err(SupervisorError::Sink(error)) if error.to_string().contains("refused")),
            "{result:?}"
        );
        let on_disk = crate::spool::Spool::open(&data_root, scope)
            .unwrap()
            .load_passport()
            .unwrap()
            .unwrap();
        let in_memory = shared.take().unwrap().lock().unwrap().clone();
        (pid, named, left, on_disk, in_memory)
    }

    /// A child that ark ends because its start could not be recorded was recorded by no one: not
    /// by a sibling's passport write that ran in between either.
    #[test]
    fn a_start_ended_as_unrecorded_was_named_by_no_other_write() {
        let (pid, named, left, on_disk, _) = a_refused_start(false, false);
        assert!(
            matches!(left, Err(ReapError::NoSuchChild { .. })),
            "pid {pid} outlived the run: {left:?}"
        );
        assert!(!named, "pid {pid} was ended though a passport named it");
        assert_eq!(on_disk.processes[0].pid, None);
    }

    /// A write that failed after its rename has recorded the child, so it is not ended (an
    /// unbounded one: a bounded one dies with its worker's thread).
    #[test]
    fn a_start_whose_failed_write_reached_the_disk_is_left_running() {
        let (pid, _, left, on_disk, _) = a_refused_start(true, false);
        assert_eq!(on_disk.processes[0].pid, Some(pid));
        assert!(
            matches!(left, Ok(WaitEvent::StillRunning)),
            "pid {pid} was ended though the passport names it: {left:?}"
        );
    }

    /// The write failed and the passport cannot be read back: ark does not know whether the child is
    /// recorded, so it is not ended, and the next passport write would name it.
    #[test]
    fn a_start_that_may_be_recorded_is_left_running() {
        crate::driver::keep_said();
        // Whether or not the failed write reached the disk: ark cannot tell the two apart.
        for renamed in [true, false] {
            let (pid, _, left, _, in_memory) = a_refused_start(renamed, true);
            assert!(
                matches!(left, Ok(WaitEvent::StillRunning)),
                "renamed {renamed}: pid {pid} was ended though a passport may name it: {left:?}"
            );
            assert_eq!(in_memory.processes[0].pid, Some(pid));
            assert!(crate::driver::said()
                .iter()
                .any(|line| line.contains(&format!("child (pid {pid})"))));
        }
    }

    /// A worker thread that cannot be created while an earlier worker's child runs: the run
    /// returns that error only after the earlier child was stopped and its worker joined.
    #[test]
    fn a_worker_that_cannot_be_created_ends_the_ones_already_started() {
        let root = tempfile::tempdir().unwrap();
        let mark = root.path().join("pid");
        let script = format!(
            "echo $$ > {0}.tmp; mv {0}.tmp {0}; exec sleep 300",
            mark.display()
        );
        let (manifest, berth) = shells(root.path(), &["first", "second"], &script);
        let scope = Supervisor::scope_for(&manifest, &berth).unwrap();
        let spool = crate::spool::Spool::open(&berth.data_root, scope).unwrap();
        let supervisor = Supervisor::new(
            manifest,
            berth,
            Box::new(crate::NativeDriver),
            Box::new(spool),
            Box::new(SystemClock),
        )
        .unwrap();
        let shutdown = supervisor.shutdown_flag();

        let child = std::cell::Cell::new(None);
        let result = supervisor.run_with(|worker| {
            if worker.spec.name == "first" {
                return start_worker(worker);
            }
            let deadline = Instant::now() + Duration::from_secs(10);
            while child.get().is_none() {
                assert!(Instant::now() < deadline, "the first child never ran");
                child.set(
                    std::fs::read_to_string(&mark)
                        .ok()
                        .and_then(|pid| pid.trim().parse::<u32>().ok()),
                );
                thread::sleep(Duration::from_millis(5));
            }
            Err(std::io::Error::other("no thread left"))
        });

        let pid = child.get().unwrap();
        let left = wait_nowait(pid);
        // Never leave it running, whatever the assertions say.
        shutdown.store(true, Ordering::SeqCst);
        assert!(
            matches!(&result, Err(SupervisorError::Io { path, message })
                if path.ends_with("thread ark-second") && message == "no thread left"),
            "{result:?}"
        );
        assert!(
            matches!(left, Err(ReapError::NoSuchChild { .. })),
            "pid {pid} outlived the run: {left:?}"
        );
    }

    /// A write that waited for the sink carries what became true while it waited, so an older
    /// passport never lands over a newer one.
    #[test]
    fn a_passport_write_carries_what_changed_while_it_waited_for_the_sink() {
        let data_root = tempfile::tempdir().unwrap();
        let scope = RuntimeScope::new(elohim_epr::cid::compute_cid(b"runtime-manifest"));
        let spool = crate::spool::Spool::open(data_root.path(), scope).unwrap();
        let sink: SharedSink = Arc::new(Mutex::new(Box::new(spool)));
        let passport = Arc::new(Mutex::new(Passport {
            schema: RECORD_SCHEMA,
            kind: PASSPORT_KIND.to_string(),
            manifest: String::new(),
            node: None,
            incarnation: 1,
            ark_version: String::new(),
            processes: Vec::new(),
            follows: Vec::new(),
            tools: Vec::new(),
            last_verdict: None,
            updated_at_epoch_ms: 1,
        }));

        let held = sink.lock().unwrap();
        let writer = {
            let (sink, passport) = (Arc::clone(&sink), Arc::clone(&passport));
            thread::spawn(move || write_passport(&sink, &passport))
        };
        thread::sleep(Duration::from_millis(500));
        passport.lock().unwrap().updated_at_epoch_ms = 2;
        drop(held);
        writer.join().unwrap().unwrap();

        let written = sink.lock().unwrap().load_passport().unwrap().unwrap();
        assert_eq!(written.updated_at_epoch_ms, 2, "an older passport landed");
    }

    #[test]
    fn the_system_clock_reads_a_plausible_wall_clock() {
        // Any epoch beyond 2020 proves this is milliseconds since the epoch, not seconds.
        assert!(SystemClock.now_epoch_ms() > 1_577_836_800_000);
    }
}
