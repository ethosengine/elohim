//! Whether `epr device supervise` starts ark in a delegated systemd user scope, and the watch
//! that proves the pid it records is ark.
//!
//! A scope gives ark a cgroup of its own that the bounding driver can delegate to its children.
//! It is taken only when it cannot shorten ark's life: a user scope belongs to the user manager,
//! which stops at logout unless the user lingers. So the scope is taken when linger is on for
//! this user, or when this supervise already runs under the user manager (its own cgroup is
//! under `user@<uid>.service`, so a plain ark would end at logout anyway). Otherwise ark starts
//! plainly, where supervise runs.
//!
//! Every input the decision reads is a field of [`Host`], so tests choose them and never read
//! this device's linger state or cgroup. None of them is read from the caller's environment: the
//! user manager's runtime directory is `/run/user/<uid>`, derived, so a restart run from a shell
//! without `XDG_RUNTIME_DIR` decides exactly as one run from a desktop terminal.

use std::{
    ffi::OsString,
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

/// `systemd-run`'s arguments for ark's scope, before `--description`.
pub(super) const SCOPE_ARGS: [&str; 5] = ["--user", "--scope", "--quiet", "-p", "Delegate=yes"];
/// How long `systemd-run` may take to answer the probe, or to exec ark.
pub(super) const SCOPE_WAIT: Duration = Duration::from_secs(5);
/// How long ark itself must stay up, counted from the moment the recorded pid is ark.
pub(super) const START_WATCH: Duration = Duration::from_millis(1500);
/// The only places `systemd-run` is taken from; never `PATH`.
pub(super) const SYSTEMD_RUN_PATHS: [&str; 3] = [
    "/usr/bin/systemd-run",
    "/bin/systemd-run",
    "/run/current-system/sw/bin/systemd-run",
];
/// Where systemd records that a user lingers (one empty file per user name).
const LINGER_DIR: &str = "/var/lib/systemd/linger";

/// What decides whether ark gets a scope.
#[derive(Clone)]
pub(super) struct Host {
    /// The user manager's runtime directory, where its private socket lives: `/run/user/<uid>`
    /// on a real host, never `XDG_RUNTIME_DIR` from the environment.
    pub(super) runtime_dir: PathBuf,
    /// The linger directory ([`LINGER_DIR`] on a real host).
    pub(super) linger_dir: PathBuf,
    /// This user's name, the file linger is recorded under.
    pub(super) user: Option<String>,
    pub(super) uid: u32,
    /// This process's cgroup v2 path (the `0::` line of `/proc/self/cgroup`).
    pub(super) own_cgroup: Option<String>,
    /// The candidates for `systemd-run`, in order ([`SYSTEMD_RUN_PATHS`] on a real host).
    pub(super) systemd_run_paths: Vec<PathBuf>,
}

impl Host {
    /// This process, as it runs.
    pub(super) fn here() -> Self {
        // SAFETY: getuid cannot fail and touches no memory.
        let uid = unsafe { libc::getuid() };
        Self {
            runtime_dir: runtime_dir_of(uid),
            linger_dir: PathBuf::from(LINGER_DIR),
            user: user_name(uid),
            uid,
            own_cgroup: fs::read_to_string("/proc/self/cgroup")
                .ok()
                .and_then(|text| {
                    text.lines()
                        .find_map(|line| line.strip_prefix("0::"))
                        .map(str::to_owned)
                }),
            systemd_run_paths: SYSTEMD_RUN_PATHS.iter().map(PathBuf::from).collect(),
        }
    }
}

/// The user manager's runtime directory for `uid`: `/run/user/<uid>`, where systemd puts it.
pub(super) fn runtime_dir_of(uid: u32) -> PathBuf {
    PathBuf::from(format!("/run/user/{uid}"))
}

/// A delegated scope ark can be started in: `<systemd_run> <args…> <ark> run …`.
#[derive(Debug, Clone)]
pub(super) struct Scope {
    pub(super) systemd_run: PathBuf,
    /// Everything between `systemd-run` and ark ([`SCOPE_ARGS`], the description, `--`).
    pub(super) args: Vec<OsString>,
    /// The runtime directory `systemd-run` is pointed at ([`Host::runtime_dir`]).
    pub(super) runtime_dir: PathBuf,
}

/// Point a `systemd-run` command at the user manager by its derived runtime directory alone:
/// `XDG_RUNTIME_DIR` is set to it and `DBUS_SESSION_BUS_ADDRESS` is removed, so neither the
/// caller's environment nor a session bus it names chooses which manager answers.
pub(super) fn reach_manager(command: &mut Command, runtime_dir: &Path) {
    command
        .env("XDG_RUNTIME_DIR", runtime_dir)
        .env_remove("DBUS_SESSION_BUS_ADDRESS");
}

/// The scope ark can be started in, or why it starts plainly (one line).
///
/// Detection is a stat of the user manager's private socket, `<runtime dir>/systemd/private`
/// (the runtime dir derived from the uid): one syscall that cannot hang, and absent where there
/// is no user manager. Then the lifetime
/// rule (module docs), then `systemd-run` from [`Host::systemd_run_paths`] alone, then one bounded
/// `systemd-run … -- <systemd-run> --version` ([`SCOPE_WAIT`], killed on expiry), so a manager
/// that refuses delegation is found here, not mistaken for ark dying at once.
pub(super) fn delegated_scope(host: &Host, description: &str) -> Result<Scope, String> {
    manager_socket(host)?;
    outlives_logout(host)?;
    let systemd_run = systemd_run(host)?;
    probe_scope(&systemd_run, &host.runtime_dir)?;
    let mut args: Vec<OsString> = SCOPE_ARGS.iter().map(OsString::from).collect();
    args.extend(["--description".into(), description.into(), "--".into()]);
    Ok(Scope {
        systemd_run,
        args,
        runtime_dir: host.runtime_dir.clone(),
    })
}

/// The only variables a restart carried by a user unit takes from the process that asked for it;
/// the rest of its environment is the user manager's. `ARK_BIN`, `ARK_ENFORCEMENT` and
/// `EPR_ARK_SCOPE` are never among them.
pub(super) const RESTART_ENV: &[&str] = &[
    "HOME",
    "BIN_STORE",
    "EPR_STORE",
    "ARK_STORE",
    "ELOHIM_DEVICE_KEY_FILE",
    "ELOHIM_RUNTIME_CONFIG_PATH",
    "ELOHIM_RUNTIME_MANIFEST_PATH",
    "ELOHIM_SESSION_ID",
    "ELOHIM_SESSION_OWNER_PID",
    "EPR_AGENT_RUNTIMES",
    "EPR_BERTH_BIN",
    "CARGO_TARGET_POOL_ROOT",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_STATE_HOME",
];

/// R: the `systemd-run --user` command that carries a restart in a transient service unit of its
/// own, outside the cgroup and the process tree of the ark it stops. The unit's environment is
/// the user manager's plus [`RESTART_ENV`] as `env` reads them; `--collect` lets the manager drop
/// the unit once it exits. Refused, in one line, where no user manager is reachable.
pub(super) fn restart_unit(
    host: &Host,
    unit: &str,
    cwd: &Path,
    program: &Path,
    args: &[OsString],
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<Command, String> {
    manager_socket(host)?;
    // AB 1: a unit in a manager that stops at logout would end the restart with it.
    outlives_logout(host).map_err(|why| {
        format!(
            "{why}; a carried restart would end there too; cure: loginctl enable-linger {}",
            host.user.as_deref().unwrap_or("$USER")
        )
    })?;
    let mut command = Command::new(systemd_run(host)?);
    // AB 4: the working directory reaches systemd-run as its own bytes.
    let mut working = OsString::from("--working-directory=");
    working.push(cwd);
    command
        .arg("--user")
        .arg(format!("--unit={unit}"))
        .args(["--collect", "--quiet"])
        // AB 2: an exec failure fails systemd-run itself, before the caller returns.
        .arg("--property=Type=exec")
        .arg("--description=epr device restart carried outside ark")
        .arg(working);
    for key in RESTART_ENV {
        if let Some(value) = env(key) {
            command.arg(format!("--setenv={key}={value}"));
        }
    }
    command.arg("--").arg(program).args(args);
    reach_manager(&mut command, &host.runtime_dir);
    Ok(command)
}

/// AB 5: how long the carry's `systemd-run` may take to say the unit started.
pub(super) const CARRY_WAIT: Duration = Duration::from_secs(10);

/// AI 2: `systemctl --user stop <unit>`, from beside the host's `systemd-run`, reaching the same
/// manager.
pub(super) fn stop_unit(host: &Host, unit: &str) -> Result<Command, String> {
    let systemctl = systemd_run(host)?.with_file_name("systemctl");
    let mut command = Command::new(systemctl);
    command.args(["--user", "stop", unit]);
    reach_manager(&mut command, &host.runtime_dir);
    Ok(command)
}

/// AB 5: run the carry's `systemd-run` bounded by `wait` (its stderr to an unnamed file): `Ok`
/// when it exits 0, else the refusal. At the deadline it is killed and the carry refused, naming
/// the unit, which may have been started. AI: the unit waits for its asker to exit and then acts
/// only if the asker's `carried` row names it, which a refused carry never writes, so a unit that
/// started anyway stops nothing; `stop` (`systemctl --user stop <unit>`, bounded by the same
/// `wait`) is run first as cleanup, and the refusal says whether it was confirmed.
pub(super) fn run_carry(
    command: Command,
    stop: Result<Command, String>,
    unit: &str,
    wait: Duration,
) -> Result<(), String> {
    match run_bounded(command, wait) {
        Bounded::Exited(result) => result,
        Bounded::Deadline => {
            let stopped = match stop.map(|stop| run_bounded(stop, wait)) {
                Ok(Bounded::Exited(Ok(()))) => "confirmed it stopped".to_owned(),
                Ok(Bounded::Exited(Err(why))) => format!("was not confirmed ({why})"),
                Ok(Bounded::Deadline) => format!(
                    "was not confirmed (it did not answer within {}s)",
                    wait.as_secs()
                ),
                Err(why) => format!("could not be run ({why})"),
            };
            Err(format!(
                "systemd-run did not answer within {}s; unit {unit} may have started; \
                 systemctl --user stop {unit} {stopped}",
                wait.as_secs()
            ))
        }
    }
}

/// How a bounded command ended.
enum Bounded {
    /// It exited: `Ok` for 0, else what it said.
    Exited(Result<(), String>),
    /// It ran past its deadline and was killed.
    Deadline,
}

/// Run `command` bounded by `wait`, its stderr to an unnamed file; killed at the deadline.
fn run_bounded(mut command: Command, wait: Duration) -> Bounded {
    let program = command.get_program().to_string_lossy().into_owned();
    let mut stderr = match tempfile::tempfile() {
        Ok(file) => file,
        Err(e) => return Bounded::Exited(Err(format!("carry stderr: {e}"))),
    };
    let piped = match stderr.try_clone() {
        Ok(file) => file,
        Err(e) => return Bounded::Exited(Err(format!("carry stderr: {e}"))),
    };
    let name = Path::new(&program)
        .file_name()
        .map_or(program.clone(), |name| name.to_string_lossy().into_owned());
    let mut child = match command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(piped)
        .spawn()
    {
        Ok(child) => child,
        Err(error) => return Bounded::Exited(Err(format!("{name} did not run: {error}"))),
    };
    let deadline = Instant::now() + wait;
    loop {
        match child.try_wait() {
            Err(e) => return Bounded::Exited(Err(e.to_string())),
            Ok(Some(status)) => {
                if status.success() {
                    return Bounded::Exited(Ok(()));
                }
                let mut said = String::new();
                if stderr.seek(SeekFrom::Start(0)).is_ok() {
                    let _ = stderr.read_to_string(&mut said);
                }
                return Bounded::Exited(Err(format!("{name} {status}: {}", one_line(&said))));
            }
            Ok(None) => {}
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Bounded::Deadline;
        }
        thread::sleep(Duration::from_millis(10));
    }
}

/// The user manager's private socket, `<runtime dir>/systemd/private`, is there: one stat that
/// cannot hang, and absent where there is no user manager.
pub(super) fn manager_socket(host: &Host) -> Result<(), String> {
    let socket = host.runtime_dir.join("systemd/private");
    let is_socket = fs::metadata(&socket).is_ok_and(|meta| {
        use std::os::unix::fs::FileTypeExt;
        meta.file_type().is_socket()
    });
    if is_socket {
        Ok(())
    } else {
        Err(format!(
            "no systemd user manager: {} is not a socket",
            socket.display()
        ))
    }
}

/// `systemd-run` from [`Host::systemd_run_paths`] alone, never `PATH`.
pub(super) fn systemd_run(host: &Host) -> Result<PathBuf, String> {
    host.systemd_run_paths
        .iter()
        .find(|path| executable(path))
        .cloned()
        .ok_or_else(|| {
            format!(
                "no systemd-run at {}",
                host.systemd_run_paths
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })
}

/// Whether a user scope lives as long as a plain ark would: linger is on for this user, or this
/// process already runs under the user manager.
pub(super) fn outlives_logout(host: &Host) -> Result<(), String> {
    let lingers = host
        .user
        .as_ref()
        .is_some_and(|user| host.linger_dir.join(user).exists());
    let manager = format!("/user@{}.service/", host.uid);
    let under_manager = host
        .own_cgroup
        .as_ref()
        .is_some_and(|cgroup| cgroup.contains(&manager));
    if lingers || under_manager {
        return Ok(());
    }
    Err(
        "the user manager stops at logout (no linger), and this supervise does not run under it, \
         so a scope would end ark at logout"
            .into(),
    )
}

/// The probe: `systemd-run --user --scope -p Delegate=yes -- <systemd-run> --version`, pointed
/// at the manager by [`reach_manager`]. The scoped command is `systemd-run` itself, a binary
/// known to be there, so the probe tests the scope and nothing else.
pub(super) fn probe_command(systemd_run: &Path, runtime_dir: &Path) -> Command {
    let mut probe = Command::new(systemd_run);
    probe
        .args(SCOPE_ARGS)
        .arg("--")
        .arg(systemd_run)
        .arg("--version");
    reach_manager(&mut probe, runtime_dir);
    probe
}

/// One [`probe_command`], bounded by [`SCOPE_WAIT`]. Its stderr goes to an unnamed file, read
/// once the probe has exited or been stopped, so a descendant that keeps the stream open cannot
/// hold the decision past the bound.
fn probe_scope(systemd_run: &Path, runtime_dir: &Path) -> Result<(), String> {
    let mut stderr = tempfile::tempfile().map_err(|e| format!("probe stderr: {e}"))?;
    let mut probe = probe_command(systemd_run, runtime_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(
            stderr
                .try_clone()
                .map_err(|e| format!("probe stderr: {e}"))?,
        )
        .spawn()
        .map_err(|e| format!("{}: {e}", systemd_run.display()))?;
    let deadline = Instant::now() + SCOPE_WAIT;
    loop {
        if let Some(status) = probe.try_wait().map_err(|e| e.to_string())? {
            if status.success() {
                return Ok(());
            }
            let mut said = String::new();
            if stderr.seek(SeekFrom::Start(0)).is_ok() {
                let _ = stderr.read_to_string(&mut said);
            }
            return Err(format!(
                "systemd-run refused a delegated scope ({status}): {}",
                one_line(&said)
            ));
        }
        if Instant::now() >= deadline {
            let _ = probe.kill();
            let _ = probe.wait();
            return Err(format!(
                "systemd-run did not answer within {}s",
                SCOPE_WAIT.as_secs()
            ));
        }
        thread::sleep(Duration::from_millis(10));
    }
}

/// Up to three non-empty lines of `said`, trimmed, joined on one line.
pub(super) fn one_line(said: &str) -> String {
    let lines: Vec<&str> = said
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(3)
        .collect();
    if lines.is_empty() {
        "it said nothing".to_owned()
    } else {
        lines.join(" | ")
    }
}

/// What `systemd-run` wrote to ark.log after `from`, the log's length when it was spawned: its
/// own words, never an earlier ark's.
fn said_since(log_path: &Path, from: u64) -> String {
    let mut said = String::new();
    if let Ok(mut log) = fs::File::open(log_path) {
        if log.seek(SeekFrom::Start(from)).is_ok() {
            let _ = log.take(4096).read_to_string(&mut said);
        }
    }
    one_line(&said)
}

/// What the start watch saw of a freshly spawned ark.
#[derive(Debug)]
pub(super) enum Watched {
    /// The recorded pid runs the verified ark, and stayed up a full [`START_WATCH`] from the
    /// moment it was ark.
    Running,
    /// Under a scope, the pid never ran ark: `systemd-run` refused the scope and exited, or was
    /// still `systemd-run` at [`SCOPE_WAIT`] and was stopped. The caller starts ark plainly.
    ScopeFailed(String),
}

/// Watch a fresh spawn of `ark`, plainly or under `systemd_run`.
///
/// "This is ark" is decided positively: `/proc/<pid>/exe` is `ark`, the verified binary this
/// start was given. Under a scope the pid is `systemd-run` until it has asked the user manager
/// for the scope and exec'd ark in the same process; [`START_WATCH`] is counted from the moment
/// the pid is ark, so ark always gets a full watch however long `systemd-run` took. A pid that
/// exits is read before it is reaped: its `/proc/<pid>/stat` name (the executed file's name,
/// kept by the zombie) says whether `systemd-run` exited before ark ran (the scope failed) or
/// ark exec'd and died within one poll (ark failed, and is not retried plainly). A scope failure
/// quotes only what was written to ark.log after `log_from` (its length at the spawn), which,
/// ark not having run, is `systemd-run`'s own stderr.
///
/// At [`SCOPE_WAIT`] a scoped pid that is still `systemd-run` is stopped and the scope fails. A
/// pid that has become anything else (neither `systemd-run` nor ark) may already be running
/// something of its own, so it is stopped ([`stop_started`]: SIGTERM, then
/// [`STOP_MARGIN`](super::STOP_MARGIN), then its process group), never waiting out ark's own
/// declared grace, and the start is refused, naming what it ran; it is never followed by a plain
/// start.
pub(super) fn watch_start(
    child: &mut Child,
    systemd_run: Option<&Path>,
    ark: &Path,
    log_path: &Path,
    log_from: u64,
) -> Result<Watched, String> {
    let pid = child.id();
    let began = Instant::now();
    let mut ark_since: Option<Instant> = None;
    loop {
        if ark_since.is_none() && runs_binary(pid, ark) {
            ark_since = Some(Instant::now());
        }
        if let Some(name) = exited_as(pid) {
            let status = child.wait().map_err(|e| e.to_string())?;
            let words = |lines| super::tail(log_path, lines);
            let ark_died = |how: &str| {
                Err(format!(
                    "REFUSED: ark {how} ({status}); its last words:\n{}",
                    words(8)
                ))
            };
            let Some(systemd_run) = systemd_run.filter(|_| ark_since.is_none()) else {
                return ark_died("exited at once");
            };
            if name == comm_of(ark) && name != comm_of(systemd_run) {
                return ark_died("exec'd under the scope and exited within one poll");
            }
            if name == comm_of(systemd_run) {
                return Ok(Watched::ScopeFailed(format!(
                    "systemd-run exited {status} before ark ran: {}",
                    said_since(log_path, log_from)
                )));
            }
            return Ok(Watched::ScopeFailed(format!(
                "the scoped pid exited {status} as {name:?}, neither systemd-run nor ark: {}",
                said_since(log_path, log_from)
            )));
        }
        match ark_since {
            Some(since) if since.elapsed() >= START_WATCH => return Ok(Watched::Running),
            Some(_) => {}
            None if systemd_run.is_none() => {
                // A plain spawn returns after exec, so a live pid that is not ark is not ark.
                stop_own_child(child);
                return Err(format!(
                    "REFUSED: pid {pid} does not run {}; nothing was recorded",
                    ark.display()
                ));
            }
            None if began.elapsed() >= SCOPE_WAIT => {
                if systemd_run.is_some_and(|systemd_run| runs_binary(pid, systemd_run)) {
                    stop_own_child(child);
                    return Ok(Watched::ScopeFailed(format!(
                        "systemd-run did not start ark within {}s and was stopped",
                        SCOPE_WAIT.as_secs()
                    )));
                }
                let runs = fs::read_link(format!("/proc/{pid}/exe")).map_or_else(
                    |_| "an executable that cannot be read".to_owned(),
                    |exe| exe.display().to_string(),
                );
                stop_started(child, super::STOP_MARGIN);
                return Err(format!(
                    "REFUSED: the scoped pid {pid} runs {runs}, neither systemd-run nor ark, \
                     after {}s; it was stopped and ark was not started plainly beside it",
                    SCOPE_WAIT.as_secs()
                ));
            }
            None => {}
        }
        // Tight while the pid may still be systemd-run, so an ark that refuses at once is seen.
        thread::sleep(Duration::from_millis(if ark_since.is_some() {
            100
        } else {
            5
        }));
    }
}

/// SIGKILL and reap a child of this process (never anyone else's).
fn stop_own_child(child: &mut Child) {
    if let Ok(raw) = libc::pid_t::try_from(child.id()) {
        // SAFETY: plain integers; `child` is our own unreaped child, so its pid cannot have been
        // recycled.
        unsafe { libc::kill(raw, libc::SIGKILL) };
    }
    let _ = child.wait();
}

/// Whether `pid` executes `binary` now (`/proc/<pid>/exe`, against the binary's real path).
pub(super) fn runs_binary(pid: u32, binary: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(exe) = fs::read_link(format!("/proc/{pid}/exe")) else {
        return false;
    };
    let want = fs::canonicalize(binary).unwrap_or_else(|_| binary.to_owned());
    // A binary replaced or removed after exec reads as `<path> (deleted)`: still that binary.
    let exe = exe.as_os_str().as_bytes();
    let want = want.as_os_str().as_bytes();
    exe == want || exe.strip_suffix(b" (deleted)") == Some(want)
}

/// Stop our own fresh spawn: SIGTERM, up to `grace` for it to exit, then SIGKILL to its whole
/// process group (the spawn leads its own, by `setsid`), then reap it. Its exit is observed with
/// `waitid(WNOWAIT)` ([`exited_as`]), never reaped before the group signal, so the leader stays
/// a zombie at worst while `killpg` names its group and that id cannot be recycled meanwhile.
/// Unlike `stop_ark`, which never escalates, this one does: the spawn is not yet an ark with
/// children of its own to stop.
fn stop_started(child: &mut Child, grace: Duration) {
    let Ok(raw) = libc::pid_t::try_from(child.id()) else {
        return;
    };
    // SAFETY: plain integers; `child` is our own unreaped child, so its pid cannot be recycled.
    unsafe { libc::kill(raw, libc::SIGTERM) };
    let deadline = Instant::now().checked_add(grace);
    while exited_as(child.id()).is_none()
        && deadline.is_some_and(|deadline| Instant::now() < deadline)
    {
        thread::sleep(Duration::from_millis(20));
    }
    // SAFETY: plain integers; the group is led by our child, still unreaped (exited_as observes
    // with WNOWAIT), so the group id cannot have been recycled.
    unsafe { libc::killpg(raw, libc::SIGKILL) };
    let _ = child.wait();
}

/// For a child of this process that has exited and is not yet reaped, the name it exited as
/// (`/proc/<pid>/stat` field 2); `None` while it runs. Never reaps.
fn exited_as(pid: u32) -> Option<String> {
    let id = libc::id_t::try_from(pid).ok()?;
    // SAFETY: an all-zero siginfo_t is valid and indicates no exit yet.
    let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
    // SAFETY: info is writable for the call and WNOWAIT leaves the child for Child::wait.
    let waited = unsafe {
        libc::waitid(
            libc::P_PID,
            id,
            &mut info,
            libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
        )
    };
    // SAFETY: si_pid is set by waitid for WEXITED; zero means nothing has exited.
    if waited != 0 || unsafe { info.si_pid() } == 0 {
        return None;
    }
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
    let open = stat.find('(')?;
    let close = stat.rfind(')')?;
    stat.get(open + 1..close).map(str::to_owned)
}

/// The name the kernel gives a process executing `path` (its file name, at most 15 bytes).
fn comm_of(path: &Path) -> String {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut end = name.len().min(15);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    name[..end].to_owned()
}

fn executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}

/// This uid's user name, from the password database.
fn user_name(uid: u32) -> Option<String> {
    let mut buf = vec![0 as libc::c_char; 4096];
    // SAFETY: an all-zero passwd is valid; getpwuid_r fills it, pointing into `buf`.
    let mut pwd: libc::passwd = unsafe { std::mem::zeroed() };
    let mut found: *mut libc::passwd = std::ptr::null_mut();
    // SAFETY: every pointer is to a live local of the stated size.
    let rc = unsafe { libc::getpwuid_r(uid, &mut pwd, buf.as_mut_ptr(), buf.len(), &mut found) };
    if rc != 0 || found.is_null() || pwd.pw_name.is_null() {
        return None;
    }
    // SAFETY: pw_name points into `buf`, NUL-terminated by getpwuid_r.
    let name = unsafe { std::ffi::CStr::from_ptr(pwd.pw_name) };
    name.to_str().ok().map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A host whose every input is a fixture: a runtime dir with a real socket where the user
    /// manager's would be, a linger dir, user `steward` uid 4242, and `systemd-run` taken only
    /// from `bin` (a copy of `/bin/true` there answers the probe).
    struct Fixture {
        _runtime: tempfile::TempDir,
        _socket: std::os::unix::net::UnixListener,
        linger: tempfile::TempDir,
        bin: tempfile::TempDir,
        host: Host,
    }

    const MANAGER: &str = "/user.slice/user-4242.slice/user@4242.service/app.slice/term.scope";
    const SESSION: &str = "/user.slice/user-4242.slice/session-3.scope";

    fn fixture(lingers: bool, under_manager: bool) -> Fixture {
        let runtime = tempfile::tempdir().unwrap();
        fs::create_dir(runtime.path().join("systemd")).unwrap();
        let socket =
            std::os::unix::net::UnixListener::bind(runtime.path().join("systemd/private")).unwrap();
        let linger = tempfile::tempdir().unwrap();
        if lingers {
            fs::write(linger.path().join("steward"), b"").unwrap();
        }
        let bin = tempfile::tempdir().unwrap();
        fs::copy("/bin/true", bin.path().join("systemd-run")).unwrap();
        crate::fork_test::settle_exec(&bin.path().join("systemd-run"), &[]);
        let host = Host {
            runtime_dir: runtime.path().to_owned(),
            linger_dir: linger.path().to_owned(),
            user: Some("steward".into()),
            uid: 4242,
            own_cgroup: Some(if under_manager { MANAGER } else { SESSION }.into()),
            systemd_run_paths: vec![bin.path().join("systemd-run")],
        };
        Fixture {
            _runtime: runtime,
            _socket: socket,
            linger,
            bin,
            host,
        }
    }

    /// R: the hand-off is one `systemd-run --user` service unit, named, collected, in the
    /// caller's directory, carrying only the named variables (never `ARK_BIN`,
    /// `ARK_ENFORCEMENT` or `EPR_ARK_SCOPE`), and reaching the manager by the uid's runtime dir.
    /// With no manager socket it is refused in one line.
    #[test]
    fn a_restart_unit_carries_only_the_named_variables() {
        let fixture = fixture(true, false);
        let env = |key: &str| match key {
            "ARK_BIN" | "ARK_ENFORCEMENT" | "EPR_ARK_SCOPE" | "LD_PRELOAD" => Some("x".into()),
            "EPR_BERTH_BIN" => Some("/b/berth".into()),
            "EPR_STORE" => Some("/e/store".into()),
            "ARK_STORE" => Some("/a/store".into()),
            "ELOHIM_SESSION_ID" => Some("s".into()),
            _ => None,
        };
        let args = ["device".into(), "supervise".into()];
        let command = restart_unit(
            &fixture.host,
            "epr-device-restart-7-9",
            Path::new("/work"),
            Path::new("/e/epr"),
            &args,
            &env,
        )
        .unwrap();
        assert_eq!(
            command.get_program(),
            fixture.bin.path().join("systemd-run")
        );
        let got: Vec<_> = command.get_args().map(|a| a.to_str().unwrap()).collect();
        assert_eq!(
            got,
            [
                "--user",
                "--unit=epr-device-restart-7-9",
                "--collect",
                "--quiet",
                "--property=Type=exec",
                "--description=epr device restart carried outside ark",
                "--working-directory=/work",
                "--setenv=EPR_STORE=/e/store",
                "--setenv=ARK_STORE=/a/store",
                "--setenv=ELOHIM_SESSION_ID=s",
                "--setenv=EPR_BERTH_BIN=/b/berth",
                "--",
                "/e/epr",
                "device",
                "supervise",
            ]
        );
        let envs: Vec<_> = command.get_envs().collect();
        assert!(envs.contains(&(
            std::ffi::OsStr::new("XDG_RUNTIME_DIR"),
            Some(fixture.host.runtime_dir.as_os_str())
        )));
        assert!(envs.contains(&(std::ffi::OsStr::new("DBUS_SESSION_BUS_ADDRESS"), None)));
        for never in ["ARK_BIN", "ARK_ENFORCEMENT", "EPR_ARK_SCOPE"] {
            assert!(!RESTART_ENV.contains(&never));
        }
        let mut unreachable = fixture.host.clone();
        unreachable.runtime_dir = PathBuf::from("/nonexistent-runtime");
        let refused = restart_unit(
            &unreachable,
            "u",
            Path::new("/"),
            Path::new("/e/epr"),
            &args,
            &env,
        )
        .unwrap_err();
        assert!(refused.starts_with("no systemd user manager"), "{refused}");
        assert!(!refused.contains('\n'));
    }

    /// AB 1: without linger, and not under the user manager, the carry is refused before the
    /// stop and the line names the cure; under the manager it is taken.
    #[test]
    fn a_restart_unit_that_would_end_at_logout_is_refused() {
        let args = ["device".into(), "supervise".into()];
        let env = |_: &str| None;
        let alone = fixture(false, false);
        let refused = restart_unit(
            &alone.host,
            "u",
            Path::new("/"),
            Path::new("/e/epr"),
            &args,
            &env,
        )
        .unwrap_err();
        assert!(
            refused.contains("cure: loginctl enable-linger steward"),
            "{refused}"
        );
        assert!(!refused.contains('\n'), "{refused}");
        let managed = fixture(false, true);
        restart_unit(
            &managed.host,
            "u",
            Path::new("/"),
            Path::new("/e/epr"),
            &args,
            &env,
        )
        .unwrap();
    }

    /// AB 4: a working directory that is not UTF-8 reaches systemd-run byte for byte.
    #[test]
    fn a_restart_units_working_directory_keeps_its_bytes() {
        use std::os::unix::ffi::OsStrExt;
        let fixture = fixture(true, false);
        let cwd = Path::new(std::ffi::OsStr::from_bytes(b"/w\xff"));
        let command = restart_unit(
            &fixture.host,
            "u",
            cwd,
            Path::new("/e/epr"),
            &[],
            &|_: &str| None,
        )
        .unwrap();
        assert!(command
            .get_args()
            .any(|arg| arg.as_bytes() == b"--working-directory=/w\xff"));
    }

    /// AB 5: a `systemd-run` that does not answer is killed at the deadline and the carry is
    /// refused naming the unit; one that exits 0 is taken; one that fails says its stderr.
    #[test]
    fn a_carry_that_does_not_answer_is_refused_at_its_deadline() {
        let dir = tempfile::tempdir().unwrap();
        let slow = dir.path().join("slow");
        fs::write(&slow, "#!/bin/sh\nexec sleep 30\n").unwrap();
        let mut perms = fs::metadata(&slow).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o755);
        fs::set_permissions(&slow, perms).unwrap();
        crate::fork_test::settle_exec(&slow, &[]);
        let begun = Instant::now();
        let refused = run_carry(
            Command::new(&slow),
            Ok(Command::new("/bin/true")),
            "u.service",
            Duration::from_millis(300),
        )
        .unwrap_err();
        assert!(begun.elapsed() < Duration::from_secs(10), "{refused}");
        assert!(
            refused.starts_with("systemd-run did not answer within 0s"),
            "{refused}"
        );
        assert!(
            refused.contains("systemctl --user stop u.service confirmed it stopped"),
            "{refused}"
        );
        // AI 2: a stop that fails or cannot run is said, never taken as confirmed.
        let unconfirmed = run_carry(
            Command::new(&slow),
            Ok(Command::new("/bin/false")),
            "u.service",
            Duration::from_millis(300),
        )
        .unwrap_err();
        assert!(
            unconfirmed.contains("systemctl --user stop u.service was not confirmed"),
            "{unconfirmed}"
        );
        let none = run_carry(
            Command::new(&slow),
            Err("no systemd-run".into()),
            "u.service",
            Duration::from_millis(300),
        )
        .unwrap_err();
        assert!(
            none.contains("systemctl --user stop u.service could not be run (no systemd-run)"),
            "{none}"
        );
        run_carry(
            Command::new("/bin/true"),
            Err(String::new()),
            "u",
            CARRY_WAIT,
        )
        .unwrap();
        let mut failing = Command::new("/bin/sh");
        failing.args(["-c", "echo nope >&2; exit 3"]);
        let said = run_carry(failing, Err(String::new()), "u", CARRY_WAIT).unwrap_err();
        assert!(said.contains("nope"), "{said}");
    }

    /// R, on this host: a carried restart runs in a unit of its own, outside this test's
    /// cgroup, with the named variables and none of ark's switches. Where no user manager is
    /// reachable it says so in one line and does not run.
    #[test]
    fn a_restart_unit_runs_outside_its_callers_cgroup() {
        let host = Host::here();
        let out = tempfile::tempdir().unwrap();
        let file = out.path().join("seen");
        let unit = format!("epr-device-restart-test-{}", std::process::id());
        let env = |key: &str| match key {
            "ARK_BIN" => Some("/should/not/arrive".into()),
            "XDG_STATE_HOME" => Some("/carried/state".into()),
            _ => None,
        };
        let script = format!(
            "env > {0}.tmp; cat /proc/self/cgroup >> {0}.tmp; mv {0}.tmp {0}",
            file.display()
        );
        let args = ["-c".into(), script.into()];
        let mut command =
            match restart_unit(&host, &unit, out.path(), Path::new("/bin/sh"), &args, &env) {
                Ok(command) => command,
                Err(why) => {
                    eprintln!("restart unit: not run, this host has no user manager ({why})");
                    return;
                }
            };
        let status = command.status().unwrap();
        if !status.success() {
            eprintln!("restart unit: not run, systemd-run refused ({status})");
            return;
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        while !file.exists() {
            assert!(
                Instant::now() < deadline,
                "the unit never wrote {}",
                file.display()
            );
            thread::sleep(Duration::from_millis(50));
        }
        let seen = fs::read_to_string(&file).unwrap();
        assert!(
            seen.lines().any(|l| l == "XDG_STATE_HOME=/carried/state"),
            "{seen}"
        );
        assert!(!seen.contains("ARK_BIN"), "{seen}");
        let cgroup = seen.lines().find_map(|l| l.strip_prefix("0::")).unwrap();
        assert!(cgroup.contains(&format!("{unit}.service")), "{cgroup}");
        let own = host.own_cgroup.clone().unwrap();
        assert!(!cgroup.starts_with(&own), "{cgroup} is under {own}");
    }

    /// Rule A, all four ways: the scope is taken when linger is on or supervise already runs
    /// under the user manager, and refused, in one line naming logout, when neither holds.
    #[test]
    fn a_scope_is_taken_only_when_it_cannot_shorten_arks_life() {
        for (lingers, under_manager, taken) in [
            (true, true, true),
            (true, false, true),
            (false, true, true),
            (false, false, false),
        ] {
            let fixture = fixture(lingers, under_manager);
            let decided = delegated_scope(&fixture.host, "ark for a test");
            assert_eq!(
                decided.is_ok(),
                taken,
                "linger {lingers} under manager {under_manager}: {decided:?}"
            );
            match decided {
                Ok(scope) => {
                    assert_eq!(scope.systemd_run, fixture.bin.path().join("systemd-run"));
                    let args: Vec<_> = scope.args.iter().map(|a| a.to_str().unwrap()).collect();
                    assert_eq!(&args[..SCOPE_ARGS.len()], SCOPE_ARGS);
                    assert_eq!(
                        &args[SCOPE_ARGS.len()..],
                        ["--description", "ark for a test", "--"]
                    );
                }
                Err(why) => {
                    assert!(!why.contains('\n'), "{why}");
                    assert!(
                        why.contains("the user manager stops at logout (no linger)"),
                        "{why}"
                    );
                }
            }
        }
        // Another uid's manager is not this user's.
        let mut other = fixture(false, true);
        other.host.uid = 4243;
        assert!(outlives_logout(&other.host).is_err());
        // Linger is read under this user's name only.
        let mut renamed = fixture(true, false);
        renamed.host.user = Some("someone-else".into());
        assert!(outlives_logout(&renamed.host).is_err());
        assert!(renamed.linger.path().join("steward").exists());
    }

    /// L: the runtime directory is derived from the uid, never read from the environment, and
    /// the probe reaches the manager by it alone: `XDG_RUNTIME_DIR` set to it, the session bus
    /// address removed.
    #[test]
    fn the_runtime_dir_is_derived_and_the_probe_reaches_the_manager_by_it_alone() {
        // SAFETY: getuid cannot fail and touches no memory.
        let uid = unsafe { libc::getuid() };
        assert_eq!(
            Host::here().runtime_dir,
            PathBuf::from(format!("/run/user/{uid}"))
        );
        assert_eq!(runtime_dir_of(4242), PathBuf::from("/run/user/4242"));
        let probe = probe_command(
            Path::new("/usr/bin/systemd-run"),
            Path::new("/run/user/4242"),
        );
        let envs: Vec<_> = probe.get_envs().collect();
        assert!(envs.contains(&(
            std::ffi::OsStr::new("XDG_RUNTIME_DIR"),
            Some(std::ffi::OsStr::new("/run/user/4242"))
        )));
        assert!(envs.contains(&(std::ffi::OsStr::new("DBUS_SESSION_BUS_ADDRESS"), None)));
        let fixture = fixture(true, true);
        let scope = delegated_scope(&fixture.host, "d").unwrap();
        assert_eq!(scope.runtime_dir, fixture.host.runtime_dir);
    }

    #[test]
    fn a_runtime_dir_without_the_managers_socket_means_no_scope() {
        let runtime = tempfile::tempdir().unwrap();
        fs::create_dir(runtime.path().join("systemd")).unwrap();
        // A plain file where the socket would be is not a manager.
        fs::write(runtime.path().join("systemd/private"), b"").unwrap();
        let mut fixture = fixture(true, true);
        fixture.host.runtime_dir = runtime.path().to_owned();
        let why = delegated_scope(&fixture.host, "d").unwrap_err();
        assert!(why.contains("is not a socket"), "{why}");
    }

    /// `systemd-run` comes from the fixed list alone: one on `PATH` (as the test process has) is
    /// never taken, and none at the listed paths is a plain start.
    #[test]
    fn systemd_run_is_taken_only_from_the_fixed_paths() {
        assert_eq!(
            SYSTEMD_RUN_PATHS,
            [
                "/usr/bin/systemd-run",
                "/bin/systemd-run",
                "/run/current-system/sw/bin/systemd-run"
            ]
        );
        let mut fixture = fixture(true, true);
        let nowhere = fixture.bin.path().join("absent/systemd-run");
        fixture.host.systemd_run_paths = vec![nowhere.clone()];
        let why = delegated_scope(&fixture.host, "d").unwrap_err();
        assert_eq!(why, format!("no systemd-run at {}", nowhere.display()));
    }

    #[test]
    fn a_manager_that_refuses_delegation_is_named_by_the_probe() {
        let mut fixture = fixture(true, true);
        let refusing = fixture.bin.path().join("refusing/systemd-run");
        fs::create_dir(refusing.parent().unwrap()).unwrap();
        crate::fork_test::write_executable(
            &refusing,
            "#!/bin/sh\necho 'Failed to start transient scope unit: Access denied' >&2; exit 1\n",
        );
        fixture.host.systemd_run_paths = vec![refusing];
        let why = delegated_scope(&fixture.host, "d").unwrap_err();
        assert!(why.contains("refused a delegated scope"), "{why}");
        assert!(why.contains("Access denied"), "{why}");
    }

    #[test]
    fn a_systemd_run_that_never_answers_the_probe_is_stopped_at_the_bound() {
        let mut fixture = fixture(true, true);
        // A `#!/bin/sh` stand-in that stops itself (SIGSTOP), so it never answers the probe and
        // never exits. (sleep would refuse `--user` as an error and exit at once.)
        let silent = fixture.bin.path().join("silent/systemd-run");
        fs::create_dir(silent.parent().unwrap()).unwrap();
        crate::fork_test::write_executable(&silent, "#!/bin/sh\nkill -STOP $$\n");
        fixture.host.systemd_run_paths = vec![silent];
        let started = Instant::now();
        let why = delegated_scope(&fixture.host, "d").unwrap_err();
        assert!(why.contains("did not answer within 5s"), "{why}");
        assert!(started.elapsed() < SCOPE_WAIT + Duration::from_secs(3));
    }

    fn stand_in(dir: &Path, body: &str) -> PathBuf {
        fs::create_dir_all(dir).unwrap();
        let path = dir.join("systemd-run");
        crate::fork_test::write_executable(&path, &format!("#!/bin/sh\n{body}\n"));
        path
    }

    /// M: the probe asks the manager for a scope around `systemd-run` itself
    /// (`-- <systemd-run> --version`), the binary ark's own start will run, not `true`.
    #[test]
    fn the_probe_runs_systemd_run_itself_under_the_scope() {
        let mut fixture = fixture(true, true);
        let dir = fixture.bin.path().join("recording");
        let args = dir.join("args");
        let recording = stand_in(&dir, &format!("printf '%s\\n' \"$@\" > {}", args.display()));
        fixture.host.systemd_run_paths = vec![recording.clone()];
        delegated_scope(&fixture.host, "d").unwrap();
        let args = fs::read_to_string(&args).unwrap();
        let args: Vec<&str> = args.lines().collect();
        assert_eq!(
            args[args.len() - 3..],
            ["--", recording.to_str().unwrap(), "--version"],
            "{args:?}"
        );
    }

    /// M: the probe's stderr is read under the bound. A refusal whose stderr a lingering child
    /// still holds open is named, with its words, without waiting for that child.
    #[test]
    fn a_refusal_whose_stderr_stays_open_is_named_within_the_bound() {
        let mut fixture = fixture(true, true);
        let refusing = stand_in(
            &fixture.bin.path().join("held"),
            "echo 'Failed to start transient scope unit: Access denied' >&2\nsleep 8 &\nexit 1",
        );
        fixture.host.systemd_run_paths = vec![refusing];
        let started = Instant::now();
        let why = delegated_scope(&fixture.host, "d").unwrap_err();
        assert!(why.contains("refused a delegated scope"), "{why}");
        assert!(why.contains("Access denied"), "{why}");
        assert!(
            started.elapsed() < SCOPE_WAIT,
            "took {:?}",
            started.elapsed()
        );
    }

    /// Spawn a copy of `/bin/sh` named `name` running `body`, and wait until it has exited
    /// (a zombie, not reaped), so the watch's first look finds it gone.
    fn exited_child(dir: &Path, name: &str, body: &str) -> (Child, PathBuf) {
        let path = dir.join(name);
        fs::copy("/bin/sh", &path).unwrap();
        crate::fork_test::settle_exec(&path, &["-c", ":"]);
        let child = Command::new(&path).args(["-c", body]).spawn().unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while !is_zombie(child.id()) {
            assert!(Instant::now() < deadline, "{} never exited", path.display());
            thread::sleep(Duration::from_millis(5));
        }
        (child, path)
    }

    /// Whether `pid` has exited and is not yet reaped (its state in `/proc/<pid>/stat` is `Z`).
    fn is_zombie(pid: u32) -> bool {
        fs::read_to_string(format!("/proc/{pid}/stat"))
            .unwrap()
            .rsplit(") ")
            .next()
            .is_some_and(|rest| rest.starts_with('Z'))
    }

    /// The exited pid's name says which failed: `systemd-run` exiting before ark ran fails the
    /// scope (and ark is started plainly by the caller); ark exec'd and dead within one poll is
    /// ark's own failure, said as such, and never retried plainly.
    #[test]
    fn an_early_exit_says_whether_systemd_run_or_ark_exited() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("ark.log");
        fs::write(&log, "Failed to start transient scope unit\n").unwrap();
        let ark = dir.path().join("ark");
        fs::copy("/bin/sh", &ark).unwrap();
        crate::fork_test::settle_exec(&ark, &["-c", ":"]);

        let (mut child, systemd_run) = exited_child(dir.path(), "systemd-run", "exit 1");
        let watched = watch_start(&mut child, Some(&systemd_run), &ark, &log, 0).unwrap();
        let Watched::ScopeFailed(why) = watched else {
            panic!("{watched:?}")
        };
        assert!(why.starts_with("systemd-run exited"), "{why}");
        assert!(why.contains("before ark ran"), "{why}");
        assert!(
            why.contains("Failed to start transient scope unit"),
            "{why}"
        );

        // The stand-in for ark exec'd in the scoped pid: here, the pid was ark when it died.
        let (mut child, _) = exited_child(dir.path(), "ark", "exit 3");
        let refused = watch_start(&mut child, Some(&systemd_run), &ark, &log, 0).unwrap_err();
        assert!(
            refused.contains("ark exec'd under the scope and exited within one poll"),
            "{refused}"
        );
    }

    /// "This is ark" is positive: a plain pid whose exe is not the ark binary it was given (a
    /// script's exe is its interpreter) is refused and stopped, never recorded.
    #[test]
    fn a_pid_that_does_not_run_the_given_ark_is_never_taken_for_it() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("ark.log");
        let ark = dir.path().join("ark");
        crate::fork_test::write_executable(&ark, "#!/bin/sh\nexec sleep 30\n");
        let mut child = Command::new(&ark).spawn().unwrap();
        let pid = child.id();
        let refused = watch_start(&mut child, None, &ark, &log, 0).unwrap_err();
        assert!(
            refused.contains(&format!("pid {pid} does not run")),
            "{refused}"
        );
        assert!(
            child.try_wait().unwrap().is_some(),
            "the pid was stopped and reaped"
        );
        assert!(!runs_binary(pid, &ark));
    }

    /// N: at the bound, a scoped pid that is neither `systemd-run` nor ark (here a shell,
    /// ignoring SIGTERM) is stopped with its group after STOP_MARGIN, and the start is refused,
    /// naming what it ran, never failed over to a plain start.
    #[test]
    fn a_scoped_pid_that_became_neither_is_stopped_with_its_group_and_refused() {
        use std::os::unix::process::CommandExt;
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("ark.log");
        let ark = dir.path().join("ark");
        fs::copy("/bin/sh", &ark).unwrap();
        crate::fork_test::settle_exec(&ark, &["-c", ":"]);
        let systemd_run = dir.path().join("systemd-run");
        fs::copy("/bin/sh", &systemd_run).unwrap();
        crate::fork_test::settle_exec(&systemd_run, &["-c", ":"]);
        let mut child = Command::new(&systemd_run)
            .args(["-c", "trap '' TERM; exec /bin/sh -c 'read -r line'"])
            .stdin(Stdio::piped())
            .process_group(0)
            .spawn()
            .unwrap();
        let began = Instant::now();
        let refused = watch_start(&mut child, Some(&systemd_run), &ark, &log, 0).unwrap_err();
        assert!(refused.contains("neither systemd-run nor ark"), "{refused}");
        let shell = fs::canonicalize("/bin/sh").unwrap();
        assert!(
            refused.contains(&format!("runs {},", shell.display())),
            "{refused}"
        );
        assert!(refused.contains("ark was not started plainly"), "{refused}");
        assert!(
            child.try_wait().unwrap().is_some(),
            "the pid was stopped and reaped"
        );
        // W3: TERM is ignored, so the stop waits STOP_MARGIN, never ark's declared grace.
        let margin = super::super::STOP_MARGIN;
        assert!(began.elapsed() >= SCOPE_WAIT + margin);
        assert!(began.elapsed() < SCOPE_WAIT + margin + Duration::from_secs(3));
    }

    /// W2: a spawn that exits on SIGTERM within the grace still has its group signalled, so a
    /// member that ignores SIGTERM does not outlive the stop.
    #[test]
    fn a_stopped_spawn_takes_its_group_with_it() {
        use std::os::unix::process::CommandExt;
        let dir = tempfile::tempdir().unwrap();
        let member = dir.path().join("member");
        let mut child = Command::new("/bin/sh")
            .args([
                "-c",
                "(trap '' TERM; exec /bin/sh -c 'echo $$ > \"$1\"; exec /bin/sleep 60' sh \"$0\") \
                 & wait",
            ])
            .arg(&member)
            .process_group(0)
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        let pid = loop {
            if let Some(pid) = fs::read_to_string(&member)
                .ok()
                .and_then(|text| text.trim().parse::<u32>().ok())
            {
                break pid;
            }
            assert!(Instant::now() < deadline, "the member never started");
            thread::sleep(Duration::from_millis(10));
        };
        assert_ne!(pid, child.id(), "the member is not the leader");
        stop_started(&mut child, Duration::from_secs(5));
        let gone = Instant::now() + Duration::from_secs(5);
        while Path::new(&format!("/proc/{pid}")).exists()
            && fs::read_to_string(format!("/proc/{pid}/stat"))
                .is_ok_and(|stat| !stat.contains(") Z "))
        {
            assert!(Instant::now() < gone, "member {pid} outlived the stop");
            thread::sleep(Duration::from_millis(10));
        }
    }

    /// N: an ark whose binary was replaced or removed after it started runs `<ark> (deleted)`;
    /// that is still the ark it was started as.
    #[test]
    fn a_deleted_ark_binary_is_still_ark() {
        let dir = tempfile::tempdir().unwrap();
        let ark = dir.path().join("ark");
        // A coreutils wrapper would run its interpreter rather than the copied executable.
        fs::copy("/bin/sh", &ark).unwrap();
        crate::fork_test::settle_exec(&ark, &["-c", ":"]);
        let mut child = Command::new(&ark)
            .args(["-c", "read -r line"])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while !runs_binary(child.id(), &ark) {
            assert!(Instant::now() < deadline, "the copy never ran");
            thread::sleep(Duration::from_millis(5));
        }
        fs::remove_file(&ark).unwrap();
        let exe = fs::read_link(format!("/proc/{}/exe", child.id())).unwrap();
        assert!(exe.to_string_lossy().ends_with(" (deleted)"), "{exe:?}");
        let still = runs_binary(child.id(), &ark);
        stop_own_child(&mut child);
        assert!(still, "a deleted ark binary is still ark");
    }

    #[test]
    fn a_name_is_the_kernels_fifteen_bytes() {
        assert_eq!(comm_of(Path::new("/usr/bin/systemd-run")), "systemd-run");
        assert_eq!(
            comm_of(Path::new("/x/a-very-long-binary-name")),
            "a-very-long-bin"
        );
    }
}
