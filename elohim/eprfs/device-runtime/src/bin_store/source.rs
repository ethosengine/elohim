use super::{files, Refusal, Result, Store};
use eprfs_core::BlobCid;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

/// One bounded external operation; credentials belong only in env.
#[derive(Clone)]
pub struct CommandSpec {
    /// Program name or absolute path.
    pub program: String,
    /// Arguments, excluding argv[0].
    pub args: Vec<String>,
    /// Optional working directory.
    pub cwd: Option<PathBuf>,
    /// Environment overrides; None removes a variable.
    pub env: BTreeMap<String, Option<String>>,
    /// Maximum elapsed runtime before the process group is killed. With a
    /// [`RunningClock`] it is instead the running budget that clock charges.
    pub timeout: Duration,
    /// Opt-in: charge the command only for the time it could run. None keeps the plain
    /// wall-clock deadline.
    pub running_clock: Option<RunningClock>,
}
/// Charge a command only for the time it could run, under a ceiling on its whole wall time.
///
/// It has two callers, both through `Store::identity` (a candidate's `--version`): ingest, and
/// landing's health check, which rewraps the refusal as `health-identity-mismatch`.
///
/// The rule: the interval between two poll ticks is charged in full, whatever state the
/// command is in, unless the runner itself was not running across it. A stop collected while
/// the runner keeps ticking is the command's own doing or a third party's, and is charged as
/// running. The device's io-guard pauses a compile tree by sending `SIGSTOP` to each process of
/// a snapshot of it (root first, then descendants) and resumes it with `SIGCONT` in reverse
/// order, so the runner is frozen with the command, cannot see when the command stopped, and
/// is continued after it. Poll ticks come 5 ms apart; ticks more than [`RUNNER_GAP`] apart mean
/// the runner was frozen (a gap). A gap is charged what the command could have run in it, and
/// never more than the gap: its own scheduler time (each thread's time on a CPU plus waiting
/// on a runqueue, `/proc/<pid>/task/*/schedstat`, or its `utime + stime` when that is larger,
/// which still holds threads that have exited) plus the CPU of the children it reaped
/// (`cutime + cstime`). That is charged only when the gap ends with evidence about the command:
/// - a stop or continue of it collected at that tick (`waitid`, `WSTOPPED | WCONTINUED`); or
/// - its exit found at that tick, without reaping it (`waitid`, `WEXITED | WNOWAIT`), its usage
///   then read from the zombie before `try_wait` reaps it. io-guard continues the command
///   before the runner, so a fast command exits before the runner's first tick and leaves no
///   stop or continue to collect (a zombie's continue is never reported). This is the one case
///   where time goes uncharged without a stop being seen. It is bounded by the gap, which is
///   the runner's freeze; a command that ran freely through a freeze of the runner alone is
///   still charged its CPU and runqueue time; and its output was already complete.
///
/// The events are collected before the exit is looked for, and only an exit found that way is
/// reaped: a command still alive at the event check leaves its pending continue there, and
/// one already a zombie is found by the exit check. Both seen at one tick: the exit counts.
///
/// Other processes in the command's group at a gap's end (in any state, a zombie included)
/// add their whole lifetime's usage, read as the command's is (the larger of per-thread
/// scheduler time and `utime + stime`, plus their reaped children's CPU). There is no
/// reading of them from before the gap, so this over-charges (it includes time already
/// charged) and never under-charges. `brit --version` is such a command: under a tree with
/// `.epr-meta/feedback-policy.json` it runs `epr feedback capture` as a child in its own group
/// and waits up to 2 s for it, so a freeze while that child lives would otherwise be charged
/// whole. With no evidence, or with any reading unavailable (the command's or a member's), the
/// whole gap is charged.
///
/// This is not a bound against a hostile command. The command runs as the runner's user and
/// can stop the runner itself (`SIGSTOP` to its parent); then no tick runs and neither the
/// budget nor the ceiling is checked. A real bound needs a supervising process or a sandbox.
/// Nor is it bound in these ways:
/// - a helper that leaves the group (`setsid`) escapes the sum over members, as it escapes
///   the group kill at the deadline;
/// - a member that exits during a gap and is reaped by something other than the command
///   (reparented) is not in the group at the gap's end, and its CPU in the gap is uncharged;
/// - the gap rule trusts that the runner's freeze is not the command's doing; under heavy load
///   the runner's own ticks can come more than [`RUNNER_GAP`] apart, so a command that stops
///   itself and has an outside process continue it, leaving an event pending at each tick,
///   can have such gaps go uncharged beyond what it ran;
/// - once the exit is reaped, the evidence checks are skipped: a freeze that begins after the
///   reaping tick and before both pipes are drained is charged whole and can refuse;
/// - a run that succeeds does not kill its group, so a helper that closed its pipes outlives it;
/// - a command reaped by something other than the runner (SIGCHLD ignored by a third party
///   during the run, or a wait in another thread) is refused, never signalled: see
///   `Unobserved`;
/// - once the runner has reaped the exit itself, a deadline that passes before both pipes are
///   drained still kills the group by the leader's id (as `wall_deadline` does). While any
///   process remains in that group the id stays reserved, but a helper that left it (`setsid`)
///   and holds the pipes can leave the id free to be reused, and that kill could then reach
///   another process's group.
#[derive(Clone, Copy, Debug)]
pub struct RunningClock {
    /// Ceiling on the run's whole wall time, uncharged time included, checked at every tick.
    pub wall_ceiling: Duration,
}
/// Poll ticks further apart than this mean the runner was itself not running (the loop
/// sleeps 5 ms between ticks).
pub const RUNNER_GAP: Duration = Duration::from_millis(100);
impl CommandSpec {
    pub(super) fn new(
        program: impl Into<String>,
        args: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self {
            program: program.into(),
            args: args.into_iter().map(Into::into).collect(),
            cwd: None,
            env: BTreeMap::new(),
            timeout: Duration::from_secs(60),
            running_clock: None,
        }
    }
}
/// Output at the subprocess boundary.
#[derive(Debug, Clone)]
pub struct CommandOutput {
    /// True only for exit zero.
    pub success: bool,
    /// Standard output.
    pub stdout: String,
    /// Standard error, captured rather than printed (may contain external credentials).
    pub stderr: String,
}
/// A command refusal that retains a spawn error's raw operating-system code.
#[derive(Debug)]
pub struct CommandError {
    refusal: Refusal,
    raw_os_error: Option<i32>,
}
impl CommandError {
    /// Preserve a failed spawn for a caller that can recover from one specific OS error.
    pub fn spawn(program: &str, error: std::io::Error) -> Self {
        Self {
            refusal: Refusal::new("command-unavailable", format!("{program}: {error}")),
            raw_os_error: error.raw_os_error(),
        }
    }

    /// The spawn error's raw operating-system code, when this refusal came from spawning.
    pub fn raw_os_error(&self) -> Option<i32> {
        self.raw_os_error
    }

    /// Flatten the command error into the stable device-boundary refusal.
    pub fn into_refusal(self) -> Refusal {
        self.refusal
    }
}
impl From<Refusal> for CommandError {
    fn from(refusal: Refusal) -> Self {
        Self {
            refusal,
            raw_os_error: None,
        }
    }
}
impl From<std::io::Error> for CommandError {
    fn from(error: std::io::Error) -> Self {
        Refusal::from(error).into()
    }
}
/// External operations needed for source checks, health, builds and attestations.
pub trait Runner: Send + Sync {
    /// Execute one bounded command. Implementations must not print environment credentials.
    fn run(&self, command: &CommandSpec) -> Result<CommandOutput>;

    /// Execute while preserving a spawn error for a caller with a narrow recovery policy.
    fn run_with_spawn_error(
        &self,
        command: &CommandSpec,
    ) -> std::result::Result<CommandOutput, CommandError> {
        self.run(command).map_err(CommandError::from)
    }
}
/// Native subprocess implementation with a process-group timeout.
pub struct SystemRunner;
impl Runner for SystemRunner {
    fn run(&self, spec: &CommandSpec) -> Result<CommandOutput> {
        self.run_with_spawn_error(spec)
            .map_err(CommandError::into_refusal)
    }

    fn run_with_spawn_error(
        &self,
        spec: &CommandSpec,
    ) -> std::result::Result<CommandOutput, CommandError> {
        use std::os::unix::process::CommandExt;
        // Held until this run returns: SIGCHLD is not ignored while the command can exit, so
        // its exit stays a zombie for the runner to find (`ChildSignal`).
        let _sigchld = ChildSignal::default_for_run();
        let mut command = Command::new(&spec.program);
        // The command leads a new process group of its own: `process_group(0)` has std call
        // `setpgid(0, 0)` in the child before exec (as `POSIX_SPAWN_SETPGROUP` when std spawns
        // through `posix_spawn`), so its group id is its pid. The deadline's `kill(-pid)` and
        // `group_others_ran(pid)` rely on exactly that. No `setsid` is used, and none is needed:
        // `setsid` would also make it a group leader (a new session starts a new group whose id
        // is the caller's pid, so it would need no separate `setpgid` either), but leaving the
        // session and its controlling terminal adds nothing the group kill or the group sum
        // needs. Nor does the parent need its own `setpgid` to close the usual race: `spawn`
        // returns only once the child has exec'd (std's fork path waits on a close-on-exec pipe;
        // glibc's `posix_spawn` suspends the parent until the exec), so the group exists before
        // the parent can signal it or list its members.
        command
            .args(&spec.args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0);
        if let Some(cwd) = &spec.cwd {
            command.current_dir(cwd);
        }
        for (k, v) in &spec.env {
            if let Some(v) = v {
                command.env(k, v);
            } else {
                command.env_remove(k);
            }
        }
        let mut child = command
            .spawn()
            .map_err(|error| CommandError::spawn(&spec.program, error))?;
        // Drain both pipes concurrently: a compiler can fill either pipe before exiting.
        let out = child.stdout.take();
        let err = child.stderr.take();
        let read = |pipe: Option<Box<dyn std::io::Read + Send>>| {
            std::thread::spawn(move || {
                let mut bytes = Vec::new();
                if let Some(mut pipe) = pipe {
                    let _ = pipe.read_to_end(&mut bytes);
                }
                bytes
            })
        };
        let out = read(out.map(|p| Box::new(p) as Box<dyn std::io::Read + Send>));
        let err = read(err.map(|p| Box::new(p) as Box<dyn std::io::Read + Send>));
        let status = match spec.running_clock {
            None => wall_deadline(&mut child, &out, &err, spec)?,
            Some(clock) => running_deadline(&mut child, &out, &err, spec, clock)?,
        };
        let stdout = String::from_utf8_lossy(&out.join().unwrap_or_default()).into_owned();
        let stderr = String::from_utf8_lossy(&err.join().unwrap_or_default()).into_owned();
        let status = status.ok_or_else(|| {
            Refusal::new(
                "command-timeout",
                format!("{} exceeded {}s", spec.program, spec.timeout.as_secs()),
            )
        })?;
        Ok(CommandOutput {
            success: status.success(),
            stdout,
            stderr,
        })
    }
}
type Drain = std::thread::JoinHandle<Vec<u8>>;
/// The plain deadline: elapsed wall time since spawn, including pipe drain.
fn wall_deadline(
    child: &mut std::process::Child,
    out: &Drain,
    err: &Drain,
    spec: &CommandSpec,
) -> std::result::Result<Option<std::process::ExitStatus>, CommandError> {
    let start = Instant::now();
    let mut status = None;
    loop {
        if status.is_none() {
            status = child.try_wait()?;
        }
        if status.is_some() && out.is_finished() && err.is_finished() {
            break;
        }
        if start.elapsed() >= spec.timeout {
            kill_group(child.id());
            let _ = child.wait();
            return Err(Refusal::new(
                "command-timeout",
                format!(
                    "{} exceeded {}ms including pipe drain",
                    spec.program,
                    spec.timeout.as_millis()
                ),
            )
            .into());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    Ok(status)
}
/// The [`RunningClock`] deadline: the running budget is charged by [`RunningCharge`], and the
/// wall ceiling, checked at every tick, bounds the whole run.
fn running_deadline(
    child: &mut std::process::Child,
    out: &Drain,
    err: &Drain,
    spec: &CommandSpec,
    clock: RunningClock,
) -> std::result::Result<Option<std::process::ExitStatus>, CommandError> {
    let start = Instant::now();
    let mut last = start;
    let mut charge = RunningCharge::default();
    let pid = child.id();
    let mut usage = Usage::read(pid);
    let mut status = None;
    loop {
        let now = Instant::now();
        let interval = now - last;
        let (mut seen, mut ran, mut others) = (None, None, Some(Duration::ZERO));
        if status.is_none() {
            #[cfg(test)]
            if REAP_UNDER_RUNNER.with(|reap| reap.replace(false)) {
                let mut reaped = 0;
                // SAFETY: waits for this runner's own child, writing only into `reaped`.
                unsafe { libc::waitpid(pid as i32, &mut reaped, 0) };
            }
            // Events first: a stop not yet collected is replaced by the continued state, which
            // stays pending for the parent until collected, though never reported for a
            // zombie. Then the exit, without reaping, so an exited command's usage is read
            // from its zombie. An exit that lands after the event check is found there; seen
            // both, the exit counts.
            for _ in 0..4 {
                match child_event(pid) {
                    Some(event) => seen = Some(event),
                    None => break,
                }
            }
            let observed = child_exited(pid);
            if observed == Ok(true) {
                seen = Some(Seen::Exited);
            }
            if observed.is_err() {
                // Not this runner's child any more: the interval is not charged, and its group
                // is sent nothing, since that id may now name another process's group.
                charge.finish();
                return Err(Refusal::new(
                    "command-timeout",
                    format!(
                        "{}: its exit could not be observed (waitid answered ECHILD: it was \
                         reaped outside this runner, or SIGCHLD was ignored), so its process \
                         group was sent no signal ({} ms wall, {} ms of running charged)",
                        spec.program,
                        (now - start).as_millis(),
                        charge.charged.as_millis()
                    ),
                )
                .into());
            }
            let next = Usage::read(pid);
            ran = usage
                .as_ref()
                .zip(next.as_ref())
                .map(|(before, after)| after.ran_since(before));
            usage = next;
            // A gap's charge also covers every other member of the group, over its lifetime.
            if interval > RUNNER_GAP && seen.is_some() {
                others = group_others_ran(pid);
            }
            // Reap only an exit already found above: an exit that lands between that check
            // and a reap here would be reaped unseen, and a gap ending there charged whole.
            if seen == Some(Seen::Exited) {
                status = child.try_wait()?;
            }
        }
        charge.tick(interval, seen, ran, others);
        last = now;
        #[cfg(test)]
        if let Some(mark) = TICK_MARK.get() {
            let _ = fs::write(mark, pid.to_string());
        }
        if status.is_some() && out.is_finished() && err.is_finished() {
            break;
        }
        let wall = now - start;
        let over_budget = charge.charged >= spec.timeout;
        if over_budget || wall >= clock.wall_ceiling {
            kill_group(child.id());
            let _ = child.wait();
            charge.finish();
            let detail = if over_budget {
                format!(
                    "{} exceeded {} ms of running including pipe drain ({} ms wall, {} ms not \
                     charged while the runner was stopped)",
                    spec.program,
                    spec.timeout.as_millis(),
                    wall.as_millis(),
                    charge.uncharged.as_millis()
                )
            } else {
                format!(
                    "{} reached the {} ms wall ceiling ({} ms of running charged of {} ms, {} \
                     ms not charged while the runner was stopped)",
                    spec.program,
                    clock.wall_ceiling.as_millis(),
                    charge.charged.as_millis(),
                    spec.timeout.as_millis(),
                    charge.uncharged.as_millis()
                )
            };
            return Err(Refusal::new("command-timeout", detail).into());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    charge.finish();
    Ok(status)
}
/// What the command was seen to do at a tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Seen {
    /// A stop of it was collected.
    Stopped,
    /// A continue of it was collected.
    Continued,
    /// It had exited (found before it was reaped).
    Exited,
}
#[cfg(test)]
thread_local! {
    /// The charge this thread's last [`RunningClock`] run finished with, for tests.
    pub(super) static LAST_CHARGE: std::cell::RefCell<Option<RunningCharge>> =
        const { std::cell::RefCell::new(None) };
}
/// For a test that freezes a runner process: a file each tick of its running clock writes
/// the command's pid to, so the freeze can be timed to land inside the clock.
#[cfg(test)]
pub(super) static TICK_MARK: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
/// What the [`RunningClock`] has charged and left uncharged, tick by tick.
#[derive(Clone, Debug, Default)]
pub(super) struct RunningCharge {
    /// Time charged against the running budget.
    pub(super) charged: Duration,
    /// Wall time not charged: the part of a runner gap the command could not have run in.
    pub(super) uncharged: Duration,
    /// What each runner gap ended with, in order: what was seen of the command, and what the
    /// group's other members were charged.
    #[cfg(test)]
    pub(super) gaps: Vec<(Option<Seen>, Option<Duration>)>,
}
impl RunningCharge {
    /// Charge the interval since the previous tick. `wall` is its length, `seen` what was
    /// collected or found about the command at this tick, `ran` what the command ran over the
    /// interval, and `others` what the other members of its group have run in their lifetimes
    /// (zero with none) at the end of a gap. Either is None when unreadable.
    pub(super) fn tick(
        &mut self,
        wall: Duration,
        seen: Option<Seen>,
        ran: Option<Duration>,
        others: Option<Duration>,
    ) {
        let charged = if wall > RUNNER_GAP {
            #[cfg(test)]
            self.gaps.push((seen, others));
            match (seen, ran, others) {
                // The runner was frozen, and the gap ended with the command seen stopped,
                // continued or exited: charge what it and the rest of its group ran or could
                // have run, never more than the gap.
                (Some(_), Some(ran), Some(others)) => ran.saturating_add(others).min(wall),
                // Nothing seen (the command may have run on through a freeze of the runner
                // alone), or a reading unavailable.
                _ => wall,
            }
        } else {
            // The runner kept ticking: the interval is charged whatever the command's state.
            wall
        };
        self.charged += charged;
        self.uncharged += wall - charged;
    }
    /// The run is over: hand the charge to the test seam (nothing outside tests).
    fn finish(&self) {
        #[cfg(test)]
        LAST_CHARGE.with(|last| *last.borrow_mut() = Some(self.clone()));
    }
}
/// The command is no longer this runner's unreaped child: `waitid` answered `ECHILD`. Something
/// else reaped it: SIGCHLD set to `SIG_IGN` (or `SA_NOCLDWAIT`) by another thread during the
/// run, which [`ChildSignal`] cannot prevent, or a wait for it, or for any child, elsewhere in
/// this process. Its pid, and so its process group's id, may then already name another
/// process, so the runner refuses at once, charges nothing more and signals nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Unobserved;

/// Kill the command's process group. Called only while the command is this runner's child,
/// unreaped as of the tick that decided the kill, or reaped by the runner itself (see
/// [`RunningClock`]'s limits), never after an [`Unobserved`] answer.
fn kill_group(pid: u32) {
    #[cfg(test)]
    GROUP_KILLS.with(|kills| kills.borrow_mut().push(pid));
    // SAFETY: the child was placed in its own group at spawn; the negative pid targets only that group.
    unsafe {
        libc::kill(-(pid as i32), libc::SIGKILL);
    }
}

#[cfg(test)]
thread_local! {
    /// Test seam: when set, the next running-clock tick on this thread reaps the command
    /// itself first (a blocking `waitpid`), as a wait elsewhere in the process would, so the
    /// tick's `waitid` answers `ECHILD`.
    pub(super) static REAP_UNDER_RUNNER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Test seam: every group this thread's runs killed, by leader pid.
    pub(super) static GROUP_KILLS: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// SIGCHLD made not ignored for the runs in flight. An ignored SIGCHLD (`SIG_IGN`, or
/// `SA_NOCLDWAIT`) is inherited across exec, so this process may start with it; then the
/// kernel reaps a command at its exit, leaves no zombie to find, and every run would end
/// [`Unobserved`]. The disposition is process-wide, so one count, under one lock, spans every
/// run in this process: the first run to begin reads SIGCHLD and, only when it is ignored,
/// installs the same handler with `SIG_IGN` replaced by `SIG_DFL` and `SA_NOCLDWAIT` cleared;
/// the last run to end restores what it read, and only if SIGCHLD is still what it installed,
/// so a change another thread made meanwhile is kept. Concurrent runs share the one change
/// (none restores under another's live child), and a nested run only counts. What this cannot
/// govern: another thread that sets SIGCHLD ignored during a run (that run then ends
/// [`Unobserved`], refused and unsignalled), and children this process started earlier,
/// relying on the ignored SIGCHLD to reap them, that exit during a run: they stay zombies until
/// something waits for them or this process exits. The command itself inherits `SIG_DFL`.
struct ChildSignal;

/// The runs in flight, and SIGCHLD as the first of them found it and as it installed it.
static CHILD_SIGNAL: std::sync::Mutex<(usize, Option<(libc::sigaction, libc::sigaction)>)> =
    std::sync::Mutex::new((0, None));

fn sigchld_now() -> Option<libc::sigaction> {
    // SAFETY: an all-zero sigaction is a valid value, and sigaction writes only into it.
    let mut now: libc::sigaction = unsafe { std::mem::zeroed() };
    // SAFETY: a null new action only reads the current one into `now`.
    (unsafe { libc::sigaction(libc::SIGCHLD, std::ptr::null(), &mut now) } == 0).then_some(now)
}

fn sigchld_ignored(action: &libc::sigaction) -> bool {
    action.sa_sigaction == libc::SIG_IGN || action.sa_flags & libc::SA_NOCLDWAIT != 0
}

impl ChildSignal {
    fn default_for_run() -> Self {
        let mut runs = CHILD_SIGNAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if runs.0 == 0 {
            if let Some(found) = sigchld_now().filter(sigchld_ignored) {
                let mut ours = found;
                if ours.sa_sigaction == libc::SIG_IGN {
                    ours.sa_sigaction = libc::SIG_DFL;
                }
                ours.sa_flags &= !libc::SA_NOCLDWAIT;
                // SAFETY: `ours` is a complete action copied from the one in force; the old
                // action is not asked for.
                if unsafe { libc::sigaction(libc::SIGCHLD, &ours, std::ptr::null_mut()) } == 0 {
                    runs.1 = Some((found, ours));
                }
            }
        }
        runs.0 += 1;
        Self
    }
}

impl Drop for ChildSignal {
    fn drop(&mut self) {
        let mut runs = CHILD_SIGNAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        runs.0 -= 1;
        if runs.0 > 0 {
            return;
        }
        if let Some((found, ours)) = runs.1.take() {
            let unchanged = sigchld_now().is_some_and(|now| {
                now.sa_sigaction == ours.sa_sigaction && now.sa_flags & libc::SA_NOCLDWAIT == 0
            });
            if unchanged {
                // SAFETY: `found` is the complete action read before the change.
                unsafe { libc::sigaction(libc::SIGCHLD, &found, std::ptr::null_mut()) };
            }
        }
    }
}

/// The child's pending stop or continue, collected; None when none is pending. `WEXITED` is
/// left out, so this never reaps: exit is collected by `try_wait`, and this is called only
/// while the child is unreaped.
pub(super) fn child_event(pid: u32) -> Option<Seen> {
    // SAFETY: an all-zero siginfo_t is a valid value, and waitid writes only into it.
    let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
    // SAFETY: `info` is a valid, writable siginfo_t for the duration of the call.
    let rc = unsafe {
        libc::waitid(
            libc::P_PID,
            pid as libc::id_t,
            &mut info,
            libc::WSTOPPED | libc::WCONTINUED | libc::WNOHANG,
        )
    };
    // With WNOHANG and nothing pending, waitid returns 0 and leaves si_pid 0 (zeroed above,
    // and Linux clears it too); an error is no observation. That includes ECHILD, which this
    // call answers for a zombie too (without `WEXITED` an exited child is not waitable), so
    // only `child_exited` can say the command is no longer this runner's child.
    // SAFETY: si_pid is read from the siginfo_t that waitid filled, or the zeroed value.
    if rc != 0 || unsafe { info.si_pid() } == 0 {
        return None;
    }
    match info.si_code {
        libc::CLD_STOPPED => Some(Seen::Stopped),
        libc::CLD_CONTINUED => Some(Seen::Continued),
        _ => None,
    }
}

/// Whether the child has exited, found without reaping it (`WNOWAIT`), so its zombie's usage
/// stays readable until `try_wait` reaps it. Called only while the child is unreaped.
///
/// This needs SIGCHLD not to be ignored: with it ignored (`SIG_IGN`, or `SA_NOCLDWAIT`), the
/// kernel reaps the command at its exit and leaves no zombie. [`ChildSignal`] holds it at its
/// default for every run in flight, so an ignored SIGCHLD inherited across exec does not reach
/// a run. One set by another thread during a run, or a wait elsewhere in this process, still
/// can; then this `waitid` answers `ECHILD`, which is [`Unobserved`]. The run refuses at once
/// as `command-timeout`, the kind `Store::identity` keeps (any other kind it rewrites to
/// `identity-failed`, which adoption reads as a broken binary and retires), with a detail
/// saying its exit could not be observed, and its group is sent no signal. The plain deadline
/// (`wall_deadline`) meets the same `ECHILD` in `try_wait` and refuses as `io`, also without a
/// signal.
pub(super) fn child_exited(pid: u32) -> std::result::Result<bool, Unobserved> {
    // SAFETY: an all-zero siginfo_t is a valid value, and waitid writes only into it.
    let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
    // SAFETY: `info` is a valid, writable siginfo_t for the duration of the call.
    let rc = unsafe {
        libc::waitid(
            libc::P_PID,
            pid as libc::id_t,
            &mut info,
            libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
        )
    };
    if rc != 0 {
        // ECHILD, with `WEXITED` asked: no zombie and no live child of this pid. Any other
        // error (EINTR) is no observation this tick.
        return if std::io::Error::last_os_error().raw_os_error() == Some(libc::ECHILD) {
            Err(Unobserved)
        } else {
            Ok(false)
        };
    }
    // SAFETY: as in `child_event`.
    Ok(unsafe { info.si_pid() } != 0)
}
/// What a command has run, read from `/proc`, in nanoseconds: each thread's scheduler time
/// (on a CPU plus waiting on a runqueue, `/proc/<pid>/task/<tid>/schedstat`; per thread,
/// because `/proc/<pid>/schedstat` holds the leader thread alone), its own CPU (`utime +
/// stime`, which keeps the time of threads that have exited, as an exited command's zombie
/// lists its leader thread alone), and the CPU of the children it has reaped (`cutime +
/// cstime`).
#[derive(Debug, Default)]
pub(super) struct Usage {
    pub(super) threads: BTreeMap<u32, u64>,
    pub(super) cpu_ns: u64,
    pub(super) reaped_ns: u64,
}
impl Usage {
    /// None when any reading is unavailable.
    pub(super) fn read(pid: u32) -> Option<Self> {
        let mut threads = BTreeMap::new();
        for entry in fs::read_dir(format!("/proc/{pid}/task")).ok()?.flatten() {
            let Ok(tid) = entry.file_name().to_string_lossy().parse::<u32>() else {
                continue;
            };
            // A thread that exited between the listing and the read has nothing to add.
            let Ok(text) = fs::read_to_string(entry.path().join("schedstat")) else {
                continue;
            };
            let mut fields = text.split_whitespace().map(str::parse::<u64>);
            let (Some(Ok(on_cpu)), Some(Ok(waiting))) = (fields.next(), fields.next()) else {
                return None;
            };
            threads.insert(tid, on_cpu.saturating_add(waiting));
        }
        if threads.is_empty() {
            return None;
        }
        let stat = parse_stat(&fs::read_to_string(format!("/proc/{pid}/stat")).ok()?)?;
        // SAFETY: sysconf reads a configuration value and has no preconditions.
        let ticks_per_second = u64::try_from(unsafe { libc::sysconf(libc::_SC_CLK_TCK) })
            .ok()
            .filter(|ticks| *ticks > 0)?;
        let ns = |ticks: u64| ticks.saturating_mul(1_000_000_000) / ticks_per_second;
        Some(Self {
            threads,
            cpu_ns: ns(stat.cpu_ticks),
            reaped_ns: ns(stat.reaped_ticks),
        })
    }
    /// What was run in the process's whole lifetime, read the same way.
    fn lifetime(&self) -> Duration {
        self.ran_since(&Self::default())
    }
    /// What was run between `before` and this reading: the larger of the threads' scheduler
    /// time (a thread born between them counts from zero) and the command's own CPU, plus the
    /// reaped children's CPU.
    pub(super) fn ran_since(&self, before: &Self) -> Duration {
        let threads = self
            .threads
            .iter()
            .map(|(tid, ns)| ns.saturating_sub(before.threads.get(tid).copied().unwrap_or(0)))
            .fold(0u64, u64::saturating_add);
        let own = threads.max(self.cpu_ns.saturating_sub(before.cpu_ns));
        Duration::from_nanos(own.saturating_add(self.reaped_ns.saturating_sub(before.reaped_ns)))
    }
}
/// The fields of `/proc/<pid>/stat` the running clock reads.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct ProcStat {
    /// Field 5: the process group.
    pub(super) pgrp: u32,
    /// Fields 14 and 15, `utime + stime`: clock ticks of the process's own threads.
    pub(super) cpu_ticks: u64,
    /// Fields 16 and 17, `cutime + cstime`: clock ticks of reaped children.
    pub(super) reaped_ticks: u64,
}
/// Parse `/proc/<pid>/stat`. The command name (field 2) is in parentheses and may itself
/// hold spaces and `)`, so the fields are read after the LAST `)`.
pub(super) fn parse_stat(text: &str) -> Option<ProcStat> {
    let (_, rest) = text.rsplit_once(')')?;
    // rest[0] is field 3 (state); field n is rest[n - 3].
    let fields: Vec<&str> = rest.split_whitespace().collect();
    let field = |n: usize| fields.get(n - 3)?.parse::<u64>().ok();
    Some(ProcStat {
        pgrp: u32::try_from(field(5)?).ok()?,
        cpu_ticks: field(14)?.saturating_add(field(15)?),
        reaped_ticks: field(16)?.saturating_add(field(17)?),
    })
}
/// Every process in group `pgrp`, from `/proc/*/stat`; None when `/proc` cannot be listed. A
/// process that exits between the listing and the read is skipped.
fn group_members(pgrp: u32) -> Option<Vec<u32>> {
    let mut members = Vec::new();
    for entry in fs::read_dir("/proc").ok()?.flatten() {
        let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };
        let Some(stat) = fs::read_to_string(entry.path().join("stat"))
            .ok()
            .and_then(|text| parse_stat(&text))
        else {
            continue;
        };
        if stat.pgrp == pgrp {
            members.push(pid);
        }
    }
    Some(members)
}
/// What every process in group `pgrp` other than its leader has run in its lifetime, in any
/// state (zero with none); None when the group or any member's usage cannot be read.
fn group_others_ran(pgrp: u32) -> Option<Duration> {
    group_members(pgrp)?
        .into_iter()
        .filter(|pid| *pid != pgrp)
        .try_fold(Duration::ZERO, |sum, pid| {
            Some(sum.saturating_add(Usage::read(pid)?.lifetime()))
        })
}
impl Store {
    pub(super) fn run(&self, spec: &CommandSpec) -> Result<CommandOutput> {
        self.runner.run(spec)
    }
    pub(super) fn run_with_spawn_error(
        &self,
        spec: &CommandSpec,
    ) -> std::result::Result<CommandOutput, CommandError> {
        self.runner.run_with_spawn_error(spec)
    }
    pub(super) fn git(&self, repo: &Path, args: &[&str]) -> Result<String> {
        let out = self.git_output(repo, args)?;
        if !out.success {
            return Err(Refusal::new(
                "git-unavailable",
                format!("git {} failed", args.first().unwrap_or(&"")),
            ));
        }
        Ok(out.stdout.trim().into())
    }
    pub(super) fn git_output(&self, repo: &Path, args: &[&str]) -> Result<CommandOutput> {
        let mut spec = CommandSpec::new("git", args.iter().copied());
        spec.cwd = Some(repo.into());
        // A hook's git plumbing must not redirect source checks into the superproject.
        for key in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_PREFIX"] {
            spec.env.insert(key.into(), None);
        }
        spec.timeout = Duration::from_secs(15);
        self.run(&spec)
    }
    pub(super) fn git_ok(&self, repo: &Path, args: &[&str]) -> bool {
        self.git_output(repo, args).is_ok_and(|r| r.success)
    }
    /// Resolve the current repository root, honoring EPR_REPO_ROOT.
    pub fn repo_root(&self, repo: Option<&Path>) -> Result<PathBuf> {
        let start = files::env("EPR_REPO_ROOT")
            .map(PathBuf::from)
            .or_else(|| repo.map(Path::to_owned))
            .unwrap_or(std::env::current_dir()?);
        Ok(PathBuf::from(
            self.git(&start, &["rev-parse", "--show-toplevel"])?,
        ))
    }
    /// Source closure from Cargo metadata, falling back conservatively to the entire checkout.
    pub fn source_paths(&self, repo: &Path) -> Vec<String> {
        if let Some(dir) = self.declared_dir() {
            return self.step_paths(repo, &format!("{dir}/build-manifest.json"), &[dir]);
        }
        if self.peer_first {
            // A consumer may have no compiler. The audited bin-build view is tracked
            // alongside the code, and the view itself participates in the comparison.
            let file = "elohim/eprfs/bin-build-view.json";
            return self.step_paths(repo, file, &[file, "elohim/eprfs"]);
        }
        // Resolve for the host that builds epr only: unfiltered, an offline resolve needs every
        // platform's crates (android_system_properties, …) that no host build downloads, so cargo
        // exits 101 and every candidate reads as a dirty build of the whole tree.
        let Some(host) = self.host_triple(&CommandSpec::new("rustc", ["-vV"])) else {
            return vec![".".into()];
        };
        let manifest = repo.join("elohim/eprfs/Cargo.toml");
        let mut spec = CommandSpec::new(
            "cargo",
            [
                "metadata",
                "--format-version",
                "1",
                "--offline",
                "--filter-platform",
                &host,
                "--manifest-path",
                &manifest.to_string_lossy(),
            ],
        );
        spec.env.insert("RUSTFLAGS".into(), Some(String::new()));
        let result = self
            .run(&spec)
            .ok()
            .filter(|o| o.success)
            .and_then(|o| serde_json::from_str::<Value>(&o.stdout).ok());
        let Some(packages) = result
            .as_ref()
            .and_then(|v| v["packages"].as_array())
            .filter(|v| !v.is_empty())
        else {
            return vec![".".into()];
        };
        // This committed base is embedded by include_str! outside Cargo's package roots.
        let mut paths = std::collections::BTreeSet::from([
            "elohim/eprfs".into(),
            "genesis/orchestrator/manifests/runtime/workspace-device.manifest.json".into(),
        ]);
        let root = repo.canonicalize().unwrap_or(repo.into());
        for package in packages.iter().filter(|v| v["source"].is_null()) {
            let Some(manifest) = package["manifest_path"].as_str() else {
                return vec![".".into()];
            };
            let Some(dir) = Path::new(manifest).parent() else {
                return vec![".".into()];
            };
            let canonical = dir.canonicalize().unwrap_or(dir.into());
            let Ok(relative) = canonical.strip_prefix(&root) else {
                return vec![".".into()];
            };
            paths.insert(relative.to_string_lossy().into_owned());
        }
        paths.into_iter().collect()
    }
    /// The directory a repository tool declares as its own (`source.path`), whose build manifest
    /// names every source it is built from; None for one whose closure is asked of cargo.
    fn declared_dir(&self) -> Option<&str> {
        let source = &self.config.source;
        source["path"]
            .as_str()
            .filter(|_| source["kind"] == "repository")
    }
    /// The declared sources of every step in the committed `file`, with `always` added; the
    /// whole checkout when any of them cannot be read as a path.
    fn step_paths(&self, repo: &Path, file: &str, always: &[&str]) -> Vec<String> {
        let view: Option<Value> = self
            .git(repo, &["show", &format!("HEAD:{file}")])
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok());
        let sources: Vec<&Value> = view
            .as_ref()
            .and_then(|v| v["steps"].as_object())
            .into_iter()
            .flat_map(|steps| steps.values())
            .filter_map(|step| step["inputs"]["sources"].as_array())
            .flatten()
            .collect();
        if sources.is_empty() {
            return vec![".".into()];
        }
        let mut paths: std::collections::BTreeSet<String> =
            always.iter().map(|path| (*path).to_owned()).collect();
        for source in sources {
            let Some(source) = source.as_str() else {
                return vec![".".into()];
            };
            let path = source.strip_suffix("/**").unwrap_or(source);
            if path.is_empty()
                || path.contains(['*', '?', '[', ':'])
                || !Path::new(path)
                    .components()
                    .all(|c| matches!(c, std::path::Component::Normal(_)))
                || !repo.join(path).exists()
            {
                return vec![".".into()];
            }
            let package = path
                .strip_suffix("/src")
                .filter(|p| repo.join(p).join("Cargo.toml").is_file());
            paths.insert(package.unwrap_or(path).to_string());
        }
        paths.into_iter().collect()
    }
    /// The commit that last changed `paths` at `revision`. A tool that declares its directory is
    /// built from it, as a gitlink's pin is: a commit elsewhere in the repository asks for no
    /// new release, and two checkouts with the same sources name the same commit, so one can
    /// draw what the other built.
    fn last_change(&self, repo: &Path, revision: &str, paths: &[String]) -> Result<String> {
        let mut args = vec!["log", "-1", "--format=%H", revision, "--"];
        args.extend(paths.iter().map(String::as_str));
        let commit = self.git(repo, &args)?;
        if commit.is_empty() {
            return Err(Refusal::new(
                "source-mismatch",
                format!(
                    "no commit in the history of {revision} touches the {} sources",
                    self.tool
                ),
            ));
        }
        Ok(commit)
    }
    /// Whether a release built at `revision` was built from `commit`: the same commit, or, for a
    /// tool that declares its directory, a later one that changed none of its sources. A revision
    /// this checkout does not hold is no.
    pub fn built_from(&self, repo: &Path, revision: &str, commit: &str) -> bool {
        revision == commit
            || (self.declared_dir().is_some()
                && revision.len() == 40
                && revision.bytes().all(|b| b.is_ascii_hexdigit())
                && self
                    .last_change(repo, revision, &self.source_paths(repo))
                    .is_ok_and(|last| last == commit))
    }
    /// The host target triple the `rustc -vV` of `probe` reports, or None when it cannot answer.
    fn host_triple(&self, probe: &CommandSpec) -> Option<String> {
        let output = self.run(probe).ok().filter(|o| o.success)?;
        output
            .stdout
            .lines()
            .find_map(|line| line.strip_prefix("host:"))
            .map(|host| host.trim().to_owned())
            .filter(|host| !host.is_empty())
    }
    /// Committed source identity and cleanliness; hook ledgers outside the build closure do not count.
    pub fn source_state(&self, repo: &Path) -> Result<Value> {
        if self.config.source["kind"] == "gitlink" {
            let path = self.config.source["path"]
                .as_str()
                .ok_or_else(|| Refusal::new("gitlink-invalid", "missing source.path"))?;
            let line = self.git(repo, &["ls-tree", "HEAD", "--", path])?;
            let sha = line
                .strip_prefix("160000 commit ")
                .and_then(|s| s.split('\t').next())
                .filter(|s| s.len() == 40)
                .ok_or_else(|| Refusal::new("gitlink-invalid", path))?;
            let dirty = self.git(
                repo,
                &[
                    "status",
                    "--porcelain",
                    "--untracked-files=normal",
                    "--",
                    path,
                ],
            )?;
            let lines = format!("{path}\t{sha}\n");
            return Ok(json!({"head":sha,"clean":dirty.is_empty(),"status":dirty,
                "closure":[{"path":path,"tree":sha}],
                "closureCid":BlobCid::compute_bytes(lines.as_bytes()).to_string()}));
        }
        let paths = self.source_paths(repo);
        let head = if self.declared_dir().is_some() {
            self.last_change(repo, "HEAD", &paths)?
        } else {
            self.git(repo, &["rev-parse", "HEAD"])?
        };
        let mut args = vec!["status", "--porcelain", "--untracked-files=normal", "--"];
        args.extend(paths.iter().map(String::as_str));
        let dirty = self.git(repo, &args)?;
        let mut closure = Vec::new();
        let mut lines = String::new();
        for path in paths {
            let object = if path == "." {
                "HEAD^{tree}".into()
            } else {
                format!("HEAD:{path}")
            };
            let tree = self.git(repo, &["rev-parse", "--verify", &object])?;
            lines.push_str(&format!("{path}\t{tree}\n"));
            closure.push(json!({"path":path,"tree":tree}));
        }
        Ok(json!({"head":head,"clean":dirty.is_empty(),"status":dirty,
            "closure":closure,"closureCid":BlobCid::compute_bytes(lines.as_bytes()).to_string()}))
    }
    pub(super) fn require_published(&self, repo: &Path, commit: &str) -> Result<()> {
        match self.unpublished(repo, commit) {
            None => Ok(()),
            Some(detail) => Err(Refusal::new("unpublished", detail)),
        }
    }

    /// Why `commit` is not published on this device, or `None` when one of the tool's
    /// `source.publishedRef`s contains it. The answer names every declared ref with the commit
    /// it resolves to here (or that it is absent) and the cure, so a stale remote-tracking ref
    /// reads as stale rather than as a commit nobody landed.
    pub fn unpublished(&self, repo: &Path, commit: &str) -> Option<String> {
        self.published_on(repo, commit).err()
    }

    /// Which of the tool's `source.publishedRef`s contains `commit`, so a line can say which
    /// ref made it published; else why none does ([`Self::unpublished`]). A remote-tracking ref
    /// (`refs/remotes/...`) is named first when it qualifies: it is what the shared branch
    /// carried at this device's last fetch. epr also declares the local `refs/heads/dev`
    /// (accepted by the 2026-10-24 slice A ruling, `land_accepts_either_local_or_remote_
    /// published_ref`), so a commit only this device's local dev holds still counts; a caller
    /// reads that from the ref it gets back ([`is_local_ref`]).
    ///
    /// # Errors
    ///
    /// Why `commit` is unpublished, naming each declared ref where it stands and the cure.
    pub fn published_on(&self, repo: &Path, commit: &str) -> std::result::Result<String, String> {
        let mut refs: Vec<&str> = self.config.source["publishedRef"]
            .as_array()
            .map(|refs| refs.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        // Stable: remote-tracking refs first, each group in declared order.
        refs.sort_by_key(|reference| is_local_ref(reference));
        if let Some(reference) = refs.iter().find(|reference| {
            self.git_ok(repo, &["merge-base", "--is-ancestor", commit, reference])
        }) {
            return Ok((*reference).to_owned());
        }
        if refs.is_empty() {
            return Err(format!(
                "{commit} is not contained in any publishedRef: the {} tool declares none",
                self.tool
            ));
        }
        let seen = refs
            .iter()
            .map(|reference| {
                let peeled = format!("{reference}^{{commit}}");
                match self.git(repo, &["rev-parse", "--verify", "--quiet", &peeled]) {
                    Ok(sha) => format!("{reference} at {}", sha.get(..12).unwrap_or(&sha)),
                    Err(_) => format!("{reference} absent"),
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        Err(format!(
            "{commit} is not contained in any publishedRef ({seen}); if it is on dev, the \
             remote-tracking ref is stale: brit fetch -r origin moves it (brit fetch origin dev \
             does not), else land the commit on dev"
        ))
    }
    pub(super) fn descends(&self, repo: &Path, ancestor: &str, descendant: &str) -> Result<bool> {
        if self.tool != "brit" {
            return Ok(self.git_ok(repo, &["merge-base", "--is-ancestor", ancestor, descendant]));
        }
        let dir = self.brit_git_dir(repo)?;
        let missing: Vec<_> = [ancestor, descendant]
            .into_iter()
            .filter(|sha| !self.git_ok(&dir, &["cat-file", "-e", &format!("{sha}^{{commit}}")]))
            .collect();
        if !missing.is_empty() {
            let mut args = vec!["fetch", "origin"];
            args.extend(missing);
            if !self.git_ok(&dir, &args) {
                return Err(Refusal::new(
                    "brit-fetch-failed",
                    "fetch missing brit commits with git fetch origin <sha>",
                ));
            }
        }
        Ok(self.git_ok(&dir, &["merge-base", "--is-ancestor", ancestor, descendant]))
    }
    pub(super) fn brit_git_dir(&self, repo: &Path) -> Result<PathBuf> {
        if let Some(dir) = files::env("BRIT_GIT_DIR") {
            return files::absolute(Path::new(&dir));
        }
        let common = PathBuf::from(self.git(repo, &["rev-parse", "--git-common-dir"])?);
        Ok(if common.is_absolute() {
            common
        } else {
            repo.join(common)
        }
        .join("modules/elohim/brit"))
    }
    /// Where cargo builds this tool: the directory of its declared `source.manifest`.
    pub(super) fn cargo_dir(&self) -> &str {
        self.config.source["manifest"]
            .as_str()
            .and_then(|manifest| manifest.strip_suffix("/Cargo.toml"))
            .unwrap_or("elohim/eprfs")
    }
    /// Resolve the build target while reading the environment through `env`.
    pub(super) fn build_target_with(
        &self,
        repo: &Path,
        env: &dyn Fn(&str) -> Option<String>,
    ) -> Result<PathBuf> {
        if let Some(target) = env("CARGO_TARGET_DIR") {
            return files::absolute(Path::new(&target));
        }
        let mut spec = CommandSpec::new(
            repo.join("genesis/agentic/bin/cargo-pool")
                .to_string_lossy(),
            ["key"],
        );
        spec.cwd = Some(repo.join(self.cargo_dir()));
        let output = self.run(&spec)?;
        output
            .stdout
            .lines()
            .find_map(|l| l.strip_prefix("slot_dev="))
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .ok_or_else(|| {
                Refusal::new(
                    "bootstrap-pool-unavailable",
                    "cargo-pool key did not return slot_dev",
                )
            })
    }
    pub(super) fn build_environment(
        &self,
        repo: &Path,
        target: &Path,
    ) -> BTreeMap<String, Option<String>> {
        let policy: Value =
            files::read_json(&repo.join("genesis/agentic/pool-policy.json")).unwrap_or(Value::Null);
        let mut env = BTreeMap::new();
        for project in ["*", "eprfs"] {
            if let Some(values) = policy["cargo_env_overrides"][project].as_object() {
                for (k, v) in values {
                    if let Some(v) = v.as_str() {
                        env.insert(k.clone(), Some(v.into()));
                    }
                }
            }
        }
        let c_target = self.declared_c_target(&policy, repo, &env);
        env.extend(c_target);
        env.insert("RUSTFLAGS".into(), Some(String::new()));
        env.insert(
            "CARGO_TARGET_DIR".into(),
            Some(target.to_string_lossy().into()),
        );
        env
    }
    /// The C level pool-policy.json `declared_targets` sets for this host and epr's workspace, in
    /// the variables gate-runner.mjs exports. Without them a sibling refuses the release, because
    /// no evidence says its C runs there. Only epr: `cargo_dir` answers epr's workspace for a tool
    /// that declares no manifest (brit), so any other tool could match a record not its own.
    /// The host is the one the build's own rustc names: `toolchain` is the environment that picks it.
    fn declared_c_target(
        &self,
        policy: &Value,
        repo: &Path,
        toolchain: &BTreeMap<String, Option<String>>,
    ) -> BTreeMap<String, Option<String>> {
        let mut env = BTreeMap::new();
        let targets = &policy["declared_targets"];
        if self.tool != "epr" || !targets.is_object() {
            return env;
        }
        let mut probe = CommandSpec::new("rustc", ["-vV"]);
        probe.env.clone_from(toolchain);
        probe.cwd = Some(repo.join(self.cargo_dir()));
        let Some(triple) = self.host_triple(&probe) else {
            return env;
        };
        let target = &targets[triple.as_str()];
        let covers = target["workspaces"]
            .as_array()
            .is_some_and(|workspaces| workspaces.iter().any(|dir| dir == self.cargo_dir()));
        let Some(cflags) = target["cflags"].as_str().filter(|_| covers) else {
            return env;
        };
        for (name, value) in target["env"].as_object().into_iter().flatten() {
            if let Some(value) = value.as_str() {
                env.insert(name.clone(), Some(value.into()));
            }
        }
        let suffix = triple.replace('-', "_");
        for language in ["CFLAGS", "CXXFLAGS"] {
            env.insert(format!("{language}_{suffix}"), Some(cflags.into()));
        }
        env
    }
}

pub(super) fn registry_credential(
    env: &dyn Fn(&str) -> Option<String>,
) -> BTreeMap<String, Option<String>> {
    let token = env("CARGO_REGISTRIES_ELOHIM_TOKEN")
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.trim().to_owned())
        .or_else(|| {
            env("NPM_TOKEN")
                .filter(|s| !s.trim().is_empty())
                .map(|s| format!("Bearer {}", s.trim()))
        });
    let Some(token) = token else {
        return BTreeMap::new();
    };
    BTreeMap::from([
        ("CARGO_REGISTRIES_ELOHIM_TOKEN".into(), Some(token)),
        (
            "CARGO_REGISTRY_GLOBAL_CREDENTIAL_PROVIDERS".into(),
            Some("cargo:token".into()),
        ),
        (
            "CARGO_REGISTRIES_ELOHIM_INDEX".into(),
            Some(env("CARGO_REGISTRIES_ELOHIM_INDEX").unwrap_or_else(|| {
                "sparse+https://nexus.ethosengine.com/repository/cargo-internal/".into()
            })),
        ),
    ])
}

pub(super) fn copy_executable(source: &Path, dest: &Path) -> Result<()> {
    files::atomic_bytes(dest, &fs::read(source)?, 0o555)
}

/// Whether `reference` is a branch of this repository rather than a remote-tracking ref: what
/// it holds has not been shown to be on the shared branch.
pub fn is_local_ref(reference: &str) -> bool {
    !reference.starts_with("refs/remotes/")
}
