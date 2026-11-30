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
/// The command is spawned leading its own process group. Time from the poll tick that
/// collects the command's stop (`CLD_STOPPED`) to the tick that collects its continue
/// (`CLD_CONTINUED`) is not charged against [`CommandSpec::timeout`], but only while every
/// process in that group is found stopped (or exited): `/proc/*/stat` is scanned for the
/// group at most every [`GROUP_SCAN_EVERY`], and an interval in which a member was found not
/// stopped, or the group could not be checked, is charged in full. So a helper the command
/// forks cannot compute uncharged while the command keeps itself stopped.
///
/// The runner itself may have been frozen with the command (the device's io-guard stops a
/// whole process tree, the runner included), so it cannot see when the command stopped: a
/// gap between ticks longer than [`RUNNER_GAP`] that ends with a collected stop or continue
/// is charged, when the command is then alone in its group, its own scheduler time over the
/// gap (every nanosecond on a CPU or waiting on a runqueue, `/proc/<pid>/task/*/schedstat`,
/// first two fields) plus the CPU of children it reaped during the gap (`cutime + cstime`),
/// never more than the gap. With any other process in the group, or either reading
/// unavailable, the whole gap is charged. A gap with no collected stop or continue is charged
/// in full: a stop of the runner alone, the command running on, counts against the command.
///
/// What this does not bound: a helper that leaves the group (`setsid`) escapes, as it already
/// escapes the group kill at the deadline; a helper that exits during a runner gap without
/// being reaped by the command (reparented and reaped elsewhere) has its CPU in the gap
/// uncharged; and the gap rule trusts that the runner's own freeze is not the command's doing.
#[derive(Clone, Copy, Debug)]
pub struct RunningClock {
    /// Ceiling on the run's whole wall time, stopped time included, so a command that keeps
    /// itself stopped cannot hold its caller open.
    pub wall_ceiling: Duration,
}
/// Poll ticks further apart than this mean the runner was itself not running (the loop
/// sleeps 5 ms between ticks).
pub const RUNNER_GAP: Duration = Duration::from_millis(100);
/// While the command is known stopped, its process group is scanned at most this often.
pub const GROUP_SCAN_EVERY: Duration = Duration::from_millis(50);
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
        let mut command = Command::new(&spec.program);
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
            // SAFETY: the child was placed in its own group at spawn; the negative pid targets only that group.
            unsafe {
                libc::kill(-(child.id() as i32), libc::SIGKILL);
            }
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
/// wall ceiling bounds the whole run.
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
    let pgrp = child.id();
    let mut usage = Usage::read(pgrp);
    // The latest scan of the group while the command is known stopped: when, and whether
    // every member was stopped or exited.
    let mut frozen: Option<(Instant, bool)> = None;
    let mut status = None;
    loop {
        if status.is_none() {
            status = child.try_wait()?;
        }
        let now = Instant::now();
        let (mut collected, mut ran) = (None, None);
        if status.is_none() {
            // Collect pending stop or continue events (a stop not yet collected is replaced
            // by the continued state, which stays pending for the parent until collected).
            for _ in 0..4 {
                match child_event(child.id()) {
                    Some(stopped) => collected = Some(stopped),
                    None => break,
                }
            }
            let next = Usage::read(pgrp);
            ran = usage
                .as_ref()
                .zip(next.as_ref())
                .map(|(before, after)| after.ran_since(before));
            usage = next;
            // A gap's scheduler-time charge covers the command and the children it reaped,
            // not a live helper: with any other process in the group the whole gap is charged.
            if now - last > RUNNER_GAP && collected.is_some() && group_has_others(pgrp) {
                ran = None;
            }
        }
        // A frozen group stays frozen until something outside it continues a member, so a
        // scan at or before the interval's start covers the interval.
        let group_frozen = frozen.is_some_and(|(_, all_stopped)| all_stopped);
        charge.tick(now - last, collected, ran, group_frozen);
        last = now;
        if status.is_some() {
            charge.exited();
        }
        if charge.stopped {
            if frozen.is_none_or(|(at, _)| now - at >= GROUP_SCAN_EVERY) {
                frozen = Some((now, group_all_stopped(pgrp)));
            }
        } else {
            frozen = None;
        }
        if status.is_some() && out.is_finished() && err.is_finished() {
            break;
        }
        let wall = now - start;
        let over_budget = charge.charged >= spec.timeout;
        if over_budget || wall >= clock.wall_ceiling {
            // SAFETY: the child was placed in its own group at spawn; the negative pid targets only that group.
            unsafe {
                libc::kill(-(child.id() as i32), libc::SIGKILL);
            }
            let _ = child.wait();
            let detail = if over_budget {
                format!(
                    "{} exceeded {} ms of running including pipe drain ({} ms wall, {} ms not \
                     charged while stopped)",
                    spec.program,
                    spec.timeout.as_millis(),
                    wall.as_millis(),
                    charge.uncharged.as_millis()
                )
            } else {
                format!(
                    "{} reached the {} ms wall ceiling ({} ms of running charged of {} ms, {} \
                     ms not charged while stopped)",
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
    Ok(status)
}
/// What the [`RunningClock`] has charged and left uncharged, tick by tick.
#[derive(Debug, Default)]
pub(super) struct RunningCharge {
    /// Time charged against the running budget.
    pub(super) charged: Duration,
    /// Wall time not charged, the command being stopped.
    pub(super) uncharged: Duration,
    /// The last collected event was a stop.
    pub(super) stopped: bool,
}
impl RunningCharge {
    /// Charge the interval since the previous tick. `wall` is its length, `collected` the
    /// last stop (true) or continue (false) collected at this tick, `ran` what the command
    /// ran over the interval when readable (None also when it cannot stand for the group),
    /// `group_frozen` whether the latest scan of its group found every member stopped.
    pub(super) fn tick(
        &mut self,
        wall: Duration,
        collected: Option<bool>,
        ran: Option<Duration>,
        group_frozen: bool,
    ) {
        let charged = if wall > RUNNER_GAP && collected.is_some() {
            // The runner was frozen and the command stopped or continued meanwhile: charge
            // what it ran or could have run, all of the gap if that is unreadable.
            ran.map_or(wall, |ran| ran.min(wall))
        } else if self.stopped && group_frozen {
            // Known stopped since a collected stop, and its whole group found stopped. A
            // continue leaves a pending event, so with none collected it stayed stopped; its
            // scheduler time, when readable, still charges anything it ran.
            ran.unwrap_or_default().min(wall)
        } else {
            wall
        };
        self.charged += charged;
        self.uncharged += wall - charged;
        if let Some(stopped) = collected {
            self.stopped = stopped;
        }
    }
    /// The command has exited: what is left is pipe drain, charged in full.
    pub(super) fn exited(&mut self) {
        self.stopped = false;
    }
}
/// The child's pending stop (true) or continue (false), collected; None when none is
/// pending. `WEXITED` is left out, so this never reaps: exit is still collected by
/// `try_wait`, and it is called only while the child is unreaped.
pub(super) fn child_event(pid: u32) -> Option<bool> {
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
    // and Linux clears it too); an error (ECHILD, EINTR) is no observation.
    // SAFETY: si_pid is read from the siginfo_t that waitid filled, or the zeroed value.
    if rc != 0 || unsafe { info.si_pid() } == 0 {
        return None;
    }
    match info.si_code {
        libc::CLD_STOPPED => Some(true),
        libc::CLD_CONTINUED => Some(false),
        _ => None,
    }
}
/// What a command has run, read from `/proc`: each thread's scheduler time in nanoseconds
/// (on a CPU plus waiting on a runqueue, `/proc/<pid>/task/<tid>/schedstat`; per thread,
/// because `/proc/<pid>/schedstat` holds the leader thread alone), and the CPU of the
/// children it has reaped (`cutime + cstime`, in nanoseconds).
#[derive(Debug, Default)]
pub(super) struct Usage {
    pub(super) threads: BTreeMap<u32, u64>,
    pub(super) reaped_ns: u64,
}
impl Usage {
    /// None when either reading is unavailable.
    fn read(pid: u32) -> Option<Self> {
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
        let reaped_ns = stat.reaped_ticks.saturating_mul(1_000_000_000) / ticks_per_second;
        Some(Self { threads, reaped_ns })
    }
    /// What was run between `before` and this reading; a thread born between them counts
    /// from zero.
    pub(super) fn ran_since(&self, before: &Self) -> Duration {
        let threads = self
            .threads
            .iter()
            .map(|(tid, ns)| ns.saturating_sub(before.threads.get(tid).copied().unwrap_or(0)))
            .fold(0u64, u64::saturating_add);
        Duration::from_nanos(
            threads.saturating_add(self.reaped_ns.saturating_sub(before.reaped_ns)),
        )
    }
}
/// The fields of `/proc/<pid>/stat` the running clock reads.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct ProcStat {
    /// Field 3: R, S, D, T, t, Z, X and so on.
    pub(super) state: char,
    /// Field 5: the process group.
    pub(super) pgrp: u32,
    /// Fields 16 and 17, `cutime + cstime`: clock ticks of reaped children.
    pub(super) reaped_ticks: u64,
}
/// Parse `/proc/<pid>/stat`. The command name (field 2) is in parentheses and may itself
/// hold spaces and `)`, so the fields are read after the LAST `)`.
pub(super) fn parse_stat(text: &str) -> Option<ProcStat> {
    let (_, rest) = text.rsplit_once(')')?;
    // rest[0] is field 3 (state); field n is rest[n - 3].
    let fields: Vec<&str> = rest.split_whitespace().collect();
    let state = fields.first()?.chars().next()?;
    let pgrp = fields.get(2)?.parse().ok()?;
    let cutime: u64 = fields.get(13)?.parse().ok()?;
    let cstime: u64 = fields.get(14)?.parse().ok()?;
    Some(ProcStat {
        state,
        pgrp,
        reaped_ticks: cutime.saturating_add(cstime),
    })
}
/// Every process in group `pgrp` with its state, from `/proc/*/stat`; None when `/proc`
/// cannot be listed. A process that exits between the listing and the read is skipped.
fn group_members(pgrp: u32) -> Option<Vec<(u32, char)>> {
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
            members.push((pid, stat.state));
        }
    }
    Some(members)
}
/// Whether every process in group `pgrp` is stopped (`T`, `t`) or exited (`Z`, `X`: a
/// zombie runs nothing). False when the group cannot be checked or has no member.
fn group_all_stopped(pgrp: u32) -> bool {
    group_members(pgrp).is_some_and(|members| {
        !members.is_empty()
            && members
                .iter()
                .all(|(_, state)| matches!(state, 'T' | 't' | 'Z' | 'X'))
    })
}
/// Whether any process other than the leader is in group `pgrp`; true when it cannot be
/// checked.
fn group_has_others(pgrp: u32) -> bool {
    group_members(pgrp).is_none_or(|members| members.iter().any(|(pid, _)| *pid != pgrp))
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
        // Resolve for the host that builds epr only: unfiltered, an offline resolve needs every
        // platform's crates (android_system_properties, …) that no host build downloads, so cargo
        // exits 101 and every candidate reads as a dirty build of the whole tree.
        let Some(host) = self.host_triple() else {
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
    /// The host target triple `rustc -vV` reports, or None when rustc cannot answer.
    fn host_triple(&self) -> Option<String> {
        let output = self
            .run(&CommandSpec::new("rustc", ["-vV"]))
            .ok()
            .filter(|o| o.success)?;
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
        let head = self.git(repo, &["rev-parse", "HEAD"])?;
        let paths = self.source_paths(repo);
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
        spec.cwd = Some(repo.join("elohim/eprfs"));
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
        env.insert("RUSTFLAGS".into(), Some(String::new()));
        env.insert(
            "CARGO_TARGET_DIR".into(),
            Some(target.to_string_lossy().into()),
        );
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
