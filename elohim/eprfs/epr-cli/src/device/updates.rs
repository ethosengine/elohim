//! `epr device updates`: find and fetch a newer release while nobody is at the keyboard.
//!
//! The peer daemon starts `epr device updates run` as a separate short process. One run looks
//! once: it fetches the published branch, picks the newest release a sibling device offers for
//! each followed tool, and keeps its bytes beside the stores. Installation through a
//! supervised trial is opt-in. A look never starts a build or changes session pins.
use super::arrival_work;
use crate::bin::sibling::{self, Judges, Offer};
use crate::peer::SiblingArtifact;
use ark_core::declaration::{Follow, FollowMode};
use chrono::{DateTime, SecondsFormat, Utc};
use elohim_device_runtime::bin_store::{
    CommandSpec, Registry, Release, Runner, Store, SystemRunner,
};
use rand_core::{OsRng, RngCore};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    fs,
    io::Write as _,
    path::{Path, PathBuf},
    process::ExitCode,
    time::{Duration, Instant},
};

mod report;
pub(crate) mod trial;
pub(super) use report::check;

/// The state file has a directory of its own, so a temporary file left in it is this updater's.
const STATE_DIR: &str = "updates";
// Keep this outside updates/. Earlier writers sweep that directory on every save.
const JOURNAL: &str = "updates-promotion.json";
const STATE_FILE: &str = "updates.json";
const VERSION: u32 = 1;
/// Held for a whole run, so two updaters never work at once. `worker.lock` is a session start's
/// too. Discovery probes it briefly and a supervised landing holds it through promotion.
const UPDATES_LOCK: &str = "updates.lock";
/// Seconds between looks, read when the daemon starts. 0 turns the unattended look off; `epr
/// device updates run` still looks. A value that is no number of seconds is not read.
const EVERY_ENV: &str = "EPR_UPDATES_EVERY_S";
const EVERY: Duration = Duration::from_secs(15 * 60);
/// The longest wait before a release whose fetch keeps failing is fetched again. A sibling that is
/// asleep fails too, so after a night off its release must not wait another day.
const LONGEST_WAIT: Duration = Duration::from_secs(6 * 60 * 60);
/// The daemon kills a run that lasts longer than this.
const RUN_LIMIT: Duration = Duration::from_secs(10 * 60);
/// A run ends itself before that, so one whose daemon is gone does not hold the lock.
const OWN_LIMIT: Duration = Duration::from_secs(9 * 60);
/// Seconds before a run ends itself, for a test.
const OWN_LIMIT_ENV: &str = "EPR_UPDATES_LIMIT_S";
/// What a run needs to check and keep what it fetched, before it ends itself: this, or a quarter
/// of a shorter limit.
const AFTER_A_FETCH: Duration = Duration::from_secs(20);
/// The largest file fetched while nobody is asked.
const MOST_BYTES: u64 = 256 * 1024 * 1024;
/// Where a run keeps the published branch it fetched. `origin/dev` belongs to the people and
/// sessions in the checkout, so it is not moved.
const FETCHED_REFS: &str = "refs/eprfs/updates/";
const GIT_LIMIT: Duration = Duration::from_secs(2 * 60);

/// What the last run saw, in one file beside the arrival worker's.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    version: u32,
    /// The last run that finished, whether or not it could look.
    last_run: Option<Run>,
    /// The last look that finished.
    looked_at: Option<String>,
    /// Set when the newest attempt could not look.
    could_not_look: Option<Failure>,
    /// The run that set out to fetch, until it is done. When that process is gone, it was
    /// interrupted.
    fetching: Option<Process>,
    /// By tool, from the last look that finished.
    tools: Tools,
    /// By tool. An epr that does not know this leaves it out, and then nothing waits.
    #[serde(default)]
    failing: Waits,
    /// The last settled trial per tool survives subsequent discovery passes.
    #[serde(default)]
    trials: BTreeMap<String, trial::Receipt>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Run {
    /// The process that started it: the peer daemon's pid, or a person's shell.
    started_by: u32,
    finished_at: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Process {
    pid: u32,
    /// Tells it from a later process with the same pid.
    start_ticks: u64,
}

impl Process {
    fn this() -> Option<Self> {
        let pid = std::process::id();
        let (_, start_ticks) = super::supervise::proc_stat(pid)?;
        Some(Self { pid, start_ticks })
    }

    fn is_running(&self) -> bool {
        super::supervise::proc_stat(self.pid)
            .is_some_and(|(state, ticks)| ticks == self.start_ticks && state != 'Z')
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct Failure {
    at: String,
    why: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Outcome {
    /// The device's own declaration says not to take a newer one.
    Skipped,
    CouldNotLook,
    NoneNewer,
    NotFetched,
    Fetched,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Tool {
    outcome: Outcome,
    installed: Option<Build>,
    /// The newest release newer than the installed one.
    newest: Option<Build>,
    /// The newer release held on this device, when there is one.
    fetched: Option<Build>,
    why: Option<String>,
    /// Offers that were not considered, and the reason.
    passed_over: Vec<String>,
    /// How far a fetch that was chosen has come, until it ends.
    draw: Option<Step>,
    #[serde(default)]
    received_bytes: u64,
    #[serde(default)]
    reused_bytes: u64,
    #[serde(default)]
    trial: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Step {
    Waiting,
    Started,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Build {
    release: String,
    commit: String,
    /// The device that offered it.
    device: Option<String>,
}

/// The releases of one tool whose last fetch failed, while `newest` is the newest one offered.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Failing {
    newest: Option<String>,
    releases: BTreeMap<String, Failures>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Failures {
    /// How many in a row.
    count: u32,
    last: String,
    why: String,
}

impl Failing {
    /// Why `release` is not fetched at `now`, when its wait has not passed.
    fn waits(&self, newest: Option<&Build>, release: &str, now: DateTime<Utc>) -> Option<String> {
        if self.newest.as_deref() != newest.map(|build| build.release.as_str()) {
            return None;
        }
        let failures = self.releases.get(release)?;
        let last = DateTime::parse_from_rfc3339(&failures.last)
            .ok()?
            .with_timezone(&Utc);
        let next = last + wait_after(failures.count);
        // A clock that was set back does not make the wait longer.
        (last..next).contains(&now).then(|| {
            format!(
                "the fetch of {release} failed {} time(s) in a row, and it is not tried again \
                 before {}: {}",
                failures.count,
                stamp(next),
                failures.why
            )
        })
    }

    fn ended(&mut self, draw: &Draw, fetched: &Result<Build, String>, now: DateTime<Utc>) {
        let Err(why) = fetched else {
            self.releases.remove(&draw.release);
            return;
        };
        let newest = draw.tool.newest.as_ref().map(|build| build.release.clone());
        if self.newest != newest {
            self.newest = newest;
            self.releases.clear();
        }
        let failures = self.releases.entry(draw.release.clone()).or_default();
        failures.count = failures.count.saturating_add(1);
        failures.last = stamp(now);
        failures.why.clone_from(why);
    }
}

/// The ordinary interval after one failure, and twice as long after each further one.
fn wait_after(failures: u32) -> Duration {
    EVERY
        .saturating_mul(2_u32.saturating_pow(failures.saturating_sub(1)))
        .min(LONGEST_WAIT)
}

fn stamp(time: DateTime<Utc>) -> String {
    time.to_rfc3339_opts(SecondsFormat::Secs, true)
}

impl Tool {
    fn new(outcome: Outcome, why: Option<String>) -> Self {
        Self {
            outcome,
            installed: None,
            newest: None,
            fetched: None,
            why,
            passed_over: Vec::new(),
            draw: None,
            received_bytes: 0,
            reused_bytes: 0,
            trial: None,
        }
    }
}

pub(super) fn run(args: &[String]) -> Result<ExitCode, String> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["run"] => look_once(&std::env::current_dir().map_err(|e| e.to_string())?),
        ["run", "--root", root] => look_once(Path::new(root)),
        ["status"] => {
            report::print();
            Ok(ExitCode::SUCCESS)
        }
        ["status", "--json"] => {
            println!(
                "{}",
                serde_json::to_string_pretty(&report::json()?).map_err(|e| e.to_string())?
            );
            Ok(ExitCode::SUCCESS)
        }
        _ => Err("usage: epr device updates status [--json] | run [--root <path>]".into()),
    }
}

fn look_once(root: &Path) -> Result<ExitCode, String> {
    let limit = seconds_from(OWN_LIMIT_ENV).unwrap_or(OWN_LIMIT);
    let until = Instant::now() + limit.saturating_sub(AFTER_A_FETCH.min(limit / 4));
    end_after(limit)?;
    let dir = arrival_work::worker_dir().map_err(|e| e.to_string())?;
    println!("device updates: {}", look_and_record(root, &dir, until)?);
    Ok(ExitCode::SUCCESS)
}

fn seconds_from(name: &str) -> Option<Duration> {
    let seconds = std::env::var(name).ok()?.parse().ok()?;
    Some(Duration::from_secs(seconds))
}

/// Say it if it can be said. `eprintln!` panics when the log's disk is full, which would end the
/// daemon's timer, or a run's deadline before it ends the run.
fn say_on_stderr(line: &str) {
    let _ = writeln!(std::io::stderr(), "{line}");
}

/// End this process at `limit`, and every command it is still running with it.
fn end_after(limit: Duration) -> Result<(), String> {
    std::thread::Builder::new()
        .spawn(move || {
            std::thread::sleep(limit);
            let me = std::process::id();
            for entry in fs::read_dir("/proc").into_iter().flatten().flatten() {
                let Some(pid) = entry
                    .file_name()
                    .to_str()
                    .and_then(|name| name.parse().ok())
                else {
                    continue;
                };
                if super::supervise::proc_ppid(pid) != Some(me) {
                    continue;
                }
                if let Ok(group) = i32::try_from(pid) {
                    // SAFETY: kill keeps no pointer. The runner starts each command as the
                    // leader of its own group.
                    unsafe { libc::kill(-group, libc::SIGKILL) };
                }
            }
            say_on_stderr(&format!(
                "epr device updates: ended at its limit of {} s",
                limit.as_secs()
            ));
            std::process::exit(1)
        })
        .map(drop)
        .map_err(|e| e.to_string())
}

/// One run: look, then write what was seen. Only a run that finds another one working writes
/// nothing. No fetch goes on after `until`.
fn look_and_record(root: &Path, dir: &Path, until: Instant) -> Result<String, String> {
    // Read first: a run whose starter dies is handed to another parent.
    let started_by = std::os::unix::process::parent_id();
    let locked = |name| {
        arrival_work::try_lock(dir, name).map_err(|e| format!("{}: {e}", dir.join(name).display()))
    };
    let Some(_only) = locked(UPDATES_LOCK)? else {
        return Ok("skipped: another look is running".into());
    };
    let now = || stamp(Utc::now());
    // Whatever this run does not learn stays as the last finished look left it.
    let mut record = match read(dir) {
        Ok(record) => record.unwrap_or_default(),
        // Left as it is: a newer epr wrote it, and will read it again.
        Err(Unread::Newer(why)) => return Err(why),
        Err(Unread::Damaged(_)) => Record::default(),
    };
    record.version = VERSION;
    if dir.join(JOURNAL).try_exists().map_err(|e| e.to_string())? {
        let result = trial::finish(root, dir, &mut record, until);
        record.last_run = Some(Run {
            started_by,
            finished_at: now(),
        });
        record.could_not_look = result.as_ref().err().map(|why| Failure {
            at: now(),
            why: format!("pending promotion recovery: {why}"),
        });
        write(dir, &record)?;
        result?;
        return Ok("checked interrupted promotion, see epr device updates status".into());
    }
    // Only whether a tool is being installed now. A session start that finds this lock held
    // follows nothing, so it is let go before anything is read.
    let installing = || locked(arrival_work::WORKER_LOCK).map(|free| free.is_none());
    let said = match look(root, &installing, record.failing.clone()) {
        Ok(None) => Ok("skipped: this device is installing a tool; next time".into()),
        Ok(Some(look)) => {
            record.looked_at = Some(now());
            record.could_not_look = None;
            record.fetching = Process::this();
            // Before any byte moves, so a run that dies while fetching leaves what is newer.
            look.fetch(until, &mut |tools, failing| {
                record.tools.clone_from(tools);
                record.failing.clone_from(failing);
                write(dir, &record)
            })?;
            record.fetching = None;
            write(dir, &record)?;
            trial::finish(root, dir, &mut record, until)?;
            Ok("looked; epr device updates status says what was found".into())
        }
        Err(why) => {
            let said = format!("could not look: {why}");
            record.could_not_look = Some(Failure { at: now(), why });
            Err(said)
        }
    };
    record.last_run = Some(Run {
        started_by,
        finished_at: now(),
    });
    write(dir, &record)?;
    said
}

fn write(dir: &Path, record: &Record) -> Result<(), String> {
    let dir = dir.join(STATE_DIR);
    // A run killed while it wrote left its temporary file. The caller holds `updates.lock`.
    for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
        if entry.file_name() != STATE_FILE {
            let _ = fs::remove_file(entry.path());
        }
    }
    super::capacity::write_atomic(&dir, STATE_FILE, "updates", record).map(drop)
}

/// Why the state file was not read.
enum Unread {
    /// A newer epr wrote it.
    Newer(String),
    Damaged(String),
}

impl Unread {
    fn why(self) -> String {
        let (Self::Newer(why) | Self::Damaged(why)) = self;
        why
    }
}

fn read(dir: &Path) -> Result<Option<Record>, Unread> {
    #[derive(Deserialize)]
    struct Versioned {
        version: u32,
    }
    let path = dir.join(STATE_DIR).join(STATE_FILE);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(Unread::Damaged(format!("{}: {e}", path.display()))),
    };
    let damaged = |why: String| Unread::Damaged(format!("{} is damaged ({why})", path.display()));
    let Versioned { version } =
        serde_json::from_slice(&bytes).map_err(|e| damaged(e.to_string()))?;
    if version > VERSION {
        return Err(Unread::Newer(format!(
            "{} was written by a newer epr (version {version}); this one cannot read it",
            path.display()
        )));
    }
    if version < VERSION {
        return Err(damaged(format!("version {version}")));
    }
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|e| damaged(e.to_string()))
}

/// The followed tools by name.
type Tools = BTreeMap<String, Tool>;
/// The followed tools with a release that waits before it is fetched again, by name.
type Waits = BTreeMap<String, Failing>;

/// What was chosen for every followed tool, and what is still to be fetched.
struct Look {
    repo: PathBuf,
    registry: Registry,
    tools: Tools,
    draws: Vec<(String, Draw)>,
    failing: Waits,
}

/// Look at every followed tool. `Ok(None)` when a tool is being installed.
fn look(
    root: &Path,
    installing: &dyn Fn() -> Result<bool, String>,
    failing: Waits,
) -> Result<Option<Look>, String> {
    let repo = crate::git::main_checkout(root)?;
    if !repo.join(".git").exists() {
        return Err(format!("there is no main checkout at {}", repo.display()));
    }
    let registry = Registry::discover().map_err(|e| e.to_string())?;
    let manifest = super::declaration::store(None, None, None)?
        .read()
        .map_err(|e| e.to_string())?;
    let published = super::published_refs()
        .into_iter()
        .next()
        .ok_or("this device declares no published branch")?;
    let reference = fetch_published(&repo, &published)?;

    if installing()? {
        return Ok(None);
    }
    let found = crate::peer::custody_artifacts(&repo, None).map_err(|e| e.to_string())?;
    let rosters = Rosters::read(&repo, &reference, &found.served_root)?;
    let mut tools = BTreeMap::new();
    let mut draws = Vec::new();
    let none = Failing::default();
    for follow in &manifest.follows {
        let Some(name) = follow.channel.strip_prefix("bin:") else {
            continue;
        };
        let choice = skipped(&registry, name, follow).map_or_else(
            || {
                let store = open(&registry, name)?;
                let bins = registry.tool(name).map_err(|e| e.to_string())?.bins;
                let offered = Offered {
                    store: &store,
                    bins: &bins,
                    repo: &repo,
                    reference: &reference,
                    rows: &found.rows,
                    me: &found.device,
                    admits: &|device| rosters.published.admits_device(device),
                    not_run: &sibling::not_run_dir(name)?,
                    failing: failing.get(name).unwrap_or(&none),
                    now: Utc::now(),
                };
                sibling::on_this_device(&repo, name, |judges| choose(&offered, judges))?
            },
            |why| Ok(Choice::Said(Tool::new(Outcome::Skipped, Some(why)))),
        );
        let mut tool = match choice {
            Ok(Choice::Said(tool)) => tool,
            Ok(Choice::Draw(draw)) => {
                let tool = Tool {
                    draw: Some(Step::Waiting),
                    ..draw.tool.clone()
                };
                draws.push((name.to_owned(), draw));
                tool
            }
            Err(why) => Tool::new(Outcome::CouldNotLook, Some(why)),
        };
        rosters.name_unseen(&mut tool);
        tools.insert(name.to_owned(), tool);
    }
    Ok(Some(Look {
        repo,
        registry,
        tools,
        draws,
        failing,
    }))
}

impl Look {
    /// Fetch what was chosen, and `save` how far it is before each fetch and at the end. No lock
    /// a session start waits for is held here.
    fn fetch(
        mut self,
        until: Instant,
        save: &mut dyn FnMut(&Tools, &Waits) -> Result<(), String>,
    ) -> Result<(), String> {
        for (name, draw) in self.draws {
            if let Some(tool) = self.tools.get_mut(&name) {
                tool.draw = Some(Step::Started);
            }
            save(&self.tools, &self.failing)?;
            let received_total = std::cell::Cell::new(0u64);
            let reused = std::cell::Cell::new(0u64);
            let tool = self
                .tools
                .get_mut(&name)
                .ok_or("tool missing during fetch")?;
            draw.attempt(
                tool,
                self.failing.entry(name.clone()).or_default(),
                Utc::now(),
                until,
                |draw| {
                    open(&self.registry, &name).and_then(|store| {
                        let incoming = incoming()?;
                        let bounded = |output: &str, dest: &Path| {
                            let bytes = draw.bytes_of(output)?;
                            let received = crate::artifact::fetch_update(
                                &self.repo, output, dest, until, bytes,
                            )
                            .map_err(|e| e.to_string())?;
                            is_as_long(dest, bytes)?;
                            received_total.set(received_total.get().saturating_add(received));
                            reused.set(reused.get().saturating_add(bytes.saturating_sub(received)));
                            Ok(())
                        };
                        sibling::on_this_device(&self.repo, &name, |judges| {
                            let judges = Judges {
                                payload_format: judges.payload_format,
                                admit: judges.admit,
                                fetch: &bounded,
                                staged: judges.staged,
                            };
                            let not_run = sibling::not_run_dir(&name)?;
                            fetch(&store, &incoming, &not_run, draw, &judges)
                        })?
                    })
                },
            );
            tool.received_bytes = received_total.get();
            tool.reused_bytes = reused.get();
        }
        save(&self.tools, &self.failing)?;
        for (name, tool) in &self.tools {
            let removed = sibling::not_run_dir(name).and_then(|dir| keep_what_is_named(&dir, tool));
            if let Err(why) = removed {
                say_on_stderr(&format!("an old fetched {name} was not removed: {why}"));
            }
        }
        Ok(())
    }
}

/// Keep at most the one release `tool` is reported as having fetched. A look that failed, or
/// fetched nothing, removes nothing.
fn keep_what_is_named(not_run: &Path, tool: &Tool) -> Result<(), String> {
    if !matches!(
        tool.outcome,
        Outcome::Skipped | Outcome::NoneNewer | Outcome::Fetched
    ) {
        return Ok(());
    }
    let fetched = tool.fetched.as_ref().map(|build| build.release.as_str());
    sibling::keep_only(not_run, fetched).map_err(|e| format!("{}: {e}", not_run.display()))
}

/// Asked before the file is read into memory.
fn is_as_long(file: &Path, bytes: u64) -> Result<(), String> {
    let came = fs::metadata(file).map_err(|e| e.to_string())?.len();
    if came == bytes {
        return Ok(());
    }
    Err(format!("{came} bytes came where {bytes} were recorded"))
}

/// An empty directory for the bytes on their way in. It is this updater's own, so whatever a
/// killed run left there goes.
fn incoming() -> Result<PathBuf, String> {
    let dir = elohim_device_runtime::layout::resolve()
        .and_then(|layout| layout.incoming())
        .map_err(|e| e.to_string())?
        .join("updates");
    match fs::remove_dir_all(&dir) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(format!("{}: {e}", dir.display()))
        }
        _ => Ok(dir),
    }
}

fn open(registry: &Registry, tool: &str) -> Result<Store, String> {
    Store::from_environment(tool, registry)
        .and_then(|store| crate::bin::payload_store_configured(store, tool))
        .map_err(|e| e.to_string())
}

/// Why this device takes no newer `tool` from a sibling, when its own declaration says so.
fn skipped(registry: &Registry, tool: &str, follow: &Follow) -> Option<String> {
    if let Some(pin) = &follow.pin {
        return Some(format!("pinned to {pin}"));
    }
    if follow.mode == FollowMode::Observe {
        return Some("this device only observes it".into());
    }
    // A submodule's commits are in another repository; it is built here, not drawn.
    registry
        .tool(tool)
        .is_ok_and(|tool| tool.source["kind"] == "gitlink")
        .then(|| "built on each device, not offered by a sibling".into())
}

/// What one tool's choice reads.
struct Offered<'a> {
    store: &'a Store,
    bins: &'a [String],
    repo: &'a Path,
    /// The published branch, as just fetched: see [`FETCHED_REFS`].
    reference: &'a str,
    /// Records of siblings the checkout's roster admits.
    rows: &'a [SiblingArtifact],
    me: &'a str,
    /// Whether the roster on `reference` admits a device as well.
    admits: &'a dyn Fn(&str) -> bool,
    /// See [`sibling::not_run_dir`].
    not_run: &'a Path,
    /// This tool's releases that wait before they are fetched again.
    failing: &'a Failing,
    now: DateTime<Utc>,
}

enum Choice {
    Said(Tool),
    Draw(Draw),
}

/// A release to fetch: any of `offers` that this host can run, all built from `commit`.
struct Draw {
    tool: Tool,
    commit: String,
    /// The one of `offers` that is fetched: the first this host can run.
    release: String,
    offers: Vec<Offer>,
    alternatives: Vec<Draw>,
    /// The size its device recorded for each output.
    sizes: BTreeMap<String, u64>,
}

impl Draw {
    /// The most bytes `output` may have, which is what was recorded for it.
    fn bytes_of(&self, output: &str) -> Result<u64, String> {
        match self.sizes.get(output) {
            Some(bytes) if *bytes <= MOST_BYTES => Ok(*bytes),
            Some(bytes) => Err(format!(
                "it is recorded as {bytes} bytes, and at most {MOST_BYTES} are fetched unasked"
            )),
            None => Err("no size is recorded for it".into()),
        }
    }

    fn attempt(
        &self,
        tool: &mut Tool,
        failing: &mut Failing,
        now: DateTime<Utc>,
        until: Instant,
        mut ask: impl FnMut(&Draw) -> Result<Build, String>,
    ) {
        tool.draw = None;
        let mut gaps = tool.why.take().into_iter().collect::<Vec<_>>();
        for choice in std::iter::once(self).chain(&self.alternatives) {
            if Instant::now() >= until {
                gaps.push("update deadline expired".into());
                break;
            }
            let result = ask(choice);
            failing.ended(choice, &result, now);
            match result {
                Ok(build) => {
                    tool.outcome = Outcome::Fetched;
                    tool.fetched = Some(build);
                    break;
                }
                Err(why) => gaps.push(why),
            }
        }
        tool.why = joined(gaps);
    }
}

/// Pick the newest release above the installed one, by where its commit stands on the published
/// branch. The time a sender wrote on its record is not read.
fn choose(offered: &Offered<'_>, judges: &Judges<'_>) -> Result<Choice, String> {
    let Offered {
        store,
        repo,
        reference,
        ..
    } = *offered;
    let (current, _) = store
        .current_artifact()
        .map_err(|e| format!("the installed release cannot be read: {e}"))?;
    let held = store
        .status(
            &elohim_device_runtime::session::resolve(),
            None,
            false,
            &|key| std::env::var(key).ok(),
        )
        .map_err(|e| e.to_string())?
        .candidates;
    let commit = installed_commit(store, &current, &held)
        .ok_or("the installed release records no source commit")?;
    let published: HashSet<String> = rev_list(repo, &[reference])?.into_iter().collect();
    if !published.contains(&commit) {
        return Err(format!(
            "the installed release was built from {commit}, which is not on {}, so nothing can \
             be called newer",
            named(reference)
        ));
    }
    // Newest first: every commit on the branch that descends from the installed one.
    let newer = rev_list(
        repo,
        &[
            "--topo-order",
            "--ancestry-path",
            &format!("{commit}..{reference}"),
        ],
    )?;
    let (rows, passed_over) = considered(offered, &published, &newer);
    // The release an earlier look kept, when it was built from `commit`.
    let kept = |commit: &String| {
        sibling::offers(&rows, offered.me, commit, offered.bins)
            .into_iter()
            .find(|offer| {
                sibling::admissible(offer, judges.payload_format, judges.admit).is_ok()
                    && sibling::is_kept(offered.not_run, offer)
            })
            .map(|offer| Build {
                release: offer.release,
                commit: commit.clone(),
                device: Some(offer.device),
            })
    };

    let mut tool = Tool {
        installed: Some(Build {
            release: current.clone(),
            commit,
            device: None,
        }),
        passed_over,
        ..Tool::new(Outcome::NoneNewer, None)
    };
    let mut gaps = Vec::new();
    let mut choices = Vec::new();
    for commit in &newer {
        let here: Vec<&Release> = held
            .iter()
            .filter(|release| built_from(release, commit) && store.verified(&release.cid))
            .collect();
        let mut offers = sibling::offers(&rows, offered.me, commit, offered.bins);
        // The installed bytes were also built from this commit, so nothing below it is newer. An
        // admitted device that lies about this can only delay an update.
        if here.iter().any(|release| release.cid == current)
            || offers.iter().any(|offer| offer.release == current)
        {
            break;
        }
        if let Some(release) = here.first() {
            let build = Build {
                release: release.cid.clone(),
                commit: commit.clone(),
                device: None,
            };
            tool.newest.get_or_insert_with(|| build.clone());
            tool.fetched = kept(commit)
                .filter(|k| k.release == build.release)
                .or(Some(build));
            break;
        }
        let Some(first) = offers.first() else {
            if rows.iter().any(|row| row.commit == *commit) {
                tool.passed_over
                    .push(format!("{commit}: no device offers the whole release"));
            }
            continue;
        };
        // A session at this commit keeps what is installed: the tool's own source is the same.
        if store.installed_covers(repo, commit).unwrap_or(false) {
            tool.passed_over.push(format!(
                "{commit}: built from the same source as the installed release"
            ));
            break;
        }
        tool.newest.get_or_insert_with(|| Build {
            release: first.release.clone(),
            commit: commit.clone(),
            device: Some(first.device.clone()),
        });
        tool.fetched = kept(commit);
        if tool.fetched.is_some() {
            break;
        }
        // One that waits holds up no other: the next newest is judged in its place.
        offers.retain(|offer| {
            let waits = offered
                .failing
                .waits(tool.newest.as_ref(), &offer.release, offered.now);
            let is_due = waits.is_none();
            gaps.extend(waits);
            is_due
        });
        let judge = |offer: &Offer| sibling::admissible(offer, judges.payload_format, judges.admit);
        for offer in offers {
            if let Err(reason) = judge(&offer) {
                gaps.push(reason);
                continue;
            }
            if choices.iter().any(|d: &Draw| d.release == offer.release) {
                continue;
            }
            let sizes = rows
                .iter()
                .filter(|r| {
                    r.commit == *commit
                        && r.device == offer.device
                        && r.release.as_ref() == Some(&offer.release)
                })
                .map(|r| (r.output.clone(), r.bytes))
                .collect();
            choices.push(Draw {
                tool: tool.clone(),
                commit: commit.clone(),
                release: offer.release.clone(),
                offers: vec![offer],
                sizes,
                alternatives: vec![],
            });
            if choices.len() == 8 {
                break;
            }
        }
        if choices.len() == 8 {
            break;
        }
    }
    tool.why = joined(gaps);
    let mut choices = choices.into_iter();
    if let Some(mut first) = choices.next() {
        tool.outcome = Outcome::NotFetched;
        first.tool = tool;
        first.alternatives = choices.collect();
        return Ok(Choice::Draw(first));
    }
    tool.outcome = match (&tool.fetched, &tool.newest) {
        (Some(_), _) => Outcome::Fetched,
        (None, Some(_)) => Outcome::NotFetched,
        (None, None) => Outcome::NoneNewer,
    };
    Ok(Choice::Said(tool))
}

fn joined(gaps: Vec<String>) -> Option<String> {
    (!gaps.is_empty()).then(|| gaps.join("; "))
}

/// The offers worth judging, and why each other one is not.
fn considered(
    offered: &Offered<'_>,
    published: &HashSet<String>,
    newer: &[String],
) -> (Vec<SiblingArtifact>, Vec<String>) {
    let newer: HashSet<&String> = newer.iter().collect();
    let mut rows = Vec::new();
    let mut passed = BTreeMap::<String, BTreeSet<&str>>::new();
    for row in offered.rows {
        let (Some(release), Some(bin)) = (&row.release, &row.release_bin) else {
            continue;
        };
        if row.device == offered.me || !offered.bins.contains(bin) {
            continue;
        }
        let why = if !(offered.admits)(&row.device) {
            format!(
                "from {}, which the roster on {} does not admit",
                row.device,
                named(offered.reference)
            )
        } else if !sibling::names_one_release(release) {
            "whose name is not one identifier".into()
        } else if !published.contains(&row.commit) {
            format!(
                "built from a commit that is not on {}",
                named(offered.reference)
            )
        } else if !newer.contains(&row.commit) {
            "not newer than the installed one".into()
        } else {
            rows.push(row.clone());
            continue;
        };
        passed.entry(why).or_default().insert(release);
    }
    let passed = passed
        .into_iter()
        .map(|(why, releases)| format!("{} release(s) {why}", releases.len()))
        .collect();
    (rows, passed)
}

fn built_from(release: &Release, commit: &str) -> bool {
    std::iter::once(&release.provenance)
        .chain(&release.sources)
        .any(|source| source.tree_clean && source.source_commit == commit)
}

/// The commit the installed release was landed at, else the one it was built from. A landing
/// since `current` was read has written about another release.
fn installed_commit(store: &Store, current: &str, held: &[Release]) -> Option<String> {
    fs::read(store.root().join("current.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .filter(|head| head["cid"] == current)
        .and_then(|head| head["commit"].as_str().map(str::to_owned))
        .or_else(|| {
            held.iter()
                .find(|release| release.cid == current)
                .map(|release| release.provenance.source_commit.clone())
        })
}

/// Fetch and check `draw` as `epr bin follow` does, and keep it without running it. The store
/// and `current` do not change.
fn fetch(
    store: &Store,
    incoming: &Path,
    not_run: &Path,
    draw: &Draw,
    judges: &Judges<'_>,
) -> Result<Build, String> {
    let kept = sibling::keep_first(store, &draw.commit, incoming, &draw.offers, judges, not_run)
        .map_err(|draw| match draw {
            sibling::Draw::Gap(why) => why,
            sibling::Draw::Refused(refusal) => refusal.to_string(),
        })?;
    Ok(Build {
        release: kept.release.clone(),
        commit: draw.commit.clone(),
        device: Some(kept.device.clone()),
    })
}

/// The published branch as a person writes it: `origin/dev`.
fn named(reference: &str) -> &str {
    reference.strip_prefix(FETCHED_REFS).unwrap_or(reference)
}

/// Fetch `published` (new commits, and the roster with any revocation) into this updater's own
/// ref, and return that ref.
fn fetch_published(repo: &Path, published: &str) -> Result<String, String> {
    let name = published
        .strip_prefix("refs/remotes/")
        .ok_or_else(|| format!("{published} names no remote branch"))?;
    let (remote, branch) = name
        .split_once('/')
        .ok_or_else(|| format!("{published} names no remote branch"))?;
    let reference = format!("{FETCHED_REFS}{name}");
    // A fetch killed while it wrote this ref leaves its lock. Only this updater writes the ref,
    // and one run holds `updates.lock`.
    let _ = fs::remove_file(repo.join(".git").join(format!("{reference}.lock")));
    let ssh = std::env::var("GIT_SSH_COMMAND")
        .ok()
        .or_else(|| {
            let set = git(repo, &["config", "--get", "core.sshCommand"]).ok()?;
            Some(set.trim().to_owned())
        })
        .filter(|command| !command.is_empty())
        .unwrap_or_else(|| "ssh".into());
    git_with(
        repo,
        &[
            "fetch",
            "--quiet",
            "--no-tags",
            "--no-recurse-submodules",
            "--no-write-fetch-head",
            "--no-auto-maintenance",
            // Without this, the fetch also moves the remote-tracking branch.
            "--refmap=",
            remote,
            &format!("+refs/heads/{branch}:{reference}"),
        ],
        &[("GIT_SSH_COMMAND", &format!("{ssh} -o BatchMode=yes"))],
    )?;
    Ok(reference)
}

/// Who the published roster admits, and which of them this checkout's own roster does not.
struct Rosters {
    published: eprfs_peer::Admission,
    unseen: Option<String>,
}

/// Offline follows must honor revocations already seen by the updater.
pub(crate) fn cached_admission(
    repo: &Path,
    served: &Path,
) -> Result<Option<eprfs_peer::Admission>, String> {
    let Some(published) = super::published_refs().into_iter().next() else {
        return Ok(None);
    };
    let Some(name) = published.strip_prefix("refs/remotes/") else {
        return Ok(None);
    };
    let reference = format!("{FETCHED_REFS}{name}");
    let refs = git(repo, &["for-each-ref", "--format=%(refname)", &reference])?;
    if !refs.lines().any(|r| r == reference) {
        return Ok(None);
    }
    // Polling can be off while a normal fetch advances the tracking
    // branch. Only a published descendant may supersede cached revocations.
    let cached = git(repo, &["rev-parse", "--verify", &reference])?;
    let refs = git(repo, &["for-each-ref", "--format=%(refname)", &published])?;
    let selected = if refs.lines().any(|r| r == published)
        && git(repo, &["merge-base", cached.trim(), &published])?.trim() == cached.trim()
    {
        published
    } else {
        reference
    };
    Rosters::read(repo, &selected, served).map(|views| Some(views.published))
}

impl Rosters {
    fn read(repo: &Path, reference: &str, served_root: &Path) -> Result<Self, String> {
        let device = crate::peer::Device::open(served_root, None).map_err(|e| e.to_string())?;
        let lineage = &device.lineage;
        let unreadable =
            |why: String| format!("the roster on {} cannot be read: {why}", named(reference));
        let path = crate::actor::roster_rel(&lineage.handle);
        let text = git(repo, &["show", &format!("{reference}:{path}")]).map_err(unreadable)?;
        let roster = elohim_epr_rea::Roster::from_jsonl(&lineage.handle, &text)
            .map_err(|e| unreadable(e.to_string()))?;
        let rows: Vec<_> = roster.rows().iter().map(|(_, row)| row.clone()).collect();
        let published = eprfs_peer::Admission::from_roster(
            &rows,
            &lineage.chain_root,
            &crate::peer::verifier(),
        );
        let here = device.admission().map_err(|e| e.to_string())?;
        let unseen: Vec<&str> = published
            .devices()
            .into_iter()
            .filter(|device| !here.admits_device(device))
            .collect();
        let unseen = (!unseen.is_empty()).then(|| {
            format!(
                "releases of {} were not seen: the roster on {} admits it and the one in {} does \
                 not; bring that checkout up to date",
                unseen.join(", "),
                named(reference),
                served_root.display()
            )
        });
        Ok(Self { published, unseen })
    }

    /// With a device unseen, "none newer" is not known.
    fn name_unseen(&self, tool: &mut Tool) {
        let Some(unseen) = &self.unseen else {
            return;
        };
        match tool.outcome {
            Outcome::NoneNewer => {
                tool.outcome = Outcome::CouldNotLook;
                tool.why = Some(unseen.clone());
            }
            Outcome::NotFetched | Outcome::Fetched => tool.passed_over.push(unseen.clone()),
            Outcome::Skipped | Outcome::CouldNotLook => {}
        }
    }
}

fn rev_list(repo: &Path, args: &[&str]) -> Result<Vec<String>, String> {
    let args: Vec<&str> = std::iter::once("rev-list")
        .chain(args.iter().copied())
        .collect();
    Ok(git(repo, &args)?.lines().map(str::to_owned).collect())
}

fn git(repo: &Path, args: &[&str]) -> Result<String, String> {
    git_with(repo, args, &[])
}

/// One bounded git command that asks nobody anything. Its stderr can carry a remote's
/// credentials, so it is not repeated.
fn git_with(repo: &Path, args: &[&str], set: &[(&str, &str)]) -> Result<String, String> {
    let mut env: BTreeMap<String, Option<String>> =
        ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_PREFIX"]
            .into_iter()
            .map(|key| (key.to_owned(), None))
            .collect();
    for (key, value) in [
        ("GIT_TERMINAL_PROMPT", "0"),
        ("GIT_ASKPASS", ""),
        ("SSH_ASKPASS", ""),
    ]
    .iter()
    .chain(set)
    {
        env.insert((*key).to_owned(), Some((*value).to_owned()));
    }
    let out = crate::git::DeviceRunner
        .run(&CommandSpec {
            program: "git".into(),
            args: args.iter().map(|arg| (*arg).to_owned()).collect(),
            cwd: Some(repo.to_owned()),
            env,
            timeout: GIT_LIMIT,
            running_clock: None,
        })
        .map_err(|e| e.to_string())?;
    if out.success {
        Ok(out.stdout)
    } else {
        Err(format!(
            "git {} failed in {}",
            args.first().unwrap_or(&""),
            repo.display()
        ))
    }
}

/// How long to wait between looks, or `None` when the unattended look is off.
fn interval(set: Option<Duration>) -> Option<Duration> {
    let every = set.unwrap_or(EVERY);
    (!every.is_zero()).then_some(every)
}

/// Start a look about every fifteen minutes, from a thread of the daemon that does nothing else.
/// It waits for each look to end before it starts the next. With [`EVERY_ENV`] 0 it starts none.
pub(crate) fn start_timer(root: &Path) {
    let root = root.to_path_buf();
    let Some(every) = interval(seconds_from(EVERY_ENV)) else {
        say_on_stderr(&format!(
            "epr peer: device updates will not be looked for: {EVERY_ENV} is 0"
        ));
        return;
    };
    let started = std::thread::Builder::new()
        .name("device-updates".into())
        .spawn(move || loop {
            std::thread::sleep(wait(every, OsRng.next_u32()));
            let ended = crate::bin::daemon_store()
                .map_err(|e| e.to_string())
                .and_then(|store| updater(&store, &root))
                .and_then(|command| finish(&command));
            if let Err(why) = ended {
                say_on_stderr(&format!("epr peer: device updates: {why}"));
            }
        });
    if let Err(error) = started {
        say_on_stderr(&format!(
            "epr peer: device updates will not be looked for: {error}"
        ));
    }
}

/// Two thirds to four thirds of `every`, so devices that started together drift apart.
fn wait(every: Duration, random: u32) -> Duration {
    let share = every * 2 / 3;
    share + share.mul_f64(f64::from(random) / f64::from(u32::MAX))
}

/// The updater is the installed release, whatever bytes this daemon runs, so a release that is
/// not installed yet does not choose what comes next.
fn updater(store: &Store, root: &Path) -> Result<CommandSpec, String> {
    let (_, program) = store.current_artifact().map_err(|e| e.to_string())?;
    Ok(CommandSpec {
        program: program.to_string_lossy().into_owned(),
        args: ["device", "updates", "run", "--root"]
            .into_iter()
            .map(str::to_owned)
            .chain([root.to_string_lossy().into_owned()])
            .collect(),
        cwd: Some(PathBuf::from(root)),
        env: ["EPR_BIN", "EPR_BIN_RECORD"]
            .into_iter()
            .map(|key| (key.to_owned(), None))
            .collect(),
        timeout: RUN_LIMIT,
        running_clock: None,
    })
}

/// Run it to its end, or kill it and everything in its group at the limit.
fn finish(command: &CommandSpec) -> Result<(), String> {
    let out = SystemRunner.run(command).map_err(|e| e.to_string())?;
    if out.success {
        return Ok(());
    }
    Err(out
        .stderr
        .lines()
        .last()
        .unwrap_or("the updater failed and said nothing")
        .to_owned())
}

#[cfg(test)]
mod tests;
