//! The native verbs the grant-bound carry watcher calls beside the claim verbs: who may answer a
//! proposal (`carry answerer`), the two carrier exception observations (`carry observe`), and the
//! supervised entry point that starts the watcher pass (`carry watch`).
//!
//! Station C1 of the unattended gate carry plan (brief `c1-cut.md`, contracts N5, N6 and N9). The
//! watcher itself is Python (`genesis/agentic/bin/held-tool-watch carry-watch`); these verbs are
//! the records and judgements it asks the device for, so no script decides them.

use std::collections::BTreeMap;
use std::process::ExitCode;

use cid::Cid;
use elohim_epr_rea::FlowRecord;
use serde::Serialize;

use crate::flow::note::MEASURE_SLOT_PREFIX;
use crate::flow::{flag_hint, measures, parse_global, take_opt, FlowError, FlowResult};

pub(in crate::flow) const ANSWERER_USAGE: &str =
    "epr flow carry answerer --session S [--json] [--root DIR]";
pub(in crate::flow) const OBSERVE_USAGE: &str =
    "epr flow carry observe --measure carry-unanswered@1|carry-grant-expired@1 --grant G --subject S [--json] [--root DIR]";
pub(in crate::flow) const WATCH_USAGE: &str =
    "epr flow carry watch --grant G [--every SECONDS] [--code-root DIR]";

/// How a watcher-pass refusal names the checkout it looked in.
const SERVED_CHECKOUT: &str = "served checkout";
const CODE_ROOT: &str = "code root";

/// The only measures `carry observe` writes: the carrying device's two exception readings.
const OBSERVED_MEASURES: [&str; 2] = ["carry-unanswered@1", "carry-grant-expired@1"];

/// Every flag of one verb takes a value, at most once; anything else is a usage error.
fn value_flags(rest: &[String], allowed: &[&str], usage: &str) -> FlowResult<()> {
    let mut seen = Vec::new();
    let mut index = 0;
    while index < rest.len() {
        let flag = rest[index].as_str();
        if !allowed.contains(&flag) {
            return Err(FlowError::InvalidArguments(format!(
                "unknown argument `{flag}`{}\nusage: {usage}",
                flag_hint(flag, allowed)
            )));
        }
        if rest
            .get(index + 1)
            .is_none_or(|value| value.trim().is_empty() || value.starts_with("--"))
        {
            return Err(FlowError::InvalidArguments(format!(
                "{flag} needs a value\nusage: {usage}"
            )));
        }
        if seen.contains(&flag) {
            return Err(FlowError::InvalidArguments(format!(
                "{flag} is accepted only once\nusage: {usage}"
            )));
        }
        seen.push(flag);
        index += 2;
    }
    Ok(())
}

fn need(rest: &[String], flag: &str, usage: &str) -> FlowResult<String> {
    take_opt(rest, flag)?
        .ok_or_else(|| FlowError::InvalidArguments(format!("needs {flag}\nusage: {usage}")))
}

fn grant_cid(raw: &str) -> FlowResult<Cid> {
    raw.parse().map_err(|_| {
        FlowError::InvalidArguments(format!("--grant `{raw}` is not a content identifier"))
    })
}

/// Whether a session could answer a carry proposal on this device.
#[derive(Debug, Serialize)]
struct Answerer {
    session: String,
    eligible: bool,
    reason: Option<&'static str>,
}

/// `epr flow carry answerer`: exit 0 when the session is eligible, 1 when it is not, 2 on a usage
/// error or when its records cannot be read. Read-only.
pub(in crate::flow) fn run_answerer(args: &[String]) -> FlowResult<ExitCode> {
    let (opts, rest) = parse_global(args)?;
    value_flags(&rest, &["--session"], ANSWERER_USAGE)?;
    let session = need(&rest, "--session", ANSWERER_USAGE)?;
    let reason = match super::grant::session_standing(&opts.root, &session) {
        Ok(_) => None,
        Err(refusal) => Some(refusal.answerer_reason().ok_or_else(|| {
            FlowError::Unavailable(format!(
                "session `{session}` could not be read: {}",
                refusal.detail()
            ))
        })?),
    };
    let answer = Answerer {
        session,
        eligible: reason.is_none(),
        reason,
    };
    if opts.json {
        println!("{}", serde_json::to_string(&answer)?);
    } else {
        match answer.reason {
            None => println!("eligible  {}", answer.session),
            Some(reason) => println!("not eligible  {}  ({reason})", answer.session),
        }
    }
    Ok(if answer.eligible {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

/// The receipt of one carrier exception observation.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Observed {
    measure: String,
    subject: String,
    grant: String,
    runner: String,
    written: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    record: Option<String>,
}

/// `epr flow carry observe`: one runner-attributed observation of a carrier exception, at most
/// once per (measure, subject) from this device.
pub(in crate::flow) fn run_observe(args: &[String]) -> FlowResult<ExitCode> {
    let (opts, rest) = parse_global(args)?;
    value_flags(&rest, &["--measure", "--grant", "--subject"], OBSERVE_USAGE)?;
    let measure = need(&rest, "--measure", OBSERVE_USAGE)?;
    if !OBSERVED_MEASURES.contains(&measure.as_str()) {
        return Err(FlowError::InvalidArguments(format!(
            "carry observe writes only {}; got `{measure}`",
            OBSERVED_MEASURES.join(" or ")
        )));
    }
    let grant = grant_cid(&need(&rest, "--grant", OBSERVE_USAGE)?)?.to_string();
    let subject = need(&rest, "--subject", OBSERVE_USAGE)?;
    super::grant::require_observed_grant(&opts.root, &grant)?;
    let runner = super::grant::current_device().map_err(FlowError::InvalidArguments)?;
    let records = super::grant::read_records(&opts.root)?;
    let mut observed = Observed {
        measure,
        subject,
        grant,
        runner,
        written: false,
        record: None,
    };
    if let Some(existing) = own_observation(&records, &observed.measure, &observed.subject) {
        observed.record = Some(existing.to_string());
    } else {
        let env = BTreeMap::from([
            ("grant".to_string(), observed.grant.clone()),
            ("runner".to_string(), observed.runner.clone()),
        ]);
        let outcome = crate::flow::note::observe_as_runner(
            &opts.root,
            "observation",
            &observed.measure,
            &observed.subject,
            1.0,
            None,
            &env,
            Some(&format!("carrier exception under grant {}", observed.grant)),
            &observed.runner,
            &measures::default_measures(&opts.root),
        )?;
        observed.written = outcome.appended;
        observed.record = Some(outcome.record_cid);
    }
    if opts.json {
        println!("{}", serde_json::to_string(&observed)?);
    } else if observed.written {
        println!("observed {}  {}", observed.measure, observed.subject);
    } else {
        println!(
            "{} on {} is already recorded from this device",
            observed.measure, observed.subject
        );
    }
    Ok(ExitCode::SUCCESS)
}

/// This device's own observation of `measure` on `subject`, if one is in its fold. A record
/// folded from a sibling (`via:`) is that sibling's, not this device's.
fn own_observation(records: &[(Cid, FlowRecord)], measure: &str, subject: &str) -> Option<Cid> {
    let measure_slot = format!("{MEASURE_SLOT_PREFIX}{measure}");
    records.iter().find_map(|(cid, record)| match record {
        FlowRecord::Event(event)
            if event.classified_as.iter().any(|slot| slot == &measure_slot)
                && !event
                    .classified_as
                    .iter()
                    .any(|slot| slot.starts_with(crate::flow::intend::VIA_PREFIX))
                && (event.classified_as.get(1).map(String::as_str) == Some(subject)
                    || event.resource.to_string() == subject) =>
        {
            Some(*cid)
        }
        _ => None,
    })
}

/// The only variables the watcher pass inherits (ruling R10 of the C1 cut): a keep list, never a
/// drop list, so no undeclared lookup input (`NODE_OPTIONS`, `PYTHONPATH`, `JUST_*`, a pinned tool
/// binary, a session's identity, any `GIT_*`) reaches the gate the pass runs. Python reads its own
/// variables before the pass could scrub them, so the scrub happens here, before the exec.
pub(crate) fn kept(name: &str) -> bool {
    const EXACT: [&str; 5] = [
        "HOME",
        "PATH",
        "CARGO_HOME",
        "RUSTUP_HOME",
        "CARGO_TARGET_POOL_ROOT",
    ];
    EXACT.contains(&name) || name.starts_with("XDG_")
}

/// `epr flow carry watch`: run the watcher pass with only the kept environment, as this process's
/// child (see [`run_watcher`]). It exists so `epr device supervise`, which runs only `bin:`
/// programs, can keep the Python pass alive; the verb stays the process ark watches, so ark's
/// readiness rungs see the epr bytes it launched. (The start line still reads `carry watch: exec`,
/// the wording callers match.)
///
/// Without `--code-root` the pass is the one in the checkout this device's peer serves, run there.
/// With `--code-root R` (an absolute path to an existing directory) the pass is R's own, resolved
/// by the same checks, run in R and told the served store with `--store-root`. The launcher
/// validates nothing else about R (whether it is a linked worktree, clean or enrolled): the watcher
/// does that.
pub(in crate::flow) fn run_watch(args: &[String]) -> FlowResult<ExitCode> {
    value_flags(args, &["--grant", "--every", "--code-root"], WATCH_USAGE)?;
    let grant = grant_cid(&need(args, "--grant", WATCH_USAGE)?)?.to_string();
    let every = take_opt(args, "--every")?
        .map(|raw| match raw.parse::<u64>() {
            Ok(seconds) if seconds > 0 => Ok(seconds),
            _ => Err(FlowError::InvalidArguments(format!(
                "--every needs a positive number of seconds, got `{raw}`"
            ))),
        })
        .transpose()?;
    let code_root = take_opt(args, "--code-root")?
        .map(code_root_dir)
        .transpose()?;
    let store = served_root()?;
    let (root, place) = match &code_root {
        Some(code_root) => (code_root, CODE_ROOT),
        None => (&store, SERVED_CHECKOUT),
    };
    let script = watcher_script(root, place)?;
    let python = resolve_python()?;
    let mut command = std::process::Command::new(&python);
    command
        .arg(&script)
        .args(["carry-watch", "--grant", &grant])
        .current_dir(root);
    if code_root.is_some() {
        eprintln!(
            "carry watch: exec {} {} carry-watch --grant {grant} --store-root {} in code root {}",
            python.display(),
            script.display(),
            store.display(),
            root.display()
        );
        command.arg("--store-root").arg(&store);
    } else {
        eprintln!(
            "carry watch: exec {} {} carry-watch --grant {grant} in {}",
            python.display(),
            script.display(),
            root.display()
        );
    }
    if let Some(every) = every {
        command.args(["--every", &every.to_string()]);
    }
    command.env_clear();
    for (name, value) in std::env::vars_os() {
        if name.to_str().is_some_and(kept) {
            command.env(&name, value);
        }
    }
    command.env("PYTHONDONTWRITEBYTECODE", "1");
    run_watcher(command)
}

/// `--code-root`: an absolute path to an existing directory, refused as a usage error otherwise.
fn code_root_dir(raw: String) -> FlowResult<std::path::PathBuf> {
    let root = std::path::PathBuf::from(&raw);
    if !root.is_absolute() {
        return Err(FlowError::InvalidArguments(format!(
            "--code-root `{raw}` is not an absolute path\nusage: {WATCH_USAGE}"
        )));
    }
    if !std::fs::metadata(&root).is_ok_and(|metadata| metadata.is_dir()) {
        return Err(FlowError::InvalidArguments(format!(
            "--code-root `{raw}` is not an existing directory\nusage: {WATCH_USAGE}"
        )));
    }
    Ok(root)
}

/// The watcher pass in the checkout `root` (review N-B7): `root` is absolute, and the script is a
/// regular file, not a symlink, whose canonical path lies under the canonical root. Each refusal
/// names which of these failed, and names `root` as `place` (the served checkout or the code root).
fn watcher_script(root: &std::path::Path, place: &str) -> FlowResult<std::path::PathBuf> {
    const SCRIPT: &str = "genesis/agentic/bin/held-tool-watch";
    if !root.is_absolute() {
        return Err(FlowError::Unavailable(format!(
            "the {place} `{}` is not an absolute path",
            root.display()
        )));
    }
    let script = root.join(SCRIPT);
    let metadata = std::fs::symlink_metadata(&script).map_err(|error| {
        FlowError::Unavailable(format!(
            "the {place} {} has no {SCRIPT}: {error}",
            root.display()
        ))
    })?;
    if metadata.file_type().is_symlink() {
        return Err(FlowError::Unavailable(format!(
            "{} is a symlink; the watcher pass must be a regular file in the {place}",
            script.display()
        )));
    }
    if !metadata.is_file() {
        return Err(FlowError::Unavailable(format!(
            "{} is not a regular file",
            script.display()
        )));
    }
    let canonical_root = root.canonicalize().map_err(|error| {
        FlowError::Unavailable(format!(
            "the {place} {} does not resolve: {error}",
            root.display()
        ))
    })?;
    let canonical = script.canonicalize().map_err(|error| {
        FlowError::Unavailable(format!("{} does not resolve: {error}", script.display()))
    })?;
    if !canonical.starts_with(&canonical_root) {
        return Err(FlowError::Unavailable(format!(
            "{} resolves to {}, outside the {place} {}",
            script.display(),
            canonical.display(),
            canonical_root.display()
        )));
    }
    Ok(canonical)
}

/// `python3`, resolved once to an absolute path from the PATH the pass keeps. That PATH is the
/// device's declared toolchain and stays trusted (review N-B7); resolving it here only fixes which
/// interpreter runs, names it in the start line, and skips any relative PATH entry.
fn resolve_python() -> FlowResult<std::path::PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join("python3"))
        .find(|candidate| is_executable(candidate))
        .ok_or_else(|| {
            FlowError::Unavailable("no python3 on an absolute entry of PATH".to_string())
        })
}

#[cfg(unix)]
fn is_executable(path: &std::path::Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(path: &std::path::Path) -> bool {
    path.is_file()
}

#[cfg(feature = "peer")]
fn served_root() -> FlowResult<std::path::PathBuf> {
    let dir = crate::peer::peer_dir().map_err(|error| {
        FlowError::Unavailable(format!("this device's peer directory: {error}"))
    })?;
    let table = eprfs_peer::HeadTable::load(&dir).map_err(|error| {
        FlowError::Unavailable(format!("the head table in {}: {error}", dir.display()))
    })?;
    let store = table.store.ok_or_else(|| {
        FlowError::Unavailable(
            "this device has no recorded served flow store; start epr peer serve first".into(),
        )
    })?;
    Ok(store.root)
}

#[cfg(not(feature = "peer"))]
fn served_root() -> FlowResult<std::path::PathBuf> {
    Err(FlowError::Unavailable(
        "peer support is unavailable in this build".into(),
    ))
}

/// How the verb passes signals on to the watcher pass it runs (C3 review findings 1 and 2).
///
/// One record per signal number, so two different signals that arrive before the watcher's pid is
/// known are both passed on (a single slot let a second overwrite the first). Once the pid is
/// published a handler passes its signal on itself. Before the watcher is reaped the pid is
/// retired: `retire` waits out any handler already between reading the pid and kill(2), and every
/// later handler reads the retired value, so no signal is sent to a pid after it is reaped and may
/// belong to another process. Every signal that reaches the verb is also kept, with the order of
/// its first arrival and whether it was passed on to a watcher still alive, for [`verb_end`] to
/// read after the reap, so no stop is swallowed (review finding 2 and its rechecks). All
/// operations are sequentially consistent atomics, which is what these arguments rest on; the type
/// holds no lock and allocates nothing, so a handler may use it.
#[cfg(target_os = "linux")]
pub(super) struct Forwarding {
    /// 0 before the watcher exists, its pid while it may be signalled, -1 once retired.
    watcher: std::sync::atomic::AtomicI32,
    /// A signal that reached the verb and is not yet passed on, by signal number.
    pending: [std::sync::atomic::AtomicBool; Forwarding::SLOTS],
    /// Arrivals counted so far; each signal's first arrival takes the next number.
    arrivals: std::sync::atomic::AtomicU64,
    /// By signal number: 0 if it never reached the verb, else the number of its first arrival.
    arrived: [std::sync::atomic::AtomicU64; Forwarding::SLOTS],
    /// By signal number: whether it was once passed on while the watcher was alive.
    answerable: [std::sync::atomic::AtomicBool; Forwarding::SLOTS],
    /// Handlers between their first read of `watcher` and the end of their kill(2).
    in_flight: std::sync::atomic::AtomicUsize,
}

/// A stop that reached the verb, as [`verb_end`] reads it.
#[cfg(target_os = "linux")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Stop {
    pub(super) signal: libc::c_int,
    /// Passed on at least once while the watcher was alive (not yet exited, not a zombie).
    pub(super) answerable: bool,
}

#[cfg(target_os = "linux")]
impl Forwarding {
    /// Signal numbers run 1 to 64 on Linux.
    const SLOTS: usize = 65;

    pub(super) const fn new() -> Self {
        Self {
            watcher: std::sync::atomic::AtomicI32::new(0),
            pending: [const { std::sync::atomic::AtomicBool::new(false) }; Self::SLOTS],
            arrivals: std::sync::atomic::AtomicU64::new(0),
            arrived: [const { std::sync::atomic::AtomicU64::new(0) }; Self::SLOTS],
            answerable: [const { std::sync::atomic::AtomicBool::new(false) }; Self::SLOTS],
            in_flight: std::sync::atomic::AtomicUsize::new(0),
        }
    }

    fn index(signal: libc::c_int) -> Option<usize> {
        usize::try_from(signal)
            .ok()
            .filter(|index| *index < Self::SLOTS)
    }

    /// Pass `signal` on with `kill`, which answers whether the watcher was alive to receive it.
    fn pass_on(
        &self,
        pid: libc::c_int,
        signal: libc::c_int,
        index: usize,
        kill: &impl Fn(libc::c_int, libc::c_int) -> bool,
    ) {
        if kill(pid, signal) {
            self.answerable[index].store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }

    /// Every stop that reached the verb, in the order of its first arrival.
    pub(super) fn stops(&self) -> Vec<Stop> {
        use std::sync::atomic::Ordering::SeqCst;
        let mut stops: Vec<(u64, Stop)> = (0..Self::SLOTS)
            .filter_map(|index| {
                let arrival = self.arrived[index].load(SeqCst);
                let signal = libc::c_int::try_from(index).ok()?;
                (arrival != 0).then(|| {
                    let answerable = self.answerable[index].load(SeqCst);
                    (arrival, Stop { signal, answerable })
                })
            })
            .collect();
        stops.sort_by_key(|(arrival, _)| *arrival);
        stops.into_iter().map(|(_, stop)| stop).collect()
    }

    /// A handler's whole act: note the signal's first arrival, record it, and pass it on if the
    /// watcher is published. The record is made before the pid is read, so either this call or
    /// `publish` takes it (`swap`), never neither. `kill` sends the signal and answers whether the
    /// watcher was alive to receive it.
    pub(super) fn on_signal(
        &self,
        signal: libc::c_int,
        kill: impl Fn(libc::c_int, libc::c_int) -> bool,
    ) {
        use std::sync::atomic::Ordering::SeqCst;
        let Some(index) = Self::index(signal) else {
            return;
        };
        if self.arrived[index].load(SeqCst) == 0 {
            let arrival = self.arrivals.fetch_add(1, SeqCst) + 1;
            let _ = self.arrived[index].compare_exchange(0, arrival, SeqCst, SeqCst);
        }
        self.in_flight.fetch_add(1, SeqCst);
        self.pending[index].store(true, SeqCst);
        let pid = self.watcher.load(SeqCst);
        if pid > 0 && self.pending[index].swap(false, SeqCst) {
            self.pass_on(pid, signal, index, &kill);
        }
        self.in_flight.fetch_sub(1, SeqCst);
    }

    /// The watcher exists: from now on handlers pass their signals on, and every signal recorded
    /// before now is passed on here, in signal-number order.
    pub(super) fn publish(
        &self,
        pid: libc::c_int,
        kill: impl Fn(libc::c_int, libc::c_int) -> bool,
    ) {
        use std::sync::atomic::Ordering::SeqCst;
        self.watcher.store(pid, SeqCst);
        for index in 0..Self::SLOTS {
            if self.pending[index].swap(false, SeqCst) {
                if let Ok(signal) = libc::c_int::try_from(index) {
                    self.pass_on(pid, signal, index, &kill);
                }
            }
        }
    }

    /// No signal is passed on after this returns. A handler that read the pid before the retired
    /// value was stored is counted in `in_flight` and finishes its kill(2) before this returns;
    /// one that starts after reads -1.
    pub(super) fn retire(&self) {
        use std::sync::atomic::Ordering::SeqCst;
        self.watcher.store(-1, SeqCst);
        while self.in_flight.load(SeqCst) != 0 {
            std::thread::yield_now();
        }
    }

    /// Whether `retire` has stored the retired value (a test reads it to know retire has run).
    #[cfg(test)]
    pub(super) fn retired(&self) -> bool {
        self.watcher.load(std::sync::atomic::Ordering::SeqCst) == -1
    }
}

#[cfg(target_os = "linux")]
static FORWARDING: Forwarding = Forwarding::new();

/// Whether `pid`, the verb's unreaped child, has not exited: waitid with WNOHANG and WNOWAIT reads
/// its state without reaping it (si_pid stays 0 while it runs). It is the raw waitid system call
/// through syscall(2), not glibc's waitid wrapper (a thread-cancellation point built on
/// SYSCALL_CANCEL), so a handler calls the kernel alone, with no lock or allocation.
#[cfg(target_os = "linux")]
fn alive(pid: libc::c_int) -> bool {
    let Ok(id) = libc::id_t::try_from(pid) else {
        return false;
    };
    // SAFETY: an all-zero siginfo_t is a valid value for waitid to fill; the kernel's waitid takes
    // (idtype, id, infop, options, rusage) and writes only into `info` (rusage is null, so not
    // filled). WNOWAIT leaves the child waitable, so its pid is not freed. si_pid reads the field
    // waitid filled (0 when no child has changed state).
    unsafe {
        let mut info: libc::siginfo_t = std::mem::zeroed();
        libc::syscall(
            libc::SYS_waitid,
            libc::P_PID,
            id,
            &mut info as *mut libc::siginfo_t,
            libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
            std::ptr::null_mut::<libc::rusage>(),
        ) == 0
            && info.si_pid() == 0
    }
}

/// Send `signal` to the watcher `pid` if it has not exited; true if it was sent to a live watcher.
/// A watcher that exits between the check and kill(2) is counted as alive; the stop then counts
/// as answered only if the watcher's own end names that very signal ([`verb_end`]).
#[cfg(target_os = "linux")]
fn kill_live(pid: libc::c_int, signal: libc::c_int) -> bool {
    if !alive(pid) {
        return false;
    }
    // SAFETY: kill(2) is async-signal-safe; `pid` is positive (never a process group) and is the
    // watcher's, alive or a zombie not yet reaped, because the verb retires forwarding before it
    // reaps (see `run_watcher`).
    unsafe { libc::kill(pid, signal) == 0 }
}

/// The verb's handler for every forwarded signal: atomics, the raw waitid system call and kill(2),
/// all async-signal-safe. It keeps the interrupted code's errno, which a failed call would
/// otherwise overwrite.
#[cfg(target_os = "linux")]
extern "C" fn forward(signal: libc::c_int) {
    // SAFETY: `__errno_location` returns this thread's errno slot, valid for the thread's life.
    let errno = unsafe { libc::__errno_location() };
    // SAFETY: reading this thread's own errno.
    let saved = unsafe { *errno };
    FORWARDING.on_signal(signal, kill_live);
    // SAFETY: restoring this thread's own errno.
    unsafe { *errno = saved };
}

/// How the verb ends once the watcher has ended.
#[cfg(target_os = "linux")]
#[derive(Debug, PartialEq, Eq)]
pub(super) enum VerbEnd {
    /// Exit with this code.
    Code(u8),
    /// End by this signal, with its default action.
    Signal(libc::c_int),
}

/// The verb's end, from the watcher's (its exit `code` or the `signal` that ended it) and the
/// `stops` that reached the verb, in order of first arrival ([`Forwarding::stops`]).
///
/// No stop may be swallowed (review finding 2 and its rechecks), so each stop is accounted for
/// alone. A stop is answered only when it was passed on while the watcher was alive and the
/// watcher's end names that very signal: it died by it, or exited 128 + its number, the
/// convention held-tool-watch keeps for the stop it handles (`return 128 + int(getattr(signal,
/// watch.signalled))`). Every other stop is unanswered: it reached only an exited watcher or a
/// zombie, arrived after forwarding was retired, or reached a live watcher that ended for another
/// reason. If any stop is unanswered the verb ends by the first unanswered one in arrival order;
/// only when every stop is answered, or none arrived, does the watcher's end pass through (its
/// code as is, its signal re-raised).
///
/// This fits how ark reads an end (ark core lifecycle.rs 201, verdict.rs 235): a shutdown ark
/// requested ends with no restart whatever the exit class, and a death by a signal ark did not
/// request is non-clean and enters the restart policy, so a stop is never hidden behind exit 0.
#[cfg(target_os = "linux")]
pub(super) fn verb_end(code: Option<i32>, signal: Option<i32>, stops: &[Stop]) -> VerbEnd {
    let answered = |stop: &&Stop| {
        stop.answerable && (signal == Some(stop.signal) || code == Some(128 + stop.signal))
    };
    if let Some(stop) = stops.iter().find(|stop| !answered(stop)) {
        return VerbEnd::Signal(stop.signal);
    }
    match (code, signal) {
        (Some(code), _) => VerbEnd::Code(u8::try_from(code).unwrap_or(1)),
        (None, Some(signal)) => VerbEnd::Signal(signal),
        (None, None) => VerbEnd::Code(1),
    }
}

/// End this process by `signal` with its default action and no core file; 128 + n if it survives.
#[cfg(target_os = "linux")]
fn end_by(signal: libc::c_int) -> ExitCode {
    // SAFETY: restoring the default action, setting a zero core limit, unblocking and raising are
    // plain libc calls on this process; the verb has nothing left to do but end as decided.
    unsafe {
        let none = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        libc::setrlimit(libc::RLIMIT_CORE, &none);
        libc::signal(signal, libc::SIG_DFL);
        let mut only = std::mem::zeroed::<libc::sigset_t>();
        libc::sigemptyset(&mut only);
        libc::sigaddset(&mut only, signal);
        libc::pthread_sigmask(libc::SIG_UNBLOCK, &only, std::ptr::null_mut());
        libc::raise(signal);
    }
    ExitCode::from(u8::try_from(128 + signal).unwrap_or(u8::MAX))
}

/// Whether the verb passes `signal` on to the watcher. Ark's stop signal is whatever the child's
/// declaration names (`Shutdown::signal`, any number; SIGINT by default, ark manifest.rs 357-370 and
/// 639-645) and is sent to the child's pid alone, then SIGKILL when the grace ends (ark
/// supervisor.rs 846-853 and 1154-1159, native.rs 188-193). So every catchable signal whose default
/// action ends a process is passed on, including the real-time signals glibc leaves to programs.
/// Not passed on, each for its reason:
/// - SIGKILL, SIGSTOP: cannot be caught (SIGKILL is answered by the parent-death signal);
/// - SIGSEGV, SIGBUS, SIGILL, SIGFPE, SIGTRAP, SIGSYS: faults of the verb's own code, which must
///   keep their default action (a handler that returns would re-run the fault);
/// - SIGPIPE: the verb's own write to a closed pipe, which Rust ignores;
/// - SIGCHLD, SIGCONT, SIGURG, SIGWINCH: their default action ends nothing;
/// - SIGTSTP, SIGTTIN, SIGTTOU: their default action stops, it does not end;
/// - 32 and 33 (below `SIGRTMIN()`): reserved by glibc for its threads.
#[cfg(target_os = "linux")]
pub(super) fn forwarded(signal: libc::c_int) -> bool {
    const KEPT: [libc::c_int; 16] = [
        libc::SIGKILL,
        libc::SIGSTOP,
        libc::SIGSEGV,
        libc::SIGBUS,
        libc::SIGILL,
        libc::SIGFPE,
        libc::SIGTRAP,
        libc::SIGSYS,
        libc::SIGPIPE,
        libc::SIGCHLD,
        libc::SIGCONT,
        libc::SIGURG,
        libc::SIGWINCH,
        libc::SIGTSTP,
        libc::SIGTTIN,
        libc::SIGTTOU,
    ];
    ((1..32).contains(&signal) && !KEPT.contains(&signal))
        || (libc::SIGRTMIN()..=libc::SIGRTMAX()).contains(&signal)
}

/// Run the watcher pass as this process's child and end as it ended (C3 defect: a supervised
/// `carry watch` must stay the process ark launched).
///
/// The verb used to replace itself with the pass by exec, so its `/proc/<pid>/exe` became
/// `python3` and ark's executable-identity readiness rung (ark core declaration.rs 317-331,
/// checked at supervisor.rs 799-806 against native.rs 199-204) could never hold: ark killed the
/// watcher five seconds after its ready line. Now the verb stays and:
///
/// - the pass inherits stdin, stdout and stderr, so its lines reach ark's pipe readers directly,
///   with no copy and no buffering added by the verb;
/// - every [`forwarded`] signal that reaches the verb is passed on to the pass ([`Forwarding`]);
///   a signal the verb inherited as ignored stays ignored, for the verb and for the pass, as it
///   was when the verb exec'd;
/// - the pass is armed with PR_SET_PDEATHSIG = SIGKILL before it execs, and refuses to start if the
///   verb is already gone, so a SIGKILL of the verb (ark's end of grace or a failed readiness
///   rung) kills the pass the same way, never leaving it orphaned. The parent-death signal follows
///   the thread that spawned; that is this process's main thread, which waits here until the end.
///   It is not inherited by the pass's own children, and the pass's process group is not changed,
///   so how the pass stops a carried gate is as it was;
/// - the verb waits for the pass's end without reaping it (waitid with WNOWAIT, so its pid stays
///   its own as a zombie), retires forwarding, gives every forwarded signal its default action
///   back (a stop arriving from then on ends the verb), and only then reaps it;
/// - the verb's end is the pass's ([`verb_end`]): its exit code as is, and a death by signal
///   re-raised on the verb with that signal's default action (no core file), so ark classifies the
///   end exactly as it did when the pass was the process it watched; but a stop the pass did not
///   acknowledge ends the verb by that stop. A signal whose default action does not end the verb
///   falls back to the conventional 128 + n.
#[cfg(target_os = "linux")]
fn run_watcher(mut command: std::process::Command) -> FlowResult<ExitCode> {
    use std::os::unix::process::{CommandExt, ExitStatusExt};

    // A SIGCHLD the verb inherited as ignored (or with SA_NOCLDWAIT) would reap the pass before the
    // wait below could read its end, so the verb gives itself the default action. The pass gets
    // the inherited action back before it execs (below), so it starts with the SIGCHLD an exec of
    // the pass by the verb would have given it.
    // SAFETY: an all-zero sigaction is a valid value; the first call only reads the action in force
    // into it, the second installs the default in its place.
    let inherited_sigchld = unsafe {
        let mut now: libc::sigaction = std::mem::zeroed();
        if libc::sigaction(libc::SIGCHLD, std::ptr::null(), &mut now) == 0
            && (now.sa_sigaction == libc::SIG_IGN || now.sa_flags & libc::SA_NOCLDWAIT != 0)
        {
            let mut default: libc::sigaction = std::mem::zeroed();
            default.sa_sigaction = libc::SIG_DFL;
            libc::sigemptyset(&mut default.sa_mask);
            libc::sigaction(libc::SIGCHLD, &default, std::ptr::null_mut());
            Some(now)
        } else {
            None
        }
    };
    let verb = std::process::id();
    // SAFETY: the closure runs in the child between fork and exec, so it calls only
    // async-signal-safe functions (prctl, getppid, sigaction) and allocates nothing: every error is
    // an OS-error value. The parent check closes the window in which the verb died before the
    // signal was armed. std leaves the child's signal mask as the verb's (it inherits, it does not
    // reset), and the verb never changes its mask, so the pass starts with the mask it had when the
    // verb exec'd it; the verb's handlers become default dispositions at exec; and an inherited
    // ignored SIGCHLD is put back, so it survives the exec as it did before.
    unsafe {
        command.pre_exec(move || {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) == -1 {
                return Err(std::io::Error::last_os_error());
            }
            if u32::try_from(libc::getppid()).ok() != Some(verb) {
                return Err(std::io::Error::from_raw_os_error(libc::ESRCH));
            }
            if let Some(action) = &inherited_sigchld {
                if libc::sigaction(libc::SIGCHLD, action, std::ptr::null_mut()) == -1 {
                    return Err(std::io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }
    let mut installed = Vec::new();
    for signal in (1..=libc::SIGRTMAX()).filter(|signal| forwarded(*signal)) {
        // SAFETY: an all-zero sigaction is a valid value; the first call only reads the action in
        // force. `forward` is an `extern "C" fn(c_int)` that makes only async-signal-safe calls;
        // installing it replaces a default action. SA_RESTART keeps the waits below from failing
        // with EINTR (they retry it anyway).
        unsafe {
            let mut now: libc::sigaction = std::mem::zeroed();
            if libc::sigaction(signal, std::ptr::null(), &mut now) == 0
                && now.sa_sigaction == libc::SIG_IGN
            {
                continue;
            }
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = forward as extern "C" fn(libc::c_int) as libc::sighandler_t;
            action.sa_flags = libc::SA_RESTART;
            libc::sigemptyset(&mut action.sa_mask);
            if libc::sigaction(signal, &action, std::ptr::null_mut()) == -1 {
                return Err(FlowError::Io(std::io::Error::last_os_error()));
            }
        }
        installed.push(signal);
    }
    let mut child = command.spawn()?;
    let pid = libc::pid_t::try_from(child.id()).map_err(|_| {
        FlowError::Unavailable(format!("the watcher pid {} is out of range", child.id()))
    })?;
    FORWARDING.publish(pid, kill_live);
    let ended = loop {
        // SAFETY: an all-zero siginfo_t is a valid value for waitid to fill; WNOWAIT leaves the
        // child waitable, so its pid is not freed for reuse.
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        let id = libc::id_t::try_from(pid).unwrap_or_default();
        // SAFETY: waitid writes only into `info`.
        let waited =
            unsafe { libc::waitid(libc::P_PID, id, &mut info, libc::WEXITED | libc::WNOWAIT) };
        if waited == 0 {
            break Ok(());
        }
        let error = std::io::Error::last_os_error();
        if error.kind() != std::io::ErrorKind::Interrupted {
            break Err(error);
        }
    };
    FORWARDING.retire();
    for signal in &installed {
        // SAFETY: an all-zero sigaction with SIG_DFL is the default action; from here a stop ends
        // the verb instead of being recorded (a stop recorded before this is read below).
        unsafe {
            let mut default: libc::sigaction = std::mem::zeroed();
            default.sa_sigaction = libc::SIG_DFL;
            libc::sigemptyset(&mut default.sa_mask);
            libc::sigaction(*signal, &default, std::ptr::null_mut());
        }
    }
    ended?;
    let status = child.wait()?;
    Ok(
        match verb_end(status.code(), status.signal(), &FORWARDING.stops()) {
            VerbEnd::Code(code) => ExitCode::from(code),
            VerbEnd::Signal(signal) => end_by(signal),
        },
    )
}

/// Outside Linux ark does not run (its identity rung reads `/proc`), so the verb keeps its exec.
#[cfg(all(unix, not(target_os = "linux")))]
fn run_watcher(mut command: std::process::Command) -> FlowResult<ExitCode> {
    use std::os::unix::process::CommandExt;
    Err(FlowError::Io(command.exec()))
}

#[cfg(not(unix))]
fn run_watcher(mut command: std::process::Command) -> FlowResult<ExitCode> {
    let status = command.status()?;
    Ok(ExitCode::from(
        u8::try_from(status.code().unwrap_or(1)).unwrap_or(1),
    ))
}
