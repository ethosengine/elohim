//! `epr device supervise` — ark runs this device's declared manifest.
//!
//! The device-head → ark node: the private manifest chain (B) says what runs; this verb
//! writes the berth ark needs and starts one `ark run` per data root, detached. When the
//! chain's head moves, a later `supervise` stops ark gracefully and starts it again under
//! the new CID, carrying the incarnation. That is reload by restart; there is no admin
//! socket.
//!
//! Every record here is device-local. The rendered manifest, the berth, the start record
//! and ark's own passport and witnesses under `<data_root>/ark/` are Ephemeral (C)
//! projections of the private chain: no DHT head, no route, no peer fact. Deleting the
//! data root loses only the death history; the next `supervise` rebuilds the rest.
//!
//! Declaration is not enforcement: ark bounds only a child whose manifest entry declares a
//! bound, and the device manifest declares none, so its children run at `EffectiveTier::None`.
//! Supervision here means restart and witnessed deaths. Where a systemd user manager is
//! present, ark is started in a delegated scope of its own (`systemd-run --user --scope -p
//! Delegate=yes`), so the cgroup it may enclose its children in is its own and nobody else's;
//! anywhere else it starts as a plain detached process and says why in one line.
use crate::flow::carry::grant::{verify_grant, GrantCheck, GrantCheckBasis, VerifyTarget};
use ark_core::{declaration, ArtifactRef, Berth, Passport, RuntimeManifest};
use elohim_device_runtime::{
    bin_store::{file_cid, Store},
    flock::Flock,
    manifest_store,
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// The berth resource and its daemon class (`genesis/agentic/pool-policy.json`).
const LEASE: &str = "device-ark";
/// Where the device ark keeps its data, under the main checkout.
const DATA_REL: &str = ".eprfs/status/ark/device";
/// The slot under the cargo pool that `hc-mesh.sh` prefers for `ark`.
const ARK_POOL_REL: &str = "family/dev/elohim/dev/debug/ark";

/// `ark`'s pool slot on this device, when the device layout names a cargo pool.
fn ark_pool_slot() -> Option<PathBuf> {
    elohim_device_runtime::layout::resolve()
        .ok()?
        .cargo_pool()
        .map(|pool| pool.join(ARK_POOL_REL))
}
/// Margin past the longest declared shutdown grace before a stop is called failed: ark
/// signals each child, waits its grace, then reaps and writes its passport.
const STOP_MARGIN: Duration = Duration::from_secs(10);
/// Two clocks (the kernel's boot-relative start tick and ark's epoch stamp) disagree by
/// rounding; a pid whose start is further than this from the passport's is someone else.
const START_TOLERANCE_MS: u64 = 2_000;
/// How long `--handover` waits for an interrupted `epr peer serve` to release its serve lock.
const HANDOVER_WAIT: Duration = Duration::from_secs(20);

type Outcome<T> = Result<T, String>;

mod receipt;
mod scope;

use scope::{delegated_scope, watch_start, Host, Scope, Watched};

/// Whether supervise speaks on stderr: a `bin` verb's stdout is its JSON, which a restart's lines
/// must not precede.
static SAY_ON_STDERR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Route this process's supervise lines to stderr (the `bin` verbs do).
pub(crate) fn say_on_stderr() {
    SAY_ON_STDERR.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// One supervise line, on stdout or (for a `bin` verb) stderr. AF: a line that cannot be written
/// (its reader is gone, as when a watcher that ran supervise died) is dropped, never a panic: a
/// panic between the old ark's stop and the new one's start would leave the device down.
macro_rules! say {
    ($($arg:tt)*) => {{
        use std::io::Write as _;
        let _ = if SAY_ON_STDERR.load(std::sync::atomic::Ordering::Relaxed) {
            writeln!(std::io::stderr(), $($arg)*)
        } else {
            writeln!(std::io::stdout(), $($arg)*)
        };
    }};
}

/// Where a start's operator lines go when a person runs it: stdout, or stderr for a `bin` verb
/// (as [`say!`] chooses). A start takes its writer as an argument, so a test reads every line a
/// fallback says instead of asserting nothing.
struct Said;

impl Write for Said {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if SAY_ON_STDERR.load(std::sync::atomic::Ordering::Relaxed) {
            std::io::stderr().write(buf)
        } else {
            std::io::stdout().write(buf)
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        if SAY_ON_STDERR.load(std::sync::atomic::Ordering::Relaxed) {
            std::io::stderr().flush()
        } else {
            std::io::stdout().flush()
        }
    }
}

/// One operator line to `out`. A line that cannot be written is not a reason to fail a start.
fn tell(out: &mut dyn Write, line: impl std::fmt::Display) {
    let _ = writeln!(out, "{line}");
}

/// What `supervise` recorded about the ark it started.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Started {
    pid: u32,
    /// `/proc/<pid>/stat` field 22, so a reused pid is never mistaken for this ark.
    start_ticks: u64,
    manifest_cid: String,
    ark: PathBuf,
    started_at_epoch_ms: u64,
    /// This start declined enforcement (`--no-enforcement`): ark ran with `ARK_ENFORCEMENT=off`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    declined_enforcement: bool,
    /// This start declined the scope (`--no-scope`): ark started plainly.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    declined_scope: bool,
    /// Ark runs in a delegated scope of its own. A record written before the field existed reads
    /// as not scoped.
    #[serde(default)]
    scoped: bool,
    /// What `/proc/<pid>/exe` read once the pid was proven ark at its start: later proof
    /// accepts exactly this (or it ` (deleted)`), whatever the ark path names by then. A record
    /// written before the field existed proves by the ark path as before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    exe: Option<PathBuf>,
}

impl Started {
    fn declined(&self) -> Decline {
        Decline {
            enforcement: self.declined_enforcement,
            scope: self.declined_scope,
        }
    }
}

/// What the operator declined for one start of ark. It is an argument of that one `epr device
/// supervise` invocation, never an environment variable and never carried: a restart epr makes
/// itself starts with enforcement on and the scope by detection.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Decline {
    /// `--no-enforcement`: ark is started with `ARK_ENFORCEMENT=off`.
    enforcement: bool,
    /// `--no-scope`: ark is started plainly, without a delegated scope.
    scope: bool,
}

impl Decline {
    /// The arguments that ask for this decline, for a line that says how to ask again.
    fn flags(self) -> String {
        let mut flags = Vec::new();
        if self.enforcement {
            flags.push("--no-enforcement");
        }
        if self.scope {
            flags.push("--no-scope");
        }
        flags.join(" ")
    }
}

/// The operator's switches over one ark. epr never hands them to ark from its own environment
/// (it removes both, then sets `ARK_ENFORCEMENT=off` only for `--no-enforcement`), and a
/// manifest process may not declare either.
pub(super) const SUPERVISE_SWITCHES: [&str; 2] = ["ARK_ENFORCEMENT", "EPR_ARK_SCOPE"];

/// One supervised child as the passport reports it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ChildStatus {
    name: String,
    pid: Option<u32>,
    ready: bool,
    deaths_in_window: u32,
}

/// The device ark as read from its data root; constructing it starts or stops nothing.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Status {
    data_root: PathBuf,
    running: bool,
    pid: Option<u32>,
    /// The manifest the running ark was started with.
    manifest_cid: Option<String>,
    /// The running ark runs in a delegated scope of its own (false when none runs).
    scoped: bool,
    /// The chain's head now.
    head_cid: String,
    /// Whether the head declares any process at all.
    declares_processes: bool,
    current: bool,
    incarnation: Option<u64>,
    witnesses: usize,
    processes: Vec<ChildStatus>,
    /// What a running ark was started declining (absent when none runs).
    #[serde(skip_serializing_if = "Option::is_none")]
    declined: Option<String>,
    /// The passport is present and unreadable: what the record proves is still said, and this.
    #[serde(skip_serializing_if = "Option::is_none")]
    passport_error: Option<String>,
}

struct Options {
    status: bool,
    stop: bool,
    json: bool,
    root: Option<PathBuf>,
    data_root: Option<PathBuf>,
    handover: bool,
    decline: Decline,
    /// Y: the head CID a carried restart's asker judged (hidden `--expect-head`).
    expect_head: Option<String>,
    /// AC: the trigger a carried restart's asker had (hidden `--carried`).
    carried: Option<String>,
    /// AG: the asker a carried unit waits for and is named by (hidden `--wait-pid`).
    wait_pid: Option<u32>,
    /// AG: that asker's start tick (hidden `--wait-start`).
    wait_start: Option<u64>,
}

pub(super) fn run(args: &[String]) -> Outcome<ExitCode> {
    let mut opts = Options {
        status: false,
        stop: false,
        json: false,
        root: None,
        data_root: None,
        handover: false,
        decline: Decline::default(),
        expect_head: None,
        carried: None,
        wait_pid: None,
        wait_start: None,
    };
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--status" => opts.status = true,
            "--stop" => opts.stop = true,
            "--json" => opts.json = true,
            "--handover" => opts.handover = true,
            "--no-enforcement" => opts.decline.enforcement = true,
            "--no-scope" => opts.decline.scope = true,
            // Y, AC: hidden; only a carried unit's asker passes them (see `carry_args`).
            "--expect-head" => {
                opts.expect_head = Some(iter.next().ok_or("--expect-head needs a CID")?.clone());
            }
            "--carried" => {
                let trigger = iter.next().ok_or("--carried needs the asker's trigger")?;
                if !CARRIED_TRIGGERS.contains(&trigger.as_str()) {
                    return Err(format!(
                        "--carried takes {}, not {trigger}",
                        CARRIED_TRIGGERS.join(" or ")
                    ));
                }
                opts.carried = Some(trigger.clone());
            }
            "--wait-pid" => {
                let pid = iter.next().ok_or("--wait-pid needs a pid")?;
                opts.wait_pid = Some(
                    pid.parse()
                        .map_err(|_| format!("--wait-pid expects a pid, got {pid}"))?,
                );
            }
            "--wait-start" => {
                let ticks = iter.next().ok_or("--wait-start needs a start tick")?;
                opts.wait_start = Some(
                    ticks
                        .parse()
                        .map_err(|_| format!("--wait-start expects a start tick, got {ticks}"))?,
                );
            }
            "--root" | "--data-root" => {
                let value: &String = iter.next().ok_or_else(|| format!("{arg} needs a path"))?;
                if arg == "--root" {
                    opts.root = Some(value.into());
                } else {
                    opts.data_root = Some(data_root_arg(value));
                }
            }
            "--help" | "-h" => {
                println!("{}", usage());
                return Ok(ExitCode::SUCCESS);
            }
            other => return Err(format!("unexpected argument {other}\n{}", usage())),
        }
    }
    if opts.status && opts.stop {
        return Err("--status reads and --stop acts; ask for one".into());
    }
    if opts.handover && (opts.status || opts.stop) {
        return Err(
            "--handover belongs to a supervise that starts ark, not --status or --stop".into(),
        );
    }
    let carried = [
        opts.expect_head.is_some(),
        opts.carried.is_some(),
        opts.wait_pid.is_some(),
        opts.wait_start.is_some(),
    ];
    if carried.contains(&true) && (opts.status || opts.stop) {
        return Err("--expect-head and --carried belong to a carried restart".into());
    }
    if carried.contains(&true) && carried.contains(&false) {
        return Err(
            "a carried restart takes --carried, --expect-head, --wait-pid and --wait-start \
             together"
                .into(),
        );
    }
    // AJ 7: a carried restart keeps the declines its asker's ark was started with (AC), so one
    // named beside it is refused here rather than dropped.
    if carried.contains(&true) && opts.decline != Decline::default() {
        return Err(format!(
            "{} does not belong to a carried restart, which keeps the declines its asker's ark \
             was started with",
            opts.decline.flags()
        ));
    }
    if opts.decline != Decline::default() && (opts.status || opts.stop) {
        return Err(format!(
            "{} belongs to a supervise that starts ark, not --status or --stop",
            opts.decline.flags()
        ));
    }
    let checkout = here_checkout();
    let data_root = opts
        .data_root
        .clone()
        .unwrap_or_else(|| default_data_root(&checkout));
    if let (Some(trigger), Some(_), Some(_)) =
        (opts.carried.as_deref(), opts.wait_pid, opts.wait_start)
    {
        // AK: named from its own arguments as its asker named it; the hand unit's asker is the
        // pid it waits for.
        let asker = unit_asker(|flag| arg_after(args, flag))?;
        return carried_hand(&opts, &checkout, &data_root, trigger, asker);
    }
    let head = read_device_head(opts.root.clone())?;
    if opts.status {
        let status = read_status(&data_root, &head)?;
        if opts.json {
            println!(
                "{}",
                serde_json::to_string_pretty(&status).map_err(|e| e.to_string())?
            );
        } else {
            print_status(&status);
        }
        return Ok(if status.passport_error.is_some() {
            ExitCode::FAILURE
        } else {
            ExitCode::SUCCESS
        });
    }
    let berth = lease_tool(&checkout);
    if opts.stop {
        if let Some((pid, runs)) = foreign_record(&data_root) {
            release_lease(berth.as_deref());
            return Err(refuse_foreign(&data_root, pid, &runs));
        }
        match running(&data_root)? {
            Some(started) => {
                stop_ark(&data_root, &started, &mut StopRecord::default())?;
                say!(
                    "device ark: stopped pid {} (manifest {})",
                    started.pid,
                    started.manifest_cid
                );
            }
            None => say!("device ark: not running"),
        }
        release_lease(berth.as_deref());
        return Ok(ExitCode::SUCCESS);
    }
    supervise_recorded(
        &data_root,
        opts.root.as_deref(),
        &head,
        berth.as_deref(),
        opts.handover,
        Some(opts.decline),
        "hand",
        None,
        &mut StopRecord::default(),
    )
}

/// The device's runtime manifest as the chain holds it now.
fn read_device_head(root: Option<PathBuf>) -> Outcome<RuntimeManifest> {
    super::declaration::store(root, None, None)?
        .read()
        .map_err(|e| e.to_string())
}

/// AG, AJ 4, AK 1: the user unit that carries a restart asked by pid `pid` at start tick `ticks`.
/// The one name on both sides: the asker starts the unit under it and its `carried` row names
/// it ([`carry_unit`]); the unit derives it from its arguments ([`unit_asker`]) for its own rows
/// and to find that `carried` row.
pub(crate) fn restart_unit_name(pid: u32, ticks: u64) -> String {
    format!("epr-device-restart-{pid}-{ticks}")
}

/// AK 2: the asker a carried unit is named after, read from the unit's own arguments through
/// `flag` (the value after a flag): `--asker-pid` and `--asker-start` where given (a deferral's
/// unit, which waits for another pid), else the pid it waits for (`--wait-pid`, `--wait-start`),
/// which is its asker for a hand or landing unit.
pub(crate) fn unit_asker<'a>(flag: impl Fn(&str) -> Option<&'a str>) -> Result<(u32, u64), String> {
    let (pid, start) = match (flag("--asker-pid"), flag("--asker-start")) {
        (None, None) => ("--wait-pid", "--wait-start"),
        (Some(_), Some(_)) => ("--asker-pid", "--asker-start"),
        _ => return Err("--asker-pid and --asker-start go together".into()),
    };
    let number = |name: &str| {
        flag(name)
            .ok_or_else(|| format!("a carried unit needs {name}"))?
            .parse::<u64>()
            .map_err(|_| format!("{name} expects a number"))
    };
    let asker = u32::try_from(number(pid)?).map_err(|_| format!("{pid} is out of range"))?;
    Ok((asker, number(start)?))
}

/// The value after `flag` in `args`, as a carried unit's own argument parser reads it.
fn arg_after<'a, S: AsRef<std::ffi::OsStr>>(args: &'a [S], flag: &str) -> Option<&'a str> {
    args.windows(2)
        .find(|pair| pair[0].as_ref() == flag)
        .and_then(|pair| pair[1].as_ref().to_str())
}

/// AI 1: the refusal of a carried unit no `carried` row names: its asker did not hand over (its
/// carry was refused at the deadline, or it never asked), so nothing is stopped. AN: when the
/// receipt cannot be read (`unreadable`, as [`receipt::handed_over`] says it), nothing can name
/// the unit, and the refusal says why.
fn not_handed_over(unit: &str, unreadable: Option<&str>) -> String {
    match unreadable {
        None => format!(
            "REFUSED: no carried row names {unit}.service, so its asker did not hand this \
             restart over; nothing was stopped"
        ),
        Some(why) => format!(
            "REFUSED: the restart receipt cannot be read ({why}), so no carried row hands \
             {unit}.service this restart; nothing was stopped"
        ),
    }
}

/// The carried unit waits for its asker (`pid` at start tick `ticks`) to exit, up to `wait`.
fn wait_for_asker(pid: u32, ticks: u64, wait: Duration) -> Outcome<()> {
    let begun = Instant::now();
    while is_same_process(pid, ticks) {
        if begun.elapsed() >= wait {
            return Err(format!(
                "its asker pid {pid} still ran after {} s; nothing restarted under it",
                wait.as_secs()
            ));
        }
        thread::sleep(Duration::from_millis(200));
    }
    Ok(())
}

/// AG: a carried `device supervise` unit, as its asker started it. It waits for its asker to
/// exit, takes the restart turn, and only then reads the head and checks it is the head its
/// asker judged (AG 4), so a head that moves while it waits is refused before anything stops.
/// However it ends, it writes one final row naming the unit (AG 1); its asker wrote its
/// `carried` row while it held the turn.
fn carried_hand(
    opts: &Options,
    checkout: &Path,
    data_root: &Path,
    trigger: &str,
    (asker, asker_ticks): (u32, u64),
) -> Outcome<ExitCode> {
    let unit = restart_unit_name(asker, asker_ticks);
    receipt::as_unit(&unit);
    let before = running(data_root).ok().flatten().map(|started| started.pid);
    let mut stopped = StopRecord::default();
    let mut judged: Option<RuntimeManifest> = None;
    let result = (|| {
        wait_for_asker(asker, asker_ticks, DEFERRED_WAIT)?;
        let turn = RestartTurn::take(data_root)?;
        // AI 1: the asker's `carried` row is the hand-over; without it nothing is stopped.
        let handed = receipt::handed_over(data_root, &format!("{unit}.service"));
        if handed != Ok(true) {
            let line = not_handed_over(&unit, handed.err().as_deref());
            receipt::Row::new(trigger, None, opts.expect_head.clone()).record(
                data_root,
                "refused",
                Some(line.clone()),
                0,
            );
            return Err(line);
        }
        let head = read_device_head(opts.root.clone())?;
        let now = head.cid().map_err(|e| e.to_string())?;
        let pid = running(data_root).ok().flatten().map(|started| started.pid);
        let expect = opts.expect_head.as_deref().unwrap_or_default();
        if let Some(line) = judged_head_refusal(expect, &now, pid) {
            receipt::Row::new(trigger, None, None).record(
                data_root,
                "refused",
                Some(line.clone()),
                0,
            );
            return Err(line);
        }
        let berth = lease_tool(checkout);
        let supervised = supervise_recorded(
            data_root,
            opts.root.as_deref(),
            &head,
            berth.as_deref(),
            opts.handover,
            // AC: a carried restart keeps its asker's decline, which is what the record says.
            None,
            trigger,
            Some(turn),
            &mut stopped,
        );
        judged = Some(head);
        supervised
    })();
    if !receipt::unit_wrote(data_root, &unit) {
        let now = running(data_root).ok().flatten();
        let pid = now.as_ref().map(|started| started.pid);
        let (mut outcome, mut reason) =
            carried_outcome(&result, before, pid, &stopped, &is_same_process);
        let mut seconds = 0;
        // AS: `ready` means what a landing's does: every child the head declares that ark
        // keeps running (permanent, AW) became ready under the landing's own budgets, with
        // the seconds it took; else `not-ready`, why.
        if let (true, Some(now), Some(head)) = (outcome == "ready", &now, &judged) {
            match wait_children(data_root, head, now, None) {
                Ok(took) => seconds = whole_seconds(took),
                Err((took, why)) => {
                    say!(
                        "device ark: not ready after {} s ({why}); the device is degraded; \
                         cure: epr device supervise --status",
                        whole_seconds(took)
                    );
                    (outcome, reason, seconds) = ("not-ready", Some(why), whole_seconds(took));
                }
            }
        }
        receipt::Row::new(trigger, None, opts.expect_head.clone())
            .record(data_root, outcome, reason, seconds);
    }
    result
}

/// AM: one signal a restart path sent, with the process it reached (pid and start tick).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Signalled {
    /// SIGTERM to this data root's ark ([`stop_ark`]).
    Ark { pid: u32, start_ticks: u64 },
    /// SIGINT to an `epr peer serve` this ark did not start, in a handover ([`hand_over`]).
    PeerServe { pid: u32, start_ticks: u64 },
}

/// AM: every signal a restart path sent. It travels with the call: the caller passes one down
/// and reads it after, so nothing is kept in process-wide state and nothing outlives the call.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct StopRecord(Vec<Signalled>);

impl StopRecord {
    fn sent(&mut self, signalled: Signalled) {
        self.0.push(signalled);
    }

    /// Nothing was signalled: only then may a failure be written `refused`.
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// One clause per signal, saying whether its process still runs (`runs` is given the pid
    /// and start tick, so a recycled pid reads as gone).
    fn said(&self, runs: &dyn Fn(u32, u64) -> bool) -> Vec<String> {
        let state = |pid, ticks| {
            if runs(pid, ticks) {
                "still runs"
            } else {
                "is gone"
            }
        };
        self.0
            .iter()
            .map(|signalled| match *signalled {
                Signalled::Ark { pid, start_ticks } => {
                    format!(
                        "ark pid {pid} was signalled and {}",
                        state(pid, start_ticks)
                    )
                }
                Signalled::PeerServe { pid, start_ticks } => format!(
                    "epr peer serve pid {pid} was interrupted (SIGINT) and {}",
                    state(pid, start_ticks)
                ),
            })
            .collect()
    }
}

/// AA: what a carried `device supervise` that wrote no row of its own did, from its result,
/// the ark pid before and after it, and every signal it sent (AM).
fn carried_outcome(
    supervised: &Outcome<ExitCode>,
    before: Option<u32>,
    now: Option<u32>,
    stopped: &StopRecord,
    runs: &dyn Fn(u32, u64) -> bool,
) -> (&'static str, Option<String>) {
    match (supervised, now) {
        (Ok(_), Some(pid)) if before == Some(pid) => (
            "skipped",
            Some(format!(
                "ark pid {pid} was current at the head; nothing restarted"
            )),
        ),
        (Ok(_), Some(_)) => ("ready", None),
        (Ok(_), None) => (
            "skipped",
            Some("the head declares no process; ark stopped".into()),
        ),
        (Err(error), now) => {
            // AH, AM: refused means nothing was signalled and the ark this unit found still runs
            // (or none ran); any signal sent, or a different ark running now, is failed and says
            // what was signalled and whether each still runs.
            let other = different_ark(before, now);
            if stopped.is_empty() && other.is_none() {
                return ("refused", Some(error.clone()));
            }
            (
                "failed",
                Some(signalled_reason(error, stopped, runs, other)),
            )
        }
    }
}

/// AM, AX 1: the clause a failure's reason adds when the ark running now is not the one this
/// call found (`before`): a landing started a different one in the meantime.
fn different_ark(before: Option<u32>, now: Option<u32>) -> Option<String> {
    now.filter(|now| Some(*now) != before)
        .map(|other| format!("a different ark, pid {other}, runs now"))
}

/// AL 4, AM 2: a failure's reason after anything was signalled: the error, then each signal and
/// whether its process still runs, then `more`. A clause the error already says (the stop's own
/// bound line names its pid) is not said twice.
fn signalled_reason(
    error: &str,
    stopped: &StopRecord,
    runs: &dyn Fn(u32, u64) -> bool,
    more: Option<String>,
) -> String {
    let mut said: Vec<String> = stopped
        .said(runs)
        .into_iter()
        .filter(|clause| !error.contains(clause.as_str()))
        .collect();
    said.extend(more);
    if said.is_empty() {
        error.to_owned()
    } else {
        format!("{error}; {}", said.join("; "))
    }
}

/// The triggers a carried `device supervise` may record: its asker's own.
const CARRIED_TRIGGERS: [&str; 2] = ["hand", "arrival"];

/// Y: the one line refusing a carried restart whose head moved after its asker judged it, or
/// `None` when the head is the one judged. Nothing is stopped before it is asked.
fn judged_head_refusal(expect: &str, now: &str, ark: Option<u32>) -> Option<String> {
    (expect != now).then(|| {
        let still = match ark {
            Some(pid) => format!("ark pid {pid} still runs"),
            None => "no ark runs".to_owned(),
        };
        format!(
            "REFUSED: the device head is {now}, not {expect} that this restart's asker judged; \
             nothing was stopped and {still}; run `epr device supervise` to judge it anew"
        )
    })
}

/// `--data-root`, made absolute once at parse: canonical where it exists, else joined to the
/// working directory.
fn data_root_arg(value: &str) -> PathBuf {
    let path = PathBuf::from(value);
    fs::canonicalize(&path).unwrap_or_else(|_| {
        std::env::current_dir()
            .map(|here| here.join(&path))
            .unwrap_or(path)
    })
}

pub(super) fn usage() -> &'static str {
    "usage: epr device supervise [--handover] [--no-enforcement] [--no-scope] \
     [--status [--json] | --stop] [--root <device root>] [--data-root <path>]\n  \
     (ark runs this device's declared manifest from <main checkout>/.eprfs/status/ark/device; \
     a moved head or a child running other bytes than its channel's current reloads it by \
     restart; --handover interrupts an `epr peer serve` this ark did not start so the \
     declared one can take its serve lock; --no-enforcement starts ark with enforcement declined \
     and --no-scope starts it without a delegated scope, for this start only: a restart epr makes \
     itself does not carry either)"
}

/// `decline` is the hand invocation's explicit request (`Some`), which restarts a current ark
/// started with a different decline; an automatic supervise passes `None` and never restarts an
/// ark only to drop its decline. `stopped` receives every signal it sends (AM).
#[allow(
    clippy::too_many_arguments,
    reason = "AM: the stop record is written into a value the caller passes down, never kept in \
              process-wide state; the other arguments are the supervise call's own"
)]
fn supervise(
    data_root: &Path,
    root: Option<&Path>,
    head: &RuntimeManifest,
    berth: Option<&Path>,
    handover: bool,
    decline: Option<Decline>,
    trigger: &str,
    stopped: &mut StopRecord,
) -> Outcome<ExitCode> {
    let head_cid = head.cid().map_err(|e| e.to_string())?;
    let started = running(data_root)?;
    // AE 5: what this invocation asked, before a child of ark's ask is set aside.
    let asked = decline;
    let mut decline = decline;
    if let Some(started) = &started {
        refuse_from_under_ark(
            Path::new("/proc"),
            started,
            decline.unwrap_or_default(),
            ark_bin_named(),
            root.is_some(),
        )?;
        decline = asked_decline(Path::new("/proc"), started, decline);
    }
    let berth_path = data_root.join("berth.json");
    let foreign: Vec<u32> = arks_for(&berth_path)
        .into_iter()
        .filter(|pid| started.as_ref().is_none_or(|s| s.pid != *pid))
        .collect();
    if let Some(pid) = foreign.first() {
        return Err(format!(
            "REFUSED: ark pid {pid} already runs {} and supervise did not start it — \
             stop it first; one data root, one ark",
            berth_path.display()
        ));
    }
    refuse_declared_launcher_env(head)?;
    // Before anything is judged, claimed, stopped or signalled: a serve lock held outside this
    // ark refuses here unless the person asked for the handover. A current ark is no answer to
    // it, since its declared peer child only waits in backoff behind the foreign holder.
    let holder = peer_serve_preflight(head, data_root, started.as_ref(), handover)?;
    // At the head, the manifest alone cannot say a child is current: ark resolves `bin:` at
    // each spawn, so a child started before a landing still runs the bytes it was started on.
    let mut stale_binary = false;
    let redecline = started.as_ref().is_some_and(|started| {
        started.manifest_cid == head_cid && decline.is_some_and(|d| d != started.declined())
    });
    if let Some(started) = &started {
        if started.manifest_cid == head_cid && redecline {
            say!(
                "device ark: running pid {} at current manifest {head_cid}, started with {}; \
                 restarting it as asked",
                started.pid,
                describe(started.declined())
            );
        } else if started.manifest_cid == head_cid && holder.is_some() {
            say!(
                "device ark: running pid {} at current manifest {head_cid}, but an epr peer \
                 serve it did not start holds the serve lock; handing over, then restarting",
                started.pid
            );
        } else if started.manifest_cid == head_cid {
            match child_identity(data_root, head, started)? {
                Identity::Current => {
                    say!(
                        "device ark: running pid {} at current manifest {head_cid}",
                        started.pid
                    );
                    return Ok(ExitCode::SUCCESS);
                }
                Identity::NoLiveChild => {
                    say!(
                        "device ark: running pid {} at current manifest {head_cid}; no child is \
                         live yet (starting or in restart backoff), so none is judged stale and \
                         nothing restarts",
                        started.pid
                    );
                    return Ok(ExitCode::SUCCESS);
                }
                Identity::Stale {
                    child,
                    running,
                    current,
                } => {
                    say!("device ark: {child} runs {running}, current is {current}; restarting");
                    stale_binary = true;
                }
            }
        }
    }
    // R, AE: a stop this process would not outlive is carried by a user unit of its own, or
    // refused, before anything is claimed or stopped.
    if let Some(started) = &started {
        if let Some(line) = hand_carry(
            Path::new("/proc"),
            &Host::here(),
            data_root,
            started,
            &head_cid,
            trigger,
            handover,
        )? {
            say!("{line}");
            if let Some(line) = uncarried_decline(asked, started.declined()) {
                say!("{line}");
            }
            return Ok(ExitCode::SUCCESS);
        }
    }
    if head.processes.is_empty() {
        if let Some(started) = &started {
            stop_ark(data_root, started, stopped)?;
            release_lease(berth);
            say!(
                "device ark: the head {head_cid} declares no process; stopped pid {}",
                started.pid
            );
        } else {
            say!(
                "device ark: the head {head_cid} declares no process; nothing to supervise \
                 (declare one with `epr device run <tool>`)"
            );
        }
        return Ok(ExitCode::SUCCESS);
    }
    // S: the passport is read and judged before anything is stopped; unreadable, the running
    // ark is left alone.
    load_passport(data_root)?;
    preflight(head)?;
    let (ark, ark_source) = ark_bin(data_root)?;
    let leased = claim_lease(berth, &head_cid)?;
    // The scope, probe included, is decided before anything is stopped.
    let plan = plan_start(&Host::here(), data_root, decline.unwrap_or_default());
    let result = (|| {
        // The holder goes first: a handover that times out leaves this device's own ark as
        // it was, never stopped for a daemon that would not stop.
        if let Some(holder) = &holder {
            hand_over(holder, stopped)?;
        }
        let interrupted = |error: String| match &holder {
            Some(holder) => format!(
                "{error} — the unowned epr peer serve (pid {}) was already interrupted, so \
                 nothing serves this device now; rerun `epr device supervise`",
                holder.pid
            ),
            None => error,
        };
        if let Some(started) = &started {
            if redecline {
                say!(
                    "device ark: stopping pid {} to start it with {}",
                    started.pid,
                    describe(decline.unwrap_or_default())
                );
            } else if stale_binary {
                say!(
                    "device ark: stopping pid {} (manifest {head_cid}) to start current bytes",
                    started.pid
                );
            } else {
                say!(
                    "device ark: reloading — stopping pid {} (manifest {}) for head {head_cid}",
                    started.pid,
                    started.manifest_cid
                );
            }
            stop_ark(data_root, started, stopped).map_err(interrupted)?;
        }
        start_ark(
            &mut Said,
            data_root,
            head,
            &head_cid,
            &ark,
            plan,
            started.as_ref(),
        )
        .map_err(interrupted)
    })();
    match result {
        Ok(started) => {
            say!(
                "device ark: started pid {} at manifest {head_cid} (log {}; ark {}, {ark_source})",
                started.pid,
                data_root.join("ark.log").display(),
                ark.display()
            );
            Ok(ExitCode::SUCCESS)
        }
        Err(error) => {
            if leased {
                release_lease(berth);
            }
            Err(error)
        }
    }
}

/// A manifest that already carries a launcher candidate key on a `bin:` process is refused
/// before anything is judged, stopped or started — even when an ark already runs it.
fn refuse_declared_launcher_env(head: &RuntimeManifest) -> Outcome<()> {
    let mut registry = None;
    for process in &head.processes {
        let Some(tool) = channel_tool(&process.artifact) else {
            continue;
        };
        if process.env.is_empty() {
            continue;
        }
        if registry.is_none() {
            registry = Some(manifest_store::registry(head).map_err(|e| e.to_string())?);
        }
        if let Some(registry) = &registry {
            super::declaration::refuse_launcher_env(
                &process.name,
                tool,
                process.env.keys(),
                registry,
                true,
            )?;
        }
    }
    Ok(())
}

/// Refuse before anything is stopped or started: every child must be a `bin:` channel the
/// device bin store can resolve to a verified current, because that is all this berth places.
fn preflight(head: &RuntimeManifest) -> Outcome<()> {
    // AV: the head ark would start must hold its grace bound; refused here, before anything is
    // stopped, rather than by the new ark after the old one has gone.
    head.check_shutdown_grace()
        .map_err(|e| format!("REFUSED: {e}"))?;
    let registry = manifest_store::registry(head).map_err(|e| e.to_string())?;
    for process in &head.processes {
        let tool = channel_tool(&process.artifact).ok_or_else(|| {
            format!(
                "REFUSED: process {} is not a bin: channel; the device berth places only \
                 tools from the device bin store",
                process.name
            )
        })?;
        Store::from_environment(tool, &registry)
            .and_then(|store| store.current_artifact())
            .map_err(|e| format!("{e} — epr bin bootstrap --tool {tool}"))?;
    }
    Ok(())
}

/// Whether the children a running ark holds run their channels' current bytes.
enum Identity {
    Current,
    /// The ark is up but no declared child has a live process (starting or backing off).
    NoLiveChild,
    Stale {
        child: String,
        running: String,
        current: String,
    },
}

/// Each live child of `started` (by the passport's pid, confirmed as this ark's child in
/// `/proc`) is judged by the bytes the kernel executes, `/proc/<pid>/exe`, against the
/// verified current of its declared `bin:` channel: the same byte CID the store files by.
fn child_identity(
    data_root: &Path,
    head: &RuntimeManifest,
    started: &Started,
) -> Outcome<Identity> {
    child_identity_on(data_root, head, started, None)
}

/// [`child_identity`] for the children on `tool`'s channel alone, when `tool` is given.
fn child_identity_on(
    data_root: &Path,
    head: &RuntimeManifest,
    started: &Started,
    only: Option<&str>,
) -> Outcome<Identity> {
    let Some(passport) = load_passport(data_root)? else {
        return Ok(Identity::NoLiveChild);
    };
    let registry = manifest_store::registry(head).map_err(|e| e.to_string())?;
    let mut live = false;
    for child in &passport.processes {
        let Some(pid) = child.pid else { continue };
        if proc_ppid(pid) != Some(started.pid) {
            continue;
        }
        let Some(tool) = head
            .processes
            .iter()
            .find(|spec| spec.name == child.name)
            .and_then(|spec| channel_tool(&spec.artifact))
            .filter(|tool| only.is_none_or(|only| only == *tool))
        else {
            continue;
        };
        let exe = PathBuf::from(format!("/proc/{pid}/exe"));
        // A child that died between the passport and this read is not live, not stale.
        let Ok(running_bytes) = file_cid(&exe) else {
            continue;
        };
        live = true;
        let store = Store::from_environment(tool, &registry).map_err(|e| e.to_string())?;
        let (current, path) = store.current_artifact().map_err(|e| e.to_string())?;
        if running_bytes != file_cid(&path).map_err(|e| e.to_string())? {
            let running = store.executable_cid(&exe).unwrap_or(running_bytes);
            return Ok(Identity::Stale {
                child: child.name.clone(),
                running,
                current,
            });
        }
    }
    Ok(if live {
        Identity::Current
    } else {
        Identity::NoLiveChild
    })
}

fn channel_tool(artifact: &ArtifactRef) -> Option<&str> {
    match artifact {
        ArtifactRef::Channel { channel_id } => channel_id.strip_prefix("bin:"),
        ArtifactRef::Pinned { .. } => None,
    }
}

/// The declared process whose argv after `{artifact}` begins `peer serve`, if any.
pub(crate) fn declared_peer_serve(head: &RuntimeManifest) -> Option<&ark_core::ChildSpec> {
    head.processes
        .iter()
        .find(|p| p.argv.get(1..3).is_some_and(|a| a == ["peer", "serve"]))
}

/// The `--root` an `epr peer serve` argv tail names, as `--root <path>` or `--root=<path>`.
/// `None` when it names none: serve's own default (its working directory) is never assumed,
/// so a daemon matched by working directory alone is never taken for the declared one.
fn serve_root(tail: &[String]) -> Option<&str> {
    tail.iter().enumerate().find_map(|(i, arg)| {
        if arg == "--root" {
            tail.get(i + 1).map(String::as_str)
        } else {
            arg.strip_prefix("--root=")
        }
    })
}

/// An `epr peer serve` holding the serve lock that this ark did not start, confirmed to be
/// the one process `--handover` may interrupt.
struct Holder {
    pid: u32,
    start_ticks: u64,
    lock: PathBuf,
    /// How long the interrupted daemon may take to release the lock: the declared peer
    /// process's shutdown grace plus a margin, as `stop_ark` allows its own children.
    wait: Duration,
    /// The running ark, whose own peer child may take the lock the moment it is released.
    ark: Option<u32>,
}

/// The serve-lock handover preflight. Nothing here signals: it returns the holder only when
/// `--handover` was asked and every check passed.
fn peer_serve_preflight(
    head: &RuntimeManifest,
    data_root: &Path,
    started: Option<&Started>,
    handover: bool,
) -> Outcome<Option<Holder>> {
    let Some(declared) = declared_peer_serve(head) else {
        return Ok(None);
    };
    let (lock, held) = super::arrival::serve_lock_probe()
        .map_err(|e| format!("REFUSED peer-serve-unprobed: {e}"))?;
    if !held {
        return Ok(None);
    }
    let holders = lock_holders(&lock);
    if let Some(started) = started.filter(|s| is_same_process(s.pid, s.start_ticks)) {
        if holders.iter().any(|pid| descends_from(*pid, started.pid)) {
            // This ark's own child: stopping the ark releases it.
            return Ok(None);
        }
    }
    let holder = holders
        .iter()
        .copied()
        .find(|pid| peer_serve_tail(*pid).is_some())
        .or_else(|| holders.first().copied());
    let start_ticks = holder.and_then(|pid| proc_stat(pid).map(|(_, ticks)| ticks));
    let Some(pid) = holder else {
        let detail = format!(
            "a process this user cannot see holds {}; ark would start a second daemon beside \
             it, so nothing starts and nothing is signalled — stop the daemon holding it with \
             SIGINT, then rerun `epr device supervise`",
            lock.display()
        );
        return Err(if handover {
            format!("REFUSED peer-serve-handover-refused: holds serve.lock: {detail}")
        } else {
            format!("REFUSED peer-serve-unowned: {detail}")
        });
    };
    let leased = daemon_lease_names(pid);
    let exe = holder_exe_cid(pid);
    if !handover {
        return Err(format!(
            "REFUSED peer-serve-unowned: pid {pid} (exe {exe}; daemon lease {}) holds {} and \
             this device ark did not start it; ark would start {} beside it, so nothing \
             starts and nothing is signalled — stop it with SIGINT (kill -INT {pid}), then \
             rerun `epr device supervise`, or rerun with --handover",
            if leased {
                "names it"
            } else {
                "names no such pid"
            },
            lock.display(),
            declared.name
        ));
    }
    let refused = |check: &str| {
        format!(
            "REFUSED peer-serve-handover-refused: pid {pid} (exe {exe}) holds {} but fails the \
             {check} check; it is left running — stop it yourself with SIGINT, then rerun \
             `epr device supervise`",
            lock.display()
        )
    };
    if proc_uid(pid).is_none() || proc_uid(pid) != proc_uid(std::process::id()) {
        return Err(refused("same-user"));
    }
    let start_ticks = start_ticks.ok_or_else(|| refused("still-running"))?;
    let Some((cwd, tail)) = peer_serve_tail(pid) else {
        return Err(refused("`epr peer serve` command line"));
    };
    let Some(declared_root) = serve_root(&declared.argv[3..]) else {
        return Err(refused(&format!(
            "same --root (the declared {} names no --root to compare)",
            declared.name
        )));
    };
    let Some(holder_root) = serve_root(&tail) else {
        return Err(refused("same --root (it names no --root)"));
    };
    let template = Berth {
        data_root: data_root.to_owned(),
        ..Berth::default()
    };
    let declared_root = template
        .resolve_template(&declared.name, Path::new(""), declared_root)
        .map_err(|e| e.to_string())?;
    let canonical = |base: &Path, root: &str| {
        let path = base.join(root);
        fs::canonicalize(&path).unwrap_or(path)
    };
    if canonical(&cwd, holder_root) != canonical(data_root, &declared_root) {
        return Err(refused("same --root"));
    }
    if !lock_holders(&lock).contains(&pid) {
        return Err(refused("holds-serve.lock"));
    }
    if !leased {
        return Err(refused("daemon-lease"));
    }
    // The checks above read /proc over time; the pid they judged must still be that process.
    if !is_same_process(pid, start_ticks) {
        return Err(refused("still-running"));
    }
    let grace = declared.policy.shutdown.grace_ms;
    Ok(Some(Holder {
        pid,
        start_ticks,
        lock,
        ark: started
            .filter(|s| is_same_process(s.pid, s.start_ticks))
            .map(|s| s.pid),
        wait: handover_wait(grace),
    }))
}

/// How long a handover waits for the interrupted holder to release its lock: the declared
/// shutdown grace, clamped as a stop clamps it ([`stop_wait`]), or [`HANDOVER_WAIT`] when none
/// is declared.
fn handover_wait(grace_ms: u64) -> Duration {
    if grace_ms == 0 {
        HANDOVER_WAIT
    } else {
        stop_wait(grace_ms)
    }
}

/// SIGINT to the one confirmed holder, then wait for the kernel to release its lock. Never
/// escalates: a daemon that keeps the lock past its wait is reported, still draining. The
/// SIGINT, once it reached the holder, is written into `stopped` (AM).
fn hand_over(holder: &Holder, stopped: &mut StopRecord) -> Outcome<()> {
    hand_over_by(holder, super::arrival::serve_lock_probe, stopped)
}

/// The serve-lock probe [`hand_over`] reads: the lock's path, and whether it is held.
type LockProbe = fn() -> Result<(PathBuf, bool), String>;

/// [`hand_over`] with the lock probe given, so a test never reads this device's own lock.
fn hand_over_by(holder: &Holder, probe: LockProbe, stopped: &mut StopRecord) -> Outcome<()> {
    if is_same_process(holder.pid, holder.start_ticks) {
        let pid = libc::pid_t::try_from(holder.pid).map_err(|e| e.to_string())?;
        say!(
            "device ark: handing over — SIGINT to epr peer serve pid {}",
            holder.pid
        );
        // SAFETY: `kill` takes plain integers; the pid was confirmed against its start tick
        // just above, so the signal cannot reach a recycled pid.
        if unsafe { libc::kill(pid, libc::SIGINT) } != 0 {
            let error = std::io::Error::last_os_error();
            if error.raw_os_error() != Some(libc::ESRCH) {
                return Err(format!("signalling pid {}: {error}", holder.pid));
            }
        } else {
            stopped.sent(Signalled::PeerServe {
                pid: holder.pid,
                start_ticks: holder.start_ticks,
            });
        }
    }
    // A deadline no clock can hold must never panic the supervisor (as in `stop_ark`).
    let deadline = Instant::now().checked_add(holder.wait);
    loop {
        match probe() {
            Ok((_, false)) => return Ok(()),
            // Released, and already taken by the declared peer this ark was holding back.
            Ok((_, true))
                if !is_same_process(holder.pid, holder.start_ticks)
                    && holder.ark.is_some_and(|ark| {
                        let holders = lock_holders(&holder.lock);
                        !holders.is_empty() && holders.iter().all(|pid| descends_from(*pid, ark))
                    }) =>
            {
                return Ok(())
            }
            Ok((_, true)) => {}
            Err(error) => return Err(format!("REFUSED peer-serve-unprobed: {error}")),
        }
        if deadline.is_none_or(|deadline| Instant::now() >= deadline) {
            return Err(format!(
                "REFUSED peer-serve-handover-timeout: {} is still held {}s after SIGINT to pid \
                 {}; it was interrupted and is probably still draining, and ark is not started \
                 beside it — wait for pid {} to exit (never kill it), then rerun \
                 `epr device supervise`",
                holder.lock.display(),
                holder.wait.as_secs(),
                holder.pid,
                holder.pid
            ));
        }
        thread::sleep(Duration::from_millis(100));
    }
}

/// Every process of this user whose open file description holds a flock on `lock`, read from
/// `/proc/<pid>/fdinfo` (the kernel lists a lock there only for the description that holds it).
fn lock_holders(lock: &Path) -> Vec<u32> {
    let lock = fs::canonicalize(lock).unwrap_or_else(|_| lock.to_owned());
    let me = std::process::id();
    let Ok(entries) = fs::read_dir("/proc") else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().to_str()?.parse::<u32>().ok())
        .filter(|pid| *pid != me)
        .filter(|pid| {
            let Ok(fds) = fs::read_dir(format!("/proc/{pid}/fd")) else {
                return false;
            };
            fds.filter_map(Result::ok).any(|fd| {
                fs::read_link(fd.path()).is_ok_and(|target| target == lock)
                    && fs::read_to_string(format!(
                        "/proc/{pid}/fdinfo/{}",
                        fd.file_name().to_string_lossy()
                    ))
                    .is_ok_and(|info| {
                        info.lines()
                            .any(|l| l.starts_with("lock:") && l.contains("FLOCK"))
                    })
            })
        })
        .collect()
}

/// `(cwd, argv after "serve")` when `/proc/<pid>/cmdline` is `epr peer serve …`.
fn peer_serve_tail(pid: u32) -> Option<(PathBuf, Vec<String>)> {
    let cmdline = fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    let args: Vec<String> = cmdline
        .split(|b| *b == 0)
        .filter(|a| !a.is_empty())
        .map(|a| String::from_utf8_lossy(a).into_owned())
        .collect();
    let named = Path::new(args.first()?)
        .file_name()
        .is_some_and(|name| name == "epr" || name == "bin-launch");
    let stored = || {
        let exe = fs::canonicalize(format!("/proc/{pid}/exe")).ok()?;
        let store = crate::bin::daemon_store().ok()?;
        let root = fs::canonicalize(store.root()).ok()?;
        exe.starts_with(root).then_some(())
    };
    (named || stored().is_some()).then_some(())?;
    (args.get(1..3)? == ["peer", "serve"]).then_some(())?;
    let cwd = fs::read_link(format!("/proc/{pid}/cwd")).ok()?;
    Some((cwd, args[3..].to_vec()))
}

/// Whether a live daemon lease in the device `epr` store names `pid` as its owner.
fn daemon_lease_names(pid: u32) -> bool {
    crate::bin::daemon_store()
        .and_then(|store| store.live_daemons(&crate::bin::daemon_proc_root()))
        .is_ok_and(|leases| leases.iter().any(|lease| lease.owner_pid == Some(pid)))
}

/// The release (or raw byte) CID of the bytes `pid` executes, when they can be read.
fn holder_exe_cid(pid: u32) -> String {
    let exe = PathBuf::from(format!("/proc/{pid}/exe"));
    crate::bin::daemon_store()
        .ok()
        .and_then(|store| store.executable_cid(&exe).ok())
        .or_else(|| file_cid(&exe).ok())
        .unwrap_or_else(|| "unreadable".into())
}

/// The real uid `/proc/<pid>/status` reports.
fn proc_uid(pid: u32) -> Option<u32> {
    fs::read_to_string(format!("/proc/{pid}/status"))
        .ok()?
        .lines()
        .find_map(|line| {
            line.strip_prefix("Uid:")?
                .split_whitespace()
                .next()?
                .parse()
                .ok()
        })
}

/// After arrival moved a tool's current, or found a supervised child behind it: when this
/// device's ark runs, the head declares a process and `device_restart.on_landing` is not `off`,
/// supervise once (see [`supervise_recorded`]) so a child still on the old bytes restarts onto
/// the new ones. An ark nobody started stays unstarted; arrival never begins supervision on its
/// own. Its authority is the hand command's (row 35, F6): an unresolvable session still
/// supervises unleased.
pub(crate) fn after_landing(checkout: &Path) -> Outcome<()> {
    let data_root = default_data_root(checkout);
    let head = super::declaration::store(None, None, None)?
        .read()
        .map_err(|e| e.to_string())?;
    if head.processes.is_empty() {
        return Ok(());
    }
    let Some(before) = running(&data_root)? else {
        say!("device ark: not running; the landed binary waits for `epr device supervise`");
        return Ok(());
    };
    if !receipt::restart_on_landing(&main_checkout(checkout)) {
        let reason = format!(
            "device_restart.on_landing is off in {} at HEAD; the landed binary waits for `epr \
             device supervise`",
            main_checkout(checkout).join(receipt::POLICY).display()
        );
        say!("device ark: not restarting: {reason}");
        if let Ok(Identity::Stale {
            running, current, ..
        }) = child_identity(&data_root, &head, &before)
        {
            receipt::Row::new("arrival", Some(running), Some(current)).record(
                &data_root,
                "skipped",
                Some(reason),
                0,
            );
        }
        return Ok(());
    }
    supervise_recorded(
        &data_root,
        None,
        &head,
        lease_tool(checkout).as_deref(),
        false,
        None,
        "arrival",
        None,
        &mut StopRecord::default(),
    )
    .map(|_| ())
}

/// Supervise once, serialised with every other restart of this ark by `restart.lock`, and when
/// that restarted a child that ran other bytes than its channel's current, wait for that
/// channel's children and write the restart's row under `trigger` (`hand` or `arrival`), so the
/// receipt holds every restart whoever caused it: what the child runs now is read from the
/// child. A failure after the old ark stopped says the device is degraded with the cure and is
/// written as `failed`. Returns what supervise returned.
#[allow(
    clippy::too_many_arguments,
    reason = "AG 4: a carried unit hands in the turn it took before reading the head; the other \
              arguments are the supervise call's own"
)]
fn supervise_recorded(
    data_root: &Path,
    root: Option<&Path>,
    head: &RuntimeManifest,
    berth: Option<&Path>,
    handover: bool,
    decline: Option<Decline>,
    trigger: &str,
    held: Option<RestartTurn>,
    stopped: &mut StopRecord,
) -> Outcome<ExitCode> {
    let before = running(data_root)?;
    let stale = before
        .as_ref()
        .and_then(|before| match child_identity(data_root, head, before) {
            Ok(Identity::Stale {
                child,
                running,
                current,
            }) => Some(StaleChild {
                child,
                running,
                current,
            }),
            _ => None,
        });
    // A data root with no ark yet may not exist; there is then nothing to serialise against.
    // AG 4: a carried unit took its turn before it read the head, and holds it here.
    let carried = held.is_some();
    let turn = match (held, &before) {
        (Some(held), _) => Some(held),
        (None, Some(_)) => Some(RestartTurn::take(data_root)?),
        (None, None) => None,
    };
    let supervised = supervise(
        data_root, root, head, berth, handover, decline, trigger, stopped,
    );
    drop(turn);
    // AR: a call that errs after it signalled anything writes `failed` on every recorded trigger
    // (a carried unit's, an arrival, a restart of a stale child), whatever `after` reads: the
    // reason names what was signalled, whether it still runs, and the cure. A plain in-line hand
    // supervise with no stale child writes no row.
    if let Err(error) = &supervised {
        let recorded = carried || trigger == "arrival" || stale.is_some();
        if before.is_some() && recorded && !stopped.is_empty() {
            // AX 1: a landing may have started a different ark meanwhile; say so, as a
            // carried unit's outcome does.
            let now = running(data_root).ok().flatten().map(|now| now.pid);
            let other = different_ark(before.as_ref().map(|before| before.pid), now);
            let reason = signalled_reason(error, stopped, &is_same_process, other);
            // The ark that ran was signalled, so the device is degraded either way (gone, or
            // still running past the bound); the line says so with its cure, as it did before.
            say!("device ark: {reason}; the device is degraded; cure: epr device supervise");
            receipt::Row::new(
                trigger,
                stale.as_ref().map(|stale| stale.running.clone()),
                stale.as_ref().map(|stale| stale.current.clone()),
            )
            .record(data_root, "failed", Some(reason), 0);
            return supervised;
        }
    }
    let (Some(before), Some(stale)) = (before, stale) else {
        return supervised;
    };
    let after = running(data_root).ok().flatten();
    let row = |to: Option<String>| {
        receipt::Row::new(
            trigger,
            Some(stale.running.clone()),
            Some(to.unwrap_or_else(|| stale.current.clone())),
        )
    };
    match &supervised {
        Ok(_) => {
            let Some(after) = after.filter(|after| after.pid != before.pid) else {
                return supervised;
            };
            let tool = head
                .processes
                .iter()
                .find(|p| p.name == stale.child)
                .and_then(|p| channel_tool(&p.artifact))
                .unwrap_or_default()
                .to_owned();
            let waited = wait_landed(data_root, head, &after, &tool);
            let observed = child_release(data_root, head, &after, &tool);
            let on = observed.clone().unwrap_or_else(|| stale.current.clone());
            match waited {
                Ok(took) => {
                    say!(
                        "device ark: {} ready on {on} in {} s",
                        stale.child,
                        whole_seconds(took)
                    );
                    row(observed).record(data_root, "ready", None, whole_seconds(took));
                }
                Err((took, why)) => {
                    say!(
                        "device ark: {on} not ready after {} s ({why}); the device is degraded; \
                         cure: epr device supervise --status",
                        whole_seconds(took)
                    );
                    row(observed).record(data_root, "not-ready", Some(why), whole_seconds(took));
                }
            }
        }
        Err(error) => {
            // The ark that ran is gone: the failure came after the stop, and the device is down.
            if after.is_none() {
                say!("device ark: {error}; the device is degraded; cure: epr device supervise");
                row(None).record(data_root, "failed", Some(error.clone()), 0);
            }
        }
    }
    supervised
}

/// How long a landing waits its turn behind another restart of the same ark.
const RESTART_TURN: Duration = Duration::from_secs(120);
/// No child's readiness budget, counted from its own spawn, is shorter than this.
const READY_FLOOR: Duration = Duration::from_secs(10);
/// While the replacement ark lives and has not yet spawned a child of the landed tool, the wait
/// is for that first spawn, this long from the ark's start. A wrong "not ready" costs more than
/// a slow one: it tells the person the device is degraded when it is only busy (CI #197 read
/// four healthy restarts as not ready on a 12 s floor; the device's real restarts on
/// 2026-11-20 served 23-43 s after the command).
const FIRST_SPAWN_WAIT: Duration = Duration::from_secs(60);
/// Ark publishes a passed rung a little after its own deadline clock reads it.
const READY_SLACK: Duration = Duration::from_secs(2);

/// What a restart after a landing did, as the landing's own record carries it (row 35, F1).
pub(crate) struct Report {
    /// `ready`, `not-ready`, `failed`, `skipped`, `refused` (before anything stopped) or
    /// `carried` (by a user unit, whose own row follows); `deferred` in a landing's own record when a
    /// worker restarts after the caller exits ([`defer_after_landed`]), whose receipt says the rest.
    pub(crate) outcome: &'static str,
    /// What the child ran before.
    pub(crate) from: Option<String>,
    /// What the child runs now, read from the child itself; else what it was restarted onto.
    pub(crate) to: Option<String>,
    pub(crate) seconds: u64,
    pub(crate) reason: Option<String>,
    /// The command that restores the device, when it is degraded.
    pub(crate) cure: Option<String>,
}

impl Report {
    pub(crate) fn json(&self) -> serde_json::Value {
        serde_json::json!({
            "outcome": self.outcome,
            "from": self.from,
            "to": self.to,
            "seconds": self.seconds,
            "reason": self.reason,
            "cure": self.cure,
        })
    }
}

/// How the restart after a landing ended.
pub(crate) enum AfterLanding {
    /// Nothing was owed: no ark, no child on the landed channel behind current, no main checkout.
    /// AO 4: why, where there is a data root to say it to (`None` when there is none).
    Untouched(Option<String>),
    /// A restart was owed; this is what happened (written to the receipt too).
    Reported(Report),
}

/// After `epr bin follow` or a forward `epr bin land` moved `tool`'s current: the hand command
/// `epr device supervise`, run for the person, with the failure behaviour it has. The landing's
/// own exit status is never this function's: its outcome goes into the record, the receipt and
/// status, and a degraded device says so in one line with the cure.
///
/// The device root comes from the main checkout of `checkout` (git's common directory), as the
/// hand command finds it. It acts only when a child on `tool`'s channel runs other bytes than
/// its current, and then restarts the WHOLE ark, as the hand command does: ark cannot restart
/// one child (a per-child restart goes with ark's admin socket). The verdict is judged on the
/// landed tool's children alone, on ark's clock; the other children's state is reported.
/// Nothing is reverted or held.
///
/// The restart is by itself only when this act holds the device-ark lease (it claims it; berth
/// renews a lease the session already holds) or no live holder exists. With no berth, no
/// session berth can resolve, or another live holder, nothing restarts, the reason is said, and
/// a known holder is sent a berth note naming the one command to run. Under `restart.lock` the
/// lease, the declaration and the switch are judged again, and the decision is made from the
/// child: a child another act already restarted is waited for, never assumed.
pub(crate) fn after_landed(
    checkout: &Path,
    trigger: &str,
    tool: &str,
    landed: Option<&str>,
    expect: Option<&str>,
    caller: Caller,
) -> AfterLanding {
    let Some(device) = device_checkout(checkout) else {
        // AG 1: no data root to write a row to (the stated exception).
        say!(
            "device ark: {} has no main checkout git can name; no automatic restart — run `epr \
             device supervise`",
            checkout.display()
        );
        return AfterLanding::Untouched(None);
    };
    let data_root = device.join(DATA_REL);
    // AG 1: a carried landing unit (one given a judged head) writes a row however it ends;
    // nothing to restart is `skipped` with the reason.
    let untouched = |reason: String| {
        if expect.is_some() {
            receipt::Row::new(trigger, None, landed.map(str::to_owned)).record(
                &data_root,
                "skipped",
                Some(reason.clone()),
                0,
            );
        }
        AfterLanding::Untouched(Some(reason))
    };
    let read_head = || {
        super::declaration::store(None, None, None)
            .and_then(|store| store.read().map_err(|e| e.to_string()))
    };
    let declares = |head: &RuntimeManifest| {
        head.processes
            .iter()
            .any(|p| channel_tool(&p.artifact) == Some(tool))
    };
    let head = match read_head() {
        Ok(head) => head,
        Err(error) => {
            say!("device ark: device manifest unreadable ({error}); no automatic restart");
            return untouched(format!("device manifest unreadable ({error})"));
        }
    };
    if !declares(&head) {
        return untouched(format!(
            "the head declares no process on {tool}'s channel; nothing to restart"
        ));
    }
    let started = match running(&data_root) {
        Ok(Some(started)) => started,
        Ok(None) => {
            match custom_root_ark(&data_root) {
                Some(other) => say!(
                    "device ark: none runs {}; an ark runs a custom data root ({}), which a \
                     landing never restarts — run `epr device supervise --data-root {}`",
                    data_root.display(),
                    other.display(),
                    other.display()
                ),
                None => say!(
                    "device ark: not running; the landed binary waits for `epr device supervise`"
                ),
            }
            return untouched(format!(
                "no ark runs {}; nothing to restart",
                data_root.display()
            ));
        }
        Err(error) => {
            say!("device ark: {error}; no automatic restart");
            return untouched(error);
        }
    };
    let report = |outcome: &'static str,
                  stale: Option<&StaleChild>,
                  to: Option<String>,
                  seconds: u64,
                  reason: Option<String>,
                  cure: Option<&str>| {
        let report = Report {
            outcome,
            from: stale.map(|s| s.running.clone()),
            to: to.or_else(|| stale.map(|s| s.current.clone())),
            seconds,
            reason,
            cure: cure.map(str::to_owned),
        };
        receipt::Row::new(trigger, report.from.clone(), report.to.clone()).record(
            &data_root,
            outcome,
            report.reason.clone(),
            seconds,
        );
        AfterLanding::Reported(report)
    };
    let skip = |stale: Option<&StaleChild>, reason: String| {
        say!("device ark: not restarting: {reason}");
        report("skipped", stale, None, 0, Some(reason), None)
    };
    let head_cid = match head.cid() {
        Ok(cid) => cid,
        Err(error) => return skip(None, error.to_string()),
    };
    // Y: a carried restart acts only on the head its asker judged.
    if let Some(line) = expect.and_then(|e| judged_head_refusal(e, &head_cid, Some(started.pid))) {
        say!("device ark: {line}");
        return report(
            "refused",
            None,
            None,
            0,
            Some(line),
            Some("epr device supervise"),
        );
    }
    if started.manifest_cid != head_cid {
        return skip(
            None,
            format!(
                "ark runs manifest {} but the head is {head_cid}; a reload is the hand command's \
                 — run `epr device supervise`",
                started.manifest_cid
            ),
        );
    }
    let stale = match child_identity_on(&data_root, &head, &started, Some(tool)) {
        Ok(Identity::Stale {
            child,
            running,
            current,
        }) => StaleChild {
            child,
            running,
            current,
        },
        // Nothing on the landed channel runs older bytes: nothing to restart, nothing owed.
        Ok(Identity::Current | Identity::NoLiveChild) => {
            return untouched(format!(
                "nothing on {tool}'s channel runs other bytes than current; nothing to restart"
            ))
        }
        Err(error) => return skip(None, error),
    };
    let stale = Some(&stale);
    let off = |device: &Path| {
        (!receipt::restart_on_landing(device)).then(|| {
            format!(
                "device_restart.on_landing is off in {} at HEAD; the landed binary waits for \
                 `epr device supervise`",
                device.join(receipt::POLICY).display()
            )
        })
    };
    if let Some(reason) = off(&device) {
        return skip(stale, reason);
    }
    // The hand command's own refusals, before anything is claimed or stopped.
    let refused = load_passport(&data_root)
        .and_then(|_| refuse_declared_launcher_env(&head))
        .and_then(|()| peer_serve_preflight(&head, &data_root, Some(&started), false).map(|_| ()))
        .and_then(|()| {
            let berth = data_root.join("berth.json");
            match arks_for(&berth).into_iter().find(|pid| *pid != started.pid) {
                Some(pid) => Err(format!(
                    "REFUSED: ark pid {pid} already runs {} and supervise did not start it",
                    berth.display()
                )),
                None => Ok(()),
            }
        })
        .and_then(|()| preflight(&head))
        .and_then(|()| {
            landing_ark(
                Path::new("/proc"),
                &data_root,
                &started,
                std::env::var_os("ARK_BIN"),
            )
        });
    let ark = match refused {
        Ok((ark, ignored)) => {
            if let Some(line) = ignored {
                say!("{line}");
            }
            ark
        }
        Err(error) => return skip(stale, error),
    };
    // R, AE: a restart this process would not outlive is carried by a user unit of its own,
    // which waits for this process to exit and then runs this same restart; or it is refused
    // before anything is claimed or stopped. The deferred worker restarts in place.
    let own_ticks = proc_stat(std::process::id()).map(|(_, ticks)| ticks);
    let carried = landing_unit_args(checkout, trigger, tool, landed, &head_cid, own_ticks);
    match carry_from_under_ark(
        Path::new("/proc"),
        &Host::here(),
        &started,
        caller,
        own_ticks,
        &carried,
    ) {
        Ok(None) => {}
        Ok(Some(Carried { line, unit })) => {
            say!("{line}");
            return report("carried", stale, None, 0, Some(unit), None);
        }
        // AA: refused before anything stopped; the ark that ran still runs.
        Err(line) => {
            say!("device ark: {line}");
            return report(
                "refused",
                stale,
                None,
                0,
                Some(line),
                Some("epr device supervise"),
            );
        }
    }
    let berth = lease_tool(&device);
    let authorised =
        |stale: Option<&StaleChild>| match claim_for_landing(berth.as_deref(), &head_cid) {
            Lease::Held => None,
            Lease::Refused { why, holder } => {
                if let (Some(berth), Some(holder)) = (berth.as_deref(), holder.as_deref()) {
                    tell_holder(berth, holder, trigger, stale);
                }
                Some(format!(
                    "{why}; nothing restarted — run `epr device supervise` from the session that \
                 holds device-ark"
                ))
            }
        };
    if let Some(reason) = authorised(stale) {
        return skip(stale, reason);
    }
    // One restart of this ark at a time.
    let turn = match RestartTurn::take(&data_root) {
        Ok(turn) => turn,
        Err(error) => return skip(stale, error),
    };
    // F4: what authorised the stop is judged again at the stop boundary, under the lock: the
    // lease (claimed or renewed again), the declaration and the switch.
    match read_head() {
        Ok(now) if now.cid().ok().as_deref() == Some(head_cid.as_str()) && declares(&now) => {}
        Ok(_) => {
            return skip(
                stale,
                "the device manifest changed while this landing waited its turn; run `epr \
                 device supervise`"
                    .into(),
            )
        }
        Err(error) => return skip(stale, error),
    }
    if let Some(reason) = off(&device) {
        return skip(stale, reason);
    }
    if let Some(reason) = authorised(stale) {
        return skip(stale, reason);
    }
    let started = match running(&data_root) {
        Ok(Some(started)) => started,
        _ => {
            return skip(
                stale,
                "the ark stopped while this landing waited its turn".into(),
            )
        }
    };
    // F2: decide from the child, never from the ark's pid.
    let stale = match child_identity_on(&data_root, &head, &started, Some(tool)) {
        Ok(Identity::Stale {
            child,
            running,
            current,
        }) => StaleChild {
            child,
            running,
            current,
        },
        Ok(Identity::Current | Identity::NoLiveChild) => {
            drop(turn);
            let child = stale.map_or("the child", |s| s.child.as_str()).to_owned();
            say!(
                "device ark: {child} was already restarted (ark pid {}); waiting for it to be \
                 ready rather than restarting it again",
                started.pid
            );
            return settle(
                &data_root, &head, &started, tool, landed, &child, stale, &report,
            );
        }
        Err(error) => return skip(stale, error),
    };
    say!(
        "device ark: {} runs {}, current is {}; restarting the ark (after {trigger}, session \
         {}): every child restarts with it, as with `epr device supervise`",
        stale.child,
        stale.running,
        stale.current,
        session_id().as_deref().unwrap_or("none")
    );
    // From the stop on, every failure leaves the device down or degraded; it is said once, with
    // the cure, and reported. The landing itself stands either way.
    let failed = |error: String| {
        say!("device ark: {error}; the device is degraded; cure: epr device supervise");
        release_lease(berth.as_deref());
        report(
            "failed",
            Some(&stale),
            None,
            0,
            Some(error),
            Some("epr device supervise"),
        )
    };
    // The scope, probe included, is decided before the stop.
    let plan = plan_start(&Host::here(), &data_root, Decline::default());
    // AL 4: a landing writes `failed` from the stop on; the stop's own error names the pid it
    // signalled and that it still runs.
    if let Err(error) = stop_ark(&data_root, &started, &mut StopRecord::default()) {
        return failed(error);
    }
    let restarted = match start_ark(
        &mut Said,
        &data_root,
        &head,
        &head_cid,
        &ark,
        plan,
        Some(&started),
    ) {
        Ok(restarted) => restarted,
        Err(error) => {
            return failed(format!(
                "the old ark stopped and its replacement did not start cleanly: {error}"
            ))
        }
    };
    say!(
        "device ark: started pid {} at manifest {head_cid} (log {})",
        restarted.pid,
        data_root.join("ark.log").display()
    );
    drop(turn);
    let child = stale.child.clone();
    settle(
        &data_root,
        &head,
        &restarted,
        tool,
        landed,
        &child,
        Some(&stale),
        &report,
    )
}

/// How long a deferred restart waits for the process it was deferred behind to exit.
pub(crate) const DEFERRED_WAIT: Duration = Duration::from_secs(600);

/// [`after_landed`], deferred behind `parent`: a follow run by a process the device ark
/// supervises (the carry watcher) must not stop that ark, and so its own caller, while the
/// caller still reads the follow's answer. One worker, in its own session, with no stdin and
/// its output in `restart-after.log` beside ark.log ([`worker_output`]), waits for `parent` to
/// exit and then runs [`after_landed`] unchanged: the same lease claim
/// (which this act's identity holds or not, as it would in the follow itself), the same checks
/// and the same receipt. The landing stands whatever the worker does.
///
/// With `parent` already gone there is nothing to wait behind and the restart runs here.
pub(crate) fn defer_after_landed(
    checkout: &Path,
    trigger: &str,
    tool: &str,
    landed: Option<&str>,
    parent: u32,
) -> AfterLanding {
    let Some((_, ticks)) = proc_stat(parent) else {
        return after_landed(checkout, trigger, tool, landed, None, Caller::InLine);
    };
    let skipped = |reason: String| {
        say!("device ark: restart not deferred: {reason}; cure: epr device supervise");
        if let Some(device) = device_checkout(checkout) {
            receipt::Row::new(trigger, None, landed.map(str::to_owned)).record(
                &device.join(DATA_REL),
                "skipped",
                Some(reason.clone()),
                0,
            );
        }
        AfterLanding::Reported(Report {
            outcome: "skipped",
            from: None,
            to: landed.map(str::to_owned),
            seconds: 0,
            reason: Some(reason),
            cure: Some("epr device supervise".into()),
        })
    };
    if let Some(reported) = defer_carried(checkout, trigger, tool, landed, (parent, ticks)) {
        return reported;
    }
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(error) => return skipped(format!("this epr cannot name itself: {error}")),
    };
    let mut command = Command::new(exe);
    command
        .args(["bin", "restart-after", "--tool", tool, "--repo"])
        .arg(checkout)
        .args(["--wait-pid", &parent.to_string()])
        .args(["--wait-start", &ticks.to_string()])
        .args(landed.map(|cid| ["--cid", cid]).into_iter().flatten())
        // Not the caller's pipes: the caller reads the follow's to their end, and the worker
        // outlives it. Its output goes to a file beside ark.log.
        .stdin(Stdio::null());
    let (stdout, stderr) = worker_output(device_checkout(checkout).map(|d| d.join(DATA_REL)));
    command.stdout(stdout).stderr(stderr);
    // SAFETY: `setsid` is async-signal-safe and touches no memory of the parent; it only takes
    // the worker out of the caller's process group, which the caller may stop whole.
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    match command.spawn() {
        Ok(worker) => {
            say!(
                "device ark: restart deferred until pid {parent} exits (worker pid {})",
                worker.id()
            );
            AfterLanding::Reported(Report {
                outcome: "deferred",
                from: None,
                to: landed.map(str::to_owned),
                seconds: 0,
                reason: Some(format!(
                    "waits for pid {parent} to exit (worker pid {})",
                    worker.id()
                )),
                cure: None,
            })
        }
        Err(error) => skipped(format!("the deferred worker did not start: {error}")),
    }
}

/// AD 7: where the deferred worker's stdout and stderr go: `restart-after.log` in the data root,
/// beside ark.log, opened once for append; nowhere when there is no data root or it cannot be
/// opened (the worker's receipt row still says how the restart ended). AJ 6: never through a
/// symlink (`O_NOFOLLOW`); one there is a refusal to open, which sends the output nowhere and
/// never stops the restart.
fn worker_output(data_root: Option<PathBuf>) -> (Stdio, Stdio) {
    // AN: never blocks on a planted FIFO, never follows a symlink, only a regular file; anything
    // else sends the output nowhere and the worker still runs.
    let file = data_root.and_then(|root| {
        receipt::open_regular(
            &root.join(WORKER_LOG),
            fs::OpenOptions::new().create(true).append(true),
        )
        .ok()
    });
    match file
        .as_ref()
        .map(|file| (file.try_clone(), file.try_clone()))
    {
        Some((Ok(out), Ok(err))) => (out.into(), err.into()),
        _ => (Stdio::null(), Stdio::null()),
    }
}

/// The deferred worker's output file, beside ark.log in the data root.
pub(crate) const WORKER_LOG: &str = "restart-after.log";

/// AE 4: a deferral asked from a leaf of the running ark, carried now by a user unit that waits
/// for `parent` (its `carried` row written), or refused now (its `refused` row written); `None`
/// when no ark runs here or this process sits in no leaf of it, and the worker waits as before.
fn defer_carried(
    checkout: &Path,
    trigger: &str,
    tool: &str,
    landed: Option<&str>,
    (parent, ticks): (u32, u64),
) -> Option<AfterLanding> {
    let data_root = device_checkout(checkout)?.join(DATA_REL);
    let started = running(&data_root).ok().flatten()?;
    let own_ticks = proc_stat(std::process::id()).map(|(_, ticks)| ticks);
    let args = deferral_unit_args(checkout, trigger, tool, landed, (parent, ticks), own_ticks);
    let (outcome, reason, cure) = match defer_from_leaf(
        Path::new("/proc"),
        &Host::here(),
        &started,
        own_ticks,
        &args,
    ) {
        Ok(None) => return None,
        Ok(Some(Carried { line, unit })) => {
            say!("{line}");
            ("carried", unit, None)
        }
        Err(line) => {
            say!("device ark: {line}");
            ("refused", line, Some("epr device supervise".to_owned()))
        }
    };
    receipt::Row::new(trigger, None, landed.map(str::to_owned)).record(
        &data_root,
        outcome,
        Some(reason.clone()),
        0,
    );
    Some(AfterLanding::Reported(Report {
        outcome,
        from: None,
        to: landed.map(str::to_owned),
        seconds: 0,
        reason: Some(reason),
        cure,
    }))
}

/// AE 5: the one line saying a carried caller's own decline flags are not given: the unit keeps
/// what the record declines. `None` when it asked for none.
fn uncarried_decline(asked: Option<Decline>, record: Decline) -> Option<String> {
    let asked = asked.filter(|asked| *asked != Decline::default())?;
    Some(format!(
        "device ark: {} not carried: the carried restart keeps what the record declines ({})",
        asked.flags(),
        describe(record)
    ))
}

/// The deferred worker (`epr bin restart-after`): wait for `parent` (that very process, by its
/// start tick `parent_ticks`) to exit, then [`after_landed`]. A parent still running after `wait` (the
/// worker's is [`DEFERRED_WAIT`]) is not restarted under: the receipt says so and names the
/// hand command.
///
/// `carried` is the asker of a user unit (a landing's, given `expect`, or a deferral asked from
/// ark's leaf, `--carried`), `None` for the plain worker. The unit is named after that asker
/// (AK 1, [`unit_asker`]) on every row (AG 2), waits for it as well as for `parent` (a deferral's
/// asker is not the pid it waits for), acts only when the asker's `carried` row names it (AI 1),
/// and always ends with a row of its own (AG 1).
#[allow(
    clippy::too_many_arguments,
    reason = "AI 1: whether this is a carried unit joins the worker's own arguments, as `epr bin \
              restart-after` parses them"
)]
pub(crate) fn after_parent_exit(
    checkout: &Path,
    trigger: &str,
    tool: &str,
    landed: Option<&str>,
    (parent, parent_ticks): (u32, u64),
    wait: Duration,
    expect: Option<&str>,
    carried: Option<(u32, u64)>,
) -> AfterLanding {
    let unit = carried.map(|(asker, ticks)| restart_unit_name(asker, ticks));
    // AG 2: a carried unit names itself on every row it writes.
    if let Some(unit) = unit.as_deref() {
        receipt::as_unit(unit);
    }
    let asker_runs = || carried.is_some_and(|(asker, ticks)| is_same_process(asker, ticks));
    let begun = Instant::now();
    while is_same_process(parent, parent_ticks) || asker_runs() {
        if begun.elapsed() >= wait {
            let who = match carried.filter(|_| !is_same_process(parent, parent_ticks)) {
                Some((asker, _)) => format!("its asker pid {asker}"),
                None => format!("pid {parent}"),
            };
            let reason = format!(
                "{who} still ran after {} s; nothing restarted under it",
                wait.as_secs()
            );
            if let Some(device) = device_checkout(checkout) {
                receipt::Row::new(trigger, None, landed.map(str::to_owned)).record(
                    &device.join(DATA_REL),
                    "skipped",
                    Some(reason.clone()),
                    whole_seconds(begun.elapsed()),
                );
            }
            return AfterLanding::Reported(Report {
                outcome: "skipped",
                from: None,
                to: landed.map(str::to_owned),
                seconds: whole_seconds(begun.elapsed()),
                reason: Some(reason),
                cure: Some("epr device supervise".into()),
            });
        }
        thread::sleep(Duration::from_millis(200));
    }
    let data_root = device_checkout(checkout).map(|device| device.join(DATA_REL));
    // AI 1: a carried unit acts only when its asker's `carried` row names it.
    if let (Some(data_root), Some(unit)) = (data_root.as_deref(), unit.as_deref()) {
        let handed = receipt::handed_over(data_root, &format!("{unit}.service"));
        if handed != Ok(true) {
            let line = not_handed_over(unit, handed.err().as_deref());
            say!("device ark: {line}");
            receipt::Row::new(trigger, None, landed.map(str::to_owned)).record(
                data_root,
                "refused",
                Some(line.clone()),
                0,
            );
            return AfterLanding::Reported(Report {
                outcome: "refused",
                from: None,
                to: landed.map(str::to_owned),
                seconds: 0,
                reason: Some(line),
                cure: Some("epr device supervise".into()),
            });
        }
    }
    let ended = after_landed(checkout, trigger, tool, landed, expect, Caller::Worker);
    // AG 1: a carried unit with nothing to restart still ends with a row of its own. AO 4: the
    // row says why nothing was restarted, as after_landed found it.
    if let (Some(data_root), Some(unit)) = (data_root.as_deref(), unit.as_deref()) {
        if !receipt::unit_wrote(data_root, unit) {
            let reason = match &ended {
                AfterLanding::Untouched(Some(reason)) => reason.clone(),
                _ => format!("nothing on {tool}'s channel to restart"),
            };
            receipt::Row::new(trigger, None, landed.map(str::to_owned)).record(
                data_root,
                "skipped",
                Some(reason),
                0,
            );
        }
    }
    ended
}

/// Record one outcome: `(outcome, stale, observed release, seconds, reason, cure)`.
type ReportFn<'a> = dyn Fn(
        &'static str,
        Option<&StaleChild>,
        Option<String>,
        u64,
        Option<String>,
        Option<&str>,
    ) -> AfterLanding
    + 'a;

/// Wait for `tool`'s children under `started`, report what the child actually runs (F3) and the
/// other children's state (F5), and write the row through `report`.
#[allow(
    clippy::too_many_arguments,
    reason = "The settlement takes the restart's context as the call site already holds it"
)]
fn settle(
    data_root: &Path,
    head: &RuntimeManifest,
    started: &Started,
    tool: &str,
    landed: Option<&str>,
    child: &str,
    stale: Option<&StaleChild>,
    report: &ReportFn<'_>,
) -> AfterLanding {
    let waited = wait_landed(data_root, head, started, tool);
    let observed = child_release(data_root, head, started, tool);
    let aimed = observed
        .clone()
        .or_else(|| stale.map(|s| s.current.clone()))
        .unwrap_or_else(|| "current".into());
    let also = match landed {
        Some(landed) if landed != aimed => format!(" (this act landed {landed})"),
        _ => String::new(),
    };
    for other in head
        .processes
        .iter()
        .filter(|p| channel_tool(&p.artifact) != Some(tool))
    {
        let state = match load_passport(data_root) {
            Err(error) => format!("unknown ({error})"),
            Ok(passport) => match passport
                .and_then(|p| p.processes.into_iter().find(|row| row.name == other.name))
            {
                Some(row)
                    if row
                        .pid
                        .is_some_and(|pid| proc_ppid(pid) == Some(started.pid)) =>
                {
                    if other.readiness.is_empty() || row.ready {
                        "ready".to_owned()
                    } else {
                        "not ready".to_owned()
                    }
                }
                _ => "not running".to_owned(),
            },
        };
        say!(
            "device ark: {} ({}) restarted with the ark: {state}; not judged for this landing",
            other.name,
            match &other.artifact {
                ark_core::ArtifactRef::Channel { channel_id } => channel_id.as_str(),
                ark_core::ArtifactRef::Pinned { .. } => "pinned",
            }
        );
    }
    match waited {
        Ok(took) => {
            say!(
                "device ark: {child} ready on {aimed} in {} s{also}",
                whole_seconds(took)
            );
            report("ready", stale, observed, whole_seconds(took), None, None)
        }
        Err((took, why)) => {
            say!(
                "device ark: {aimed} not ready after {} s ({why}){also}; the device is degraded; \
                 cure: epr device supervise --status",
                whole_seconds(took)
            );
            report(
                "not-ready",
                stale,
                observed,
                whole_seconds(took),
                Some(why),
                Some("epr device supervise --status"),
            )
        }
    }
}

/// The release the first live child of `started` on `tool`'s channel executes, read from the
/// child itself (`/proc/<pid>/exe`).
fn child_release(
    data_root: &Path,
    head: &RuntimeManifest,
    started: &Started,
    tool: &str,
) -> Option<String> {
    let registry = manifest_store::registry(head).ok()?;
    let store = Store::from_environment(tool, &registry).ok()?;
    // An unreadable passport names itself through `wait_landed`, which `settle` reads first.
    load_passport(data_root)
        .ok()??
        .processes
        .iter()
        .filter(|row| {
            head.processes
                .iter()
                .any(|p| p.name == row.name && channel_tool(&p.artifact) == Some(tool))
        })
        .filter_map(|row| row.pid)
        .filter(|pid| proc_ppid(*pid) == Some(started.pid))
        .find_map(|pid| {
            let exe = PathBuf::from(format!("/proc/{pid}/exe"));
            store
                .executable_cid(&exe)
                .ok()
                .or_else(|| file_cid(&exe).ok())
        })
}

/// A child found on other bytes than its channel's current.
struct StaleChild {
    child: String,
    running: String,
    current: String,
}

/// The session an act runs in, written down as its cause.
fn session_id() -> Option<String> {
    elohim_device_runtime::session::resolve().session
}

/// Whole seconds, rounded up so a quick start never reads as zero.
fn whole_seconds(took: Duration) -> u64 {
    took.as_millis()
        .div_ceil(1000)
        .try_into()
        .unwrap_or(u64::MAX)
}

/// The main checkout of `checkout`, through git's common directory (with the declared trust).
fn device_checkout(checkout: &Path) -> Option<PathBuf> {
    let output = crate::git::command(checkout)
        .args(["rev-parse", "--path-format=absolute", "--git-common-dir"])
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    let common = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
    (common.file_name()? == ".git")
        .then(|| common.parent().map(Path::to_owned))
        .flatten()
}

/// An ark of this user running a berth other than `data_root`'s: a custom data root.
fn custom_root_ark(data_root: &Path) -> Option<PathBuf> {
    let mine = data_root.join("berth.json");
    let me = proc_uid(std::process::id());
    fs::read_dir("/proc")
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().to_str()?.parse::<u32>().ok())
        .filter(|pid| proc_uid(*pid) == me)
        .find_map(|pid| {
            let cmdline = fs::read(format!("/proc/{pid}/cmdline")).ok()?;
            let args: Vec<&[u8]> = cmdline.split(|b| *b == 0).collect();
            if !args.contains(&b"run".as_slice()) {
                return None;
            }
            let berth = args
                .windows(2)
                .find(|w| w[0] == b"--berth")
                .map(|w| PathBuf::from(String::from_utf8_lossy(w[1]).into_owned()))?;
            (berth != mine && berth.file_name()? == "berth.json")
                .then(|| berth.parent().map(Path::to_owned))
                .flatten()
        })
}

/// Whether this act may restart the device's ark.
enum Lease {
    Held,
    Refused { why: String, holder: Option<String> },
}

/// Claim (or renew) device-ark for a landing. Unlike the hand command, no berth and no
/// resolvable session are refusals here: an unattended act never stops an ark unleased.
fn claim_for_landing(berth: Option<&Path>, head_cid: &str) -> Lease {
    let Some(berth) = berth else {
        return Lease::Refused {
            why: "no berth on this device to hold the device-ark lease".into(),
            holder: None,
        };
    };
    let output = match Command::new(berth)
        .args(["claim", LEASE, "--class", LEASE, "--note"])
        .arg(format!("epr bin landing restarts {head_cid}"))
        .output()
    {
        Ok(output) => output,
        Err(error) => {
            return Lease::Refused {
                why: format!("{}: {error}", berth.display()),
                holder: None,
            }
        }
    };
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    match output.status.code() {
        Some(0) => Lease::Held,
        Some(4) => Lease::Refused {
            why: "no berth session resolvable for this act, so it cannot hold device-ark".into(),
            holder: None,
        },
        code => Lease::Refused {
            holder: stderr
                .split("held by ")
                .nth(1)
                .and_then(|rest| rest.split_whitespace().next())
                .map(|holder| holder.trim_end_matches(['.', ',', ';']).to_owned()),
            why: format!(
                "{stderr}{}",
                code.map_or_else(String::new, |c| format!(" (berth exit {c})"))
            ),
        },
    }
}

/// A berth note to the session holding device-ark, naming the one command to run.
fn tell_holder(berth: &Path, holder: &str, trigger: &str, stale: Option<&StaleChild>) {
    let me = session_id();
    let text = format!(
        "device ark: an `epr bin {trigger}` (session {}) landed {} on this device, and you hold \
         device-ark, so nothing restarted; run `epr device supervise` to restart {} onto it",
        me.as_deref().unwrap_or("unresolved"),
        stale.map_or("a new release", |s| s.current.as_str()),
        stale.map_or("the child", |s| s.child.as_str())
    );
    let mut command = Command::new(berth);
    command.arg("say");
    if let Some(me) = &me {
        command.args(["--session", me]);
    }
    match command.args(["--to", holder]).arg(text).output() {
        Ok(output) if output.status.success() => {
            say!("device ark: told {holder}, who holds device-ark (berth say)");
        }
        Ok(output) => say!(
            "device ark: the note to {holder} was not sent: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ),
        Err(error) => say!("device ark: the note to {holder} was not sent: {error}"),
    }
}

/// This act's turn to restart the device's ark: an exclusive flock on `<data root>/restart.lock`,
/// held only around the stop and start, never during the readiness wait.
struct RestartTurn {
    /// Dropping it unlocks and releases the turn.
    _held: Flock,
}

impl RestartTurn {
    fn take(data_root: &Path) -> Outcome<RestartTurn> {
        Self::take_within(data_root, RESTART_TURN)
    }

    fn take_within(data_root: &Path, patience: Duration) -> Outcome<RestartTurn> {
        let path = data_root.join("restart.lock");
        let file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        match Flock::exclusive_within(file, patience, Duration::from_millis(100)) {
            Ok(Ok(held)) => Ok(RestartTurn { _held: held }),
            Ok(Err(_)) => Err(format!(
                "another restart of this ark held {} for {}s",
                path.display(),
                patience.as_secs()
            )),
            Err(error) => Err(format!("{}: {error}", path.display())),
        }
    }
}

/// Wait for the children on `tool`'s channel of `started`, on ark's clock (row 35, F7): each
/// child's budget is its own declared readiness patience (never less than [`READY_FLOOR`]),
/// counted from its own first spawn as the passport records it. Until ark has spawned a child,
/// the wait is for that first spawn, up to [`FIRST_SPAWN_WAIT`] from the ark's start, while
/// the ark lives. A child that declares no readiness is ready once
/// ark runs it. Any child past its budget fails the wait, whatever time a sibling has left.
/// Other channels' children are never judged. Reads the passport only; holds nothing.
fn wait_landed(
    data_root: &Path,
    head: &RuntimeManifest,
    started: &Started,
    tool: &str,
) -> Result<Duration, (Duration, String)> {
    wait_children(data_root, head, started, Some(tool))
}

/// [`wait_landed`] for the children on `only`'s channel when given, else (AS, a carried hand
/// restart, which lands no tool) for every child `head` declares that ark is expected to keep
/// running, under the same budgets. AW: that is a permanent child; a transient or temporary one
/// may have exited cleanly and is then never running, so it is not waited for.
fn wait_children(
    data_root: &Path,
    head: &RuntimeManifest,
    started: &Started,
    only: Option<&str>,
) -> Result<Duration, (Duration, String)> {
    let children: Vec<&ark_core::ChildSpec> = head
        .processes
        .iter()
        .filter(|p| match only {
            Some(tool) => channel_tool(&p.artifact) == Some(tool),
            None => p.policy.restart == ark_core::manifest::Restart::Permanent,
        })
        .collect();
    let millis = |duration: Duration| u64::try_from(duration.as_millis()).unwrap_or(u64::MAX);
    let budget = |child: &ark_core::ChildSpec| {
        let declared: u64 = child
            .readiness
            .iter()
            .map(|probe| match probe {
                ark_core::Probe::ExecutableIdentity { patience_ms }
                | ark_core::Probe::StdoutLine { patience_ms, .. }
                | ark_core::Probe::TcpListen { patience_ms, .. } => *patience_ms,
            })
            .fold(0, u64::saturating_add);
        millis(Duration::from_millis(declared).max(READY_FLOOR) + READY_SLACK)
    };
    let unseen = millis(FIRST_SPAWN_WAIT);
    let begun = Instant::now();
    let mut spawned: std::collections::BTreeMap<String, u64> = Default::default();
    loop {
        if !is_same_process(started.pid, started.start_ticks) {
            return Err((begun.elapsed(), "ark exited".into()));
        }
        let passport = load_passport(data_root).map_err(|error| (begun.elapsed(), error))?;
        let now = epoch_ms();
        let mut waiting = Vec::new();
        let mut overdue = Vec::new();
        for child in &children {
            let row = passport
                .as_ref()
                .and_then(|p| p.processes.iter().find(|row| row.name == child.name));
            let ours = row
                .and_then(|row| row.pid)
                .is_some_and(|pid| proc_ppid(pid) == Some(started.pid));
            if ours {
                let at = row.and_then(|row| row.started_at_epoch_ms).unwrap_or(now);
                spawned.entry(child.name.clone()).or_insert(at);
            }
            if ours && (child.readiness.is_empty() || row.is_some_and(|row| row.ready)) {
                continue;
            }
            waiting.push(child.name.as_str());
            // Each bound that can fire is named with its value, so a failure says its cause.
            let (deadline, bound) = match spawned.get(&child.name) {
                Some(first) => (
                    first.saturating_add(budget(child)),
                    format!("readiness budget {} ms from its spawn", budget(child)),
                ),
                None => (
                    started.started_at_epoch_ms.saturating_add(unseen),
                    format!("first-spawn wait {unseen} ms from the ark's start"),
                ),
            };
            if now >= deadline {
                overdue.push(format!("{} ({bound})", child.name));
            }
        }
        if waiting.is_empty() {
            return Ok(begun.elapsed());
        }
        if !overdue.is_empty() {
            let elapsed = begun.elapsed();
            return Err((
                elapsed,
                format!(
                    "not ready: {}; waited {} ms",
                    overdue.join(", "),
                    millis(elapsed)
                ),
            ));
        }
        thread::sleep(Duration::from_millis(200));
    }
}

/// What the newest restart row says on the peer daemon line.
pub(crate) enum RestartNote {
    /// A ready restart: the suffix for a line serving at current.
    Ready(String),
    /// A restart that did not come up or failed after the stop: the line is degraded while the
    /// supervisor reads anything short of every child ready.
    Degraded { note: String, cure: String },
    /// A landing that skipped its restart, and why.
    Note(String),
}

/// The newest restart row this device's ark data root holds, as the peer daemon line says it.
pub(crate) fn restart_note(checkout: &Path) -> Option<RestartNote> {
    let data_root = device_checkout(checkout)
        .map(|device| device.join(DATA_REL))
        .unwrap_or_else(|| default_data_root(checkout));
    let row = receipt::newest(&data_root)?;
    let ark = running(&data_root)
        .ok()
        .flatten()
        .map(|started| started.pid);
    Some(note_for(&row, ark))
}

/// AA: how one restart row reads on the peer daemon line, `ark` being the pid that runs now.
fn note_for(row: &receipt::Row, ark: Option<u32>) -> RestartNote {
    let to = row.to.as_deref().unwrap_or("-");
    let reason = row.reason.clone().unwrap_or_default();
    let runs = match ark {
        Some(pid) => format!("ark pid {pid} still runs"),
        None => "no ark runs".to_owned(),
    };
    match row.outcome.as_str() {
        // A refusal came before anything stopped: never a degraded device, never "after the
        // old ark stopped".
        "refused" => RestartNote::Note(format!(
            " (the {} at {} was refused before anything stopped: {reason}; {runs})",
            row.trigger, row.at
        )),
        "carried" => RestartNote::Note(format!(
            " (the {} at {} was carried by user unit {reason})",
            row.trigger, row.at
        )),
        "ready" => RestartNote::Ready(format!(
            " (restarted by {} at {} in {} s)",
            row.trigger, row.at, row.seconds
        )),
        "not-ready" => RestartNote::Degraded {
            note: format!(
                " (last restart by {} at {}: {to} not ready after {} s: {reason})",
                row.trigger, row.at, row.seconds
            ),
            cure: "epr device supervise --status".into(),
        },
        "failed" => RestartNote::Degraded {
            note: format!(
                " (last restart by {} at {} failed after the old ark stopped: {reason})",
                row.trigger, row.at
            ),
            cure: "epr device supervise".into(),
        },
        _ => RestartNote::Note(format!(
            " (the {} at {} did not restart: {reason})",
            row.trigger, row.at
        )),
    }
}

/// Whether this device's running ark, at the head manifest, holds a child on other bytes than
/// its channel's current. Arrival asks it so a current that some other verb moved (`epr bin
/// follow`, a landing's own ingest) still reaches the running child: found on shem at dev
/// 34b2fdabe, where a followed epr left the supervised peer on the old bytes and the next
/// arrival, having moved nothing itself, asked nothing. Anything unreadable answers `false`;
/// arrival never disturbs supervision on a guess.
pub(crate) fn child_behind(checkout: &Path) -> bool {
    let data_root = default_data_root(checkout);
    let Ok(head) = super::declaration::store(None, None, None)
        .and_then(|store| store.read().map_err(|e| e.to_string()))
    else {
        return false;
    };
    let (Ok(head_cid), Ok(Some(started))) = (head.cid(), running(&data_root)) else {
        return false;
    };
    started.manifest_cid == head_cid
        && matches!(
            child_identity(&data_root, &head, &started),
            Ok(Identity::Stale { .. })
        )
}

/// Start ark with `decline` (this start's own; never read from the environment). When
/// `previous` declined something this start does not, one line says the decline is not carried
/// and how to decline again.
fn start_ark(
    out: &mut dyn Write,
    data_root: &Path,
    head: &RuntimeManifest,
    head_cid: &str,
    ark: &Path,
    plan: StartPlan,
    previous: Option<&Started>,
) -> Outcome<Started> {
    if let Some(line) =
        previous.and_then(|previous| dropped_decline(previous.declined(), plan.decline))
    {
        tell(out, line);
    }
    let replaces_scoped = previous.is_some_and(|previous| previous.scoped);
    start_ark_in(out, data_root, head, head_cid, ark, plan, replaces_scoped)
}

/// One start's scope, decided before the running ark is stopped, and what the operator
/// declined.
struct StartPlan {
    /// The scope ark starts under, or why it starts plainly (one line).
    scope: Result<Scope, String>,
    decline: Decline,
}

/// Decide a start's scope on `host`. The probe runs here, before the caller stops anything, so
/// a restart never stops ark and then waits on `systemd-run`. `--no-scope` runs no probe.
fn plan_start(host: &Host, data_root: &Path, decline: Decline) -> StartPlan {
    let scope = if decline.scope {
        Err("the operator declined it with --no-scope".to_owned())
    } else {
        delegated_scope(host, &format!("ark for {}", data_root.display()))
    };
    StartPlan { scope, decline }
}

/// What a start declines, for a person.
fn describe(decline: Decline) -> String {
    match (decline.enforcement, decline.scope) {
        (false, false) => "enforcement on and the scope by detection".into(),
        (true, false) => "enforcement declined".into(),
        (false, true) => "the scope declined".into(),
        (true, true) => "enforcement and the scope declined".into(),
    }
}

/// The one line a start says when the previous start declined something it does not.
fn dropped_decline(previous: Decline, now: Decline) -> Option<String> {
    let dropped = Decline {
        enforcement: previous.enforcement && !now.enforcement,
        scope: previous.scope && !now.scope,
    };
    (dropped != Decline::default()).then(|| {
        format!(
            "device ark: the earlier start declined {} ({}); this start does not carry it — \
             decline again with `epr device supervise {}`",
            match (dropped.enforcement, dropped.scope) {
                (true, true) => "enforcement and the scope",
                (true, false) => "enforcement",
                _ => "the scope",
            },
            dropped.flags(),
            dropped.flags()
        )
    })
}

/// [`start_ark`] with the scope already decided: `Ok` starts ark under it, `Err` says in one line
/// why ark starts plainly. When `replaces_scoped` (the ark this start replaces ran in a scope of
/// its own) and this one comes up without one, a second line says so and why.
fn start_ark_in(
    out: &mut dyn Write,
    data_root: &Path,
    head: &RuntimeManifest,
    head_cid: &str,
    ark: &Path,
    plan: StartPlan,
    replaces_scoped: bool,
) -> Outcome<Started> {
    start_ark_by(
        out,
        data_root,
        (head, head_cid),
        ark,
        plan,
        replaces_scoped,
        recordable_ticks,
    )
}

/// [`start_ark_in`] with the start tick read by `ticks` (so a test can see a refusal reap).
fn start_ark_by(
    out: &mut dyn Write,
    data_root: &Path,
    (head, head_cid): (&RuntimeManifest, &str),
    ark: &Path,
    plan: StartPlan,
    replaces_scoped: bool,
    ticks: fn(u32) -> Outcome<u64>,
) -> Outcome<Started> {
    let StartPlan { scope, decline } = plan;
    if let Some((name, pid)) = live_orphan(data_root)? {
        return Err(format!(
            "REFUSED: {name} (pid {pid}) from an earlier ark still runs without it; a second \
             ark would start a second {name} — stop pid {pid}, then supervise again"
        ));
    }
    create_private_dir(data_root)?;
    let incarnation = carried_incarnation(data_root)?;
    let manifest_path = data_root.join("manifest.json");
    let rendered = declaration::render_manifest(head).map_err(|e| e.to_string())?;
    // The bytes ark reads must address to the head; never start under a CID they do not carry.
    let reread = RuntimeManifest::from_json(&rendered)
        .and_then(|m| m.cid())
        .map_err(|e| e.to_string())?;
    if reread != head_cid {
        return Err(format!(
            "REFUSED: the rendered manifest addresses {reread}, not the head {head_cid}"
        ));
    }
    write_atomic(&manifest_path, rendered.as_bytes())?;
    let berth = Berth {
        manifest: head_cid.to_owned(),
        data_root: data_root.to_owned(),
        incarnation,
        ..Berth::default()
    };
    let berth_path = data_root.join("berth.json");
    write_atomic(
        &berth_path,
        &serde_json::to_vec_pretty(&berth).map_err(|e| e.to_string())?,
    )?;
    let log_path = data_root.join("ark.log");
    // Why this start has no scope, once it has none.
    let mut unscoped: Option<String> = None;
    let mut scope = match scope {
        Ok(scope) => Some(scope),
        Err(why) => {
            tell(
                out,
                format!("device ark: ark runs without a cgroup of its own ({why})"),
            );
            unscoped = Some(why);
            None
        }
    };
    let mut retry = false;
    loop {
        // A plain retry after a failed scope asks for an orphan again: the failed attempt took
        // time, and a second ark must never start beside a child an earlier one left running.
        if std::mem::replace(&mut retry, true) {
            if let Some((name, pid)) = live_orphan(data_root)? {
                return Err(format!(
                    "REFUSED: {name} (pid {pid}) from an earlier ark still runs without it; a \
                     second ark would start a second {name} — stop pid {pid}, then supervise \
                     again"
                ));
            }
        }
        let mut command = ark_command(
            ark,
            scope.as_ref(),
            decline.enforcement,
            &manifest_path,
            &berth_path,
            data_root,
            &log_path,
        )?;
        let systemd_run = scope.as_ref().map(|scope| scope.systemd_run.as_path());
        // What is written to ark.log from here on is this spawn's.
        let log_from = fs::metadata(&log_path).map_or(0, |meta| meta.len());
        let mut child = match (command.spawn(), systemd_run) {
            (Ok(child), _) => child,
            (Err(e), Some(systemd_run)) => {
                let why = format!(
                    "systemd-run could not be started: {}: {e}",
                    systemd_run.display()
                );
                tell(
                    out,
                    format!("device ark: ark runs without a cgroup of its own ({why})"),
                );
                unscoped = Some(why);
                scope = None;
                continue;
            }
            (Err(e), None) => return Err(format!("{}: {e}", ark.display())),
        };
        let pid = child.id();
        match watch_start(&mut child, systemd_run, ark, &log_path, log_from)? {
            Watched::Running => {
                let start_ticks = match ticks(pid) {
                    Ok(ticks) => ticks,
                    Err(error) => {
                        // An exited ark is this process's child: reap it, never leave a zombie.
                        let _ = child.try_wait();
                        return Err(error);
                    }
                };
                let started = Started {
                    pid,
                    start_ticks,
                    manifest_cid: head_cid.to_owned(),
                    ark: ark.to_owned(),
                    started_at_epoch_ms: epoch_ms(),
                    declined_enforcement: decline.enforcement,
                    declined_scope: decline.scope,
                    scoped: scope.is_some(),
                    exe: proven_exe(pid),
                };
                write_atomic(
                    &data_root.join("supervise.json"),
                    &serde_json::to_vec_pretty(&started).map_err(|e| e.to_string())?,
                )?;
                if replaces_scoped && !started.scoped {
                    tell(
                        out,
                        format!(
                            "device ark: the ark this start replaces ran in a scope of its own; \
                             this one runs without one ({})",
                            unscoped.as_deref().unwrap_or("no scope was taken")
                        ),
                    );
                }
                return Ok(started);
            }
            Watched::ScopeFailed(why) => {
                tell(
                    out,
                    format!("device ark: ark runs without a cgroup of its own ({why})"),
                );
                unscoped = Some(why);
                scope = None;
            }
        }
    }
}

/// The command that starts ark: `<ark> run …`, or the same behind the scope's `systemd-run`
/// and its arguments ([`scope::SCOPE_ARGS`], the description, `--`) when a scope is taken.
/// `systemd-run --scope` keeps its own environment and execs ark in place, so `EPR_BIN_TOOLS`,
/// the removed `EPR_BIN`, the null stdin, the log and the working directory reach ark as set
/// here, and `setsid` (run before `systemd-run` execs) is ark's session too.
fn ark_command(
    ark: &Path,
    scope: Option<&Scope>,
    decline_enforcement: bool,
    manifest_path: &Path,
    berth_path: &Path,
    data_root: &Path,
    log_path: &Path,
) -> Outcome<Command> {
    let log = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path)
        .map_err(|e| format!("{}: {e}", log_path.display()))?;
    let mut command = match scope {
        Some(scope) => {
            let mut command = Command::new(&scope.systemd_run);
            command.args(&scope.args).arg(ark);
            // The manager is reached by the derived runtime directory alone; ark, exec'd in
            // place, keeps this environment too.
            scope::reach_manager(&mut command, &scope.runtime_dir);
            command
        }
        None => Command::new(ark),
    };
    command
        .arg("run")
        .arg("--manifest")
        .arg(manifest_path)
        .arg("--berth")
        .arg(berth_path)
        .current_dir(data_root)
        // The registry ark resolves `bin:` channels against is the declaration it runs, never
        // a committed base found by walking up from its working directory.
        .env("EPR_BIN_TOOLS", manifest_path)
        // Ark (and the bin: children it resolves) choose epr from the verified current, never
        // from a candidate whoever ran supervise happened to carry.
        .env_remove("EPR_BIN")
        // Ark chooses nothing by ARK_BIN, and a child that carried it would be refused a
        // restart (refuse_from_under_ark); so none of ark's children inherits it.
        .env_remove("ARK_BIN")
        .stdin(Stdio::null())
        .stdout(log.try_clone().map_err(|e| e.to_string())?)
        .stderr(log);
    // The operator's switches never travel by environment: neither reaches ark from whoever ran
    // supervise, and enforcement is declined only for this start's own --no-enforcement.
    for switch in SUPERVISE_SWITCHES {
        command.env_remove(switch);
    }
    if decline_enforcement {
        command.env("ARK_ENFORCEMENT", "off");
    }
    // SAFETY: `setsid` is async-signal-safe and touches no memory of the parent; it only
    // detaches the child from this terminal's session so the ark outlives the shell.
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    Ok(command)
}

/// AQ, AV: the longest grace a child may declare, ark core's own bound. A manifest declaring more
/// is refused where a declaration is accepted, at ark's start and by [`preflight`] before anything
/// is stopped, so [`STOP_BOUND`] holds every stop this device starts; reading one never fails on
/// it. Where [`stop_ark_by`] reads such a grace (a head stored before the bound, or a file a
/// child rewrote), its estimate is this bound.
const MAX_STOP_GRACE: Duration = Duration::from_millis(ark_core::manifest::MAX_SHUTDOWN_GRACE_MS);

/// Refuse, in one line naming the ark pid, an invocation from under the running ark (`started`)
/// that asks for what only someone outside ark may ask: `--no-enforcement`, `--no-scope`, or a
/// start or restart with `ARK_BIN` set. A bare supervise and `--status` from a child stay
/// allowed. Descent is read under `proc_root` (`/proc`, or a fixture tree in tests): this
/// process's cgroup at or under the ark's own scope cgroup (only when that ark is scoped), or
/// the ark pid among its `PPid` ancestors.
///
/// A guard against a child's mistake, not a security boundary: a child that wants out of ark can
/// leave its process tree and cgroup by other means, and this check does not pretend otherwise.
fn refuse_from_under_ark(
    proc_root: &Path,
    started: &Started,
    decline: Decline,
    ark_bin: bool,
    root: bool,
) -> Outcome<()> {
    let mut asked = Vec::new();
    if decline.enforcement {
        asked.push("--no-enforcement");
    }
    if decline.scope {
        asked.push("--no-scope");
    }
    if ark_bin {
        asked.push("ARK_BIN");
    }
    if root {
        asked.push("--root");
    }
    if asked.is_empty() {
        return Ok(());
    }
    match ark_above(proc_root, started) {
        Some(pid) => Err(refuse_child_line(pid, &asked)),
        None => Ok(()),
    }
}

/// AC: the decline a supervise from under the running ark asks for is `None`: what the record
/// says stands, and a child of ark neither adds nor drops `--no-scope` or `--no-enforcement`
/// (asking for either is refused before this, by [`refuse_from_under_ark`]).
fn asked_decline(proc_root: &Path, started: &Started, decline: Option<Decline>) -> Option<Decline> {
    ark_above(proc_root, started).map_or(decline, |_| None)
}

/// U: the ark a landing restart starts, and the one line to say when `ARK_BIN` was ignored.
/// From under the running ark (`started`, read under `proc_root`) an `ARK_BIN` is ignored and ark
/// is resolved as if it were unset: a child of ark does not choose the ark that replaces its own,
/// and a landing restart is not refused for an environment it inherited. A hand supervise from
/// a child with `ARK_BIN` set is still refused ([`refuse_from_under_ark`]). A guard against a
/// child's mistake, not a security boundary.
fn landing_ark(
    proc_root: &Path,
    data_root: &Path,
    started: &Started,
    explicit: Option<std::ffi::OsString>,
) -> Outcome<(PathBuf, Option<String>)> {
    let named = explicit.filter(|v| !v.is_empty());
    match (named, ark_above(proc_root, started)) {
        (Some(named), Some(pid)) => {
            let (ark, source) = ark_bin_from(data_root, None)?;
            let said = format!(
                "device ark: ARK_BIN={} ignored: this landing restart runs under ark pid {pid}, \
                 and a child of ark does not choose the ark that replaces its own; ark is {} \
                 ({source})",
                Path::new(&named).display(),
                ark.display()
            );
            Ok((ark, Some(said)))
        }
        (named, _) => ark_bin_from(data_root, named).map(|(ark, _)| (ark, None)),
    }
}

/// Whether this invocation names its ark by `ARK_BIN`.
fn ark_bin_named() -> bool {
    std::env::var_os("ARK_BIN").is_some_and(|value| !value.is_empty())
}

/// The one line that refuses a child of ark what only someone outside ark may ask.
fn refuse_child_line(pid: u32, asked: &[&str]) -> String {
    format!(
        "REFUSED: this runs under ark pid {pid}, and a child of ark may not ask for {}; run it \
         from outside ark",
        asked.join(" or ")
    )
}

/// The running ark's pid when this process descends from it, read under `proc_root`. See
/// [`refuse_from_under_ark`]; a guard, not a security boundary.
fn ark_above(proc_root: &Path, started: &Started) -> Option<u32> {
    let cgroup_of = |who: &str| {
        fs::read_to_string(proc_root.join(who).join("cgroup"))
            .ok()?
            .lines()
            .find_map(|line| line.strip_prefix("0::"))
            .map(str::to_owned)
    };
    if started.scoped {
        if let (Some(own), Some(arks)) = (cgroup_of("self"), cgroup_of(&started.pid.to_string())) {
            // The ark's own scope: the innermost `.scope` ancestor of its cgroup (ark may sit
            // in a leaf of it, and the whole may sit inside a container's outer `.scope`), else
            // its cgroup itself.
            let scope = arks
                .match_indices('/')
                .map(|(at, _)| &arks[..at])
                .chain(std::iter::once(arks.as_str()))
                .rfind(|prefix| prefix.ends_with(".scope"))
                .unwrap_or(&arks);
            if own == scope || own.starts_with(&format!("{scope}/")) {
                return Some(started.pid);
            }
        }
    }
    let ppid_of = |who: &str| {
        fs::read_to_string(proc_root.join(who).join("status"))
            .ok()?
            .lines()
            .find_map(|line| line.strip_prefix("PPid:"))?
            .trim()
            .parse::<u32>()
            .ok()
    };
    let mut who = "self".to_owned();
    for _ in 0..64 {
        let parent = ppid_of(&who)?;
        if parent == started.pid {
            return Some(started.pid);
        }
        if parent <= 1 {
            return None;
        }
        who = parent.to_string();
    }
    None
}

/// Who asks for a restart that stops ark, as the code path knows it (AE): the person's own
/// supervise or a landing that restarts in line, or the deferred worker deciding after the process
/// it waited for has exited.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Caller {
    /// `epr device supervise` by hand, or a landing that restarts in line.
    InLine,
    /// The deferred worker (`epr bin restart-after`): a child of ark only by adoption, which ark's
    /// stop sends nothing; its output already goes to `restart-after.log`. It restarts in place.
    Worker,
}

/// `(pid, parent, process group)` from `<proc_root>/<who>/stat`, every id read in the one pid
/// namespace that procfs shows (AE 3: never `NSpgid`). The command name may hold `) `, so the
/// fields are read after its last `) `.
fn stat_ids(proc_root: &Path, who: &str) -> Option<(u32, u32, u32)> {
    let text = fs::read_to_string(proc_root.join(who).join("stat")).ok()?;
    let pid = text.split_whitespace().next()?.parse().ok()?;
    let mut rest = text.rsplit_once(") ")?.1.split_whitespace().skip(1);
    let parent = rest.next()?.parse().ok()?;
    let group = rest.next()?.parse().ok()?;
    Some((pid, parent, group))
}

/// Whether this process sits in a leaf of the running ark other than ark's own supervisor leaf:
/// a cgroup beside `ark-<berth>-supervisor` whose name carries the same `ark-<berth>-` prefix, or
/// under one. Ark kills such a leaf when its child exits (s9 run.log, AE step 4) and on every
/// stop (s8 zb.log). False for an ark with no supervisor leaf of its own.
fn in_arks_leaf(proc_root: &Path, started: &Started) -> bool {
    let cgroup_of = |who: &str| {
        fs::read_to_string(proc_root.join(who).join("cgroup"))
            .ok()?
            .lines()
            .find_map(|line| line.strip_prefix("0::"))
            .map(str::to_owned)
    };
    let leaf = || {
        let arks = cgroup_of(&started.pid.to_string())?;
        let (holder, supervisor) = arks.rsplit_once('/')?;
        let prefix = supervisor.strip_suffix("supervisor")?;
        if holder.is_empty() || !prefix.starts_with("ark-") || !prefix.ends_with('-') {
            return None;
        }
        let own_cgroup = cgroup_of("self")?;
        let below = own_cgroup.strip_prefix(holder)?.strip_prefix('/')?;
        let leaf = below.split('/').next()?;
        Some(leaf.starts_with(prefix) && leaf != supervisor)
    };
    leaf().unwrap_or(false)
}

/// AE: the ark pid whose stop this process, asking in line, may not outlive, read under
/// `proc_root`; `None` when it stays in place. Not "what ark's stop signals" (round four's
/// question): a declared child told to stop commonly takes its own descendants with it (it
/// forwards the signal, a parent-death signal fires, or the pipe a descendant writes to closes),
/// and epr cannot know which. So, needing no passport, this process is carried when:
///
/// - its parent chain reaches ark (any descendant, a direct child included);
/// - it sits in a leaf of this ark other than the supervisor leaf ([`in_arks_leaf`]);
/// - its process group is not ark's and that group's leader is a child of ark.
///
/// Otherwise in place: a shell in the holder cgroup of an unscoped ark is no descendant and is
/// neither carried nor refused (Z5(c)). Every id comes from `/proc/<pid>/stat` ([`stat_ids`]).
/// Not a security boundary.
fn under_arks_stop(proc_root: &Path, started: &Started) -> Option<u32> {
    let ark = started.pid;
    let (_, parent, group) = stat_ids(proc_root, "self")?;
    let descends = || {
        let mut who = parent;
        for _ in 0..64 {
            if who == ark {
                return true;
            }
            if who <= 1 {
                return false;
            }
            match stat_ids(proc_root, &who.to_string()) {
                Some((_, next, _)) => who = next,
                None => return false,
            }
        }
        false
    };
    let led_by_a_child = || {
        let arks_group = stat_ids(proc_root, &ark.to_string()).map(|(_, _, group)| group);
        arks_group != Some(group)
            && stat_ids(proc_root, &group.to_string())
                .is_some_and(|(_, leader_parent, _)| leader_parent == ark)
    };
    (descends() || in_arks_leaf(proc_root, started) || led_by_a_child()).then_some(ark)
}

/// R: the one line a restart that would die with ark is refused with, before anything stops.
fn refuse_dying_line(pid: u32, why: &str) -> String {
    format!(
        "REFUSED: this runs under ark pid {pid}, which would stop it with itself, and no user \
         manager can carry the restart ({why}); the ark keeps running and the landed binary \
         waits; run `epr device supervise` from outside ark"
    )
}

/// R, AE: when `caller` asks in line from under the ark a restart stops ([`under_arks_stop`]),
/// carry the restart in a user unit of its own (`Ok(Some(carried))`, the line and the unit) or
/// refuse before anything stops (`Err(line)`); `Ok(None)` when it restarts in place: the deferred
/// worker always does (AE), and so does a caller ark's stop does not take.
fn carry_from_under_ark(
    proc_root: &Path,
    host: &Host,
    started: &Started,
    caller: Caller,
    own_ticks: Option<u64>,
    args: &[std::ffi::OsString],
) -> Result<Option<Carried>, String> {
    if caller == Caller::Worker {
        return Ok(None);
    }
    let Some(pid) = under_arks_stop(proc_root, started) else {
        return Ok(None);
    };
    carry_unit(host, own_ticks, args, |unit| {
        format!(
            "device ark: this runs under ark pid {pid}, which would stop it with itself; the \
             restart continues in user unit {unit}.service (journalctl --user -u {unit})"
        )
    })
    .map(Some)
    .map_err(|why| refuse_dying_line(pid, &why))
}

/// Hand `args` to a user unit of its own named for this process and its start tick `own_ticks`,
/// running this very epr ([`carry_exe`]): the carried restart and the line `said` says of it, or
/// why it could not be carried (one line).
fn carry_unit(
    host: &Host,
    own_ticks: Option<u64>,
    args: &[std::ffi::OsString],
    said: impl Fn(&str) -> String,
) -> Result<Carried, String> {
    let unit = carry_unit_name(own_ticks)?;
    let env = |key: &str| std::env::var(key).ok();
    own_exe()
        .map_err(|error| format!("this epr cannot name itself: {error}"))
        .and_then(carry_exe)
        .and_then(|exe| {
            let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"));
            scope::restart_unit(host, &unit, &cwd, &exe, args, &env)
        })
        .and_then(|command| {
            let name = format!("{unit}.service");
            let stop = scope::stop_unit(host, &name);
            scope::run_carry(command, stop, &name, scope::CARRY_WAIT)
        })
        .map(|()| Carried {
            line: said(&unit),
            unit: format!("{unit}.service"),
        })
        .map_err(|why| why.replace('\n', " "))
}

/// AK 1, 2: the name the asker starts its unit under and writes in its `carried` row: this
/// process and its start tick `own_ticks`. AB 6: never tick 0; an unreadable tick refuses.
fn carry_unit_name(own_ticks: Option<u64>) -> Result<String, String> {
    let Some(ticks) = own_ticks else {
        return Err(
            "this process's own start tick is unreadable, so the unit could not tell it from a \
             reused pid"
                .into(),
        );
    };
    Ok(restart_unit_name(std::process::id(), ticks))
}

/// Y, AC, AG: a hand unit's arguments (`epr device supervise`): the head judged here, under this
/// trigger, keeping the record's declines; it waits for this process, its asker, by its start
/// tick `own_ticks` (an unreadable tick refuses the carry, never `--wait-start 0`). No `--root`:
/// a child of ark naming one is refused before.
fn hand_unit_args(
    data_root: &Path,
    head_cid: &str,
    trigger: &str,
    handover: bool,
    own_ticks: Option<u64>,
) -> Vec<std::ffi::OsString> {
    let mut args: Vec<std::ffi::OsString> =
        vec!["device".into(), "supervise".into(), "--data-root".into()];
    args.push(data_root.as_os_str().to_owned());
    args.extend([
        "--expect-head".into(),
        head_cid.into(),
        "--carried".into(),
        trigger.into(),
        "--wait-pid".into(),
        std::process::id().to_string().into(),
        "--wait-start".into(),
        own_ticks.unwrap_or_default().to_string().into(),
    ]);
    if handover {
        args.push("--handover".into());
    }
    args
}

/// The `epr bin restart-after` arguments a carried landing or deferral unit shares: it waits
/// for `waited` (a pid and its start tick).
fn restart_after_args(
    checkout: &Path,
    trigger: &str,
    tool: &str,
    landed: Option<&str>,
    (waited, waited_ticks): (u32, u64),
) -> Vec<std::ffi::OsString> {
    let mut args: Vec<std::ffi::OsString> = ["bin", "restart-after", "--tool", tool, "--repo"]
        .into_iter()
        .map(Into::into)
        .collect();
    args.push(checkout.as_os_str().to_owned());
    for (flag, value) in [
        ("--trigger", trigger.to_owned()),
        ("--wait-pid", waited.to_string()),
        ("--wait-start", waited_ticks.to_string()),
    ] {
        args.extend([flag.into(), value.into()]);
    }
    if let Some(cid) = landed {
        args.extend(["--cid".into(), cid.into()]);
    }
    args
}

/// R, AE: a landing unit's arguments: it waits for this process, its asker, by its start tick
/// (AB 6: an unreadable tick refuses the carry, never `--wait-start 0`), and acts only on the
/// head judged here (`--expect-head`).
fn landing_unit_args(
    checkout: &Path,
    trigger: &str,
    tool: &str,
    landed: Option<&str>,
    head_cid: &str,
    own_ticks: Option<u64>,
) -> Vec<std::ffi::OsString> {
    let own = (std::process::id(), own_ticks.unwrap_or_default());
    let mut args = restart_after_args(checkout, trigger, tool, landed, own);
    args.extend(["--expect-head".into(), head_cid.into()]);
    args
}

/// AE 4: a deferral unit's arguments: it waits for `waited` (the pid the follow was told to
/// restart after), and acts only on this deferral's `carried` row (AI 1). AK 2: it is named after
/// its asker, this process, told apart from the pid it waits for (`--asker-pid`,
/// `--asker-start`), so two deferrals waiting for one parent never share a name.
fn deferral_unit_args(
    checkout: &Path,
    trigger: &str,
    tool: &str,
    landed: Option<&str>,
    waited: (u32, u64),
    own_ticks: Option<u64>,
) -> Vec<std::ffi::OsString> {
    let mut args = restart_after_args(checkout, trigger, tool, landed, waited);
    for (flag, value) in [
        ("--asker-pid", std::process::id().to_string()),
        ("--asker-start", own_ticks.unwrap_or_default().to_string()),
    ] {
        args.extend([flag.into(), value.into()]);
    }
    args.push("--carried".into());
    args
}

/// AE 4: a deferral asked from a leaf of the running ark (a bounded child or below it) cannot
/// wait in a worker there: ark kills the leaf when its child exits, and on every stop (s9 run.log,
/// AE step 4). It is carried at the moment it is asked, by a user unit that waits for the pid as
/// a landing's does (`Ok(Some)`), or refused there when no user manager can carry it (`Err`).
/// `Ok(None)` outside such a leaf: the worker waits as before.
fn defer_from_leaf(
    proc_root: &Path,
    host: &Host,
    started: &Started,
    own_ticks: Option<u64>,
    args: &[std::ffi::OsString],
) -> Result<Option<Carried>, String> {
    if !in_arks_leaf(proc_root, started) {
        return Ok(None);
    }
    let pid = started.pid;
    carry_unit(host, own_ticks, args, |unit| {
        format!(
            "device ark: this runs in a leaf of ark pid {pid}, which ark kills when its child \
             exits; the deferred restart waits in user unit {unit}.service (journalctl --user -u \
             {unit})"
        )
    })
    .map(Some)
    .map_err(|why| {
        format!(
            "REFUSED: this runs in a leaf of ark pid {pid}, which ark kills when its child exits, \
             and no user manager can carry the deferred restart ({why}); the ark keeps running \
             and the landed binary waits; run `epr device supervise` from outside ark"
        )
    })
}

/// This epr, as a carried unit is handed it. A test stands another path in on its own thread
/// ([`with_own_exe`]), so the check of what the unit runs can be reached without replacing the
/// test binary.
fn own_exe() -> std::io::Result<PathBuf> {
    #[cfg(test)]
    if let Some(exe) = OWN_EXE.with(|exe| exe.borrow().clone()) {
        return Ok(exe);
    }
    std::env::current_exe()
}

#[cfg(test)]
thread_local! {
    static OWN_EXE: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// Run `f` with [`own_exe`] answering `exe` on this thread.
#[cfg(test)]
fn with_own_exe<T>(exe: PathBuf, f: impl FnOnce() -> T) -> T {
    OWN_EXE.with(|own| *own.borrow_mut() = Some(exe));
    let out = f();
    OWN_EXE.with(|own| *own.borrow_mut() = None);
    out
}

/// AB 3: the binary a carried unit runs, refused when it was replaced since this process
/// started (`/proc/self/exe` then ends in ` (deleted)`) or is no executable file.
fn carry_exe(exe: PathBuf) -> Result<PathBuf, String> {
    use std::os::unix::ffi::OsStrExt;
    if exe.as_os_str().as_bytes().ends_with(b" (deleted)") {
        return Err(format!(
            "this epr ({}) was replaced on disk since it started, so a unit cannot run it",
            exe.display()
        ));
    }
    if !executable(&exe) {
        return Err(format!("{} is not an executable file", exe.display()));
    }
    Ok(exe)
}

/// A restart handed to a user unit: the line said, and the unit that carries it.
#[derive(Debug, PartialEq)]
struct Carried {
    line: String,
    unit: String,
}

/// R, AE, AA: the hand path's carry from under `started`, written down before anything is
/// claimed or stopped: the line to say when a unit carries the restart (`Ok(Some)`), the
/// refusal (`Err`), or `Ok(None)` when it restarts in place.
fn hand_carry(
    proc_root: &Path,
    host: &Host,
    data_root: &Path,
    started: &Started,
    head_cid: &str,
    trigger: &str,
    handover: bool,
) -> Result<Option<String>, String> {
    let canonical = fs::canonicalize(data_root).unwrap_or_else(|_| data_root.to_owned());
    let own_ticks = proc_stat(std::process::id()).map(|(_, ticks)| ticks);
    let args = hand_unit_args(&canonical, head_cid, trigger, handover, own_ticks);
    let carried = carry_from_under_ark(proc_root, host, started, Caller::InLine, own_ticks, &args);
    record_hand_carry(&canonical, trigger, carried)
}

/// AA: the hand path's carry, written down: `carried` naming the unit, or `refused` with the
/// line, before anything stopped. Returns the line to say on success, the refusal on error.
fn record_hand_carry(
    data_root: &Path,
    trigger: &str,
    carried: Result<Option<Carried>, String>,
) -> Result<Option<String>, String> {
    match carried {
        Ok(None) => Ok(None),
        Ok(Some(Carried { line, unit })) => {
            receipt::Row::new(trigger, None, None).record(data_root, "carried", Some(unit), 0);
            Ok(Some(line))
        }
        Err(line) => {
            receipt::Row::new(trigger, None, None).record(
                data_root,
                "refused",
                Some(line.clone()),
                0,
            );
            Err(line)
        }
    }
}

/// `ARK_BIN`, checked before anything is spawned: an executable ELF file. A wrapper script is
/// refused, because the pid that runs it has its interpreter as `/proc/<pid>/exe` and so can
/// never be proven to be ark.
fn explicit_ark(path: PathBuf) -> Outcome<PathBuf> {
    if !executable(&path) {
        return Err(format!(
            "REFUSED: ARK_BIN={} is not an executable file",
            path.display()
        ));
    }
    let mut magic = [0_u8; 4];
    let elf = fs::File::open(&path)
        .and_then(|mut file| std::io::Read::read_exact(&mut file, &mut magic))
        .is_ok()
        && magic == *b"\x7fELF";
    if elf {
        Ok(path)
    } else {
        Err(format!(
            "REFUSED: ARK_BIN={} is not an ELF binary; a wrapper script cannot be proven to be \
             ark (its pid runs the interpreter), so name the ark binary itself",
            path.display()
        ))
    }
}

/// The longest shutdown grace `manifest` declares, in milliseconds.
fn longest_grace(manifest: &RuntimeManifest) -> u64 {
    manifest
        .processes
        .iter()
        .map(|p| p.policy.shutdown.grace_ms)
        .max()
        .unwrap_or(0)
}

/// AL 3: how long a stop that reached ark is waited out, at most: a constant, never a value read
/// from a file a child can write. Once ark is signalled, finishing is the only way the device has
/// an ark again, so the restarter waits for it to be gone up to here, and starts the new one then.
const STOP_BOUND: Duration = Duration::from_secs(MAX_STOP_GRACE.as_secs() + STOP_MARGIN.as_secs());

/// The estimate of a stop: the longest declared grace (clamped to [`MAX_STOP_GRACE`]), plus
/// [`STOP_MARGIN`]. Past it a stop says it is still waiting; it never ends the wait
/// ([`STOP_BOUND`] does).
fn stop_wait(grace_ms: u64) -> Duration {
    Duration::from_millis(grace_ms).min(MAX_STOP_GRACE) + STOP_MARGIN
}

/// When a stop of the ark at `data_root` is past its estimate: [`stop_wait`] of the longest grace
/// `manifest.json` declares, a grace above [`MAX_STOP_GRACE`] read as the bound (AV). It only
/// says when a still-waiting line is due; a child of the same uid can rewrite that file, so it
/// never shortens the wait.
fn stop_estimate(data_root: &Path) -> Duration {
    let grace = fs::read_to_string(data_root.join("manifest.json"))
        .ok()
        .and_then(|text| RuntimeManifest::from_json(&text).ok())
        .map_or(20_000, |m| longest_grace(&m));
    stop_wait(grace)
}

/// Stop the ark `started` records: SIGTERM, then wait for it to be gone, up to [`STOP_BOUND`],
/// saying past the declared estimate ([`stop_wait`]) that it is still waiting. It never
/// escalates: an ark that will not stop is reported, because killing it would orphan the
/// children it is still stopping. The SIGTERM, once sent, is written into `stopped` (AM). (`scope::stop_started`, which stops a fresh
/// spawn that is not yet an ark, does escalate to its process group.)
///
/// The signal goes only to a pid proven to be this data root's ark, through a pidfd opened
/// before the proof, so the process proven is the process signalled; where no pidfd can be had
/// (ENOSYS, EPERM) the same proofs run and the signal goes by pid, said once. Anything else at
/// that pid is refused in one line and nothing is signalled. This guards against a corrupted or
/// stale record and a child's mistake; it is not a security boundary (whoever can write
/// `supervise.json` can already stop ark).
fn stop_ark(data_root: &Path, started: &Started, stopped: &mut StopRecord) -> Outcome<()> {
    stop_ark_by(
        data_root,
        started,
        open_pidfd,
        &mut |line| say!("{line}"),
        stop_bound(),
        stopped,
    )
}

/// [`STOP_BOUND`]; a test build alone may shorten it on its own thread ([`with_stop_bound`]),
/// so a restart path that reaches the bound can be driven whole in seconds. Never read from a
/// file or the environment.
fn stop_bound() -> Duration {
    #[cfg(test)]
    if let Some(bound) = TEST_STOP_BOUND.with(std::cell::Cell::get) {
        return bound;
    }
    STOP_BOUND
}

#[cfg(test)]
thread_local! {
    static TEST_STOP_BOUND: std::cell::Cell<Option<Duration>> = const { std::cell::Cell::new(None) };
}

/// Run `f` with [`stop_bound`] answering `bound` on this thread.
#[cfg(test)]
fn with_stop_bound<T>(bound: Duration, f: impl FnOnce() -> T) -> T {
    TEST_STOP_BOUND.with(|own| own.set(Some(bound)));
    let out = f();
    TEST_STOP_BOUND.with(|own| own.set(None));
    out
}

/// `pidfd_open(pid, 0)`, owned.
fn open_pidfd(pid: libc::pid_t) -> std::io::Result<std::os::fd::OwnedFd> {
    use std::os::fd::FromRawFd;
    // SAFETY: plain integers; a pidfd names one process for as long as it is held.
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    let fd = i32::try_from(fd).map_err(std::io::Error::other)?;
    // SAFETY: `fd` was just returned by pidfd_open and is owned here alone.
    Ok(unsafe { std::os::fd::OwnedFd::from_raw_fd(fd) })
}

/// [`stop_ark`] with the pidfd open given (`open`, so a test can make it fail), each line it
/// says handed to `note`, and the bound given (so a test takes seconds; [`stop_ark`] passes
/// [`STOP_BOUND`]).
fn stop_ark_by(
    data_root: &Path,
    started: &Started,
    open: fn(libc::pid_t) -> std::io::Result<std::os::fd::OwnedFd>,
    note: &mut dyn FnMut(&str),
    bound: Duration,
    stopped: &mut StopRecord,
) -> Outcome<()> {
    let estimate = stop_estimate(data_root);
    let pid = libc::pid_t::try_from(started.pid).map_err(|e| e.to_string())?;
    use std::os::fd::AsRawFd;
    // A pidfd names one process for as long as it is held, so the checks below are about the
    // process the signal reaches.
    // V: where no pidfd can be had (ENOSYS: an older kernel; EPERM: a seccomp or LSM policy),
    // the same proofs run and the signal goes by pid, said once. Between the proofs and a kill
    // by pid the pid could in principle be recycled; the start tick is read again right before
    // the kill to keep that window as small as a pid allows.
    let fd = match open(pid) {
        Ok(fd) => Ok(fd),
        Err(error) if error.raw_os_error() == Some(libc::ESRCH) => return Ok(()),
        Err(error) if matches!(error.raw_os_error(), Some(libc::ENOSYS | libc::EPERM)) => {
            Err(error)
        }
        Err(error) => return Err(format!("opening ark pid {}: {error}", started.pid)),
    };
    if !is_same_process(started.pid, started.start_ticks) {
        // Gone (or recycled) since the record was read: nothing of ours to stop.
        return Ok(());
    }
    if !is_this_ark(data_root, started) {
        return Err(refuse_foreign(
            data_root,
            started.pid,
            &what_runs(started.pid),
        ));
    }
    let sent = match &fd {
        // SAFETY: a valid pidfd, a signal number, and no siginfo.
        Ok(fd) => unsafe {
            libc::syscall(
                libc::SYS_pidfd_send_signal,
                fd.as_raw_fd(),
                libc::SIGTERM,
                std::ptr::null::<libc::siginfo_t>(),
                0,
            )
        },
        Err(_) if !is_same_process(started.pid, started.start_ticks) => return Ok(()),
        Err(error) => {
            note(&format!(
                "device ark: no pidfd could be had for ark pid {} ({error}); the stop signal \
                 went by pid, after the same proofs (start tick, executable, arguments)",
                started.pid
            ));
            // SAFETY: a pid just proven to be this ark at its recorded start tick, and a signal.
            libc::c_long::from(unsafe { libc::kill(pid, libc::SIGTERM) })
        }
    };
    if sent != 0 {
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() != Some(libc::ESRCH) {
            return Err(format!("signalling ark pid {}: {error}", started.pid));
        }
    } else {
        // AM: the stop reached ark; the caller's record says so.
        stopped.sent(Signalled::Ark {
            pid: started.pid,
            start_ticks: started.start_ticks,
        });
    }
    let begun = Instant::now();
    let mut due = estimate;
    while is_same_process(started.pid, started.start_ticks) {
        let waited = begun.elapsed();
        if waited >= bound {
            // AL 4: something was stopped, so this is no refusal; the cure stays.
            return Err(format!(
                "ark pid {} was signalled and still runs {}s after its stop; not starting a \
                 second ark beside it — wait for pid {} to exit (never kill it), then rerun \
                 `epr device supervise`",
                started.pid,
                waited.as_secs(),
                started.pid
            ));
        }
        if waited >= due {
            note(&format!(
                "device ark: still waiting for ark pid {} to stop, {}s so far (its declared \
                 grace says {}s; this waits up to {}s)",
                started.pid,
                waited.as_secs(),
                estimate.as_secs(),
                bound.as_secs()
            ));
            due = due.saturating_add(estimate);
        }
        thread::sleep(Duration::from_millis(100));
    }
    // The record stays: `running` reads it as stopped (the pid no longer matches its start
    // tick), and `recorded_ark` still finds the ark this device chose after a clean stop.
    Ok(())
}

/// The ark `supervise` started for this data root, when it is still that process.
fn running(data_root: &Path) -> Outcome<Option<Started>> {
    Ok(read_record(data_root)?.filter(|started| {
        is_same_process(started.pid, started.start_ticks) && is_this_ark(data_root, started)
    }))
}

/// The record in `supervise.json`, as written, whatever runs at its pid now.
fn read_record(data_root: &Path) -> Outcome<Option<Started>> {
    let path = data_root.join("supervise.json");
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// Whether the recorded pid runs this data root's ark: `/proc/<pid>/exe` is the recorded ark
/// (or that file since replaced, `<ark> (deleted)`), and its arguments are
/// `run --manifest <data_root>/manifest.json --berth <data_root>/berth.json`. A guard against a
/// corrupted or stale record and a child's mistake, not a security boundary.
fn is_this_ark(data_root: &Path, started: &Started) -> bool {
    use std::os::unix::ffi::OsStrExt;
    if !runs_recorded_ark(started) {
        return false;
    }
    let Ok(cmdline) = fs::read(format!("/proc/{}/cmdline", started.pid)) else {
        return false;
    };
    let args: Vec<&[u8]> = cmdline
        .strip_suffix(b"\0")
        .unwrap_or(&cmdline)
        .split(|b| *b == 0)
        .skip(1)
        .collect();
    let same = |arg: &[u8], path: PathBuf| {
        let arg = Path::new(std::ffi::OsStr::from_bytes(arg));
        arg == path
            || matches!(
                (fs::canonicalize(arg), fs::canonicalize(&path)),
                (Ok(a), Ok(b)) if a == b
            )
    };
    matches!(
        args.as_slice(),
        [run, manifest_flag, manifest, berth_flag, berth]
            if *run == b"run"
                && *manifest_flag == b"--manifest"
                && *berth_flag == b"--berth"
                && same(manifest, data_root.join("manifest.json"))
                && same(berth, data_root.join("berth.json"))
    )
}

/// T: what `/proc/<pid>/exe` reads for a pid just proven ark, without a ` (deleted)` suffix.
fn proven_exe(pid: u32) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    let exe = fs::read_link(format!("/proc/{pid}/exe")).ok()?;
    let bytes = exe.as_os_str().as_bytes();
    Some(match bytes.strip_suffix(b" (deleted)") {
        Some(stripped) => PathBuf::from(std::ffi::OsStr::from_bytes(stripped)),
        None => exe,
    })
}

/// T: the recorded pid runs the ark its start proved: exactly the exe read then (or it
/// ` (deleted)`). An older record, with no exe, proves by the ark path as before, or by the
/// raw recorded path.
fn runs_recorded_ark(started: &Started) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(exe) = fs::read_link(format!("/proc/{}/exe", started.pid)) else {
        return false;
    };
    let exe = exe.as_os_str().as_bytes();
    let same = |want: &Path| {
        let want = want.as_os_str().as_bytes();
        exe == want || exe.strip_suffix(b" (deleted)") == Some(want)
    };
    match &started.exe {
        Some(recorded) => same(recorded),
        None => scope::runs_binary(started.pid, &started.ark) || same(&started.ark),
    }
}

/// What `pid` runs, for a person: its exe and its arguments.
fn what_runs(pid: u32) -> String {
    let exe = fs::read_link(format!("/proc/{pid}/exe")).map_or_else(
        |_| "an unreadable executable".to_owned(),
        |exe| exe.display().to_string(),
    );
    let args = fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
    let args: Vec<String> = args
        .split(|b| *b == 0)
        .skip(1)
        .filter(|arg| !arg.is_empty())
        .map(|arg| String::from_utf8_lossy(arg).into_owned())
        .collect();
    if args.is_empty() {
        exe
    } else {
        format!("{exe} {}", args.join(" "))
    }
}

/// A recorded pid alive at its recorded start tick that is not this data root's ark.
fn foreign_record(data_root: &Path) -> Option<(u32, String)> {
    let started = read_record(data_root).ok()??;
    (is_same_process(started.pid, started.start_ticks) && !is_this_ark(data_root, &started))
        .then(|| (started.pid, what_runs(started.pid)))
}

/// The one line that refuses to signal a recorded pid that is not ark.
fn refuse_foreign(data_root: &Path, pid: u32, runs: &str) -> String {
    format!(
        "REFUSED: pid {pid} recorded in {} runs {runs}, not the ark for this data root; nothing \
         was signalled",
        data_root.join("supervise.json").display()
    )
}

pub(crate) fn read_status(data_root: &Path, head: &RuntimeManifest) -> Outcome<Status> {
    let head_cid = head.cid().map_err(|e| e.to_string())?;
    let started = running(data_root)?;
    let (passport, passport_error) = match load_passport(data_root) {
        Ok(passport) => (passport, None),
        Err(error) => (None, Some(error)),
    };
    let processes = match (&started, &passport) {
        (Some(_), Some(passport)) => passport
            .processes
            .iter()
            .map(|p| ChildStatus {
                name: p.name.clone(),
                pid: p.pid,
                ready: p.ready,
                deaths_in_window: p.deaths_in_window,
            })
            .collect(),
        _ => Vec::new(),
    };
    let witnesses = fs::read_dir(data_root.join("ark/witnesses"))
        .map(|dir| {
            dir.filter_map(Result::ok)
                .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
                .count()
        })
        .unwrap_or(0);
    Ok(Status {
        data_root: data_root.to_owned(),
        running: started.is_some(),
        pid: started.as_ref().map(|s| s.pid),
        current: started.as_ref().is_some_and(|s| s.manifest_cid == head_cid),
        scoped: started.as_ref().is_some_and(|s| s.scoped),
        declined: started.as_ref().map(|s| describe(s.declined())),
        manifest_cid: started.map(|s| s.manifest_cid),
        declares_processes: !head.processes.is_empty(),
        head_cid,
        incarnation: passport.map(|p| p.incarnation),
        witnesses,
        processes,
        passport_error,
    })
}

fn print_status(status: &Status) {
    print!("{}", status_text(status));
}

/// What `--status` prints, one line per fact.
fn status_text(status: &Status) -> String {
    let mut out = String::new();
    macro_rules! println {
        ($($arg:tt)*) => {{
            out.push_str(&format!($($arg)*));
            out.push('\n');
        }};
    }
    if let Some(error) = &status.passport_error {
        match status.pid {
            Some(pid) if status.running => println!(
                "device ark: running pid {pid} (proven ark), {}, started with {}",
                if status.scoped {
                    "scoped"
                } else {
                    "not scoped"
                },
                status.declined.as_deref().unwrap_or("-")
            ),
            _ => println!("device ark: no ark runs for this data root"),
        }
        println!("device ark: {error}");
        return out;
    }
    if !status.running {
        println!(
            "device ark: stopped (head {}{})",
            status.head_cid,
            if status.declares_processes {
                ""
            } else {
                ", which declares no process"
            }
        );
        return out;
    }
    println!(
        "device ark: running pid {} incarnation {} — manifest {} {} (head {})",
        status.pid.unwrap_or_default(),
        status
            .incarnation
            .map_or_else(|| "-".into(), |i| i.to_string()),
        status.manifest_cid.as_deref().unwrap_or("-"),
        if status.current { "current" } else { "STALE" },
        status.head_cid
    );
    println!(
        "  scoped: {}",
        if status.scoped {
            "yes (a delegated scope of its own)"
        } else {
            "no (where supervise ran)"
        }
    );
    for child in &status.processes {
        println!(
            "  {}: {} pid {} deaths-in-window {}",
            child.name,
            if child.ready { "ready" } else { "not ready" },
            child.pid.map_or_else(|| "-".into(), |p| p.to_string()),
            child.deaths_in_window
        );
    }
    println!(
        "  witnesses: {} (ark witness ls --berth {})",
        status.witnesses,
        status.data_root.join("berth.json").display()
    );
    out
}

/// Use the same sole-failure rule as the watcher. Missing evidence, revocation
/// and unrelated commands must not turn into an instruction to renew a grant.
fn expired_watch_grant(
    argv: &[String],
    audit: impl FnOnce(&str) -> Option<Vec<GrantCheck>>,
) -> Option<&str> {
    if argv.get(1..4)? != ["flow", "carry", "watch"] {
        return None;
    }
    let mut grants = argv[4..].windows(2).filter(|pair| pair[0] == "--grant");
    let cid = grants.next()?[1].as_str();
    if grants.next().is_some() {
        return None;
    }
    let checks = audit(cid)?;
    let mut failures = checks.iter().filter(|check| !check.passed);
    let failure = failures.next()?;
    (failure.check == "grant has not expired"
        && failure.basis == GrantCheckBasis::Content
        && failures.next().is_none())
    .then_some(cid)
}

/// The arrival line: running at the head with every child ready, or a cure. Never refused —
/// the device works without a supervisor; it only loses restart and witnessed deaths.
pub(crate) fn check(checkout: &Path, diagnose: bool) -> (bool, String, Option<String>) {
    let cure = Some("epr device supervise".to_owned());
    let head = match super::declaration::store(None, None, None)
        .and_then(|s| s.read().map_err(|e| e.to_string()))
    {
        Ok(head) => head,
        Err(error) => return (false, format!("device manifest unreadable: {error}"), cure),
    };
    let status = match read_status(&default_data_root(checkout), &head) {
        Ok(status) => status,
        Err(error) => return (false, error, cure),
    };
    // The way out is in the line itself; no cure names a command that refuses on this passport.
    if let Some(error) = status.passport_error {
        return (false, error, None);
    }
    if !status.declares_processes && !status.running {
        return (
            true,
            "the head declares no process to supervise".into(),
            None,
        );
    }
    if !status.running {
        return (
            false,
            format!("no device ark runs head {}", status.head_cid),
            cure,
        );
    }
    if !status.current {
        return (
            false,
            format!(
                "ark runs {}; head is {}",
                status.manifest_cid.as_deref().unwrap_or("-"),
                status.head_cid
            ),
            cure,
        );
    }
    // A child declared without a ready line makes no readiness claim, so ark never marks it
    // ready; it counts as waiting only while it has no live process.
    let claims_readiness = |name: &str| {
        head.processes
            .iter()
            .any(|child| child.name == name && !child.readiness.is_empty())
    };
    let waiting: Vec<_> = status
        .processes
        .iter()
        .filter(|p| {
            if claims_readiness(&p.name) {
                !p.ready
            } else {
                p.pid.is_none()
            }
        })
        .map(|p| p.name.as_str())
        .collect();
    if !waiting.is_empty() {
        // The peer restart check also asks about readiness. Audit the binding only
        // for the supervisor's own status line, against the served checkout.
        let expired = head
            .processes
            .iter()
            .find(|p| diagnose && p.name == "carry-watch" && waiting.contains(&"carry-watch"))
            .and_then(|child| {
                expired_watch_grant(&child.argv, |cid| {
                    verify_grant(&main_checkout(checkout), VerifyTarget::Commitment(cid))
                        .ok()
                        .map(|audit| audit.checks)
                })
            });
        if let Some(cid) = expired {
            let cure = "Check for a replacement Commitment on this device. If needed, have the \
                        steward renew grantsCarry in a local Claude Code session. Redeclare \
                        carry-watch with the verified Commitment and run epr device supervise.";
            return (
                false,
                format!(
                    "not ready: {} (carry-watch grant expired: {cid})",
                    waiting.join(", ")
                ),
                Some(cure.into()),
            );
        }
        return (
            false,
            format!("not ready: {}", waiting.join(", ")),
            Some("epr device supervise --status".into()),
        );
    }
    (
        true,
        format!(
            "ark pid {} at head {}, {} ready",
            status.pid.unwrap_or_default(),
            status.head_cid,
            status.processes.len()
        ),
        None,
    )
}

/// Ark's passport, `None` only when there is none. A passport that is present but cannot be read
/// or parsed is an error, never an absent passport: reading it as absent would hide a child ark
/// still runs (an orphan, a stale binary) behind "no live child".
fn load_passport(data_root: &Path) -> Outcome<Option<Passport>> {
    let path = data_root.join("ark/passport.json");
    let ark = || running(data_root).ok().flatten().map(|started| started.pid);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(unreadable_passport(&path, &e.to_string(), ark())),
    };
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|e| unreadable_passport(&path, &e.to_string(), ark()))
}

/// The one line for a passport that is present and unreadable.
fn unreadable_passport(path: &Path, error: &str, ark: Option<u32>) -> String {
    let path = path.display();
    match ark {
        Some(pid) => format!(
            "REFUSED: {path} is present but unreadable ({error}); ark pid {pid} runs for this data \
             root and rewrites its passport itself, so it was left alone and nothing was stopped"
        ),
        None => format!(
            "REFUSED: {path} is present but unreadable ({error}); no ark runs for this data root. \
             Way out: check that no ark and none of its children run for this data root, move \
             the file aside and keep it (mv {path} {path}.unreadable), then run `epr device \
             supervise` again; the incarnation count starts again"
        ),
    }
}

/// Incarnation is monotone across restarts. A passport that exists but cannot say its count
/// fails closed: substituting 0 would rewind what the spool remembers.
fn carried_incarnation(data_root: &Path) -> Outcome<u64> {
    let path = data_root.join("ark/passport.json");
    match fs::read(&path) {
        Ok(bytes) => serde_json::from_slice::<Passport>(&bytes)
            .map(|p| p.incarnation)
            .map_err(|e| unreadable_passport(&path, &e.to_string(), None)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(0),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// A child named in the passport that is still the process the passport started.
fn live_orphan(data_root: &Path) -> Outcome<Option<(String, u32)>> {
    let Some(passport) = load_passport(data_root)? else {
        return Ok(None);
    };
    Ok(passport.processes.into_iter().find_map(|p| {
        let pid = p.pid?;
        let started = p.started_at_epoch_ms?;
        let actual = proc_started_epoch_ms(pid)?;
        (actual.abs_diff(started) <= START_TOLERANCE_MS).then_some((p.name, pid))
    }))
}

/// Every live `ark run … --berth <berth>` on this host, whoever started it.
fn arks_for(berth: &Path) -> Vec<u32> {
    let want = berth.as_os_str().as_encoded_bytes();
    let Ok(entries) = fs::read_dir("/proc") else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().to_str()?.parse::<u32>().ok())
        .filter(|pid| {
            let Ok(cmdline) = fs::read(format!("/proc/{pid}/cmdline")) else {
                return false;
            };
            let args: Vec<&[u8]> = cmdline.split(|b| *b == 0).collect();
            args.iter().any(|a| *a == b"run")
                && args.windows(2).any(|w| w[0] == b"--berth" && w[1] == want)
                && proc_stat(*pid).is_some_and(|(state, _)| state != 'Z')
        })
        .collect()
}

/// `(state, start ticks)` from `/proc/<pid>/stat`, past the parenthesised command name.
fn proc_stat(pid: u32) -> Option<(char, u64)> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let rest = stat.get(stat.rfind(')')? + 2..)?;
    let fields: Vec<&str> = rest.split_whitespace().collect();
    Some((
        fields.first()?.chars().next()?,
        fields.get(19)?.parse().ok()?,
    ))
}

/// The start tick of a started ark that may be recorded: a pid that is gone, or that has exited
/// and only waits to be reaped (state `Z`), is no running ark.
fn recordable_ticks(pid: u32) -> Outcome<u64> {
    match proc_stat(pid) {
        Some(('Z', _)) => Err(format!("ark pid {pid} exited before it could be recorded")),
        Some((_, ticks)) => Ok(ticks),
        None => Err(format!(
            "ark pid {pid} vanished before it could be recorded"
        )),
    }
}

/// The parent pid from `/proc/<pid>/stat`, for a process that is not a zombie.
fn proc_ppid(pid: u32) -> Option<u32> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let rest = stat.get(stat.rfind(')')? + 2..)?;
    let mut fields = rest.split_whitespace();
    let state = fields.next()?;
    (state != "Z").then_some(())?;
    fields.next()?.parse().ok()
}

/// Whether `pid` is `ancestor`'s child or a descendant of one (a child may hand its lock to a
/// worker it forked), walking at most a few parents.
fn descends_from(pid: u32, ancestor: u32) -> bool {
    let mut current = pid;
    for _ in 0..8 {
        match proc_ppid(current) {
            Some(parent) if parent == ancestor => return true,
            Some(parent) if parent > 1 => current = parent,
            _ => return false,
        }
    }
    false
}

fn is_same_process(pid: u32, start_ticks: u64) -> bool {
    proc_stat(pid).is_some_and(|(state, ticks)| state != 'Z' && ticks == start_ticks)
}

fn proc_started_epoch_ms(pid: u32) -> Option<u64> {
    let (state, ticks) = proc_stat(pid)?;
    if state == 'Z' {
        return None;
    }
    let boot_s: u64 = fs::read_to_string("/proc/stat")
        .ok()?
        .lines()
        .find_map(|line| line.strip_prefix("btime ")?.trim().parse().ok())?;
    // SAFETY: `sysconf` reads a constant of the running kernel and has no preconditions.
    let hz = u64::try_from(unsafe { libc::sysconf(libc::_SC_CLK_TCK) }).ok()?;
    (hz > 0).then(|| boot_s * 1000 + ticks * 1000 / hz)
}

fn epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

fn executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// The ark this data root last started, while that file is still executable. It is read
/// whether or not that ark still runs: a follow driven by a hook carries no `ARK_BIN`, and the
/// ark a steward chose once must not silently fall back to an older pool build.
fn recorded_ark(data_root: &Path) -> Option<PathBuf> {
    let bytes = fs::read(data_root.join("supervise.json")).ok()?;
    let started: Started = serde_json::from_slice(&bytes).ok()?;
    executable(&started.ark).then_some(started.ark)
}

/// `ARK_BIN`, else the ark this data root last started (see [`recorded_ark`]), else the pool
/// slot `hc-mesh.sh` prefers, else `ark` on PATH — with the name of the rule that chose it.
fn ark_bin(data_root: &Path) -> Outcome<(PathBuf, &'static str)> {
    ark_bin_from(data_root, std::env::var_os("ARK_BIN"))
}

/// [`ark_bin`] with `ARK_BIN`'s value given (`None` or empty: as if unset).
fn ark_bin_from(
    data_root: &Path,
    explicit: Option<std::ffi::OsString>,
) -> Outcome<(PathBuf, &'static str)> {
    if let Some(explicit) = explicit.filter(|v| !v.is_empty()) {
        return explicit_ark(PathBuf::from(explicit)).map(|path| (path, "ARK_BIN"));
    }
    if let Some(recorded) = recorded_ark(data_root) {
        return Ok((recorded, "recorded in supervise.json"));
    }
    let pool = ark_pool_slot();
    if let Some(pool) = pool.as_ref().filter(|pool| executable(pool)) {
        return Ok((pool.clone(), "cargo pool slot"));
    }
    std::env::var_os("PATH")
        .into_iter()
        .flat_map(|path| std::env::split_paths(&path).collect::<Vec<_>>())
        .map(|dir| dir.join("ark"))
        .find(|p| executable(p))
        .map(|path| (path, "PATH"))
        .ok_or_else(|| {
            let target = pool.as_ref().map_or_else(
                || "<target dir>".to_owned(),
                |slot| slot.display().to_string().trim_end_matches("/debug/ark").to_owned(),
            );
            format!(
                "REFUSED: no ark binary — use the toolchain pinned in genesis/agentic/pool-policy.json \
                 to run `(cd elohim && CARGO_TARGET_DIR={target} RUSTFLAGS= cargo build -p elohim-ark)`, \
                 or set ARK_BIN"
            )
        })
}

/// The berth script that holds the daemon lease: `EPR_BERTH_BIN` (empty = none), else the
/// checkout's own. A device without one supervises unleased (local-first).
fn lease_tool(checkout: &Path) -> Option<PathBuf> {
    match std::env::var_os("EPR_BERTH_BIN") {
        Some(value) if value.is_empty() => None,
        Some(value) => Some(PathBuf::from(value)),
        None => Some(checkout.join("genesis/agentic/bin/berth")).filter(|p| p.is_file()),
    }
}

/// Exit 0 holds or renews the lease; exit 4 (no session) proceeds unleased as `just mesh
/// start` does; any other code is a refusal. Returns whether a lease is now held.
fn claim_lease(berth: Option<&Path>, head_cid: &str) -> Outcome<bool> {
    let Some(berth) = berth else {
        say!("device ark: no berth on this device; supervising unleased");
        return Ok(false);
    };
    let output = Command::new(berth)
        .args(["claim", LEASE, "--class", LEASE, "--note"])
        .arg(format!("epr device supervise {head_cid}"))
        .output()
        .map_err(|e| format!("{}: {e}", berth.display()))?;
    match output.status.code() {
        Some(0) => Ok(true),
        Some(4) => {
            say!("device ark: no berth session resolvable; supervising unleased");
            Ok(false)
        }
        code => Err(format!(
            "{}{}",
            String::from_utf8_lossy(&output.stderr).trim(),
            code.map_or_else(String::new, |c| format!(" (berth exit {c})"))
        )),
    }
}

fn release_lease(berth: Option<&Path>) {
    if let Some(berth) = berth {
        let _ = Command::new(berth)
            .args(["release", LEASE])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

fn here_checkout() -> PathBuf {
    let here = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let checkout = crate::git::checkout(&here).unwrap_or(here);
    main_checkout(&checkout)
}

pub(crate) fn default_data_root(checkout: &Path) -> PathBuf {
    main_checkout(checkout).join(DATA_REL)
}

/// A linked worktree's main checkout (the same rule as `berth`'s `main_checkout`): one device,
/// one ark, whichever worktree asks. A submodule or separate git dir keeps its own root.
fn main_checkout(root: &Path) -> PathBuf {
    let resolve = || -> Option<PathBuf> {
        let marker = fs::read_to_string(root.join(".git")).ok()?;
        let git_dir = root.join(marker.trim().strip_prefix("gitdir: ")?);
        let common = fs::read_to_string(git_dir.join("commondir")).ok()?;
        let common = fs::canonicalize(git_dir.join(common.trim())).ok()?;
        (common.file_name()? == ".git" && common.is_dir())
            .then(|| common.parent().map(Path::to_owned))
            .flatten()
    };
    resolve().unwrap_or_else(|| root.to_owned())
}

fn create_private_dir(path: &Path) -> Outcome<()> {
    use std::os::unix::fs::DirBuilderExt;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
        .map_err(|e| format!("{}: {e}", path.display()))
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Outcome<()> {
    let dir = path.parent().ok_or("a record path has no directory")?;
    let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    file.write_all(bytes).map_err(|e| e.to_string())?;
    file.persist(path)
        .map(|_| ())
        .map_err(|e| format!("{}: {e}", path.display()))
}

fn tail(path: &Path, lines: usize) -> String {
    let text = fs::read_to_string(path).unwrap_or_default();
    let all: Vec<&str> = text.lines().collect();
    all[all.len().saturating_sub(lines)..].join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use crate::fork_test::park_child_before_exec;

    fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
        let path = dir.join(name);
        crate::fork_test::write_executable(&path, &format!("#!/bin/sh\n{body}\n"));
        path
    }

    /// A stand-in `systemd-run`: a copy of `/bin/sh` under that name (so `/proc/<pid>/exe` is
    /// the copy, never `/bin/sh`), given `-c <body>` before ark. `exec "$0" "$@"` in the body
    /// execs ark in the same pid, as `systemd-run --scope` does.
    fn stand_in_scope(dir: &Path, body: &str) -> Scope {
        let systemd_run = dir.join("systemd-run");
        fs::copy("/bin/sh", &systemd_run).unwrap();
        crate::fork_test::settle_exec(&systemd_run, &["-c", ":"]);
        Scope {
            systemd_run,
            args: vec!["-c".into(), body.into()],
            runtime_dir: scope::runtime_dir_of(4242),
        }
    }

    #[test]
    fn the_scoped_command_is_systemd_run_execing_ark_with_the_supervise_environment() {
        let dir = tempfile::tempdir().unwrap();
        let (manifest, berth, log) = (
            dir.path().join("manifest.json"),
            dir.path().join("berth.json"),
            dir.path().join("ark.log"),
        );
        let ark = Path::new("/opt/ark");
        let scope = Scope {
            systemd_run: PathBuf::from("/usr/bin/systemd-run"),
            args: ["--user", "--scope", "--description", "ark for d", "--"]
                .map(std::ffi::OsString::from)
                .to_vec(),
            runtime_dir: PathBuf::from("/run/user/4242"),
        };
        let scoped = ark_command(
            ark,
            Some(&scope),
            false,
            &manifest,
            &berth,
            dir.path(),
            &log,
        )
        .unwrap();
        let plain = ark_command(ark, None, false, &manifest, &berth, dir.path(), &log).unwrap();
        let args = |c: &Command| -> Vec<String> {
            c.get_args()
                .map(|a| a.to_string_lossy().into_owned())
                .collect()
        };
        assert_eq!(scoped.get_program(), "/usr/bin/systemd-run");
        assert_eq!(plain.get_program(), ark);
        let run = vec![
            "run".to_owned(),
            "--manifest".to_owned(),
            manifest.display().to_string(),
            "--berth".to_owned(),
            berth.display().to_string(),
        ];
        let mut wrapped: Vec<String> = ["--user", "--scope", "--description", "ark for d", "--"]
            .map(str::to_owned)
            .to_vec();
        wrapped.push("/opt/ark".to_owned());
        wrapped.extend(run.clone());
        assert_eq!(args(&scoped), wrapped);
        assert_eq!(args(&plain), run);
        for command in [&scoped, &plain] {
            let envs: Vec<_> = command.get_envs().collect();
            assert!(envs.contains(&(
                std::ffi::OsStr::new("EPR_BIN_TOOLS"),
                Some(manifest.as_os_str())
            )));
            assert!(envs.contains(&(std::ffi::OsStr::new("EPR_BIN"), None)));
            assert!(envs.contains(&(std::ffi::OsStr::new("ARK_BIN"), None)));
            assert_eq!(command.get_current_dir(), Some(dir.path()));
        }
        // L: systemd-run reaches the manager by the derived runtime directory alone; a plain
        // start leaves both variables as supervise has them.
        let manager = |command: &Command, key: &str| {
            command
                .get_envs()
                .find(|(k, _)| *k == std::ffi::OsStr::new(key))
                .map(|(_, value)| value.map(|v| v.to_string_lossy().into_owned()))
        };
        assert_eq!(
            manager(&scoped, "XDG_RUNTIME_DIR"),
            Some(Some("/run/user/4242".to_owned()))
        );
        assert_eq!(manager(&scoped, "DBUS_SESSION_BUS_ADDRESS"), Some(None));
        assert_eq!(manager(&plain, "XDG_RUNTIME_DIR"), None);
        assert_eq!(manager(&plain, "DBUS_SESSION_BUS_ADDRESS"), None);
    }

    /// W6: `start_ark` derives "replaces a scoped ark" from the previous record's `scoped`, and
    /// only from it: a scoped previous ark yields the second line, an unscoped one or none does
    /// not.
    #[test]
    fn start_ark_says_it_replaces_a_scoped_ark_only_from_the_previous_record() {
        for previous_scoped in [Some(true), Some(false), None] {
            let fixture = fixture(RECORDING_ARK);
            let previous = previous_scoped.map(|scoped| Started {
                scoped,
                ..Started::default()
            });
            let mut said = Vec::new();
            let started = start_ark(
                &mut said,
                &fixture.data_root,
                &fixture.head,
                &fixture.head_cid,
                &fixture.ark,
                StartPlan {
                    scope: Err("no systemd user manager here".to_owned()),
                    decline: Decline::default(),
                },
                previous.as_ref(),
            )
            .unwrap();
            let said = String::from_utf8(said).unwrap();
            assert_eq!(
                said.contains("the ark this start replaces ran in a scope of its own"),
                previous_scoped == Some(true),
                "{previous_scoped:?}: {said}"
            );
            let cgroup = ark_cgroup(&fixture.data_root);
            stop_and_see_gone(&fixture, &started, &cgroup, false);
        }
    }

    /// L: a start records whether ark runs in a scope of its own, `--status` reads it, and a
    /// start that comes up unscoped where the ark it replaces was scoped says so, and why, in a
    /// line of its own (not the dropped-decline line).
    #[test]
    fn a_restart_that_comes_up_unscoped_after_a_scoped_ark_says_so_and_why() {
        for replaces_scoped in [true, false] {
            let fixture = fixture(RECORDING_ARK);
            let mut said = Vec::new();
            let started = start_ark_in(
                &mut said,
                &fixture.data_root,
                &fixture.head,
                &fixture.head_cid,
                &fixture.ark,
                StartPlan {
                    scope: Err("no systemd user manager here".to_owned()),
                    decline: Decline::default(),
                },
                replaces_scoped,
            )
            .unwrap();
            assert!(!started.scoped);
            let recorded: Started = serde_json::from_slice(
                &fs::read(fixture.data_root.join("supervise.json")).unwrap(),
            )
            .unwrap();
            assert!(!recorded.scoped);
            let status = read_status(&fixture.data_root, &fixture.head).unwrap();
            assert!(status.running && !status.scoped);
            let json = serde_json::to_value(&status).unwrap();
            assert_eq!(json["scoped"], false);
            let said = String::from_utf8(said).unwrap();
            let lines: Vec<&str> = said.lines().collect();
            assert_eq!(
                lines[0],
                "device ark: ark runs without a cgroup of its own (no systemd user manager here)"
            );
            if replaces_scoped {
                assert_eq!(
                    lines.get(1).copied(),
                    Some(
                        "device ark: the ark this start replaces ran in a scope of its own; this \
                         one runs without one (no systemd user manager here)"
                    ),
                    "{said}"
                );
            }
            assert_eq!(lines.len(), if replaces_scoped { 2 } else { 1 }, "{said}");
            let cgroup = ark_cgroup(&fixture.data_root);
            stop_and_see_gone(&fixture, &started, &cgroup, false);
        }
        let old: Started = serde_json::from_str(
            r#"{"pid":1,"startTicks":2,"manifestCid":"c","ark":"/a","startedAtEpochMs":3}"#,
        )
        .unwrap();
        assert!(
            !old.scoped,
            "a record from before the field reads as not scoped"
        );
    }

    /// E1, E2: neither switch reaches ark from whoever ran supervise, scoped or plain; only this
    /// start's own --no-enforcement sets `ARK_ENFORCEMENT=off`, and nothing ever sets the scope's.
    #[test]
    fn the_switches_never_reach_ark_by_environment_and_only_a_decline_sets_one() {
        let dir = tempfile::tempdir().unwrap();
        let (manifest, berth, log) = (
            dir.path().join("manifest.json"),
            dir.path().join("berth.json"),
            dir.path().join("ark.log"),
        );
        let scope = Scope {
            systemd_run: PathBuf::from("/usr/bin/systemd-run"),
            args: vec![],
            runtime_dir: scope::runtime_dir_of(4242),
        };
        for scoped in [None, Some(&scope)] {
            for declined in [false, true] {
                let command = ark_command(
                    Path::new("/opt/ark"),
                    scoped,
                    declined,
                    &manifest,
                    &berth,
                    dir.path(),
                    &log,
                )
                .unwrap();
                let env = |key: &str| {
                    command
                        .get_envs()
                        .find(|(k, _)| *k == std::ffi::OsStr::new(key))
                        .map(|(_, value)| value.map(|v| v.to_string_lossy().into_owned()))
                };
                assert_eq!(env("EPR_ARK_SCOPE"), Some(None), "always removed");
                assert_eq!(
                    env("ARK_ENFORCEMENT"),
                    Some(declined.then(|| "off".to_owned())),
                    "scoped {} declined {declined}",
                    scoped.is_some()
                );
            }
        }
    }

    /// E2: the switches are arguments of the invocation that starts ark, and refused beside
    /// --status or --stop (before anything is read or started).
    #[test]
    fn the_decline_arguments_belong_to_a_start() {
        for (args, flag) in [
            (["--no-enforcement", "--status"], "--no-enforcement"),
            (["--no-scope", "--stop"], "--no-scope"),
        ] {
            let args: Vec<String> = args.map(str::to_owned).to_vec();
            let refused = run(&args).unwrap_err();
            assert!(
                refused.contains(&format!("{flag} belongs to a supervise that starts ark")),
                "{refused}"
            );
        }
        assert!(usage().contains("--no-enforcement"));
        assert!(usage().contains("--no-scope"));
    }

    /// E3: a decline is not carried. A record written before the field existed reads as no
    /// decline, and a start that drops an earlier decline says so in one line with the cure.
    #[test]
    fn a_decline_is_recorded_and_a_restart_that_drops_it_says_so() {
        let old: Started = serde_json::from_str(
            r#"{"pid":1,"startTicks":2,"manifestCid":"c","ark":"/a","startedAtEpochMs":3}"#,
        )
        .unwrap();
        assert_eq!(old.declined(), Decline::default());
        let both = Decline {
            enforcement: true,
            scope: true,
        };
        let record = Started {
            declined_enforcement: true,
            ..Started::default()
        };
        let json = serde_json::to_string(&record).unwrap();
        assert!(json.contains("\"declinedEnforcement\":true"), "{json}");
        assert!(!json.contains("declinedScope"), "{json}");

        assert_eq!(
            dropped_decline(Decline::default(), Decline::default()),
            None
        );
        assert_eq!(dropped_decline(both, both), None);
        let line = dropped_decline(both, Decline::default()).unwrap();
        assert!(!line.contains('\n'));
        assert!(
            line.contains("declined enforcement and the scope"),
            "{line}"
        );
        assert!(
            line.contains("decline again with `epr device supervise --no-enforcement --no-scope`"),
            "{line}"
        );
        let line = dropped_decline(
            both,
            Decline {
                enforcement: false,
                scope: true,
            },
        )
        .unwrap();
        assert!(
            line.contains("declined enforcement (--no-enforcement)"),
            "{line}"
        );
    }

    /// A data root and a stand-in ark for [`start_ark_in`]: a copy of `/bin/sh` named `ark`
    /// that runs `<data_root>/run` (its first argument), so `/proc/<pid>/exe` is the stand-in
    /// itself, as it is for the real ark. `run` is `body`.
    struct Fixture {
        _bin: tempfile::TempDir,
        _root: tempfile::TempDir,
        ark: PathBuf,
        data_root: PathBuf,
        head: RuntimeManifest,
        head_cid: String,
    }

    fn fixture(body: &str) -> Fixture {
        let bin = tempfile::tempdir().unwrap();
        let ark = bin.path().join("ark");
        fs::copy("/bin/sh", &ark).unwrap();
        crate::fork_test::settle_exec(&ark, &["-c", ":"]);
        let root = tempfile::tempdir().unwrap();
        let data_root = root.path().join("device");
        fs::create_dir(&data_root).unwrap();
        script(&data_root, "run", body);
        // The stand-in never reads its manifest; the head only has to be one ark accepts.
        let head = RuntimeManifest {
            processes: vec![ark_core::ChildSpec {
                name: "child".into(),
                kind: ark_core::manifest::ProcessKind::Native,
                artifact: ArtifactRef::Pinned {
                    cid: None,
                    sha256: "0".repeat(64),
                    bytes: None,
                },
                argv: vec!["{artifact}".into()],
                ..ark_core::ChildSpec::default()
            }],
            ..RuntimeManifest::default()
        };
        let head_cid = head.cid().unwrap();
        Fixture {
            _bin: bin,
            _root: root,
            ark,
            data_root,
            head,
            head_cid,
        }
    }

    /// A stand-in ark that records itself, then runs until SIGTERM.
    const RECORDING_ARK: &str = "echo \"$$\" > \"$PWD/pid\"\n\
         cut -d' ' -f6 /proc/$$/stat > \"$PWD/sid\"\n\
         cat /proc/$$/cgroup > \"$PWD/cgroup\"\n\
         tr '\\0' '\\n' < /proc/$$/environ > \"$PWD/environ\"\n\
         readlink /proc/$$/fd/0 > \"$PWD/stdin\"\n\
         echo \"$@\" > \"$PWD/argv\"\n\
         trap 'echo stopped > \"$PWD/stopped\"; exit 0' TERM\n\
         while :; do sleep 0.1; done";

    fn own_cgroup() -> String {
        let own = fs::read_to_string("/proc/self/cgroup").unwrap();
        own.lines()
            .find_map(|l| l.strip_prefix("0::"))
            .unwrap()
            .to_owned()
    }

    /// The cgroup the stand-in ark recorded for itself.
    fn ark_cgroup(data_root: &Path) -> String {
        let cgroup = fs::read_to_string(data_root.join("cgroup")).unwrap();
        cgroup
            .lines()
            .find_map(|line| line.strip_prefix("0::"))
            .unwrap()
            .to_owned()
    }

    /// Stop the stand-in through `stop_ark` and see it gone (and its scope collected).
    fn stop_and_see_gone(fixture: &Fixture, started: &Started, cgroup: &str, scoped: bool) {
        stop_ark(&fixture.data_root, started, &mut StopRecord::default()).unwrap();
        let read = |name: &str| fs::read_to_string(fixture.data_root.join(name)).unwrap();
        assert_eq!(read("stopped").trim(), "stopped");
        assert!(running(&fixture.data_root).unwrap().is_none());
        if scoped {
            let dir = PathBuf::from(format!("/sys/fs/cgroup{cgroup}"));
            let deadline = Instant::now() + Duration::from_secs(10);
            while dir.exists() {
                assert!(Instant::now() < deadline, "{} outlived ark", dir.display());
                thread::sleep(Duration::from_millis(50));
            }
        }
    }

    /// No process left running a stand-in at `path`.
    fn none_runs(path: &Path) -> bool {
        let want = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
        fs::read_dir("/proc")
            .unwrap()
            .flatten()
            .all(|entry| fs::read_link(entry.path().join("exe")).map_or(true, |exe| exe != want))
    }

    /// What every start must show, scoped or not: the recorded pid and start tick are ark's,
    /// ark leads its own session, sees the supervise environment, reads /dev/null, and was given
    /// its manifest.
    fn assert_ark_itself(fixture: &Fixture, started: &Started) {
        let read = |name: &str| fs::read_to_string(fixture.data_root.join(name)).unwrap();
        assert_eq!(read("pid").trim(), started.pid.to_string());
        assert_eq!(
            read("sid").trim(),
            started.pid.to_string(),
            "ark leads its session"
        );
        assert!(scope::runs_binary(started.pid, &fixture.ark));
        assert_eq!(
            proc_stat(started.pid).map(|(_, t)| t),
            Some(started.start_ticks)
        );
        let recorded: Started =
            serde_json::from_slice(&fs::read(fixture.data_root.join("supervise.json")).unwrap())
                .unwrap();
        assert_eq!(recorded.pid, started.pid);
        assert_eq!(recorded.scoped, started.scoped);
        let environ = read("environ");
        let tools = format!(
            "EPR_BIN_TOOLS={}",
            fixture.data_root.join("manifest.json").display()
        );
        assert!(environ.lines().any(|line| line == tools), "{environ}");
        assert!(!environ.lines().any(|line| line.starts_with("EPR_BIN=")));
        assert!(!environ.lines().any(|line| line.starts_with("ARK_BIN=")));
        assert_eq!(read("stdin").trim(), "/dev/null");
        assert!(read("argv").starts_with("--manifest "));
    }

    /// One plain start and stop through the seam `supervise` uses; it holds on every host. The
    /// start says in one line why it has no scope, the recorded pid is ark itself, it stays in
    /// supervise's own cgroup, and a stop ends it.
    #[test]
    fn start_ark_records_ark_itself_when_it_starts_plainly() {
        let fixture = fixture(RECORDING_ARK);
        let mut said = Vec::new();
        let started = start_ark_in(
            &mut said,
            &fixture.data_root,
            &fixture.head,
            &fixture.head_cid,
            &fixture.ark,
            StartPlan {
                scope: Err("declined by the test".to_owned()),
                decline: Decline::default(),
            },
            false,
        )
        .unwrap();
        assert!(!started.scoped);
        assert_eq!(
            String::from_utf8(said).unwrap(),
            "device ark: ark runs without a cgroup of its own (declined by the test)\n"
        );
        assert_ark_itself(&fixture, &started);
        let cgroup = ark_cgroup(&fixture.data_root);
        assert_eq!(
            cgroup,
            own_cgroup(),
            "a plain ark stays where supervise runs"
        );
        stop_and_see_gone(&fixture, &started, &cgroup, false);
    }

    /// One start under this host's real scope decision, where a scope is taken; where none is
    /// (no user manager, no linger), it says so in one line and does not run. Containment is
    /// proven by membership, not by a unit's name: the pid's own cgroup is in a `.scope` that is
    /// not this test's, and that scope's `cgroup.procs` lists the pid. A stop ends ark and the
    /// scope is collected.
    #[test]
    fn start_ark_runs_ark_in_a_scope_of_its_own_where_one_is_taken() {
        let scope = match delegated_scope(&Host::here(), "ark for a test") {
            Ok(scope) => scope,
            Err(why) => {
                eprintln!("start_ark scoped: not run, this host takes no scope ({why})");
                return;
            }
        };
        let fixture = fixture(RECORDING_ARK);
        let mut said = Vec::new();
        let started = start_ark_in(
            &mut said,
            &fixture.data_root,
            &fixture.head,
            &fixture.head_cid,
            &fixture.ark,
            StartPlan {
                scope: Ok(scope),
                decline: Decline::default(),
            },
            false,
        )
        .unwrap();
        let live = fs::read_to_string(format!("/proc/{}/cgroup", started.pid)).unwrap();
        let live = live
            .lines()
            .find_map(|line| line.strip_prefix("0::"))
            .unwrap()
            .to_owned();
        let contained = || {
            assert!(started.scoped);
            assert_eq!(
                String::from_utf8(said.clone()).unwrap(),
                "",
                "a scoped start says nothing"
            );
            assert_ark_itself(&fixture, &started);
            let scope = live
                .match_indices('/')
                .map(|(at, _)| &live[..at])
                .chain(std::iter::once(live.as_str()))
                .find(|prefix| prefix.ends_with(".scope"))
                .unwrap_or_else(|| panic!("{live} is in no .scope"));
            let own = own_cgroup();
            assert!(
                own != scope && !own.starts_with(&format!("{scope}/")),
                "{scope} is this test's own ({own})"
            );
            let procs = fs::read_to_string(format!("/sys/fs/cgroup{scope}/cgroup.procs")).unwrap();
            assert!(
                procs.lines().any(|pid| pid == started.pid.to_string()),
                "{scope}/cgroup.procs does not list {}: {procs}",
                started.pid
            );
        };
        let held = std::panic::catch_unwind(std::panic::AssertUnwindSafe(contained));
        eprintln!("start_ark scoped: pid {} cgroup {live}", started.pid);
        stop_and_see_gone(&fixture, &started, &live, true);
        if let Err(panic) = held {
            std::panic::resume_unwind(panic);
        }
    }

    /// A scope whose `systemd-run` exits before ark ran fails the scope, and ark then starts
    /// plainly: the recorded pid is the plain ark, in supervise's own cgroup.
    #[test]
    fn a_systemd_run_that_exits_before_ark_ran_is_followed_by_a_plain_start() {
        let fixture = fixture(RECORDING_ARK);
        let stand_in = tempfile::tempdir().unwrap();
        let scope = stand_in_scope(stand_in.path(), "exit 7");
        let mut said = Vec::new();
        let started = start_ark_in(
            &mut said,
            &fixture.data_root,
            &fixture.head,
            &fixture.head_cid,
            &fixture.ark,
            StartPlan {
                scope: Ok(scope.clone()),
                decline: Decline::default(),
            },
            false,
        )
        .unwrap();
        assert!(scope::runs_binary(started.pid, &fixture.ark));
        let cgroup = ark_cgroup(&fixture.data_root);
        assert_eq!(
            cgroup,
            own_cgroup(),
            "the plain start stays where supervise runs"
        );
        assert!(none_runs(&scope.systemd_run));
        let said = String::from_utf8(said).unwrap();
        assert_eq!(said.lines().count(), 1, "{said}");
        assert!(
            said.starts_with(
                "device ark: ark runs without a cgroup of its own (systemd-run exited exit status: \
                 7 before ark ran"
            ),
            "{said}"
        );
        stop_and_see_gone(&fixture, &started, &cgroup, false);
    }

    /// M: a scope failure quotes what `systemd-run` itself said this start, never an earlier
    /// line of ark.log.
    #[test]
    fn a_scope_failure_quotes_systemd_run_and_never_arks_log() {
        let fixture = fixture(RECORDING_ARK);
        fs::write(
            fixture.data_root.join("ark.log"),
            "an earlier ark said this\nand this\n",
        )
        .unwrap();
        let stand_in = tempfile::tempdir().unwrap();
        let scope = stand_in_scope(
            stand_in.path(),
            "echo 'Failed to start transient scope unit: Access denied' >&2; exit 1",
        );
        let mut said = Vec::new();
        let started = start_ark_in(
            &mut said,
            &fixture.data_root,
            &fixture.head,
            &fixture.head_cid,
            &fixture.ark,
            StartPlan {
                scope: Ok(scope),
                decline: Decline::default(),
            },
            false,
        )
        .unwrap();
        let said = String::from_utf8(said).unwrap();
        assert_eq!(said.lines().count(), 1, "{said}");
        assert!(
            said.contains("Failed to start transient scope unit: Access denied"),
            "{said}"
        );
        assert!(!said.contains("earlier ark"), "{said}");
        assert!(!said.contains("and this"), "{said}");
        let cgroup = ark_cgroup(&fixture.data_root);
        stop_and_see_gone(&fixture, &started, &cgroup, false);
    }

    /// A fixture `/proc`: each entry is (who, cgroup, parent pid).
    fn proc_tree(entries: &[(&str, &str, u32)]) -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        for (who, cgroup, ppid) in entries {
            let dir = root.path().join(who);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("cgroup"), format!("0::{cgroup}\n")).unwrap();
            fs::write(
                dir.join("status"),
                format!("Name:\tx\nState:\tS\nPPid:\t{ppid}\n"),
            )
            .unwrap();
        }
        root
    }

    /// J: descent from the running ark, read from fixture `/proc` trees: inside its scope (only
    /// when it is scoped), below it by `PPid`, or neither.
    #[test]
    fn a_child_of_ark_is_found_by_its_scope_or_its_ancestry() {
        const SCOPE: &str =
            "/user.slice/user-4242.slice/user@4242.service/app.slice/run-p100.scope";
        let ark = |scoped| Started {
            pid: 100,
            scoped,
            ..Started::default()
        };
        // Inside the scope, in a leaf of its own, with no ancestry through ark (it was moved).
        let inside = proc_tree(&[
            ("self", &format!("{SCOPE}/children/peer"), 50),
            ("50", "/elsewhere", 1),
            ("100", &format!("{SCOPE}/ark"), 1),
        ]);
        assert_eq!(ark_above(inside.path(), &ark(true)), Some(100));
        assert_eq!(
            ark_above(inside.path(), &ark(false)),
            None,
            "the cgroup counts only for a scoped ark"
        );
        // Outside any scope, but ark is a grandparent.
        let below = proc_tree(&[
            ("self", "/user.slice/session-3.scope", 70),
            ("70", "/user.slice/session-3.scope", 100),
            ("100", "/user.slice/session-3.scope", 1),
        ]);
        assert_eq!(ark_above(below.path(), &ark(false)), Some(100));
        // Neither: another scope, and an ancestry that ends at init.
        let neither = proc_tree(&[
            ("self", "/user.slice/session-4.scope", 70),
            ("70", "/user.slice/session-4.scope", 1),
            ("100", SCOPE, 1),
        ]);
        assert_eq!(ark_above(neither.path(), &ark(true)), None);
        // A cgroup that only shares a prefix with the scope's name is not inside it.
        let prefix = proc_tree(&[("self", &format!("{SCOPE}-other"), 1), ("100", SCOPE, 1)]);
        assert_eq!(ark_above(prefix.path(), &ark(true)), None);
    }

    /// Give the fixture's `self` a pid, a parent and a process group (`NSpgid:`).
    fn as_self(root: &Path, pid: u32, ppid: u32, group: u32) {
        fs::write(
            root.join("self/status"),
            format!("Name:\tx\nState:\tS\nPid:\t{pid}\nPPid:\t{ppid}\nNSpgid:\t{group}\n"),
        )
        .unwrap();
    }

    /// Z, AE: the leaf rule. A leaf of this ark, or below one, is killed with its child and on
    /// every stop; the holder itself, ark's own supervisor leaf, a sibling cgroup, another
    /// berth's leaf and an ark with no supervisor leaf of its own are not leaves of this ark.
    #[test]
    fn a_leaf_of_this_ark_is_known_by_its_prefix_beside_the_supervisor_leaf() {
        const SCOPE: &str = "/user.slice/user@4242.service/app.slice/run-p100.scope";
        let ark = Started {
            pid: 100,
            scoped: true,
            ..Started::default()
        };
        let sup = format!("{SCOPE}/ark-ab-supervisor");
        let leaf = |own: &str, ark_cgroup: &str| {
            let tree = proc_tree(&[("self", own, 1), ("100", ark_cgroup, 1)]);
            in_arks_leaf(tree.path(), &ark)
        };
        assert!(!leaf("/user.slice/session-3.scope", &sup));
        assert!(leaf(&format!("{SCOPE}/ark-ab-peer-0"), &sup));
        assert!(leaf(&format!("{SCOPE}/ark-ab-peer-0/x"), &sup));
        assert!(leaf(
            "/x.slice/y.service/ark-ab-carry-watch",
            "/x.slice/y.service/ark-ab-supervisor"
        ));
        assert!(!leaf(SCOPE, &sup), "the holder");
        assert!(!leaf(&sup, &sup), "ark's own leaf");
        assert!(!leaf(&format!("{SCOPE}/other"), &sup), "a sibling");
        assert!(
            !leaf(&format!("{SCOPE}/ark-cd-peer-0"), &sup),
            "another berth"
        );
        assert!(!leaf(&format!("{SCOPE}-other/ark-ab-peer-0"), &sup));
        assert!(!leaf("/x.slice", "/x.slice/y.service/ark-ab-supervisor"));
        assert!(!leaf(
            "/user.slice/session-3.scope",
            "/user.slice/session-3.scope"
        ));
    }

    /// AE 3: the ids come from `stat`, all in one namespace, read after the command name's last
    /// `) `; a `status` that says otherwise (another namespace's `NSpgid`) is not read.
    #[test]
    fn the_ids_are_read_from_stat_in_one_namespace() {
        let tree = proc_ids(&[("self", 70, 100, 70, "/s")]);
        fs::write(
            tree.path().join("self/status"),
            "Pid:\t9\nPPid:\t9\nNSpgid:\t9 70\n",
        )
        .unwrap();
        assert_eq!(stat_ids(tree.path(), "self"), Some((70, 100, 70)));
        assert_eq!(stat_ids(tree.path(), "absent"), None);
    }

    /// Z step 4: authority asks "is the asker one of ark's children". A deferred worker, once
    /// its parent exited, is adopted by ark (a subreaper) and is one; under an unscoped ark and
    /// under a scoped ark whose holder it sits in, its inherited `ARK_BIN` is ignored with the
    /// line, never honoured and never a reason to refuse.
    #[test]
    fn a_deferred_worker_is_a_child_of_ark_scoped_or_not() {
        const SCOPE: &str = "/user.slice/user@4242.service/app.slice/run-p100.scope";
        let data_root = tempfile::tempdir().unwrap();
        let recorded = data_root.path().join("recorded-ark");
        fs::copy("/bin/true", &recorded).unwrap();
        let named = data_root.path().join("named-ark");
        fs::copy("/bin/true", &named).unwrap();
        for (scoped, own, arks) in [
            (
                false,
                "/user.slice/session-3.scope".to_owned(),
                "/user.slice/session-3.scope".to_owned(),
            ),
            (true, SCOPE.to_owned(), format!("{SCOPE}/ark-ab-supervisor")),
        ] {
            let ark = Started {
                pid: 100,
                scoped,
                ark: recorded.clone(),
                ..Started::default()
            };
            write_atomic(
                &data_root.path().join("supervise.json"),
                &serde_json::to_vec(&ark).unwrap(),
            )
            .unwrap();
            let worker = proc_tree(&[("self", &own, 100), ("100", &arks, 1)]);
            as_self(worker.path(), 300, 100, 300);
            let (chosen, said) = landing_ark(
                worker.path(),
                data_root.path(),
                &ark,
                Some(named.clone().into_os_string()),
            )
            .unwrap();
            assert_eq!(chosen, recorded, "scoped={scoped}");
            assert!(
                said.as_deref()
                    .is_some_and(|s| s.contains("ARK_BIN=") && s.contains("ignored")),
                "scoped={scoped}: {said:?}"
            );
            // AE: the worker is a child of ark by adoption, which the rule alone would carry;
            // the code path knows it is the worker, and the worker restarts in place.
            let worker_ids =
                proc_ids(&[("self", 300, 100, 300, &own), ("100", 100, 1, 100, &arks)]);
            assert_eq!(under_arks_stop(worker_ids.path(), &ark), Some(100));
            let mut unreachable = Host::here();
            unreachable.runtime_dir = PathBuf::from("/nonexistent-runtime");
            assert_eq!(
                carry_from_under_ark(
                    worker_ids.path(),
                    &unreachable,
                    &ark,
                    Caller::Worker,
                    Some(9),
                    &[]
                ),
                Ok(None),
                "scoped={scoped}"
            );
        }
    }

    /// A fixture `/proc` whose every entry carries its ids in one namespace, as `/proc/<pid>/stat`
    /// does (and, for the readers that still use it, `status`): (who, pid, parent, group, cgroup).
    fn proc_ids(entries: &[(&str, u32, u32, u32, &str)]) -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        for (who, pid, ppid, group, cgroup) in entries {
            let dir = root.path().join(who);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("cgroup"), format!("0::{cgroup}\n")).unwrap();
            fs::write(
                dir.join("status"),
                format!("Name:\tx\nState:\tS\nPid:\t{pid}\nPPid:\t{ppid}\nNSpgid:\t{group}\n"),
            )
            .unwrap();
            fs::write(
                dir.join("stat"),
                format!("{pid} (a name) with) S {ppid} {group} {group} 0 -1 0 0 0 0 0\n"),
            )
            .unwrap();
        }
        root
    }

    /// AE: the hand path's fixtures. A scoped ark 100 whose supervisor leaf holds its unbounded
    /// children; the reachable manager is absent, so "carried" shows as the refusal before the
    /// stop and "in place" as `Ok(None)`.
    const AE_SCOPE: &str = "/user.slice/user@4242.service/app.slice/run-p100.scope";

    fn ae_sup() -> String {
        format!("{AE_SCOPE}/ark-ab-supervisor")
    }

    fn ae_hand(tree: &tempfile::TempDir) -> Result<Option<Carried>, String> {
        let ark = Started {
            pid: 100,
            scoped: true,
            ..Started::default()
        };
        let mut unreachable = Host::here();
        unreachable.runtime_dir = PathBuf::from("/nonexistent-runtime");
        carry_from_under_ark(
            tree.path(),
            &unreachable,
            &ark,
            Caller::InLine,
            Some(9),
            &[],
        )
    }

    /// AE: a grandchild under an unbounded declared child (ark's group, the supervisor leaf) is
    /// carried: a declared child told to stop commonly takes its descendants with it (s9
    /// run.log, AE step 1: the watcher pass SIGKILLed the caller).
    #[test]
    fn a_grandchild_under_an_unbounded_child_is_carried() {
        let sup = ae_sup();
        let tree = proc_ids(&[
            ("self", 90, 80, 100, &sup),
            ("80", 80, 70, 100, &sup),
            ("70", 70, 100, 100, &sup),
            ("100", 100, 1, 100, &sup),
        ]);
        assert!(ae_hand(&tree).is_err(), "{:?}", ae_hand(&tree));
    }

    /// AE: a direct child of ark is carried with no passport naming it.
    #[test]
    fn a_direct_child_is_carried_without_a_passport() {
        let sup = ae_sup();
        let tree = proc_ids(&[("self", 70, 100, 100, &sup), ("100", 100, 1, 100, &sup)]);
        assert!(ae_hand(&tree).is_err(), "{:?}", ae_hand(&tree));
    }

    /// AE: a process whose group is led by a child of ark is carried, though it left ark's tree
    /// and cgroup.
    #[test]
    fn a_group_led_by_a_child_of_ark_is_carried() {
        let sup = ae_sup();
        let tree = proc_ids(&[
            ("self", 75, 1, 70, "/user.slice/elsewhere.scope"),
            ("70", 70, 100, 70, &format!("{AE_SCOPE}/ark-ab-peer-0")),
            ("100", 100, 1, 100, &sup),
        ]);
        assert!(ae_hand(&tree).is_err(), "{:?}", ae_hand(&tree));
    }

    /// AE, Z5(c): a shell in the holder cgroup, outside ark's tree, stays in place.
    #[test]
    fn a_shell_in_the_holder_outside_arks_tree_is_not_carried() {
        let sup = ae_sup();
        let tree = proc_ids(&[
            ("self", 60, 50, 50, AE_SCOPE),
            ("50", 50, 1, 50, AE_SCOPE),
            ("100", 100, 1, 100, &sup),
        ]);
        assert_eq!(ae_hand(&tree), Ok(None));
    }

    /// AE 4: a deferral asked from a leaf of this ark (a bounded child) is carried at the ask, or
    /// refused there when no manager can carry it; one asked from ark's supervisor leaf (an
    /// unbounded child) waits in its worker as before.
    #[test]
    fn a_deferral_from_a_bounded_childs_leaf_is_carried_or_refused_at_the_ask() {
        let sup = ae_sup();
        let ark = Started {
            pid: 100,
            scoped: true,
            ..Started::default()
        };
        let mut unreachable = Host::here();
        unreachable.runtime_dir = PathBuf::from("/nonexistent-runtime");
        let bounded = proc_ids(&[
            ("self", 71, 70, 70, &format!("{AE_SCOPE}/ark-ab-c9-child-0")),
            ("100", 100, 1, 100, &sup),
        ]);
        let refused =
            defer_from_leaf(bounded.path(), &unreachable, &ark, Some(9), &[]).unwrap_err();
        assert!(
            refused.starts_with("REFUSED: this runs in a leaf of ark pid 100, which ark kills"),
            "{refused}"
        );
        assert!(refused.contains("no systemd user manager"), "{refused}");
        let unbounded = proc_ids(&[("self", 71, 70, 100, &sup), ("100", 100, 1, 100, &sup)]);
        assert_eq!(
            defer_from_leaf(unbounded.path(), &unreachable, &ark, Some(9), &[]),
            Ok(None)
        );
    }

    /// AE 5: a carried caller's own decline flags are said, in one line, not to be carried; a
    /// caller that asked for none hears nothing.
    #[test]
    fn a_carried_callers_decline_is_said_not_to_be_carried() {
        let scope = Decline {
            enforcement: false,
            scope: true,
        };
        assert_eq!(
            uncarried_decline(Some(scope), Decline::default()).unwrap(),
            "device ark: --no-scope not carried: the carried restart keeps what the record \
             declines (enforcement on and the scope by detection)"
        );
        assert_eq!(uncarried_decline(Some(Decline::default()), scope), None);
        assert_eq!(uncarried_decline(None, scope), None);
    }

    /// R: the refusal says the ark keeps running, the landed binary waits, and the way out.
    #[test]
    fn a_restart_that_would_die_with_ark_is_refused_in_one_line() {
        assert_eq!(
            refuse_dying_line(
                100,
                "no systemd user manager: /run/user/1/systemd/private is not a socket"
            ),
            "REFUSED: this runs under ark pid 100, which would stop it with itself, and no user \
             manager can carry the restart (no systemd user manager: /run/user/1/systemd/private \
             is not a socket); the ark keeps running and the landed binary waits; run `epr \
             device supervise` from outside ark"
        );
        let below = proc_ids(&[("self", 70, 100, 70, "/s"), ("100", 100, 1, 100, "/s")]);
        let ark = Started {
            pid: 100,
            ..Started::default()
        };
        let mut unreachable = Host::here();
        unreachable.runtime_dir = PathBuf::from("/nonexistent-runtime");
        let refused = carry_from_under_ark(
            below.path(),
            &unreachable,
            &ark,
            Caller::InLine,
            Some(9),
            &[],
        )
        .unwrap_err();
        assert!(
            refused.starts_with("REFUSED: this runs under ark pid 100"),
            "{refused}"
        );
        let outside = proc_ids(&[("self", 60, 1, 60, "/t"), ("100", 100, 1, 100, "/s")]);
        assert_eq!(
            carry_from_under_ark(
                outside.path(),
                &unreachable,
                &ark,
                Caller::InLine,
                Some(9),
                &[]
            )
            .unwrap(),
            None
        );
    }

    /// J: the refusal is one line naming the ark pid and what was asked; a child asking for
    /// nothing (a bare supervise) is never refused.
    #[test]
    fn a_child_of_ark_is_refused_what_only_an_outsider_may_ask() {
        let below = proc_tree(&[("self", "/s", 100), ("100", "/s", 1)]);
        let ark = Started {
            pid: 100,
            ..Started::default()
        };
        let both = Decline {
            enforcement: true,
            scope: true,
        };
        let refused = refuse_from_under_ark(below.path(), &ark, both, true, false).unwrap_err();
        assert_eq!(
            refused,
            "REFUSED: this runs under ark pid 100, and a child of ark may not ask for \
             --no-enforcement or --no-scope or ARK_BIN; run it from outside ark"
        );
        assert_eq!(
            refuse_child_line(100, &["ARK_BIN"]),
            "REFUSED: this runs under ark pid 100, and a child of ark may not ask for ARK_BIN; \
             run it from outside ark"
        );
        refuse_from_under_ark(below.path(), &ark, Decline::default(), false, false).unwrap();
        let outside = proc_tree(&[("self", "/t", 1), ("100", "/s", 1)]);
        refuse_from_under_ark(outside.path(), &ark, both, true, false).unwrap();
    }

    /// Y step 2: a child of ark naming `--root` is refused by the same guard, in the same line,
    /// as `--no-enforcement` and `ARK_BIN`; from outside ark `--root` is taken.
    #[test]
    fn a_child_of_ark_may_not_name_the_root() {
        let below = proc_tree(&[("self", "/s", 100), ("100", "/s", 1)]);
        let outside = proc_tree(&[("self", "/t", 1), ("100", "/s", 1)]);
        let ark = Started {
            pid: 100,
            ..Started::default()
        };
        assert_eq!(
            refuse_from_under_ark(below.path(), &ark, Decline::default(), false, true).unwrap_err(),
            "REFUSED: this runs under ark pid 100, and a child of ark may not ask for --root; \
             run it from outside ark"
        );
        refuse_from_under_ark(outside.path(), &ark, Decline::default(), false, true).unwrap();
    }

    /// AC step 2: from under ark the decline asked is `None`, so the record's stands; from
    /// outside it is the one asked.
    #[test]
    fn a_supervise_from_under_ark_keeps_the_recorded_decline() {
        let below = proc_tree(&[("self", "/s", 100), ("100", "/s", 1)]);
        let outside = proc_tree(&[("self", "/t", 1), ("100", "/s", 1)]);
        let ark = Started {
            pid: 100,
            ..Started::default()
        };
        let asked = Some(Decline::default());
        assert_eq!(asked_decline(below.path(), &ark, asked), None);
        assert_eq!(asked_decline(outside.path(), &ark, asked), asked);
    }

    /// AA steps 1 and 2: a refusal before anything stopped is a note naming the reason and the
    /// ark that still runs, never degraded and never "after the old ark stopped"; a carried
    /// restart names its unit and never reads as "did not restart".
    #[test]
    fn a_refused_or_carried_row_reads_as_what_happened() {
        let row = |outcome: &str, reason: &str| {
            let mut row = receipt::Row::new("landing", None, None);
            row.at = "T".into();
            row.outcome = outcome.into();
            row.reason = Some(reason.into());
            row
        };
        match note_for(&row("refused", "REFUSED: no manager"), Some(7)) {
            RestartNote::Note(note) => assert_eq!(
                note,
                " (the landing at T was refused before anything stopped: REFUSED: no manager; \
                 ark pid 7 still runs)"
            ),
            _ => panic!("a refusal is a note"),
        }
        match note_for(&row("carried", "epr-device-restart-1-2.service"), Some(7)) {
            RestartNote::Note(note) => assert_eq!(
                note,
                " (the landing at T was carried by user unit epr-device-restart-1-2.service)"
            ),
            _ => panic!("a carry is a note"),
        }
        // The arms that were there stay: a failure after the stop is degraded.
        assert!(matches!(
            note_for(&row("failed", "x"), None),
            RestartNote::Degraded { .. }
        ));
    }

    /// AB 3 and 6: a carry is refused before the stop when this epr was replaced on disk or is
    /// not executable, and when its own start tick is unreadable.
    #[test]
    fn a_carry_that_cannot_run_is_refused_before_the_stop() {
        let dir = tempfile::tempdir().unwrap();
        let replaced = dir.path().join("epr (deleted)");
        fs::copy("/bin/true", &replaced).unwrap();
        assert!(carry_exe(replaced)
            .unwrap_err()
            .contains("replaced on disk"));
        let plain = dir.path().join("plain");
        fs::write(&plain, b"x").unwrap();
        assert!(carry_exe(plain)
            .unwrap_err()
            .contains("not an executable file"));
        let elf = dir.path().join("epr");
        fs::copy("/bin/true", &elf).unwrap();
        assert_eq!(carry_exe(elf.clone()).unwrap(), elf);
        let below = proc_ids(&[("self", 70, 100, 70, "/s"), ("100", 100, 1, 100, "/s")]);
        let ark = Started {
            pid: 100,
            ..Started::default()
        };
        let refused =
            carry_from_under_ark(below.path(), &Host::here(), &ark, Caller::InLine, None, &[])
                .unwrap_err();
        assert!(refused.contains("start tick is unreadable"), "{refused}");
        assert!(
            refused.starts_with("REFUSED: this runs under ark pid 100"),
            "{refused}"
        );
    }

    /// AJ 3: `carry_from_under_ark` hands the unit this epr only through `carry_exe`: an epr
    /// replaced on disk is refused for that, before any host is asked to carry it.
    #[test]
    fn a_carry_from_under_ark_refuses_an_epr_replaced_on_disk() {
        let below = proc_ids(&[("self", 70, 100, 70, "/s"), ("100", 100, 1, 100, "/s")]);
        let ark = Started {
            pid: 100,
            ..Started::default()
        };
        let mut unreachable = Host::here();
        unreachable.runtime_dir = PathBuf::from("/nonexistent-runtime");
        let refused = with_own_exe(PathBuf::from("/gone/epr (deleted)"), || {
            carry_from_under_ark(
                below.path(),
                &unreachable,
                &ark,
                Caller::InLine,
                Some(9),
                &[],
            )
        })
        .unwrap_err();
        assert!(
            refused.contains("this epr (/gone/epr (deleted)) was replaced on disk"),
            "{refused}"
        );
    }

    /// AJ 3: the hand path's carry (what `supervise` runs under ark) writes its refusal down
    /// through `record_hand_carry` before anything stops.
    #[test]
    fn a_hand_supervise_under_ark_writes_its_carry_down() {
        let below = proc_ids(&[("self", 70, 100, 70, "/s"), ("100", 100, 1, 100, "/s")]);
        let ark = Started {
            pid: 100,
            ..Started::default()
        };
        let mut unreachable = Host::here();
        unreachable.runtime_dir = PathBuf::from("/nonexistent-runtime");
        let data_root = tempfile::tempdir().unwrap();
        let refused = hand_carry(
            below.path(),
            &unreachable,
            data_root.path(),
            &ark,
            "bafy-head",
            "hand",
            false,
        )
        .unwrap_err();
        assert!(
            refused.starts_with("REFUSED: this runs under ark pid 100"),
            "{refused}"
        );
        let row = receipt::newest(data_root.path()).unwrap();
        assert_eq!(
            (row.outcome.as_str(), row.reason.as_deref()),
            ("refused", Some(refused.as_str()))
        );
        let outside = proc_ids(&[("self", 60, 1, 60, "/t"), ("100", 100, 1, 100, "/s")]);
        let quiet = tempfile::tempdir().unwrap();
        assert_eq!(
            hand_carry(
                outside.path(),
                &unreachable,
                quiet.path(),
                &ark,
                "bafy-head",
                "hand",
                false
            ),
            Ok(None)
        );
        assert!(receipt::newest(quiet.path()).is_none());
    }

    /// AN: a FIFO planted at the worker's log, with no reader, never blocks the open (bounded
    /// by a timeout so a regression fails instead of hanging): the output goes nowhere and the
    /// worker is still spawned. A unit whose receipt is such a FIFO says so in its refusal.
    #[test]
    fn a_fifo_at_the_workers_log_never_blocks_the_worker() {
        let root = tempfile::tempdir().unwrap();
        let fifo = root.path().join(WORKER_LOG);
        let c = std::ffi::CString::new(fifo.as_os_str().as_encoded_bytes()).unwrap();
        // SAFETY: a NUL-terminated path and a mode.
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
        let dir = root.path().to_owned();
        let (tx, rx) = std::sync::mpsc::channel();
        thread::spawn(move || {
            let (out, err) = worker_output(Some(dir));
            let status = Command::new("/bin/true")
                .stdout(out)
                .stderr(err)
                .status()
                .map(|s| s.success());
            let _ = tx.send(status);
        });
        let ran = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("a FIFO at restart-after.log blocked the worker's open");
        assert_eq!(ran.ok(), Some(true), "the worker still runs");
        let said = not_handed_over(
            "epr-device-restart-1-2",
            Some("/d/restarts.jsonl is not a regular file"),
        );
        assert_eq!(
            said,
            "REFUSED: the restart receipt cannot be read (/d/restarts.jsonl is not a regular \
             file), so no carried row hands epr-device-restart-1-2.service this restart; nothing \
             was stopped"
        );
    }

    /// AJ 6: the worker's output file is never reached through a symlink; one there sends the
    /// output nowhere, and the worker still runs.
    #[test]
    fn the_deferred_workers_output_never_follows_a_symlink() {
        let root = tempfile::tempdir().unwrap();
        let elsewhere = root.path().join("elsewhere");
        fs::write(&elsewhere, "").unwrap();
        std::os::unix::fs::symlink(&elsewhere, root.path().join(WORKER_LOG)).unwrap();
        let (out, err) = worker_output(Some(root.path().to_owned()));
        let status = Command::new("/bin/sh")
            .args(["-c", "echo said; echo failed >&2"])
            .stdout(out)
            .stderr(err)
            .status()
            .unwrap();
        assert!(status.success(), "the worker runs whatever its output does");
        assert_eq!(fs::read_to_string(&elsewhere).unwrap(), "");
    }

    /// AJ 7: a carried restart keeps the record's declines, so naming one beside `--carried` is
    /// refused at parsing, never dropped.
    #[test]
    fn a_carried_restart_refuses_a_decline_beside_it() {
        let data_root = tempfile::tempdir().unwrap();
        for flag in ["--no-enforcement", "--no-scope"] {
            let args: Vec<String> = [
                "--data-root",
                &data_root.path().display().to_string(),
                "--carried",
                "hand",
                "--expect-head",
                "bafy-head",
                "--wait-pid",
                "1",
                "--wait-start",
                "1",
                flag,
            ]
            .map(str::to_owned)
            .to_vec();
            let refused = run(&args).unwrap_err();
            assert!(
                refused.contains(&format!(
                    "{flag} does not belong to a carried restart, which keeps the declines its \
                     asker's ark was started with"
                )),
                "{refused}"
            );
        }
        assert!(receipt::newest(data_root.path()).is_none());
    }

    /// AA step 3: the hand path's carry writes `carried` naming the unit, or `refused` with the
    /// line, as the landing path does; nothing to carry writes nothing.
    #[test]
    fn the_hand_paths_carry_is_written_down() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(record_hand_carry(dir.path(), "hand", Ok(None)), Ok(None));
        assert_eq!(receipt::count(dir.path()), 0);
        let refused = record_hand_carry(dir.path(), "arrival", Err("REFUSED: x".into()));
        assert_eq!(refused, Err("REFUSED: x".to_owned()));
        let row = receipt::newest(dir.path()).unwrap();
        assert_eq!(
            (
                row.trigger.as_str(),
                row.outcome.as_str(),
                row.reason.as_deref()
            ),
            ("arrival", "refused", Some("REFUSED: x"))
        );
        let carried = record_hand_carry(
            dir.path(),
            "hand",
            Ok(Some(Carried {
                line: "said".into(),
                unit: "u.service".into(),
            })),
        );
        assert_eq!(carried, Ok(Some("said".to_owned())));
        let row = receipt::newest(dir.path()).unwrap();
        assert_eq!(
            (row.outcome.as_str(), row.reason.as_deref()),
            ("carried", Some("u.service"))
        );
    }

    /// AA step 4: the final row a carried `device supervise` writes when supervise wrote none.
    #[test]
    fn a_carried_supervise_says_how_it_ended() {
        let ok: Outcome<ExitCode> = Ok(ExitCode::SUCCESS);
        let err: Outcome<ExitCode> = Err("REFUSED: y".into());
        let none = StopRecord::default();
        let ark = |pid| {
            let mut record = StopRecord::default();
            record.sent(Signalled::Ark {
                pid,
                start_ticks: 7,
            });
            record
        };
        let runs = |_: u32, _: u64| true;
        let gone = |_: u32, _: u64| false;
        assert_eq!(
            carried_outcome(&ok, Some(1), Some(2), &none, &runs),
            ("ready", None)
        );
        assert_eq!(
            carried_outcome(&ok, Some(1), Some(1), &none, &runs).0,
            "skipped"
        );
        assert_eq!(
            carried_outcome(&ok, Some(1), None, &none, &runs).0,
            "skipped"
        );
        // AH 2: an error with nothing signalled is refused, and only that.
        assert_eq!(
            carried_outcome(&err, Some(1), Some(1), &none, &runs),
            ("refused", Some("REFUSED: y".to_owned()))
        );
        // An error after a stop was sent is failed, naming the pid signalled and whether it
        // still runs.
        assert_eq!(
            carried_outcome(&err, Some(1), Some(1), &ark(1), &runs),
            (
                "failed",
                Some("REFUSED: y; ark pid 1 was signalled and still runs".to_owned())
            )
        );
        assert_eq!(
            carried_outcome(&err, Some(1), None, &ark(1), &gone),
            (
                "failed",
                Some("REFUSED: y; ark pid 1 was signalled and is gone".to_owned())
            )
        );
        // A different ark running now is failed, naming it, whether or not this one signalled.
        assert_eq!(
            carried_outcome(&err, Some(1), Some(2), &none, &runs),
            (
                "failed",
                Some("REFUSED: y; a different ark, pid 2, runs now".to_owned())
            )
        );
        assert_eq!(
            carried_outcome(&err, Some(1), Some(2), &ark(1), &gone),
            (
                "failed",
                Some(
                    "REFUSED: y; ark pid 1 was signalled and is gone; a different ark, pid 2, \
                     runs now"
                        .to_owned()
                )
            )
        );
        // AM 2: a handover's SIGINT alone makes it failed, never "nothing was stopped".
        let mut interrupted = StopRecord::default();
        interrupted.sent(Signalled::PeerServe {
            pid: 9,
            start_ticks: 3,
        });
        assert_eq!(
            carried_outcome(&err, None, None, &interrupted, &runs),
            (
                "failed",
                Some(
                    "REFUSED: y; epr peer serve pid 9 was interrupted (SIGINT) and still runs"
                        .to_owned()
                )
            )
        );
        // AL 4: the bound's own line already names the pid; it is not said twice.
        let bound: Outcome<ExitCode> =
            Err("ark pid 1 was signalled and still runs 610s after its stop; …".into());
        assert_eq!(
            carried_outcome(&bound, Some(1), Some(1), &ark(1), &runs),
            (
                "failed",
                Some("ark pid 1 was signalled and still runs 610s after its stop; …".to_owned())
            )
        );
    }

    /// Y step 1: the line refusing a carried restart whose head moved names both CIDs and the
    /// ark that still runs; the judged head is no refusal.
    #[test]
    fn a_carried_restart_refuses_a_head_its_asker_did_not_judge() {
        assert_eq!(judged_head_refusal("bafy-a", "bafy-a", Some(7)), None);
        assert_eq!(
            judged_head_refusal("bafy-a", "bafy-b", Some(7)).unwrap(),
            "REFUSED: the device head is bafy-b, not bafy-a that this restart's asker judged; \
             nothing was stopped and ark pid 7 still runs; run `epr device supervise` to judge \
             it anew"
        );
        assert!(judged_head_refusal("bafy-a", "bafy-b", None)
            .unwrap()
            .contains("no ark runs"));
    }

    /// N: a non-ELF `ARK_BIN` is refused before anything is spawned, in one line; an ELF binary
    /// is taken.
    #[test]
    fn a_non_elf_ark_bin_is_refused_before_any_spawn() {
        let dir = tempfile::tempdir().unwrap();
        let wrapper = script(dir.path(), "ark", "exec /bin/true");
        let refused = explicit_ark(wrapper.clone()).unwrap_err();
        assert_eq!(
            refused,
            format!(
                "REFUSED: ARK_BIN={} is not an ELF binary; a wrapper script cannot be proven to \
                 be ark (its pid runs the interpreter), so name the ark binary itself",
                wrapper.display()
            )
        );
        let elf = dir.path().join("elf-ark");
        fs::copy("/bin/true", &elf).unwrap();
        assert_eq!(explicit_ark(elf.clone()).unwrap(), elf);
        let missing = dir.path().join("missing");
        assert!(explicit_ark(missing)
            .unwrap_err()
            .contains("is not an executable file"));
    }

    /// N: an orphan is asked for again before every plain retry. A child an earlier ark left
    /// running that is found only after the scope failed refuses the plain start.
    #[test]
    fn a_plain_retry_asks_again_for_an_orphan() {
        let fixture = fixture(RECORDING_ARK);
        let stand_in = tempfile::tempdir().unwrap();
        let mut orphan = Command::new("/bin/sleep").arg("30").spawn().unwrap();
        let started_ms = proc_started_epoch_ms(orphan.id()).unwrap();
        let passport = serde_json::json!({
            "schema": 1,
            "kind": "runtime-passport",
            "manifest": "m",
            "node": null,
            "incarnation": 1,
            "ark_version": "0",
            "processes": [{
                "name": "peer",
                "artifact_sha256": "",
                "artifact_path": "",
                "pid": orphan.id(),
                "started_at_epoch_ms": started_ms,
                "ready": false,
                "effective_tier": "none",
                "deaths_in_window": 0,
            }],
            "last_verdict": null,
            "updated_at_epoch_ms": 0,
        });
        let prepared = stand_in.path().join("passport.json");
        fs::write(&prepared, passport.to_string()).unwrap();
        let ark_dir = fixture.data_root.join("ark");
        let scope = stand_in_scope(
            stand_in.path(),
            &format!(
                "mkdir -p {dir} && cp {prepared} {dir}/passport.json; exit 7",
                dir = ark_dir.display(),
                prepared = prepared.display()
            ),
        );
        let mut said = Vec::new();
        let refused = start_ark_in(
            &mut said,
            &fixture.data_root,
            &fixture.head,
            &fixture.head_cid,
            &fixture.ark,
            StartPlan {
                scope: Ok(scope),
                decline: Decline::default(),
            },
            false,
        );
        let _ = orphan.kill();
        let _ = orphan.wait();
        if let Ok(started) = &refused {
            let cgroup = ark_cgroup(&fixture.data_root);
            stop_and_see_gone(&fixture, started, &cgroup, false);
        }
        let refused = refused.unwrap_err();
        assert!(
            refused.contains(&format!("peer (pid {}) from an earlier ark", orphan.id())),
            "{refused}"
        );
        assert!(!fixture.data_root.join("supervise.json").exists());
    }

    /// AI 2, 5: a carry whose `systemd-run` does not answer by its deadline is refused, and the
    /// unit it may have started is stopped first (`systemctl --user stop <unit>`, beside the
    /// host's `systemd-run`); the refusal says whether that stop was confirmed and is written as
    /// `refused`.
    /// AK 4: for each kind of carried unit, the name its asker starts it under and writes in its
    /// `carried` row ([`carry_unit_name`]) is the name the unit derives from the arguments the
    /// real call site builds ([`unit_asker`], as both units' parsers read them). The deferral
    /// waits for another pid than its asker's, which is where the two used to part.
    #[test]
    fn a_carried_unit_is_named_after_its_asker_on_both_sides() {
        let own_ticks = proc_stat(std::process::id()).map(|(_, ticks)| ticks);
        let asked = carry_unit_name(own_ticks).unwrap();
        let checkout = Path::new("/checkout");
        // The pid a deferral was told to restart after: this process's parent, not itself.
        let parent = proc_ppid(std::process::id()).unwrap();
        let parent_ticks = proc_stat(parent).unwrap().1;
        let kinds = [
            (
                "hand",
                hand_unit_args(Path::new("/data"), "bafyhead", "hand", false, own_ticks),
            ),
            (
                "landing",
                landing_unit_args(
                    checkout,
                    "follow",
                    "epr",
                    Some("bafyland"),
                    "bafyhead",
                    own_ticks,
                ),
            ),
            (
                "deferral",
                deferral_unit_args(
                    checkout,
                    "follow",
                    "epr",
                    Some("bafyland"),
                    (parent, parent_ticks),
                    own_ticks,
                ),
            ),
        ];
        for (kind, args) in kinds {
            let (pid, ticks) = unit_asker(|flag| arg_after(&args, flag)).unwrap();
            assert_eq!(
                restart_unit_name(pid, ticks),
                asked,
                "{kind}: the unit's own name is its asker's ({args:?})"
            );
        }
    }

    #[test]
    fn a_carry_past_its_deadline_stops_its_unit_before_it_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = dir.path().join("runtime");
        fs::create_dir_all(runtime.join("systemd")).unwrap();
        let _socket =
            std::os::unix::net::UnixListener::bind(runtime.join("systemd/private")).unwrap();
        let linger = dir.path().join("linger");
        fs::create_dir(&linger).unwrap();
        fs::write(linger.join("steward"), b"").unwrap();
        let bin = dir.path().join("bin");
        fs::create_dir(&bin).unwrap();
        let (begun, stopped) = (dir.path().join("begun"), dir.path().join("stopped"));
        crate::fork_test::write_executable(
            &bin.join("systemd-run"),
            &format!("#!/bin/sh\n: > {}\nexec sleep 60\n", begun.display()),
        );
        crate::fork_test::write_executable(
            &bin.join("systemctl"),
            &format!("#!/bin/sh\necho \"$@\" > {}\n", stopped.display()),
        );
        let host = Host {
            runtime_dir: runtime,
            linger_dir: linger,
            user: Some("steward".into()),
            uid: 4242,
            own_cgroup: Some("/user.slice/user-4242.slice/session-3.scope".into()),
            systemd_run_paths: vec![bin.join("systemd-run")],
        };
        let ticks = proc_stat(std::process::id()).map(|(_, ticks)| ticks);
        let unit = restart_unit_name(std::process::id(), ticks.unwrap());
        let data_root = dir.path().join("data");
        fs::create_dir(&data_root).unwrap();
        let carried = carry_unit(&host, ticks, &["device".into()], |unit| unit.to_owned());
        let refused = record_hand_carry(&data_root, "hand", carried.map(Some)).unwrap_err();
        assert!(begun.exists(), "the unit's systemd-run ran: {refused}");
        assert_eq!(
            fs::read_to_string(&stopped).unwrap_or_default().trim(),
            format!("--user stop {unit}.service"),
            "{refused}"
        );
        assert!(
            refused.contains(&format!(
                "unit {unit}.service may have started; systemctl --user stop {unit}.service \
                 confirmed it stopped"
            )),
            "{refused}"
        );
        let row = receipt::newest(&data_root).unwrap();
        assert_eq!(row.outcome, "refused");
    }

    /// P: `--no-scope` starts plainly and runs no probe. On a host where the probe does run (it
    /// leaves a mark), the declined plan leaves none.
    #[test]
    fn no_scope_runs_no_probe() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = dir.path().join("runtime");
        fs::create_dir_all(runtime.join("systemd")).unwrap();
        let _socket =
            std::os::unix::net::UnixListener::bind(runtime.join("systemd/private")).unwrap();
        let linger = dir.path().join("linger");
        fs::create_dir(&linger).unwrap();
        fs::write(linger.join("steward"), b"").unwrap();
        let mark = dir.path().join("probed");
        let systemd_run = dir.path().join("systemd-run");
        crate::fork_test::write_executable(
            &systemd_run,
            &format!("#!/bin/sh\necho \"$@\" >> {}\n", mark.display()),
        );
        let host = Host {
            runtime_dir: runtime,
            linger_dir: linger,
            user: Some("steward".into()),
            uid: 4242,
            own_cgroup: Some("/user.slice/user-4242.slice/session-3.scope".into()),
            systemd_run_paths: vec![systemd_run],
        };
        let declined = plan_start(
            &host,
            dir.path(),
            Decline {
                enforcement: false,
                scope: true,
            },
        );
        assert_eq!(
            declined.scope.unwrap_err(),
            "the operator declined it with --no-scope"
        );
        assert!(!mark.exists(), "--no-scope ran the probe");
        let detected = plan_start(&host, dir.path(), Decline::default());
        assert!(detected.scope.is_ok());
        assert!(mark.exists(), "this host does run the probe");
    }

    /// M: a scoped `systemd-run` that cannot be spawned at all is a scope failure like any
    /// other: one line, then the plain start.
    #[test]
    fn a_scoped_spawn_that_fails_is_followed_by_a_plain_start() {
        let fixture = fixture(RECORDING_ARK);
        let missing = fixture.data_root.join("no-such-dir/systemd-run");
        let scope = Scope {
            systemd_run: missing.clone(),
            args: vec![],
            runtime_dir: scope::runtime_dir_of(4242),
        };
        let mut said = Vec::new();
        let started = start_ark_in(
            &mut said,
            &fixture.data_root,
            &fixture.head,
            &fixture.head_cid,
            &fixture.ark,
            StartPlan {
                scope: Ok(scope),
                decline: Decline::default(),
            },
            false,
        )
        .unwrap();
        assert!(!started.scoped);
        assert!(scope::runs_binary(started.pid, &fixture.ark));
        assert_eq!(
            String::from_utf8(said).unwrap(),
            format!(
                "device ark: ark runs without a cgroup of its own (systemd-run could not be \
                 started: {}: No such file or directory (os error 2))\n",
                missing.display()
            )
        );
        let cgroup = ark_cgroup(&fixture.data_root);
        stop_and_see_gone(&fixture, &started, &cgroup, false);
    }

    /// A scope whose `systemd-run` never execs ark is stopped at [`scope::SCOPE_WAIT`] (it is our
    /// own child), and ark then starts plainly.
    #[test]
    fn a_systemd_run_that_never_execs_ark_is_stopped_and_followed_by_a_plain_start() {
        let fixture = fixture(RECORDING_ARK);
        let stand_in = tempfile::tempdir().unwrap();
        // It stops itself: its exe stays the stand-in, it holds no child, it burns nothing.
        let scope = stand_in_scope(stand_in.path(), "kill -STOP $$");
        let mut said = Vec::new();
        let began = Instant::now();
        let started = start_ark_in(
            &mut said,
            &fixture.data_root,
            &fixture.head,
            &fixture.head_cid,
            &fixture.ark,
            StartPlan {
                scope: Ok(scope.clone()),
                decline: Decline::default(),
            },
            false,
        )
        .unwrap();
        assert!(began.elapsed() >= scope::SCOPE_WAIT);
        assert!(scope::runs_binary(started.pid, &fixture.ark));
        assert!(
            none_runs(&scope.systemd_run),
            "the stopped stand-in was killed"
        );
        let cgroup = ark_cgroup(&fixture.data_root);
        assert_eq!(cgroup, own_cgroup());
        assert_eq!(
            String::from_utf8(said).unwrap(),
            "device ark: ark runs without a cgroup of its own (systemd-run did not start ark \
             within 5s and was stopped)\n"
        );
        stop_and_see_gone(&fixture, &started, &cgroup, false);
    }

    /// Ark gets a full start watch from the moment the pid is ark, however long `systemd-run`
    /// took: an ark that dies one second after a one-second `systemd-run` is refused (counted
    /// from the spawn it would have read as up), and one that stays is recorded as the pid
    /// `systemd-run` exec'd it in.
    #[test]
    fn ark_gets_its_own_full_start_watch_under_a_slow_scope() {
        let stand_in = tempfile::tempdir().unwrap();
        let slow = stand_in_scope(stand_in.path(), "sleep 1; exec \"$0\" \"$@\"");

        let dying = fixture("sleep 1; exit 3");
        let refused = start_ark_in(
            &mut Vec::new(),
            &dying.data_root,
            &dying.head,
            &dying.head_cid,
            &dying.ark,
            StartPlan {
                scope: Ok(slow.clone()),
                decline: Decline::default(),
            },
            false,
        )
        .unwrap_err();
        assert!(refused.contains("REFUSED: ark exited at once"), "{refused}");

        let staying = fixture(RECORDING_ARK);
        let began = Instant::now();
        let started = start_ark_in(
            &mut Vec::new(),
            &staying.data_root,
            &staying.head,
            &staying.head_cid,
            &staying.ark,
            StartPlan {
                scope: Ok(slow),
                decline: Decline::default(),
            },
            false,
        )
        .unwrap();
        assert!(began.elapsed() >= Duration::from_secs(1) + scope::START_WATCH);
        let read = |name: &str| fs::read_to_string(staying.data_root.join(name)).unwrap();
        assert_eq!(read("pid").trim(), started.pid.to_string());
        assert!(scope::runs_binary(started.pid, &staying.ark));
        let cgroup = ark_cgroup(&staying.data_root);
        stop_and_see_gone(&staying, &started, &cgroup, false);
    }

    /// A declared grace no clock can hold (u64::MAX ms) neither panics nor hangs the stop: the
    /// clamp reads it at the stated maximum, a manifest file declaring it is refused on read (AQ),
    /// and an ark that stops at once is stopped at once.
    #[test]
    fn a_huge_declared_grace_cannot_make_the_stop_panic_or_hang() {
        assert_eq!(stop_wait(u64::MAX), MAX_STOP_GRACE + STOP_MARGIN);
        assert_eq!(stop_wait(0), STOP_MARGIN);
        assert_eq!(stop_wait(1_500), Duration::from_millis(1_500) + STOP_MARGIN);
        // The handover wait takes the same clamp; an undeclared grace waits HANDOVER_WAIT.
        assert_eq!(handover_wait(u64::MAX), MAX_STOP_GRACE + STOP_MARGIN);
        assert_eq!(handover_wait(0), HANDOVER_WAIT);
        assert_eq!(
            handover_wait(1_500),
            Duration::from_millis(1_500) + STOP_MARGIN
        );

        let fixture = fixture(RECORDING_ARK);
        let mut head = RuntimeManifest {
            processes: vec![ark_core::ChildSpec {
                name: "child".into(),
                kind: ark_core::manifest::ProcessKind::Native,
                artifact: ArtifactRef::Pinned {
                    cid: None,
                    sha256: "0".repeat(64),
                    bytes: None,
                },
                argv: vec!["{artifact}".into()],
                ..ark_core::ChildSpec::default()
            }],
            ..RuntimeManifest::default()
        };
        head.processes[0].policy.shutdown.grace_ms = u64::MAX;
        // A started stand-in ark (it exits on SIGTERM), then the huge grace in its manifest.
        let started = start_ark_in(
            &mut Vec::new(),
            &fixture.data_root,
            &fixture.head,
            &fixture.head_cid,
            &fixture.ark,
            StartPlan {
                scope: Err("a test".into()),
                decline: Decline::default(),
            },
            false,
        )
        .unwrap();
        fs::write(
            fixture.data_root.join("manifest.json"),
            declaration::render_manifest(&head).unwrap(),
        )
        .unwrap();
        let began = Instant::now();
        stop_ark(&fixture.data_root, &started, &mut StopRecord::default()).unwrap();
        assert!(began.elapsed() < Duration::from_secs(5));
    }

    /// Dropping a restart turn unlocks it even while a child forked by another thread is paused
    /// before exec with its inherited descriptor copy.
    #[cfg(unix)]
    #[test]
    fn a_restart_turn_ends_despite_a_forked_child() {
        let dir = tempfile::tempdir().unwrap();
        let turn = RestartTurn::take(dir.path()).unwrap();
        let (mut release, child) = park_child_before_exec();
        drop(turn);
        let reacquired = RestartTurn::take_within(dir.path(), Duration::ZERO);
        if let Err(error) = reacquired {
            panic!("{error}");
        }
        release.release();
        child.join();
    }

    #[test]
    fn carry_watch_expiry_needs_one_conclusive_failure_on_the_bound_grant() {
        let args = ["{artifact}", "flow", "carry", "watch", "--grant", "bound"].map(String::from);
        let expired = GrantCheck {
            check: "grant has not expired",
            passed: false,
            basis: GrantCheckBasis::Content,
            voids: false,
            detail: String::new(),
        };
        assert_eq!(
            expired_watch_grant(&args, |cid| {
                assert_eq!(cid, "bound");
                Some(vec![expired.clone()])
            }),
            Some("bound")
        );
        let healthy = GrantCheck {
            passed: true,
            ..expired.clone()
        };
        let unreadable = GrantCheck {
            basis: GrantCheckBasis::Unreadable,
            ..expired.clone()
        };
        let revoked = GrantCheck {
            check: "no void names the Commitment",
            ..expired.clone()
        };
        for result in [
            None,
            Some(vec![healthy]),
            Some(vec![unreadable]),
            Some(vec![expired, revoked]),
        ] {
            assert_eq!(expired_watch_grant(&args, |_| result), None);
        }
        assert_eq!(expired_watch_grant(&args[..5], |_| unreachable!()), None);
        assert_eq!(expired_watch_grant(&args[1..], |_| unreachable!()), None);
    }

    #[test]
    fn a_passport_present_but_unreadable_is_not_absent() {
        let root = tempfile::tempdir().unwrap();
        assert!(
            load_passport(root.path()).unwrap().is_none(),
            "none is absent"
        );
        assert!(live_orphan(root.path()).unwrap().is_none());
        fs::create_dir_all(root.path().join("ark")).unwrap();
        let path = root.path().join("ark/passport.json");
        fs::write(&path, b"{ not a passport").unwrap();
        let refused = load_passport(root.path()).unwrap_err();
        assert!(
            refused.starts_with(&format!(
                "REFUSED: {} is present but unreadable (",
                path.display()
            )),
            "{refused}"
        );
        assert!(
            !["remove", "delete", "rm "]
                .iter()
                .any(|word| refused.contains(word)),
            "the message never suggests deleting the passport: {refused}"
        );
        assert_eq!(live_orphan(root.path()).unwrap_err(), refused);
        // A passport that cannot be read at all (a directory in its place) is no absent one either.
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        assert!(load_passport(root.path()).is_err());
    }

    /// S: the refusal names the file and the error and says whether an ark runs for this data
    /// root; with none running it gives the way out, never deleting the file.
    #[test]
    fn an_unreadable_passport_is_refused_saying_whether_ark_runs() {
        let path = Path::new("/d/ark/passport.json");
        assert_eq!(
            unreadable_passport(path, "EOF", Some(42)),
            "REFUSED: /d/ark/passport.json is present but unreadable (EOF); ark pid 42 runs for \
             this data root and rewrites its passport itself, so it was left alone and nothing \
             was stopped"
        );
        assert_eq!(
            unreadable_passport(path, "EOF", None),
            "REFUSED: /d/ark/passport.json is present but unreadable (EOF); no ark runs for this \
             data root. Way out: check that no ark and none of its children run for this data \
             root, move the file aside and keep it (mv /d/ark/passport.json \
             /d/ark/passport.json.unreadable), then run `epr device supervise` again; the \
             incarnation count starts again"
        );
    }

    /// S: with a moved head and an unreadable passport, supervise refuses before the stop and
    /// the running ark is left alone (this also pins read-before-stop); `--status` still says
    /// what the record proves, then the passport error on its own line.
    #[test]
    fn an_unreadable_passport_leaves_a_running_ark_alone() {
        let fixture = fixture(RECORDING_ARK);
        let started = start_ark_in(
            &mut Vec::new(),
            &fixture.data_root,
            &fixture.head,
            &fixture.head_cid,
            &fixture.ark,
            StartPlan {
                scope: Err("declined by the test".to_owned()),
                decline: Decline::default(),
            },
            false,
        )
        .unwrap();
        fs::create_dir_all(fixture.data_root.join("ark")).unwrap();
        let path = fixture.data_root.join("ark/passport.json");
        fs::write(&path, b"{ not a passport").unwrap();
        let mut moved = fixture.head.clone();
        moved.processes[0].name = "moved".into();
        let held = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let refused = supervise(
                &fixture.data_root,
                None,
                &moved,
                None,
                false,
                None,
                "hand",
                &mut StopRecord::default(),
            )
            .unwrap_err();
            assert!(
                refused.contains(&format!("ark pid {} runs for this data root", started.pid)),
                "{refused}"
            );
            assert!(
                running(&fixture.data_root).unwrap().is_some(),
                "ark was stopped"
            );
            assert!(!fixture.data_root.join("stopped").exists());
            let status = read_status(&fixture.data_root, &moved).unwrap();
            let text = status_text(&status);
            let lines: Vec<_> = text.lines().collect();
            assert_eq!(
                lines[0],
                format!(
                    "device ark: running pid {} (proven ark), not scoped, started with \
                     enforcement on and the scope by detection",
                    started.pid
                )
            );
            assert!(lines[1].starts_with("device ark: REFUSED: "), "{text}");
            assert_eq!(lines.len(), 2, "{text}");
        }));
        stop_ark(&fixture.data_root, &started, &mut StopRecord::default()).unwrap();
        if let Err(panic) = held {
            std::panic::resume_unwind(panic);
        }
    }

    /// T: an ark started through a symlink is still this ark after the symlink is retargeted:
    /// `running()` finds it and a stop ends it. The proof is what `/proc/<pid>/exe` read at start.
    #[test]
    fn an_ark_started_through_a_symlink_stays_this_ark_after_a_retarget() {
        let fixture = fixture(RECORDING_ARK);
        let links = tempfile::tempdir().unwrap();
        let link = links.path().join("ark");
        std::os::unix::fs::symlink(&fixture.ark, &link).unwrap();
        let started = start_ark_in(
            &mut Vec::new(),
            &fixture.data_root,
            &fixture.head,
            &fixture.head_cid,
            &link,
            StartPlan {
                scope: Err("declined by the test".to_owned()),
                decline: Decline::default(),
            },
            false,
        )
        .unwrap();
        let other = links.path().join("other");
        fs::copy("/bin/true", &other).unwrap();
        fs::remove_file(&link).unwrap();
        std::os::unix::fs::symlink(&other, &link).unwrap();
        let held = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let found = running(&fixture.data_root).unwrap();
            assert_eq!(
                found.map(|s| s.pid),
                Some(started.pid),
                "no longer this ark"
            );
        }));
        if let Err(panic) = held {
            // Not this ark by the old rule: end the stand-in by its own pid, which this test
            // started, then fail.
            let _ = Command::new("kill").arg(started.pid.to_string()).status();
            std::panic::resume_unwind(panic);
        }
        // AD 4: a restart through the retargeted link stops the ark started before the retarget
        // and starts the new target, which is then this ark.
        let newer = links.path().join("newer-ark");
        fs::copy(&fixture.ark, &newer).unwrap();
        fs::remove_file(&link).unwrap();
        std::os::unix::fs::symlink(&newer, &link).unwrap();
        let restarted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            stop_and_see_gone(&fixture, &started, &own_cgroup(), false);
            fs::remove_file(fixture.data_root.join("stopped")).unwrap();
            let again = start_ark_in(
                &mut Vec::new(),
                &fixture.data_root,
                &fixture.head,
                &fixture.head_cid,
                &link,
                StartPlan {
                    scope: Err("declined by the test".to_owned()),
                    decline: Decline::default(),
                },
                false,
            )
            .unwrap();
            assert_ne!(again.pid, started.pid);
            assert_eq!(again.exe, Some(fs::canonicalize(&newer).unwrap()));
            assert_eq!(
                running(&fixture.data_root).unwrap().map(|s| s.pid),
                Some(again.pid)
            );
            stop_and_see_gone(&fixture, &again, &own_cgroup(), false);
        }));
        if let Err(panic) = restarted {
            // End any stand-in this test started, by its own pid, then fail.
            let _ = Command::new("kill").arg(started.pid.to_string()).status();
            if let Ok(text) = fs::read_to_string(fixture.data_root.join("pid")) {
                let _ = Command::new("kill").arg(text.trim()).status();
            }
            std::panic::resume_unwind(panic);
        }
    }

    /// A stand-in ark with one child of its own (`sleep`), whose pid it records in `child`.
    const PARENT_ARK: &str = "sleep 300 &\n\
         echo \"$!\" > \"$PWD/child\"\n\
         trap 'kill $!; exit 0' TERM\n\
         while :; do sleep 0.1; done";

    /// `ark/passport.json` with one row per `(name, pid, ready, started_at_epoch_ms)`.
    fn write_passport_rows(data_root: &Path, rows: &[(&str, Option<u32>, bool, u64)]) {
        let processes: Vec<_> = rows
            .iter()
            .map(|(name, pid, ready, at)| {
                serde_json::json!({
                    "name": name, "artifact_sha256": "0".repeat(64), "artifact_path": "/x",
                    "pid": pid, "started_at_epoch_ms": pid.map(|_| *at), "ready": ready,
                    "effective_tier": "none", "deaths_in_window": 0,
                })
            })
            .collect();
        fs::create_dir_all(data_root.join("ark")).unwrap();
        fs::write(
            data_root.join("ark/passport.json"),
            serde_json::to_vec(&serde_json::json!({
                "schema": 1, "kind": "runtime-passport", "manifest": "m", "node": null,
                "incarnation": 1, "ark_version": "t", "processes": processes,
                "last_verdict": null, "updated_at_epoch_ms": 0,
            }))
            .unwrap(),
        )
        .unwrap();
    }

    /// AW: a hand restart (`only: None`) waits for the children ark is expected to keep running,
    /// the permanent ones. A transient child that has exited cleanly (no pid) is not waited for,
    /// so a healthy device ends `ready` with the true seconds; a permanent child that never
    /// becomes ready still ends `not-ready`. The first-spawn wait is spent before either call, so
    /// a child that is waited for and absent would be overdue at once.
    #[test]
    fn a_hand_restart_waits_only_for_the_children_ark_keeps_running() {
        let fixture = fixture(PARENT_ARK);
        let mut started = start_ark_in(
            &mut Vec::new(),
            &fixture.data_root,
            &fixture.head,
            &fixture.head_cid,
            &fixture.ark,
            StartPlan {
                scope: Err("declined by the test".to_owned()),
                decline: Decline::default(),
            },
            false,
        )
        .unwrap();
        let checked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            started.started_at_epoch_ms = 0;
            let deadline = Instant::now() + Duration::from_secs(10);
            let child: u32 = loop {
                if let Some(pid) = fs::read_to_string(fixture.data_root.join("child"))
                    .ok()
                    .and_then(|text| text.trim().parse().ok())
                {
                    break pid;
                }
                assert!(Instant::now() < deadline, "the stand-in never spawned");
                thread::sleep(Duration::from_millis(50));
            };
            let mut head = fixture.head.clone();
            head.processes[0].name = "keeper".into();
            head.processes[0].readiness =
                vec![ark_core::Probe::ExecutableIdentity { patience_ms: 0 }];
            let mut once = head.processes[0].clone();
            once.name = "once".into();
            once.policy.restart = ark_core::manifest::Restart::Transient;
            head.processes.push(once);

            write_passport_rows(
                &fixture.data_root,
                &[
                    ("keeper", Some(child), true, epoch_ms()),
                    ("once", None, false, 0),
                ],
            );
            let took = wait_children(&fixture.data_root, &head, &started, None)
                .unwrap_or_else(|(_, why)| panic!("{why}"));
            assert!(took < Duration::from_secs(5), "{took:?}");

            write_passport_rows(
                &fixture.data_root,
                &[("keeper", Some(child), false, 0), ("once", None, false, 0)],
            );
            let (_, why) = wait_children(&fixture.data_root, &head, &started, None).unwrap_err();
            assert!(
                why.starts_with("not ready: keeper (readiness budget") && !why.contains("once"),
                "{why}"
            );
        }));
        let _ = Command::new("kill").arg(started.pid.to_string()).status();
        if let Ok(text) = fs::read_to_string(fixture.data_root.join("child")) {
            let _ = Command::new("kill").arg(text.trim()).status();
        }
        if let Err(panic) = checked {
            std::panic::resume_unwind(panic);
        }
    }

    /// T: `--data-root` is absolute from parse on, a relative one resolved against the working
    /// directory.
    #[test]
    fn a_relative_data_root_is_made_absolute_at_parse() {
        let here = std::env::current_dir().unwrap();
        assert_eq!(data_root_arg("no-such-root/x"), here.join("no-such-root/x"));
        let root = tempfile::tempdir().unwrap();
        let canonical = fs::canonicalize(root.path()).unwrap();
        assert_eq!(data_root_arg(&root.path().to_string_lossy()), canonical);
        assert!(data_root_arg(".").is_absolute());
    }

    /// U: a landing restart from under ark ignores `ARK_BIN`, resolves ark as if it were unset
    /// and says so in one line; from outside ark `ARK_BIN` is taken. A hand supervise from a
    /// child with `ARK_BIN` set is still refused.
    #[test]
    fn a_landing_restart_from_under_ark_ignores_ark_bin_and_says_so() {
        let data_root = tempfile::tempdir().unwrap();
        let recorded = data_root.path().join("recorded-ark");
        fs::copy("/bin/true", &recorded).unwrap();
        let named = data_root.path().join("named-ark");
        fs::copy("/bin/true", &named).unwrap();
        let ark = Started {
            pid: 100,
            ark: recorded.clone(),
            ..Started::default()
        };
        write_atomic(
            &data_root.path().join("supervise.json"),
            &serde_json::to_vec(&ark).unwrap(),
        )
        .unwrap();
        let below = proc_tree(&[("self", "/s", 100), ("100", "/s", 1)]);
        let (chosen, said) = landing_ark(
            below.path(),
            data_root.path(),
            &ark,
            Some(named.clone().into_os_string()),
        )
        .unwrap();
        assert_eq!(chosen, recorded);
        assert_eq!(
            said.as_deref(),
            Some(
                format!(
                    "device ark: ARK_BIN={} ignored: this landing restart runs under ark pid 100, \
                     and a child of ark does not choose the ark that replaces its own; ark is {} \
                     (recorded in supervise.json)",
                    named.display(),
                    recorded.display()
                )
                .as_str()
            )
        );
        let outside = proc_tree(&[("self", "/t", 1), ("100", "/s", 1)]);
        let (chosen, said) = landing_ark(
            outside.path(),
            data_root.path(),
            &ark,
            Some(named.clone().into_os_string()),
        )
        .unwrap();
        assert_eq!((chosen, said), (named, None));
        // The hand path is unchanged: a child naming ARK_BIN is refused.
        assert!(
            refuse_from_under_ark(below.path(), &ark, Decline::default(), true, false).is_err()
        );
    }

    /// V: where `pidfd_open` fails with ENOSYS or EPERM, the stop runs the same proofs, signals
    /// by pid and says so once; a record naming another process is still refused unsignalled.
    /// A stand-in ark that, on its first SIGTERM, takes `SLOW_STOP_S` seconds to go (past the
    /// estimate a zero grace gives, [`STOP_MARGIN`]); a later one stops at once.
    const SLOW_STOP_S: u64 = 13;

    fn slow_stop_ark() -> String {
        format!(
            "echo \"$$\" > \"$PWD/pid\"\n\
             if [ -e \"$PWD/slow-done\" ]; then trap 'exit 0' TERM; else \
             trap ': > \"$PWD/slow-done\"; sleep {SLOW_STOP_S}; exit 0' TERM; fi\n\
             while :; do sleep 0.1; done"
        )
    }

    fn start_stand_in(fixture: &Fixture) -> Started {
        start_ark_in(
            &mut Vec::new(),
            &fixture.data_root,
            &fixture.head,
            &fixture.head_cid,
            &fixture.ark,
            StartPlan {
                scope: Err("declined by the test".to_owned()),
                decline: Decline::default(),
            },
            false,
        )
        .unwrap()
    }

    /// The head written as `<data root>/manifest.json` with every grace set to `grace_ms`, as a
    /// child of the same uid could rewrite it.
    fn write_manifest_grace(fixture: &Fixture, grace_ms: u64) {
        let mut head = fixture.head.clone();
        for process in &mut head.processes {
            process.policy.shutdown.grace_ms = grace_ms;
        }
        fs::write(
            fixture.data_root.join("manifest.json"),
            serde_json::to_string(&head).unwrap(),
        )
        .unwrap();
    }

    /// AL 3, 6, AP 2: an ark that outlives the old estimate and then exits is waited out, with a
    /// still-waiting line naming its pid and the seconds so far, and the stop it sent is
    /// returned. The manifest says `grace_ms: 0` (an estimate of 10 s), and the stop is still
    /// waited out past it. This proves the wait only: the new ark's start and the row a carried
    /// unit writes after it are the integration test
    /// `a_hand_supervise_from_a_grandchild_of_ark_is_carried_and_a_new_ark_comes_up`, and the
    /// bound production hands down is
    /// `the_production_stop_waits_to_the_hard_bound_whatever_the_manifest_says`.
    #[test]
    fn a_stop_past_its_estimate_is_waited_out_saying_so() {
        let fixture = fixture(&slow_stop_ark());
        let old = start_stand_in(&fixture);
        // After the start, as a child of the same uid could: ark keeps the grace it read.
        write_manifest_grace(&fixture, 0);
        let estimate = fs::read_to_string(fixture.data_root.join("manifest.json"))
            .ok()
            .and_then(|text| RuntimeManifest::from_json(&text).ok())
            .map(|m| stop_wait(longest_grace(&m)));
        assert_eq!(
            estimate,
            Some(STOP_MARGIN),
            "the rewritten manifest reads as grace 0"
        );
        let mut said = Vec::new();
        let mut stopped = StopRecord::default();
        let begun = Instant::now();
        let result = stop_ark_by(
            &fixture.data_root,
            &old,
            open_pidfd,
            &mut |l| said.push(l.to_owned()),
            STOP_BOUND,
            &mut stopped,
        );
        if result.is_err() {
            let _ = Command::new("kill")
                .args(["-KILL", &old.pid.to_string()])
                .status();
        }
        assert_eq!(result, Ok(()), "{said:?}");
        assert!(
            begun.elapsed() > STOP_MARGIN,
            "the stop outlived the old estimate"
        );
        let still = said
            .iter()
            .find(|l| l.contains("still waiting"))
            .unwrap_or_else(|| panic!("a still-waiting line: {said:?}"));
        assert!(
            still.contains(&format!("ark pid {} to stop, 1", old.pid))
                && still.contains("s so far"),
            "{still}"
        );
        assert_eq!(
            stopped,
            StopRecord(vec![Signalled::Ark {
                pid: old.pid,
                start_ticks: old.start_ticks
            }])
        );
    }

    /// AQ, AV: epr's grace bound is ark core's constant. A `manifest.json` declaring one
    /// millisecond more is still read where `stop_ark_by` reads it (never refused there), and
    /// its estimate is the bound; refusing it is a separate check ([`preflight`]), which runs
    /// before anything is stopped and names the cure.
    #[test]
    fn the_stop_grace_bound_is_arks_and_a_longer_grace_is_estimated_at_the_bound() {
        assert_eq!(
            MAX_STOP_GRACE,
            Duration::from_millis(ark_core::manifest::MAX_SHUTDOWN_GRACE_MS)
        );
        assert_eq!(STOP_BOUND, MAX_STOP_GRACE + STOP_MARGIN);
        let fixture = fixture(RECORDING_ARK);
        write_manifest_grace(&fixture, ark_core::manifest::MAX_SHUTDOWN_GRACE_MS);
        assert_eq!(stop_estimate(&fixture.data_root), STOP_BOUND);
        write_manifest_grace(&fixture, ark_core::manifest::MAX_SHUTDOWN_GRACE_MS + 1);
        let text = fs::read_to_string(fixture.data_root.join("manifest.json")).unwrap();
        assert!(RuntimeManifest::from_json(&text).is_ok());
        assert_eq!(stop_estimate(&fixture.data_root), STOP_BOUND);
        write_manifest_grace(&fixture, 0);
        assert_eq!(stop_estimate(&fixture.data_root), STOP_MARGIN);
        let mut head = fixture.head.clone();
        head.processes[0].policy.shutdown.grace_ms = ark_core::manifest::MAX_SHUTDOWN_GRACE_MS + 1;
        let refused = preflight(&head).unwrap_err();
        assert!(
            refused.contains(&format!("process {} declares", head.processes[0].name))
                && refused.contains("600001")
                && refused.contains("600000 ms")
                && refused.contains("`epr device apply --base <manifest.json>`"),
            "{refused}"
        );
    }

    /// AP 1: the wait production hands down is [`STOP_BOUND`], whatever `manifest.json` says.
    /// Beside a manifest of `grace_ms: 0` (an estimate of [`STOP_MARGIN`]), an ark that takes
    /// [`SLOW_STOP_S`] s to go is waited out by [`stop_ark`] itself, the call every restart path
    /// makes; a bound taken from that file would give up at the estimate.
    #[test]
    fn the_production_stop_waits_to_the_hard_bound_whatever_the_manifest_says() {
        let fixture = fixture(&slow_stop_ark());
        let old = start_stand_in(&fixture);
        write_manifest_grace(&fixture, 0);
        let mut stopped = StopRecord::default();
        let result = stop_ark(&fixture.data_root, &old, &mut stopped);
        if result.is_err() {
            let _ = Command::new("kill")
                .args(["-KILL", &old.pid.to_string()])
                .status();
        }
        assert_eq!(result, Ok(()), "stop_ark gave up before its ark was gone");
        assert!(!is_same_process(old.pid, old.start_ticks));
        assert_eq!(
            stopped,
            StopRecord(vec![Signalled::Ark {
                pid: old.pid,
                start_ticks: old.start_ticks
            }])
        );
    }

    /// AL 4, 6: at the hard bound (injected here, so the test takes seconds) the stop is
    /// `failed`, never a refusal: the line names the pid signalled and that it still runs.
    #[test]
    fn a_stop_past_the_hard_bound_fails_naming_the_pid_that_still_runs() {
        let fixture =
            fixture("echo \"$$\" > \"$PWD/pid\"\ntrap '' TERM\nwhile :; do sleep 0.1; done");
        let started = start_stand_in(&fixture);
        let mut stopped = StopRecord::default();
        let result = stop_ark_by(
            &fixture.data_root,
            &started,
            open_pidfd,
            &mut |_| {},
            Duration::from_secs(2),
            &mut stopped,
        );
        let alive = is_same_process(started.pid, started.start_ticks);
        let _ = Command::new("kill")
            .args(["-KILL", &started.pid.to_string()])
            .status();
        let error = result.unwrap_err();
        assert!(alive, "nothing escalated past SIGTERM");
        assert!(!error.starts_with("REFUSED"), "{error}");
        assert!(
            error.starts_with(&format!(
                "ark pid {} was signalled and still runs 2s after its stop",
                started.pid
            )),
            "{error}"
        );
        assert!(
            error.contains("epr device supervise"),
            "the cure stays: {error}"
        );
        let err: Outcome<ExitCode> = Err(error.clone());
        assert_eq!(
            carried_outcome(
                &err,
                Some(started.pid),
                Some(started.pid),
                &stopped,
                &|_, _| true
            ),
            ("failed", Some(error))
        );
    }

    /// AR: a stop that reaches the bound (injected, so this takes seconds) leaves the old ark
    /// running, and `supervise_recorded` still writes `failed` naming the pid signalled, that it
    /// still runs and the cure, on the arrival trigger and for a carried unit (which hands in its
    /// turn), whatever `after` reads. A plain in-line hand supervise still writes no row
    /// (recorded, not built). The head declares no process, so the stop is the whole call.
    #[test]
    fn a_stop_past_the_bound_is_failed_on_every_recorded_trigger() {
        for (trigger, carried, recorded) in [
            ("arrival", false, true),
            ("hand", true, true),
            ("hand", false, false),
        ] {
            let fixture =
                fixture("echo \"$$\" > \"$PWD/pid\"\ntrap '' TERM\nwhile :; do sleep 0.1; done");
            let started = start_stand_in(&fixture);
            let head = RuntimeManifest::default();
            let held = carried.then(|| RestartTurn::take(&fixture.data_root).unwrap());
            let mut stopped = StopRecord::default();
            let result = with_stop_bound(Duration::from_secs(2), || {
                supervise_recorded(
                    &fixture.data_root,
                    None,
                    &head,
                    None,
                    false,
                    None,
                    trigger,
                    held,
                    &mut stopped,
                )
            });
            let alive = is_same_process(started.pid, started.start_ticks);
            let _ = Command::new("kill")
                .args(["-KILL", &started.pid.to_string()])
                .status();
            let error = result.unwrap_err();
            assert!(alive, "{trigger}/{carried}: nothing escalated past SIGTERM");
            assert_eq!(
                stopped,
                StopRecord(vec![Signalled::Ark {
                    pid: started.pid,
                    start_ticks: started.start_ticks
                }])
            );
            let row = receipt::newest(&fixture.data_root);
            if !recorded {
                assert!(row.is_none(), "an in-line hand writes no row: {row:?}");
                continue;
            }
            let row = row.unwrap_or_else(|| panic!("{trigger}/{carried}: no row; {error}"));
            assert_eq!(
                (row.trigger.as_str(), row.outcome.as_str()),
                (trigger, "failed")
            );
            let reason = row.reason.unwrap_or_default();
            assert!(
                reason.contains(&format!(
                    "ark pid {} was signalled and still runs",
                    started.pid
                )) && reason.contains("epr device supervise"),
                "{reason}"
            );
        }
    }

    /// AX 1: a stop that reaches the bound while a different ark has started (a landing that
    /// took the device in that window) writes `failed` naming the pid signalled, that it still
    /// runs, and that a different ark, with its pid, runs now, as a carried unit's outcome says.
    /// The first stand-in marks that it was signalled; the test then starts the second, which
    /// is recorded as the device's ark.
    #[test]
    fn a_stop_past_the_bound_says_a_different_ark_runs_now() {
        let fixture = fixture(
            "echo \"$$\" > \"$PWD/pid\"\ntrap 'touch \"$PWD/termed\"' TERM\nwhile :; do sleep 0.1; done",
        );
        let first = start_stand_in(&fixture);
        let head = RuntimeManifest::default();
        let mut stopped = StopRecord::default();
        let second = std::sync::Mutex::new(None::<Started>);
        let result = thread::scope(|scope| {
            scope.spawn(|| {
                let deadline = Instant::now() + Duration::from_secs(10);
                while !fixture.data_root.join("termed").exists() && Instant::now() < deadline {
                    thread::sleep(Duration::from_millis(20));
                }
                *second.lock().unwrap() = Some(start_stand_in(&fixture));
            });
            with_stop_bound(Duration::from_secs(3), || {
                supervise_recorded(
                    &fixture.data_root,
                    None,
                    &head,
                    None,
                    false,
                    None,
                    "arrival",
                    None,
                    &mut stopped,
                )
            })
        });
        let second = second.into_inner().unwrap();
        for pid in std::iter::once(first.pid).chain(second.as_ref().map(|s| s.pid)) {
            let _ = Command::new("kill")
                .args(["-KILL", &pid.to_string()])
                .status();
        }
        let second = second.expect("the second stand-in never started");
        let error = result.unwrap_err();
        let row = receipt::newest(&fixture.data_root).unwrap_or_else(|| panic!("no row; {error}"));
        assert_eq!(
            (row.trigger.as_str(), row.outcome.as_str()),
            ("arrival", "failed")
        );
        let reason = row.reason.unwrap_or_default();
        assert!(
            reason.contains(&format!(
                "ark pid {} was signalled and still runs",
                first.pid
            )) && reason.contains(&format!("a different ark, pid {}, runs now", second.pid)),
            "{reason}"
        );
    }

    /// AM 3: the SIGTERM `stop_ark_by` sends to a real stand-in is in the record it returns.
    #[test]
    fn a_stop_returns_the_signal_it_sent() {
        let fixture = fixture(RECORDING_ARK);
        let started = start_stand_in(&fixture);
        let mut stopped = StopRecord::default();
        stop_ark_by(
            &fixture.data_root,
            &started,
            open_pidfd,
            &mut |_| {},
            STOP_BOUND,
            &mut stopped,
        )
        .unwrap();
        assert_eq!(
            stopped,
            StopRecord(vec![Signalled::Ark {
                pid: started.pid,
                start_ticks: started.start_ticks
            }])
        );
    }

    /// AM 3: the handover's SIGINT to a real stand-in daemon is in the record, with its pid.
    #[test]
    fn a_handover_returns_the_interrupt_it_sent() {
        fn released() -> Result<(PathBuf, bool), String> {
            Ok((PathBuf::from("/nonexistent/serve.lock"), false))
        }
        let mut daemon = Command::new("/bin/sleep").arg("60").spawn().unwrap();
        let pid = daemon.id();
        let start_ticks = proc_stat(pid).unwrap().1;
        let holder = Holder {
            pid,
            start_ticks,
            lock: PathBuf::from("/nonexistent/serve.lock"),
            wait: Duration::from_secs(2),
            ark: None,
        };
        let mut stopped = StopRecord::default();
        let result = hand_over_by(&holder, released, &mut stopped);
        let status = daemon.wait().unwrap();
        assert_eq!(result, Ok(()));
        assert_eq!(
            std::os::unix::process::ExitStatusExt::signal(&status),
            Some(libc::SIGINT),
            "{status}"
        );
        assert_eq!(
            stopped,
            StopRecord(vec![Signalled::PeerServe { pid, start_ticks }])
        );
    }

    #[test]
    fn a_stop_without_a_pidfd_proves_the_same_and_signals_by_pid() {
        fn no_pidfd(_: libc::pid_t) -> std::io::Result<std::os::fd::OwnedFd> {
            Err(std::io::Error::from_raw_os_error(libc::ENOSYS))
        }
        fn not_permitted(_: libc::pid_t) -> std::io::Result<std::os::fd::OwnedFd> {
            Err(std::io::Error::from_raw_os_error(libc::EPERM))
        }
        let fixture = fixture(RECORDING_ARK);
        let started = start_ark_in(
            &mut Vec::new(),
            &fixture.data_root,
            &fixture.head,
            &fixture.head_cid,
            &fixture.ark,
            StartPlan {
                scope: Err("declined by the test".to_owned()),
                decline: Decline::default(),
            },
            false,
        )
        .unwrap();
        // A record naming another binary is refused with no pidfd too, and nothing is signalled.
        let elsewhere = fixture.data_root.join("other-ark");
        fs::copy("/bin/sh", &elsewhere).unwrap();
        let mislabelled = Started {
            ark: elsewhere.clone(),
            exe: Some(elsewhere),
            ..started.clone()
        };
        let mut said = Vec::new();
        let mut refused_record = StopRecord::default();
        let refused = stop_ark_by(
            &fixture.data_root,
            &mislabelled,
            not_permitted,
            &mut |l| said.push(l.to_owned()),
            STOP_BOUND,
            &mut refused_record,
        );
        assert!(refused_record.is_empty(), "nothing was signalled");
        let mut stopped_said = Vec::new();
        let stopped = stop_ark_by(
            &fixture.data_root,
            &started,
            no_pidfd,
            &mut |l| stopped_said.push(l.to_owned()),
            STOP_BOUND,
            &mut StopRecord::default(),
        );
        if stopped.is_err() {
            let _ = Command::new("kill").arg(started.pid.to_string()).status();
        }
        assert!(
            refused
                .as_ref()
                .is_err_and(|e| e.contains("nothing was signalled")),
            "{refused:?}"
        );
        assert!(said.is_empty(), "{said:?}");
        stopped.unwrap();
        assert!(
            fixture.data_root.join("stopped").exists(),
            "no SIGTERM reached the ark"
        );
        assert_eq!(
            stopped_said,
            [format!(
                "device ark: no pidfd could be had for ark pid {} ({}); the stop signal went \
                 by pid, after the same proofs (start tick, executable, arguments)",
                started.pid,
                std::io::Error::from_raw_os_error(libc::ENOSYS)
            )]
        );
    }

    /// W1: inside an outer container `.scope`, ark's own scope is the innermost `.scope`
    /// ancestor of its cgroup; a process elsewhere in the container is not under ark.
    #[test]
    fn an_outer_container_scope_is_not_arks_own() {
        let ark = Started {
            pid: 100,
            scoped: true,
            ..Started::default()
        };
        let arks = "/box.scope/app.slice/run-p100-i1.scope/ark-x-supervisor";
        let beside = proc_tree(&[
            ("self", "/box.scope/app.slice/other.service", 1),
            ("100", arks, 1),
        ]);
        assert_eq!(ark_above(beside.path(), &ark), None);
        let within = proc_tree(&[
            (
                "self",
                "/box.scope/app.slice/run-p100-i1.scope/ark-x-child-a",
                1,
            ),
            ("100", arks, 1),
        ]);
        assert_eq!(ark_above(within.path(), &ark), Some(100));
    }

    /// AD 7: the deferred worker's output lands in the data root beside ark.log, both streams;
    /// with no data root it goes nowhere.
    #[test]
    fn the_deferred_workers_output_lands_beside_ark_log() {
        let root = tempfile::tempdir().unwrap();
        let (out, err) = worker_output(Some(root.path().to_owned()));
        let status = Command::new("/bin/sh")
            .args(["-c", "echo said; echo failed >&2"])
            .stdout(out)
            .stderr(err)
            .status()
            .unwrap();
        assert!(status.success());
        let log = fs::read_to_string(root.path().join(WORKER_LOG)).unwrap();
        assert!(log.contains("said") && log.contains("failed"), "{log}");
        let (out, _) = worker_output(None);
        drop(out);
    }

    /// AD 5: an ark that exits between its start and its record is refused through
    /// `start_ark_in` itself, never recorded, and reaped: no zombie is left behind.
    #[test]
    fn a_zombie_is_not_recorded_as_a_started_ark() {
        use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
        static PID: AtomicU32 = AtomicU32::new(0);
        static TICKS: AtomicU64 = AtomicU64::new(0);
        /// Ends the stand-in and waits until it is a zombie, then reads it as a start would.
        fn exits_first(pid: u32) -> Outcome<u64> {
            PID.store(pid, Ordering::SeqCst);
            let _ = Command::new("kill")
                .args(["-KILL", &pid.to_string()])
                .status();
            let deadline = Instant::now() + Duration::from_secs(10);
            while proc_stat(pid).map(|(state, _)| state) != Some('Z') {
                assert!(Instant::now() < deadline, "pid {pid} never became a zombie");
                thread::sleep(Duration::from_millis(10));
            }
            TICKS.store(proc_stat(pid).map_or(0, |(_, t)| t), Ordering::SeqCst);
            recordable_ticks(pid)
        }
        let fixture = fixture(RECORDING_ARK);
        let refused = start_ark_by(
            &mut Vec::new(),
            &fixture.data_root,
            (&fixture.head, &fixture.head_cid),
            &fixture.ark,
            StartPlan {
                scope: Err("declined by the test".to_owned()),
                decline: Decline::default(),
            },
            false,
            exits_first,
        )
        .unwrap_err();
        let pid = PID.load(Ordering::SeqCst);
        assert_eq!(
            refused,
            format!("ark pid {pid} exited before it could be recorded")
        );
        assert!(!fixture.data_root.join("supervise.json").exists());
        let ticks = TICKS.load(Ordering::SeqCst);
        assert_ne!(ticks, 0);
        assert_ne!(
            proc_stat(pid).map(|(_, t)| t),
            Some(ticks),
            "pid {pid} was left a zombie"
        );
        assert!(recordable_ticks(std::process::id()).is_ok());
    }

    #[test]
    fn proc_stat_reads_this_process_and_survives_a_spaced_name() {
        let (state, ticks) = proc_stat(std::process::id()).unwrap();
        assert_ne!(state, 'Z');
        assert!(is_same_process(std::process::id(), ticks));
        assert!(!is_same_process(std::process::id(), ticks + 1));
        assert!(proc_started_epoch_ms(std::process::id()).unwrap() <= epoch_ms());
    }

    #[test]
    fn a_worktree_resolves_to_its_main_checkout_and_a_plain_root_to_itself() {
        let dir = tempfile::tempdir().unwrap();
        let main = dir.path().join("main");
        let wt_git = main.join(".git/worktrees/wt");
        fs::create_dir_all(&wt_git).unwrap();
        fs::write(wt_git.join("commondir"), "../..\n").unwrap();
        let wt = dir.path().join("wt");
        fs::create_dir_all(&wt).unwrap();
        fs::write(wt.join(".git"), format!("gitdir: {}\n", wt_git.display())).unwrap();
        let main = fs::canonicalize(&main).unwrap();
        assert_eq!(main_checkout(&wt), main);
        assert_eq!(default_data_root(&wt), main.join(DATA_REL));
        assert_eq!(main_checkout(&main), main);
    }

    #[test]
    fn an_unreadable_passport_refuses_to_reset_the_incarnation() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(carried_incarnation(dir.path()).unwrap(), 0);
        fs::create_dir_all(dir.path().join("ark")).unwrap();
        fs::write(dir.path().join("ark/passport.json"), "{").unwrap();
        assert!(carried_incarnation(dir.path())
            .unwrap_err()
            .contains("incarnation"));
    }

    #[test]
    fn the_recorded_ark_is_reused_only_while_it_is_executable() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        assert!(recorded_ark(dir.path()).is_none(), "no record");
        let ark = dir.path().join("ark-bin");
        fs::write(&ark, "#!/bin/sh\n").unwrap();
        let record = Started {
            pid: 1,
            start_ticks: 0,
            manifest_cid: "bafy".into(),
            ark: ark.clone(),
            started_at_epoch_ms: 0,
            ..Started::default()
        };
        write_atomic(
            &dir.path().join("supervise.json"),
            &serde_json::to_vec(&record).unwrap(),
        )
        .unwrap();
        fs::set_permissions(&ark, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(recorded_ark(dir.path()).is_none(), "not executable");
        fs::set_permissions(&ark, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            recorded_ark(dir.path()),
            Some(ark.clone()),
            "read although that ark no longer runs"
        );
        fs::remove_file(&ark).unwrap();
        assert!(recorded_ark(dir.path()).is_none(), "gone");
    }

    /// K: a recorded pid that is alive at its recorded start tick but does not run this data
    /// root's ark (here our own `sleep`, recorded with `sleep` as its ark so the exe matches and
    /// only the arguments do not) is not a running ark, and a stop refuses it in one line naming
    /// the pid and what it runs, signalling nothing.
    #[test]
    fn a_record_whose_pid_is_not_this_ark_is_never_signalled() {
        let dir = tempfile::tempdir().unwrap();
        let mut other = Command::new("/bin/sleep").arg("60").spawn().unwrap();
        let started = Started {
            pid: other.id(),
            start_ticks: proc_stat(other.id()).unwrap().1,
            manifest_cid: "bafy".into(),
            ark: fs::canonicalize("/bin/sleep").unwrap(),
            started_at_epoch_ms: epoch_ms(),
            ..Started::default()
        };
        write_atomic(
            &dir.path().join("supervise.json"),
            &serde_json::to_vec(&started).unwrap(),
        )
        .unwrap();
        let running_now = running(dir.path()).unwrap();
        let stopped = stop_ark(dir.path(), &started, &mut StopRecord::default());
        let alive = other.try_wait().unwrap().is_none();
        let _ = other.kill();
        let _ = other.wait();
        assert!(
            running_now.is_none(),
            "a pid that is not ark is not running"
        );
        assert!(alive, "nothing was signalled");
        let refused = stopped.unwrap_err();
        assert!(
            refused.starts_with(&format!("REFUSED: pid {} recorded in ", started.pid)),
            "{refused}"
        );
        assert!(refused.contains("sleep 60"), "{refused}");
        assert!(refused.contains("nothing was signalled"), "{refused}");
        assert_eq!(refused.lines().count(), 1, "{refused}");
    }

    /// K: the exe must be the recorded ark too: a start's own pid, recorded with another ark
    /// path, is not taken for it; recorded rightly, it is, and stops.
    #[test]
    fn a_record_naming_another_ark_binary_is_not_this_ark() {
        let fixture = fixture(RECORDING_ARK);
        let started = start_ark_in(
            &mut Vec::new(),
            &fixture.data_root,
            &fixture.head,
            &fixture.head_cid,
            &fixture.ark,
            StartPlan {
                scope: Err("a test".into()),
                decline: Decline::default(),
            },
            false,
        )
        .unwrap();
        let elsewhere = fixture.data_root.join("other-ark");
        fs::copy("/bin/sh", &elsewhere).unwrap();
        // T: the proof is the exe the start read, so a mislabelled record names another one
        // there too (an older record without it proves by the ark path, as before).
        let mislabelled = Started {
            ark: elsewhere.clone(),
            exe: Some(elsewhere.clone()),
            ..started.clone()
        };
        let older = Started {
            ark: elsewhere,
            exe: None,
            ..started.clone()
        };
        assert!(!runs_recorded_ark(&older));
        let record = |started: &Started| {
            write_atomic(
                &fixture.data_root.join("supervise.json"),
                &serde_json::to_vec(started).unwrap(),
            )
            .unwrap();
        };
        record(&mislabelled);
        let running_now = running(&fixture.data_root).unwrap();
        let refused = stop_ark(&fixture.data_root, &mislabelled, &mut StopRecord::default());
        record(&started);
        let cgroup = ark_cgroup(&fixture.data_root);
        let rightly = running(&fixture.data_root).unwrap().unwrap();
        assert_eq!(
            (rightly.pid, rightly.start_ticks),
            (started.pid, started.start_ticks)
        );
        stop_and_see_gone(&fixture, &started, &cgroup, false);
        assert!(running_now.is_none());
        assert!(refused.unwrap_err().contains("nothing was signalled"));
    }

    /// A record whose pid is gone or recycled is not a running ark; one whose pid lives at its
    /// recorded tick is not one either unless that pid runs this data root's ark (K: here it is
    /// the test process itself, read as foreign).
    #[test]
    fn a_stale_record_is_not_a_running_ark() {
        let dir = tempfile::tempdir().unwrap();
        assert!(running(dir.path()).unwrap().is_none());
        let (_, ticks) = proc_stat(std::process::id()).unwrap();
        let record = |ticks| Started {
            pid: std::process::id(),
            start_ticks: ticks,
            manifest_cid: "bafy".into(),
            ark: "/bin/true".into(),
            started_at_epoch_ms: 0,
            ..Started::default()
        };
        write_atomic(
            &dir.path().join("supervise.json"),
            &serde_json::to_vec(&record(ticks + 7)).unwrap(),
        )
        .unwrap();
        assert!(running(dir.path()).unwrap().is_none(), "a recycled pid");
        write_atomic(
            &dir.path().join("supervise.json"),
            &serde_json::to_vec(&record(ticks)).unwrap(),
        )
        .unwrap();
        assert!(running(dir.path()).unwrap().is_none(), "not an ark");
        assert_eq!(
            foreign_record(dir.path()).map(|(pid, _)| pid),
            Some(std::process::id())
        );
    }
}
