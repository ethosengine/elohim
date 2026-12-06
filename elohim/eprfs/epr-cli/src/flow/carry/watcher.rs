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

/// The stops that reached the verb, in the order of their first arrival, each with whether it was
/// once passed on to a watcher still alive (C3 review findings 1 and 2). One synchronous loop owns
/// it: no handler runs, so it needs no atomics and no lock.
#[cfg(target_os = "linux")]
#[derive(Debug, Default)]
pub(super) struct Stops(Vec<Stop>);

/// A stop that reached the verb, as [`verb_end`] reads it.
#[cfg(target_os = "linux")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Stop {
    pub(super) signal: libc::c_int,
    /// Passed on at least once while the watcher was alive (not yet exited, not a zombie).
    pub(super) answerable: bool,
}

#[cfg(target_os = "linux")]
impl Stops {
    /// Note `signal`; a repeat keeps its first place and is answerable if any arrival was.
    pub(super) fn record(&mut self, signal: libc::c_int, answerable: bool) {
        match self.0.iter_mut().find(|stop| stop.signal == signal) {
            Some(stop) => stop.answerable |= answerable,
            None => self.0.push(Stop { signal, answerable }),
        }
    }

    pub(super) fn all(&self) -> &[Stop] {
        &self.0
    }
}

/// Whether `pid`, the verb's unreaped child, has not exited: waitid with WNOHANG and WNOWAIT reads
/// its state without reaping it (si_pid stays 0 while it runs).
#[cfg(target_os = "linux")]
fn alive(pid: libc::c_int) -> bool {
    let Ok(id) = libc::id_t::try_from(pid) else {
        return false;
    };
    // SAFETY: an all-zero siginfo_t is a valid value for waitid to fill, and waitid writes only
    // into it. WNOWAIT leaves the child waitable, so its pid is not freed. si_pid reads the field
    // waitid filled (0 when the child has not changed state).
    unsafe {
        let mut info: libc::siginfo_t = std::mem::zeroed();
        libc::waitid(
            libc::P_PID,
            id,
            &mut info,
            libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
        ) == 0
            && info.si_pid() == 0
    }
}

/// Send `signal` to the watcher if it has not exited; true if it was sent to a live watcher. The
/// verb reaps only after the loop ends, and the loop is the only sender, so `pid` is the watcher's
/// (alive or its zombie) for every call.
#[cfg(target_os = "linux")]
fn kill_live(pid: libc::c_int, signal: libc::c_int) -> bool {
    // SAFETY: kill(2) on a positive pid (never a process group) that is the verb's unreaped child.
    alive(pid) && unsafe { libc::kill(pid, signal) == 0 }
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
/// - the pass inherits stdin, stdout and stderr, so its lines reach ark's pipe readers directly;
/// - before it spawns, the verb blocks SIGCHLD and every [`forwarded`] signal it did not inherit
///   as ignored, then runs one synchronous loop: sigwait takes the next signal, a stop is noted
///   ([`Stops`]) and passed on to the pass if it has not exited, and the loop ends once the pass
///   has exited. No handler runs. A stop that arrives before the spawn waits, blocked, for the
///   loop's first sigwait, so it too reaches the pass. The verb is single-threaded here, so the
///   blocked mask is the whole process's;
/// - the pass gets back the verb's mask from before the block, and an inherited ignored SIGCHLD,
///   before it execs, so it starts as an exec by the verb would have started it; a signal the verb
///   inherited as ignored stays ignored for both;
/// - the pass is armed with PR_SET_PDEATHSIG = SIGKILL before it execs, and refuses to start if the
///   verb is already gone, so a SIGKILL of the verb (ark's end of grace or a failed readiness
///   rung) kills the pass the same way. It is not inherited by the pass's own children, and the
///   pass's process group is not changed, so how the pass stops a carried gate is as it was;
/// - once the pass has exited, stops still pending are taken without waiting and noted as having
///   reached no live watcher; only then is the pass reaped;
/// - the verb's end is the pass's ([`verb_end`]): its exit code as is, and a death by signal
///   re-raised on the verb with that signal's default action (no core file); but a stop the pass
///   did not acknowledge ends the verb by that stop. Before an exit by code the old mask is
///   restored, so a stop that arrived after the drain ends the verb by its default action.
#[cfg(target_os = "linux")]
fn run_watcher(mut command: std::process::Command) -> FlowResult<ExitCode> {
    use std::os::unix::process::{CommandExt, ExitStatusExt};

    // A SIGCHLD the verb inherited as ignored (or with SA_NOCLDWAIT) would reap the pass before the
    // loop could read its end, so the verb gives itself the default action; the pass gets the
    // inherited action back before it execs.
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
    // SAFETY: all-zero sigset_t values are filled by sigemptyset before use; sigaction with a null
    // new action only reads; pthread_sigmask changes this (the only) thread's mask and writes the
    // previous one into `old`.
    let (taken, old) = unsafe {
        let mut taken: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut taken);
        libc::sigaddset(&mut taken, libc::SIGCHLD);
        for signal in (1..=libc::SIGRTMAX()).filter(|signal| forwarded(*signal)) {
            let mut now: libc::sigaction = std::mem::zeroed();
            if libc::sigaction(signal, std::ptr::null(), &mut now) == 0
                && now.sa_sigaction != libc::SIG_IGN
            {
                libc::sigaddset(&mut taken, signal);
            }
        }
        let mut old: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut old);
        let blocked = libc::pthread_sigmask(libc::SIG_BLOCK, &taken, &mut old);
        if blocked != 0 {
            return Err(FlowError::Io(std::io::Error::from_raw_os_error(blocked)));
        }
        (taken, old)
    };
    let restore = || {
        // SAFETY: puts back this thread's mask from before the block.
        unsafe { libc::pthread_sigmask(libc::SIG_SETMASK, &old, std::ptr::null_mut()) };
    };
    let verb = std::process::id();
    // SAFETY: the closure runs in the child between fork and exec, so it calls only
    // async-signal-safe functions (prctl, getppid, sigaction, pthread_sigmask) and allocates
    // nothing. The parent check closes the window in which the verb died before the signal was
    // armed.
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
            let unblocked = libc::pthread_sigmask(libc::SIG_SETMASK, &old, std::ptr::null_mut());
            if unblocked != 0 {
                return Err(std::io::Error::from_raw_os_error(unblocked));
            }
            Ok(())
        });
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            restore();
            return Err(error.into());
        }
    };
    let pid = libc::pid_t::try_from(child.id()).map_err(|_| {
        FlowError::Unavailable(format!("the watcher pid {} is out of range", child.id()))
    })?;
    let mut stops = Stops::default();
    while alive(pid) {
        let mut signal: libc::c_int = 0;
        // SAFETY: sigwait reads the set and writes the taken signal's number into `signal`.
        if unsafe { libc::sigwait(&taken, &mut signal) } != 0 || signal == libc::SIGCHLD {
            continue;
        }
        stops.record(signal, kill_live(pid, signal));
    }
    let none = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    loop {
        // SAFETY: sigtimedwait reads the set and the zero timeout; with a null info it returns a
        // pending signal of the set, or -1 when none is pending.
        let signal = unsafe { libc::sigtimedwait(&taken, std::ptr::null_mut(), &none) };
        if signal <= 0 {
            break;
        }
        if signal != libc::SIGCHLD {
            stops.record(signal, false);
        }
    }
    let status = child.wait()?;
    Ok(
        match verb_end(status.code(), status.signal(), stops.all()) {
            VerbEnd::Code(code) => {
                restore();
                ExitCode::from(code)
            }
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
