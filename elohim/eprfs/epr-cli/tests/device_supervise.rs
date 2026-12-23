//! Story: ark runs the device's declared manifest.
//!
//! A person declares a resident with `epr device run`, asks `epr device supervise` to run it,
//! and the device keeps it: a killed child is restarted with its death witnessed, a moved
//! head reloads ark under the new CID with the incarnation carried, and `--stop` leaves
//! nothing running.
//!
//! A binary landed under an unchanged manifest reaches a running child the same way: supervise
//! sees the child's executing bytes differ from its channel's current and restarts ark. And an
//! `epr peer serve` the person started by hand keeps its serve lock until they hand it over:
//! supervise refuses beside it, and `--handover` interrupts it (SIGINT only) before ark starts
//! the declared one.
//!
//! The ark stories need a built `ark`, which lives in the `elohim` cargo workspace, not this
//! one. They run only when `ARK_BIN` names one (for example the pool slot
//! `/projects/.cargo-target-pool/family/dev/elohim/dev/debug/ark` after `just gate elohim-ark`);
//! otherwise they say so and pass without asserting anything. The eprfs gate does not set
//! `ARK_BIN`, so run it as `ARK_BIN=<ark> just gate eprfs`. The refusals before ark is reached
//! run everywhere a `python3` is on PATH (it stands in for a hand-started daemon holding the
//! serve lock).
#[path = "support/exec_settle.rs"]
mod exec_settle;

use elohim_device_runtime::{
    bin_store::{CommandOutput, CommandSpec, IngestOptions, Refusal, Runner, Store},
    manifest_store,
};
use serde_json::{json, Value};
use std::{
    ffi::OsStr,
    fs,
    io::{BufRead, BufReader},
    os::unix::fs::{symlink, PermissionsExt},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Output, Stdio},
    thread,
    time::{Duration, Instant},
};

const READY: &str = "fixture-ready";

struct Fixture {
    /// First, so it drops before the directory it watches is removed.
    _reaper: Reaper,
    _temp: tempfile::TempDir,
    base: PathBuf,
    repo: PathBuf,
    ark: PathBuf,
    /// The berth stand-in `EPR_BERTH_BIN` names; `None` is no berth on this device.
    berth: Option<PathBuf>,
}

impl Fixture {
    fn epr(&self, args: &[&str]) -> Output {
        self.epr_with(args, &[])
    }

    fn epr_with(&self, args: &[&str], extra: &[(&str, &OsStr)]) -> Output {
        self.command(args, extra).output().expect("run epr")
    }

    /// The `epr` these stories run, with the fixture's environment, not yet started.
    fn command(&self, args: &[&str], extra: &[(&str, &OsStr)]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_epr"));
        command
            .args(args)
            .current_dir(&self.repo)
            .env("HOME", &self.base)
            // A launcher an arrival installs lands in the fixture, never the host's cargo home.
            .env("CARGO_HOME", self.base.join("cargo-home"))
            .env("XDG_CONFIG_HOME", self.base.join("config"))
            .env("XDG_CACHE_HOME", self.base.join("cache-home"))
            .env("ELOHIM_DEVICE_KEY_FILE", self.base.join("device/seed"))
            .env("BIN_STORE", self.base.join("bins"))
            .env("ARK_BIN", &self.ark)
            .env(
                "EPR_BERTH_BIN",
                self.berth
                    .as_deref()
                    .map_or(OsStr::new(""), Path::as_os_str),
            )
            .env("EPR_PROC_ROOT", self.base.join("proc"))
            // A landing worker owns its own session. Its PID cannot own this fixture.
            .env("ELOHIM_SESSION_ID", "supervise-fixture")
            .env_remove("ELOHIM_SESSION_OWNER_PID")
            // These fixtures stand for a workspace container, whose peer starts from its devfile;
            // named here so the cure text does not depend on the host that runs the test.
            .env("DEVWORKSPACE_ID", "supervise-fixture")
            .env("CLAUDE_CONFIG_DIR", self.base.join("berth-config"))
            .env("PATH", "/usr/bin:/bin")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env_remove("EPR_SESSION_LAZY")
            // EPR_REPO_ROOT overrides --repo; a session's pins would redirect the tools it
            // names. None of the caller's reaches a story.
            .env_remove("EPR_REPO_ROOT")
            .env_remove("EPR_BIN")
            .env_remove("BRIT_BIN")
            .env_remove("BRIT_BUILD_REF_BIN")
            .env_remove("BRIT_BUILD_REF")
            .env_remove("BRIT_VERIFY_BIN")
            .env_remove("EPR_BIN_TOOLS")
            .env_remove("EPR_STORE")
            .env_remove("BRIT_STORE")
            .env_remove("ELOHIM_RUNTIME_CONFIG_PATH")
            .env_remove("ELOHIM_RUNTIME_MANIFEST_PATH")
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE");
        for (key, value) in extra {
            command.env(key, value);
        }
        command
    }

    fn ok(&self, args: &[&str]) -> String {
        let output = self.epr(args);
        let stderr = String::from_utf8_lossy(&output.stderr);
        // An ark older than this device-runtime cannot verify the store's current; name the cure
        // instead of leaving a reader to decode the refusal.
        let cure = if stderr.contains("unverified-current") {
            format!("\n{}", ark_cure(&self.ark))
        } else {
            String::new()
        };
        assert!(
            output.status.success(),
            "epr {args:?}: {}\n{stderr}{cure}",
            String::from_utf8_lossy(&output.stdout),
        );
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    fn status(&self) -> Value {
        serde_json::from_str(&self.ok(&["device", "supervise", "--status", "--json"])).unwrap()
    }

    fn head(&self) -> String {
        let view: Value = serde_json::from_str(&self.ok(&["device", "show"])).unwrap();
        view["manifestCid"].as_str().unwrap().to_owned()
    }

    fn supervisor_line(&self) -> Value {
        let output = self.epr(&["device", "status", "--json"]);
        let rows: Vec<Value> = serde_json::from_slice(&output.stdout).unwrap();
        rows.into_iter()
            .find(|row| row["name"] == "device supervisor")
            .expect("a device supervisor line")
    }

    fn data_root(&self) -> PathBuf {
        self.repo.join(".eprfs/status/ark/device")
    }

    fn store(&self) -> Store {
        let registry =
            manifest_store::registry(&manifest_store::workspace_base().unwrap()).unwrap();
        Store::new(self.base.join("bins/epr"), "epr", &registry)
            .unwrap()
            .with_runner(std::sync::Arc::new(IdentityRunner))
    }

    /// The current `bin:epr` release and the file ark executes for it.
    fn current(&self) -> (String, PathBuf) {
        self.store().current_artifact().unwrap()
    }

    /// A daemon lease naming `pid`, as `epr peer serve` records its own.
    fn lease(&self, pid: u32) {
        let cid = self.current().0;
        assert!(self
            .store()
            .daemon_lease(&cid, pid, Path::new("/proc"))
            .unwrap()
            .is_some());
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // Never leave an ark behind a failed assertion.
        let _ = self.epr(&["device", "supervise", "--stop"]);
    }
}

/// Every process a story starts under its fixture's directory (the ark, its children, a
/// deferred restart worker) leaves with the story, even when the test process is killed: the
/// supervisor detaches from its caller by design (setsid), so the test cannot hold it in a
/// process group. The reaper is the test's own child, with SIGTERM as its parent-death signal; on
/// SIGTERM (that, or its drop) it sends SIGTERM to every process whose command line names the
/// fixture's directory, so an ark stops its own children in order, and SIGKILL to any left five
/// seconds later. The directory reaches it through the environment, never its own argv.
struct Reaper(Child);

const REAPER: &str = r#"
root="$FIXTURE_ROOT/"
trap 'kill "$nap" 2>/dev/null
/usr/bin/pkill -TERM -f -- "$root"
i=0
while [ "$i" -lt 50 ] && /usr/bin/pgrep -f -- "$root" >/dev/null; do sleep 0.1; i=$((i + 1)); done
/usr/bin/pkill -KILL -f -- "$root"
exit 0' TERM
while :; do sleep 3600 & nap=$!; wait "$nap"; done
"#;

impl Reaper {
    fn start(root: &Path) -> Reaper {
        use std::os::unix::process::CommandExt;
        let parent = std::process::id();
        let mut command = Command::new("/bin/sh");
        command
            .args(["-c", REAPER])
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("FIXTURE_ROOT", root)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // SAFETY: the closure runs between fork and exec, so it calls only async-signal-safe
        // functions (prctl, getppid) and allocates nothing: both errors are OS-error values, which
        // carry no heap data. The parent check closes the window in which the test died before the
        // signal was armed (ESRCH: the parent process is gone). PR_SET_PDEATHSIG follows the thread
        // that forked, not the process, so the reaper would be signalled when that thread exits;
        // every fixture is created and dropped on its test's own thread, so that thread outlives
        // the fixture and the signal fires only when the test process dies.
        unsafe {
            command.pre_exec(move || {
                if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                if u32::try_from(libc::getppid()).ok() != Some(parent) {
                    return Err(std::io::Error::from_raw_os_error(libc::ESRCH));
                }
                Ok(())
            });
        }
        Reaper(command.spawn().expect("start the fixture's reaper"))
    }
}

impl Drop for Reaper {
    fn drop(&mut self) {
        let _ = Command::new("/bin/kill")
            .args(["-TERM", &self.0.id().to_string()])
            .status();
        let _ = self.0.wait();
    }
}

/// Ingest resolves a tool's version by running it; the fixture answers for it.
struct IdentityRunner;
impl Runner for IdentityRunner {
    fn run(&self, command: &CommandSpec) -> Result<CommandOutput, Refusal> {
        Ok(CommandOutput {
            success: true,
            stdout: json!({
                "cid": elohim_device_runtime::bin_store::file_cid(Path::new(&command.program))?,
                "version": "fixture"
            })
            .to_string(),
            stderr: String::new(),
        })
    }
}

fn fixture() -> Option<Fixture> {
    let Some(ark) = std::env::var_os("ARK_BIN").filter(|v| !v.is_empty()) else {
        eprintln!("device_supervise: ARK_BIN is unset; the ark story is not exercised");
        return None;
    };
    Some(fixture_with(PathBuf::from(ark)))
}

fn fixture_with(ark: PathBuf) -> Fixture {
    let fx = fixture_bare(ark);
    land(&fx, "source", b"");
    fx
}

/// How to build an `ark` these stories can run, and where `ARK_BIN` would name it.
fn ark_cure(ark: &Path) -> String {
    format!(
        "the ark at {} is missing or older than this device-runtime (it refuses the store's \
         current as unverified-current); rebuild it: (cd elohim/ark && \
         CARGO_TARGET_DIR=/projects/.cargo-target-pool/family/dev/elohim/dev RUSTFLAGS= \
         RUSTUP_TOOLCHAIN=1.100.0 cargo build -p elohim-ark --bin ark), or set ARK_BIN to one",
        ark.display()
    )
}

/// A fixture whose bin store holds nothing yet, for stories that land through `epr bin`.
fn fixture_bare(ark: PathBuf) -> Fixture {
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path().to_owned();
    let repo = base.join("repo");
    fs::create_dir_all(&repo).unwrap();
    assert!(Command::new("git")
        .args(["init", "-q"])
        .current_dir(&repo)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .status()
        .unwrap()
        .success());
    // A real executable, so the identity rung reads the same bytes it was declared with: a
    // `#!` script would run as its interpreter and the rung would rightly refuse it. The
    // resident is declared as the workspace base's own `epr` tool, because the bin store
    // ingests only the tools it knows how to identify; its bytes here are a copy of bash.
    Fixture {
        _reaper: Reaper::start(&base),
        _temp: temp,
        base,
        repo,
        ark,
        berth: None,
    }
}

/// Ingest a copy of bash (with `tail` appended, so each landing is new bytes that still run)
/// and make it the verified current, as `epr bin land` would.
fn land(fx: &Fixture, dir: &str, tail: &[u8]) -> String {
    let source = fx.base.join(dir);
    fs::create_dir_all(&source).unwrap();
    for bin in ["epr", "bin-launch"] {
        let mut bytes = fs::read("/bin/bash").unwrap();
        bytes.extend_from_slice(tail);
        fs::write(source.join(bin), bytes).unwrap();
        fs::set_permissions(source.join(bin), fs::Permissions::from_mode(0o755)).unwrap();
    }
    let store = fx.store();
    let release = store
        .ingest(
            &source.join("epr"),
            &IngestOptions {
                source_commit: Some("a".repeat(40)),
                tree_clean: Some(true),
                gate_run: Some("fixture".into()),
                ..Default::default()
            },
        )
        .unwrap();
    let link = store.root().join("current");
    let previous = fs::read_link(&link).ok();
    let _ = fs::remove_file(&link);
    symlink(&release.cid, &link).unwrap();
    let mut record = json!({ "cid": release.cid });
    if let Some(previous) = previous {
        record["previous"] = json!(previous.to_string_lossy());
    }
    fs::write(store.root().join("current.json"), record.to_string()).unwrap();
    release.cid
}

/// A declared env as the run wrote it, less the device dirs the test host's own shell carries
/// (`device run` carries HOME and the XDG homes it finds; the fixture sets HOME and
/// XDG_CONFIG_HOME, the host may set the rest).
fn declared_env(env: &Value, fx: &Fixture) -> Value {
    let mut env = env.clone();
    let map = env.as_object_mut().expect("env is an object");
    for key in ["XDG_DATA_HOME", "XDG_CACHE_HOME", "XDG_STATE_HOME"] {
        map.remove(key);
    }
    assert_eq!(map.remove("HOME"), Some(json!(fx.base)), "HOME is carried");
    assert_eq!(
        map.remove("XDG_CONFIG_HOME"),
        Some(json!(fx.base.join("config"))),
        "XDG_CONFIG_HOME is carried"
    );
    env
}

/// Wait on `probe`'s condition. The deadline is only how long a hung run takes to fail: a
/// loaded gate machine may take tens of seconds to start a resident (F1).
fn wait_for(what: &str, mut probe: impl FnMut() -> Option<Value>) -> Value {
    let deadline = Instant::now() + Duration::from_secs(180);
    loop {
        if let Some(value) = probe() {
            return value;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        thread::sleep(Duration::from_millis(200));
    }
}

fn script(tag: &str) -> String {
    format!("trap 'exit 0' INT TERM; echo {READY} {tag}; while :; do sleep 1; done")
}

fn alive(pid: u64) -> bool {
    fs::read_to_string(format!("/proc/{pid}/stat"))
        .ok()
        .and_then(|stat| {
            let rest = stat.get(stat.rfind(')')? + 2..)?.to_owned();
            rest.chars().next()
        })
        .is_some_and(|state| state != 'Z')
}

#[test]
fn ark_keeps_the_declared_resident_and_reloads_a_moved_head() {
    let Some(fx) = fixture() else { return };

    // Nothing declared yet: there is nothing to supervise, and that is not a lack.
    assert!(fx
        .ok(&["device", "supervise"])
        .contains("declares no process"));

    // The person declares a resident: offline, one act on the chain.
    let first = script("v1");
    fx.ok(&[
        "device",
        "run",
        "epr",
        "--ready-line",
        READY,
        "--restart",
        "permanent",
        "--",
        "-c",
        &first,
    ]);
    let head1 = fx.head();
    assert_eq!(fx.supervisor_line()["state"], "degraded");

    assert!(fx.ok(&["device", "supervise"]).contains("started pid"));
    let ready = wait_for("the resident to become ready", || {
        let status = fx.status();
        (status["processes"][0]["ready"] == true).then_some(status)
    });
    assert_eq!(ready["manifestCid"], head1);
    assert_eq!(ready["current"], true);
    let incarnation1 = ready["incarnation"].as_u64().unwrap();
    let child1 = ready["processes"][0]["pid"].as_u64().unwrap();
    assert_eq!(fx.supervisor_line()["state"], "ok");
    // A second supervise at the same head starts nothing.
    assert!(fx.ok(&["device", "supervise"]).contains("current manifest"));

    // Kill the resident: ark restarts it and witnesses the death.
    assert!(Command::new("kill")
        .args(["-9", &child1.to_string()])
        .status()
        .unwrap()
        .success());
    let restarted = wait_for("ark to restart the resident", || {
        let status = fx.status();
        let pid = status["processes"][0]["pid"].as_u64()?;
        (status["processes"][0]["ready"] == true && pid != child1 && status["witnesses"] != 0)
            .then_some(status)
    });
    let witnesses = Command::new(&fx.ark)
        .args(["witness", "ls", "--berth"])
        .arg(fx.data_root().join("berth.json"))
        .output()
        .unwrap();
    assert!(witnesses.status.success());
    let rows: Vec<Value> = serde_json::from_slice(&witnesses.stdout).unwrap();
    let death = rows
        .iter()
        .find(|row| row["pid"] == child1)
        .expect("a witness for the killed resident");
    assert_eq!(death["exit"]["signal"], 9);
    assert_eq!(restarted["manifestCid"], head1);

    // Supersede the declaration: the running ark is now stale until supervise reloads it.
    let second = script("v2");
    fx.ok(&[
        "device",
        "run",
        "epr",
        "--ready-line",
        READY,
        "--",
        "-c",
        &second,
    ]);
    let head2 = fx.head();
    assert_ne!(head1, head2);
    assert_eq!(fx.status()["current"], false);
    assert_eq!(fx.supervisor_line()["state"], "degraded");
    let ark1 = fx.status()["pid"].as_u64().unwrap();
    assert!(fx.ok(&["device", "supervise"]).contains("reloading"));
    let reloaded = wait_for("the reload under the new head", || {
        let status = fx.status();
        (status["manifestCid"] == head2.as_str() && status["processes"][0]["ready"] == true)
            .then_some(status)
    });
    assert_eq!(reloaded["current"], true);
    assert!(reloaded["incarnation"].as_u64().unwrap() > incarnation1);
    assert_ne!(reloaded["pid"].as_u64().unwrap(), ark1);
    assert!(
        !alive(ark1),
        "the stale ark stopped before the new one started"
    );
    assert_eq!(fx.supervisor_line()["state"], "ok");

    // Stop: nothing of the device ark is left running.
    let ark2 = reloaded["pid"].as_u64().unwrap();
    let child2 = reloaded["processes"][0]["pid"].as_u64().unwrap();
    assert!(fx
        .ok(&["device", "supervise", "--stop"])
        .contains("stopped"));
    let stopped = fx.status();
    assert_eq!(stopped["running"], false);
    assert!(!alive(ark2));
    wait_for("the resident to be gone", || {
        (!alive(child2)).then_some(Value::Null)
    });
    assert_eq!(fx.supervisor_line()["state"], "degraded");
}

/// No ark is needed to declare: the run act writes argv, the readiness ladder and the
/// restart policy offline, and refuses a stop that carries launch detail.
#[test]
fn run_declares_args_readiness_and_restart_offline() {
    let fx = fixture_with(PathBuf::from("/nonexistent/ark"));
    fx.ok(&[
        "device",
        "run",
        "epr",
        "--ready-line",
        READY,
        "--restart",
        "transient",
        "--",
        "-c",
        "echo --not-a-flag",
    ]);
    let manifest: Value =
        serde_json::from_str(&fx.ok(&["device", "show", "--render", "manifest"])).unwrap();
    let child = &manifest["processes"][0];
    assert_eq!(
        child["argv"],
        json!(["{artifact}", "-c", "echo --not-a-flag"])
    );
    assert_eq!(child["readiness"][0]["stdout_line"]["contains"], READY);
    assert!(child["readiness"][1]["executable_identity"].is_object());
    assert_eq!(child["policy"]["restart"], "transient");
    let stop_with_args = fx.epr(&["device", "run", "epr", "--stop", "--", "x"]);
    assert!(!stop_with_args.status.success());
    let bad_restart = fx.epr(&["device", "run", "epr", "--restart", "sometimes"]);
    assert!(!bad_restart.status.success());
    let follow_with_args = fx.epr(&["device", "follow", "bin:epr", "--ready-line", "x"]);
    assert!(!follow_with_args.status.success());
    // With no ark anywhere, supervise refuses in one line naming how to build one.
    let refused = fx.epr(&["device", "supervise"]);
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("ARK_BIN"));
    assert_eq!(fx.status()["running"], false);
    fx.ok(&["device", "run", "epr", "--stop"]);
    assert_eq!(
        serde_json::from_str::<Value>(&fx.ok(&["device", "show"])).unwrap()["processes"],
        json!([])
    );
}

/// AV: a head stored before the grace bound, declaring a longer grace, is read
/// (`device show`, `supervise --status`), stopped (`supervise --stop`) and declared again. A
/// supervise that would start ark under it refuses before anything is stopped, naming the child,
/// its value, the bound and the cure; the cure (undeclare the child, declare it again) works. A
/// new declaration above the bound (adopting a base) is refused with its own cure, and the head
/// stays as it was.
#[test]
fn a_stored_head_above_the_grace_bound_is_read_stopped_and_declared_again_offline() {
    let fx = fixture_with(PathBuf::from("/nonexistent/ark"));
    fx.ok(&["device", "run", "epr"]);
    let above = ark_core::manifest::MAX_SHUTDOWN_GRACE_MS + 1;
    let grace = |fx: &Fixture| {
        let rendered: Value =
            serde_json::from_str(&fx.ok(&["device", "show", "--render", "manifest"])).unwrap();
        rendered["processes"][0]["policy"]["shutdown"]["grace_ms"].clone()
    };
    // As an epr before the bound stored it: a version and a head naming it.
    let chain = fx.base.join("device/manifest");
    let head: Value = serde_json::from_slice(&fs::read(chain.join("head")).unwrap()).unwrap();
    let cid = head["cid"].as_str().unwrap();
    let mut manifest =
        ark_core::RuntimeManifest::from_cbor(&fs::read(chain.join(format!("{cid}.cbor"))).unwrap())
            .unwrap();
    manifest.processes[0].policy.shutdown.grace_ms = above;
    let long = manifest.cid().unwrap();
    fs::write(
        chain.join(format!("{long}.cbor")),
        manifest.canonical_bytes().unwrap(),
    )
    .unwrap();
    fs::write(
        chain.join("head"),
        serde_json::to_vec(&json!({"cid": long, "base": head["base"]})).unwrap(),
    )
    .unwrap();

    assert_eq!(grace(&fx), json!(above));
    fx.ok(&["device", "supervise", "--status", "--json"]);
    fx.ok(&["device", "supervise", "--stop"]);
    let refused = fx.epr(&["device", "supervise"]);
    let said = stderr(&refused);
    assert!(!refused.status.success());
    assert!(
        said.contains("process epr declares shutdown grace_ms 600001, above the bound 600000 ms")
            && said.contains("`epr device run epr --name epr --stop`")
            && !said.contains("ARK_BIN"),
        "{said}"
    );

    // A new declaration above the bound, adopting a base, is refused with its cure.
    let mut base: Value =
        serde_json::from_str(&fx.ok(&["device", "show", "--render", "manifest"])).unwrap();
    base["supersedes"] = Value::Null;
    base["processes"][0]["argv"]
        .as_array_mut()
        .unwrap()
        .push(json!("--again"));
    let base_path = fx.base.join("long-grace.manifest.json");
    fs::write(&base_path, serde_json::to_vec(&base).unwrap()).unwrap();
    let adopted = fx.epr(&[
        "device",
        "apply",
        "--base",
        base_path.to_str().unwrap(),
        "--replace-processes",
    ]);
    let said = stderr(&adopted);
    assert!(!adopted.status.success());
    assert!(
        said.contains("above the bound 600000 ms")
            && said.contains("`epr device apply --base <manifest.json>`"),
        "{said}"
    );
    assert_eq!(
        fx.head(),
        long,
        "a refused declaration leaves the head where it was"
    );

    // The cure the refusal named: undeclare the child and declare it again.
    fx.ok(&["device", "run", "epr", "--name", "epr", "--stop"]);
    fx.ok(&["device", "run", "epr", "--name", "epr"]);
    assert_eq!(grace(&fx), json!(20_000));
    let refused = fx.epr(&["device", "supervise"]);
    let said = stderr(&refused);
    assert!(
        !said.contains("above the bound") && said.contains("ARK_BIN"),
        "{said}"
    );
}

/// AY, AZ2: a chain with no head reads its saved base (`runtime-manifest.json`), and the store
/// judges a declared grace against that same manifest. A child the saved base already declares
/// above the bound is carried forward, so an act that leaves it unchanged is accepted.
///
/// The saved base declares two children above the bound, `epr` and `peer`, so the bin cure
/// (`run --name epr --stop`, then run again) is shown while `peer` stays above the bound. That
/// cure step is the one AY made possible: before AY, commit judged a headless chain against no
/// prior, so every child of the next manifest counted as newly declared, and stopping `epr` left
/// `peer` to refuse (s14/logs/az2-red.log, against commit's pre-AY head-only prior, fails at the
/// `--stop` step). With a single over-bound child, stopping it left nothing to refuse, so the
/// cure passed before AY too.
#[test]
fn a_saved_base_above_the_grace_bound_takes_acts_and_the_bin_cure_without_a_head_offline() {
    let fx = fixture_with(PathBuf::from("/nonexistent/ark"));
    fx.ok(&["device", "run", "epr"]);
    fx.ok(&["device", "run", "epr", "--name", "peer"]);
    let above = ark_core::manifest::MAX_SHUTDOWN_GRACE_MS + 1;
    let grace = |fx: &Fixture, name: &str| {
        let rendered: Value =
            serde_json::from_str(&fx.ok(&["device", "show", "--render", "manifest"])).unwrap();
        rendered["processes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["name"] == name)
            .map(|p| p["policy"]["shutdown"]["grace_ms"].clone())
    };
    // As an epr before the bound left it: a saved base declaring both children with the longer
    // grace, no head.
    let root = fx.base.join("device");
    let chain = root.join("manifest");
    let head: Value = serde_json::from_slice(&fs::read(chain.join("head")).unwrap()).unwrap();
    let cid = head["cid"].as_str().unwrap();
    let mut saved =
        ark_core::RuntimeManifest::from_cbor(&fs::read(chain.join(format!("{cid}.cbor"))).unwrap())
            .unwrap();
    assert_eq!(saved.processes.len(), 2);
    for process in &mut saved.processes {
        process.policy.shutdown.grace_ms = above;
    }
    saved.supersedes = None;
    let saved_path = root.join("runtime-manifest.json");
    let headless = || {
        fs::write(
            &saved_path,
            ark_core::declaration::render_manifest(&saved).unwrap(),
        )
        .unwrap();
        fs::remove_file(chain.join("head")).unwrap();
    };
    headless();
    assert_eq!(grace(&fx, "epr"), Some(json!(above)));
    assert_eq!(grace(&fx, "peer"), Some(json!(above)));

    // The bin cure the refusals name, from the headless chain, for one child while the other
    // stays above the bound: undeclare, declare again.
    fx.ok(&["device", "run", "epr", "--name", "epr", "--stop"]);
    assert_eq!(grace(&fx, "epr"), None);
    assert_eq!(grace(&fx, "peer"), Some(json!(above)));
    fx.ok(&["device", "run", "epr", "--name", "epr"]);
    assert_eq!(grace(&fx, "epr"), Some(json!(20_000)));
    assert_eq!(grace(&fx, "peer"), Some(json!(above)));

    // An act that leaves the saved base's children unchanged is accepted, and carries them.
    headless();
    fx.ok(&["device", "run", "epr", "--name", "other"]);
    assert_eq!(grace(&fx, "epr"), Some(json!(above)));
    assert_eq!(grace(&fx, "peer"), Some(json!(above)));
    assert_eq!(grace(&fx, "other"), Some(json!(20_000)));

    // An act through a base that raises a grace further is refused. Setting
    // ELOHIM_RUNTIME_MANIFEST_PATH makes that base explicit, so this is the act-without-a-head
    // path with an explicit base: since AZ1 the store's reconcile refuses the base itself, before
    // the act, as the declaration it is (the base applied alone is AZ1's
    // `a_base_applied_without_a_head_is_checked_as_a_declaration` in device-runtime).
    headless();
    let mut raised = saved.clone();
    raised.processes[0].policy.shutdown.grace_ms = above + 1;
    let raised_path = fx.base.join("raised.manifest.json");
    fs::write(
        &raised_path,
        ark_core::declaration::render_manifest(&raised).unwrap(),
    )
    .unwrap();
    let refused = fx.epr_with(
        &["device", "run", "epr", "--name", "other"],
        &[("ELOHIM_RUNTIME_MANIFEST_PATH", raised_path.as_os_str())],
    );
    let said = stderr(&refused);
    assert!(!refused.status.success(), "{said}");
    assert!(
        said.contains("process epr declares shutdown grace_ms 600002, above the bound 600000 ms"),
        "{said}"
    );
    assert!(!chain.join("head").exists(), "a refused act writes no head");
}

/// A named run act declares a second resident of one tool: `peer` runs `bin:epr` beside any
/// default `epr`, with its declared environment kept in the stored manifest. The printed
/// view follows the runtime-declaration schema, which carries no environment.
#[test]
fn run_declares_a_named_process_with_its_environment_offline() {
    let fx = fixture_with(PathBuf::from("/nonexistent/ark"));
    let view: Value = serde_json::from_str(&fx.ok(&[
        "device",
        "run",
        "epr",
        "--name",
        "peer",
        "--env",
        "A=1",
        "--env",
        "B=2",
        "--ready-line",
        "epr peer: serving",
        "--",
        "peer",
        "serve",
        "--root",
        "/x",
    ]))
    .unwrap();
    let process = &view["processes"][0];
    assert_eq!(process["name"], "peer");
    assert_eq!(process["channelId"], "bin:epr");
    assert_eq!(
        process["argv"],
        json!(["{artifact}", "peer", "serve", "--root", "/x"])
    );
    let manifest: Value =
        serde_json::from_str(&fx.ok(&["device", "show", "--render", "manifest"])).unwrap();
    let child = &manifest["processes"][0];
    assert_eq!(
        declared_env(&child["env"], &fx),
        json!({"A": "1", "B": "2"})
    );
    assert_eq!(
        child["readiness"][0]["stdout_line"]["contains"],
        "epr peer: serving"
    );
    // The default `epr` coexists; stopping by name removes only `peer`.
    fx.ok(&["device", "run", "epr"]);
    let names = |view: &Value| -> Vec<String> {
        view["processes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["name"].as_str().unwrap().to_owned())
            .collect()
    };
    let shown: Value = serde_json::from_str(&fx.ok(&["device", "show"])).unwrap();
    assert_eq!(names(&shown), ["peer", "epr"]);
    let stopped: Value =
        serde_json::from_str(&fx.ok(&["device", "run", "epr", "--name", "peer", "--stop"]))
            .unwrap();
    assert_eq!(names(&stopped), ["epr"]);
    // Refusals: a secret-named key, a malformed entry, a bad name, launch flags off `run`.
    for refused in [
        &[
            "device",
            "run",
            "epr",
            "--name",
            "peer",
            "--env",
            "EPR_TOKEN=x",
        ][..],
        &["device", "run", "epr", "--env", "NOEQUALS"],
        &["device", "run", "epr", "--env", "A=1", "--env", "A=2"],
        &["device", "run", "epr", "--name", "a/b"],
        &[
            "device", "run", "epr", "--name", "peer", "--env", "A=1", "--stop",
        ],
        &["device", "follow", "bin:epr", "--name", "peer"],
        &["device", "follow", "bin:epr", "--env", "A=1"],
    ] {
        assert!(!fx.epr(refused).status.success(), "{refused:?}");
    }
}

/// `--env` splits at the first `=` only, keeps an empty value, and refuses at declaration what
/// spawn would refuse later: an unresolvable `{…}` placeholder, loader keys, a duplicate
/// `--name`, and a name already held by another tool's process.
#[test]
fn run_env_entries_keep_their_text_and_refuse_what_spawn_cannot_honour_offline() {
    let fx = fixture_with(PathBuf::from("/nonexistent/ark"));
    fx.ok(&[
        "device",
        "run",
        "epr",
        "--name",
        "peer",
        "--env",
        "A=b=c",
        "--env",
        "E=",
        "--env",
        "ROOT={data_root}/peer",
    ]);
    let manifest: Value =
        serde_json::from_str(&fx.ok(&["device", "show", "--render", "manifest"])).unwrap();
    assert_eq!(
        declared_env(&manifest["processes"][0]["env"], &fx),
        json!({"A": "b=c", "E": "", "ROOT": "{data_root}/peer"})
    );
    fx.ok(&["device", "run", "epr"]);
    for refused in [
        &["device", "run", "epr", "--name", "peer", "--env", "X={foo}"][..],
        &["device", "run", "epr", "--name", "peer", "--env", "X=a{b"],
        &[
            "device",
            "run",
            "epr",
            "--name",
            "peer",
            "--env",
            "LD_PRELOAD=/x.so",
        ],
        &[
            "device",
            "run",
            "epr",
            "--name",
            "peer",
            "--env",
            "DYLD_INSERT_LIBRARIES=/x",
        ],
        &[
            "device",
            "run",
            "epr",
            "--name",
            "peer",
            "--env",
            "GCONV_PATH=/x",
        ],
        &["device", "run", "epr", "--name", "peer", "--name", "other"],
        &["device", "run", "brit", "--name", "epr"],
        &["device", "run", "brit", "--name", "epr", "--stop"],
    ] {
        let output = fx.epr(refused);
        assert!(!output.status.success(), "{refused:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            !stderr.contains("{foo}") && !stderr.contains("x.so"),
            "{stderr}"
        );
    }
    // Every refusal left the declaration as it was.
    let manifest: Value =
        serde_json::from_str(&fx.ok(&["device", "show", "--render", "manifest"])).unwrap();
    assert_eq!(manifest["processes"].as_array().unwrap().len(), 2);
    assert_eq!(manifest["processes"][0]["env"]["A"], "b=c");
}

/// A hand-started `epr peer serve` stand-in: `python3` invoked through a link named `epr` as
/// `epr peer serve --root <root>`, so its command line reads as the daemon's. It takes the
/// serve lock under the fixture's `XDG_CONFIG_HOME` and exits 0 on SIGINT (1 on SIGTERM, so a
/// handover that terminated it would show).
struct Holder {
    child: Child,
}

fn python3() -> Option<PathBuf> {
    let found = std::env::var_os("PATH").and_then(|path| {
        std::env::split_paths(&path)
            .map(|dir| dir.join("python3"))
            .find(|p| p.is_file())
    });
    let Some(found) = found else {
        eprintln!("device_supervise: no python3 on PATH; the serve-lock story is not exercised");
        return None;
    };
    // A nix `python3` is a wrapper that re-executes the interpreter under the interpreter's own
    // name, so a symlink to it never shows `epr` in /proc/<pid>/cmdline (eprfs dev #160). The
    // holder links to the interpreter the wrapper ends in; it imports the standard library only.
    let real = Command::new(&found)
        .args(["-c", "import os; print(os.readlink('/proc/self/exe'))"])
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| PathBuf::from(String::from_utf8_lossy(&out.stdout).trim()))
        .filter(|path| path.is_file());
    Some(real.unwrap_or(found))
}

impl Holder {
    /// `epr peer serve --root <root>`, run from its own directory.
    fn start(fx: &Fixture, root: &Path) -> Option<Holder> {
        let tail = ["--root".to_owned(), root.display().to_string()];
        Holder::start_in(fx, &fx.base.join("holder"), &tail)
    }

    /// `epr peer serve <tail…>` with working directory `dir`.
    fn start_in(fx: &Fixture, dir: &Path, tail: &[String]) -> Option<Holder> {
        Holder::start_answering(fx, dir, tail, "lambda *_: sys.exit(0)")
    }

    /// AM: a holder that ignores SIGINT and keeps the lock, so a handover's wait runs out after
    /// its interrupt was sent.
    fn start_deaf(fx: &Fixture, root: &Path) -> Option<Holder> {
        let tail = ["--root".to_owned(), root.display().to_string()];
        Holder::start_answering(fx, &fx.base.join("holder"), &tail, "signal.SIG_IGN")
    }

    /// `epr peer serve <tail…>` whose SIGINT handler is `on_int` (a Python expression).
    fn start_answering(fx: &Fixture, dir: &Path, tail: &[String], on_int: &str) -> Option<Holder> {
        let python = python3()?;
        let dir = dir.to_owned();
        fs::create_dir_all(&dir).unwrap();
        let link = dir.join("epr");
        let _ = fs::remove_file(&link);
        symlink(python, &link).unwrap();
        fs::write(
            dir.join("peer"),
            format!(
                "import fcntl, os, signal, sys, time\n\
                 path = os.path.join(os.environ['XDG_CONFIG_HOME'], 'epr', 'peer', 'serve.lock')\n\
                 os.makedirs(os.path.dirname(path), exist_ok=True)\n\
                 lock = open(path, 'a')\n\
                 fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)\n\
                 signal.signal(signal.SIGINT, {on_int})\n\
                 signal.signal(signal.SIGTERM, lambda *_: sys.exit(1))\n\
                 print('held', flush=True)\n\
                 while True:\n    time.sleep(0.1)\n"
            ),
        )
        .unwrap();
        let mut child = Command::new(&link)
            .args(["peer", "serve"])
            .args(tail)
            .current_dir(&dir)
            .env_clear()
            .env("XDG_CONFIG_HOME", fx.base.join("config"))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        assert_eq!(line.trim(), "held", "the holder took the serve lock");
        Some(Holder { child })
    }

    fn pid(&self) -> u32 {
        self.child.id()
    }

    fn running(&mut self) -> bool {
        self.child.try_wait().unwrap().is_none()
    }

    fn exit(&mut self) -> ExitStatus {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status;
            }
            assert!(Instant::now() < deadline, "the holder never exited");
            thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Holder {
    fn drop(&mut self) {
        if self.running() {
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
    }
}

fn declare_peer(fx: &Fixture, env: &[&str]) {
    let root = fx.repo.to_str().unwrap().to_owned();
    declare_peer_with(fx, env, &["--root", &root]);
}

/// Declare `peer` as `peer serve <root_args…>`.
fn declare_peer_with(fx: &Fixture, env: &[&str], root_args: &[&str]) {
    let mut args = vec!["device", "run", "epr", "--name", "peer"];
    for entry in env {
        args.extend(["--env", entry]);
    }
    args.extend(["--ready-line", "epr peer: serving", "--", "peer", "serve"]);
    args.extend(root_args);
    fx.ok(&args);
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

const REAL_PROC: (&str, &str) = ("EPR_PROC_ROOT", "/proc");

/// With no ark anywhere: a hand-started daemon holding the serve lock refuses supervise before
/// ark is even looked for, and nothing is signalled. `--handover` refuses too while any check
/// fails, naming the check, and the daemon keeps running.
#[test]
fn a_serve_lock_held_outside_ark_refuses_and_signals_nothing_offline() {
    let fx = fixture_with(PathBuf::from("/nonexistent/ark"));
    let daemon_cure = || {
        let rows: Vec<Value> =
            serde_json::from_slice(&fx.epr(&["device", "status", "--json"]).stdout).unwrap();
        let row = rows
            .into_iter()
            .find(|r| r["name"] == "peer daemon")
            .unwrap();
        row["cure"].as_str().unwrap_or_default().to_owned()
    };
    // A silent daemon's cure is the devfile command until the head declares one, then the
    // supervisor.
    assert!(daemon_cure().contains("devfile"), "{}", daemon_cure());
    declare_peer(&fx, &[]);
    assert!(
        daemon_cure().starts_with("epr device supervise"),
        "{}",
        daemon_cure()
    );
    let Some(mut holder) = Holder::start(&fx, &fx.repo) else {
        return;
    };
    let proc = [(REAL_PROC.0, OsStr::new(REAL_PROC.1))];

    let refused = fx.epr_with(&["device", "supervise"], &proc);
    assert!(!refused.status.success());
    let text = stderr(&refused);
    assert!(text.contains("REFUSED peer-serve-unowned"), "{text}");
    assert!(text.contains(&format!("pid {}", holder.pid())), "{text}");
    assert!(text.contains("--handover"), "{text}");
    assert!(holder.running(), "an unowned refusal signals nothing");
    assert_eq!(fx.status()["running"], false, "ark was not started");

    // Every check but the lease holds: refused, naming the lease, and nothing is signalled.
    let refused = fx.epr_with(&["device", "supervise", "--handover"], &proc);
    assert!(!refused.status.success());
    let text = stderr(&refused);
    assert!(
        text.contains("REFUSED peer-serve-handover-refused") && text.contains("daemon-lease"),
        "{text}"
    );
    assert!(holder.running());
    assert_eq!(fx.status()["running"], false);
}

/// A daemon serving another root is not the one the head declares: `--handover` refuses it by
/// the root check, though its lease names it, and leaves it running.
#[test]
fn handover_refuses_a_daemon_serving_another_root_offline() {
    let fx = fixture_with(PathBuf::from("/nonexistent/ark"));
    declare_peer(&fx, &[]);
    let elsewhere = fx.base.join("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    let Some(mut holder) = Holder::start(&fx, &elsewhere) else {
        return;
    };
    fx.lease(holder.pid());
    let refused = fx.epr_with(
        &["device", "supervise", "--handover"],
        &[(REAL_PROC.0, OsStr::new(REAL_PROC.1))],
    );
    assert!(!refused.status.success());
    let text = stderr(&refused);
    assert!(
        text.contains("REFUSED peer-serve-handover-refused") && text.contains("same --root"),
        "{text}"
    );
    assert!(holder.running(), "a refused handover signals nothing");
    assert_eq!(fx.status()["running"], false);
}

/// The root check reads `--root <path>` and `--root=<path>` alike, and a daemon that names no
/// root is never matched by its working directory: here every holder runs from the data root,
/// the directory a declared `--root={data_root}` resolves against.
#[test]
fn handover_compares_both_root_forms_and_never_a_working_directory_offline() {
    let fx = fixture_with(PathBuf::from("/nonexistent/ark"));
    let proc = [(REAL_PROC.0, OsStr::new(REAL_PROC.1))];
    let data_root = fx.data_root();
    let repo = fx.repo.display().to_string();
    let attempt = |declared: &[&str], tail: &[String]| -> Option<String> {
        declare_peer_with(&fx, &[], declared);
        let mut holder = Holder::start_in(&fx, &data_root, tail)?;
        fx.lease(holder.pid());
        let refused = fx.epr_with(&["device", "supervise", "--handover"], &proc);
        assert!(!refused.status.success());
        assert!(holder.running(), "a refused handover signals nothing");
        Some(stderr(&refused))
    };
    // A daemon in the data root naming no root, against a declared `--root={data_root}`.
    let Some(text) = attempt(&["--root={data_root}"], &[]) else {
        return;
    };
    assert!(
        text.contains("peer-serve-handover-refused") && text.contains("names no --root"),
        "{text}"
    );
    // Declared `--root={data_root}/peer`, a daemon in the data root serving another root.
    let text = attempt(
        &["--root={data_root}/peer"],
        &["--root".into(), fx.base.display().to_string()],
    )
    .unwrap();
    assert!(text.contains("same --root"), "{text}");
    // A declared child naming no root has nothing to compare: refused, not matched by cwd.
    let text = attempt(&[], &["--root".into(), repo.clone()]).unwrap();
    assert!(text.contains("names no --root to compare"), "{text}");
    // Both spellings of the same root pass the root check; the lease check (passed here) and
    // only the start-tick reconfirmation stand after it, so the handover proceeds to ark.
    for (declared, tail) in [
        (
            format!("--root={repo}"),
            vec!["--root".to_owned(), repo.clone()],
        ),
        ("--root".to_owned(), vec![format!("--root={repo}")]),
    ] {
        let declared: Vec<&str> = if declared == "--root" {
            vec!["--root", &repo]
        } else {
            vec![declared.as_str()]
        };
        let text = attempt(&declared, &tail).unwrap();
        assert!(!text.contains("handover-refused"), "{text}");
        assert!(text.contains("ARK_BIN"), "only ark is missing: {text}");
    }
}

/// The handover: SIGINT to the one confirmed daemon, its lock freed, then ark starts the
/// declared `peer` with its declared environment — `XDG_CONFIG_HOME` (where the child writes
/// what it saw) and `EPR_BIN_TOOLS` as a `{data_root}` template, with no working-directory
/// field: ark's working directory is the data root.
#[test]
fn handover_interrupts_the_unowned_daemon_and_ark_starts_the_declared_one() {
    let Some(fx) = fixture() else { return };
    let config = fx.base.join("config");
    let xdg = format!("XDG_CONFIG_HOME={}", config.display());
    declare_peer(
        &fx,
        &[
            &xdg,
            "EPR_BIN_TOOLS={data_root}/manifest.json",
            "FIXTURE_MARK=declared",
        ],
    );
    // The declared child is bash (the fixture's `epr` bytes) running `peer serve --root …`,
    // which reads the script `peer` from its working directory, the data root.
    fs::create_dir_all(fx.data_root()).unwrap();
    fs::write(
        fx.data_root().join("peer"),
        "trap 'exit 0' INT TERM\nenv > \"$XDG_CONFIG_HOME/child.env\"\n\
         echo \"epr peer: serving $*\"\nwhile :; do sleep 1; done\n",
    )
    .unwrap();
    let Some(mut holder) = Holder::start(&fx, &fx.repo) else {
        return;
    };
    fx.lease(holder.pid());

    let output = fx.epr_with(
        &["device", "supervise", "--handover"],
        &[(REAL_PROC.0, OsStr::new(REAL_PROC.1))],
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{stdout}\n{}", stderr(&output));
    assert!(
        stdout.contains(&format!("SIGINT to epr peer serve pid {}", holder.pid())),
        "{stdout}"
    );
    assert!(stdout.contains("started pid"), "{stdout}");
    let status = holder.exit();
    assert_eq!(
        status.code(),
        Some(0),
        "the daemon left on SIGINT, never SIGTERM or SIGKILL: {status}"
    );
    let ready = wait_for("the declared peer to serve", || {
        let status = fx.status();
        (status["processes"][0]["ready"] == true).then_some(status)
    });
    assert_eq!(ready["processes"][0]["name"], "peer");

    let seen = fs::read_to_string(config.join("child.env")).unwrap();
    let has = |line: String| seen.lines().any(|l| l == line);
    assert!(has(xdg.clone()), "{seen}");
    assert!(
        has(format!(
            "EPR_BIN_TOOLS={}",
            fx.data_root().join("manifest.json").display()
        )),
        "{seen}"
    );
    assert!(has("FIXTURE_MARK=declared".into()), "{seen}");
    assert!(
        !seen.lines().any(|l| l.starts_with("BIN_STORE=")),
        "ark's scrub keeps undeclared keys out: {seen}"
    );
}

/// AM 2, 3: a carried `--handover` unit that interrupted the unowned daemon and then failed
/// (the daemon here ignores SIGINT and keeps the lock past its wait) writes `failed`, naming the
/// SIGINT and that the daemon still runs. Before, with no ark signalled, it wrote `refused`
/// ("nothing was stopped") although it had interrupted what served the device.
#[test]
fn a_carried_handover_that_interrupted_the_daemon_is_never_refused() {
    let Some(fx) = fixture() else {
        eprintln!(
            "a_carried_handover_that_interrupted_the_daemon_is_never_refused: SKIPPED, no built ark"
        );
        return;
    };
    let config = fx.base.join("config");
    let xdg = format!("XDG_CONFIG_HOME={}", config.display());
    declare_peer(&fx, &[&xdg]);
    let Some(mut holder) = Holder::start_deaf(&fx, &fx.repo) else {
        return;
    };
    fx.lease(holder.pid());
    let mut args = carried_args(&fx, &fx.head(), "hand");
    args.push("--handover".into());
    let unit = exited_asker_unit(&args);
    let output = fx.epr_with(
        &args.iter().map(String::as_str).collect::<Vec<_>>(),
        &[(REAL_PROC.0, OsStr::new(REAL_PROC.1))],
    );
    let said = text(&output);
    assert!(
        said.contains(&format!("SIGINT to epr peer serve pid {}", holder.pid())),
        "{said}"
    );
    assert!(!output.status.success(), "{said}");
    assert!(holder.running(), "the daemon ignored SIGINT: {said}");
    let row = rows(&fx).pop().expect("the unit's own row");
    assert_eq!(row["unit"], unit.trim_end_matches(".service"), "{row}");
    assert_eq!(row["outcome"], "failed", "{row}");
    let reason = row["reason"].as_str().unwrap_or_default();
    assert!(
        reason.contains(&format!(
            "epr peer serve pid {} was interrupted (SIGINT) and still runs",
            holder.pid()
        )),
        "{row}"
    );
}

fn start_ticks(pid: u64) -> String {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
    let rest = &stat[stat.rfind(')').unwrap() + 2..];
    rest.split_whitespace().nth(19).unwrap().to_owned()
}

/// Same manifest, same bytes: supervise leaves ark alone. Same manifest, a landed current:
/// supervise names the stale child and restarts ark, and the new child executes the current.
#[test]
fn a_child_on_old_bytes_restarts_onto_the_landed_current_and_a_current_one_stays() {
    let Some(fx) = fixture() else { return };
    let resident = script("bytes");
    fx.ok(&[
        "device",
        "run",
        "epr",
        "--ready-line",
        READY,
        "--",
        "-c",
        &resident,
    ]);
    let head = fx.head();
    assert!(fx.ok(&["device", "supervise"]).contains("started pid"));
    let first = wait_for("the resident to become ready", || {
        let status = fx.status();
        (status["processes"][0]["ready"] == true).then_some(status)
    });
    let ark1 = first["pid"].as_u64().unwrap();
    let ticks1 = start_ticks(ark1);
    let child1 = first["processes"][0]["pid"].as_u64().unwrap();

    let again = fx.ok(&["device", "supervise"]);
    assert!(again.contains("at current manifest"), "{again}");
    assert_eq!(fx.status()["pid"].as_u64().unwrap(), ark1);
    assert_eq!(start_ticks(ark1), ticks1, "the same ark, never restarted");
    assert!(alive(child1));

    let old = fx.current().0;
    let new = land(&fx, "source-v2", b"\n# landed v2\n");
    assert_ne!(old, new);
    assert_eq!(fx.head(), head, "a landing leaves the manifest as it was");
    let restarted = fx.ok(&["device", "supervise"]);
    assert!(
        restarted.contains(&format!("epr runs {old}, current is {new}; restarting")),
        "{restarted}"
    );
    let second = wait_for("the resident on the landed bytes", || {
        let status = fx.status();
        let pid = status["processes"][0]["pid"].as_u64()?;
        (status["processes"][0]["ready"] == true && pid != child1).then_some(status)
    });
    assert_eq!(second["manifestCid"], head);
    assert_ne!(second["pid"].as_u64().unwrap(), ark1);
    assert!(!alive(ark1));
    let child2 = second["processes"][0]["pid"].as_u64().unwrap();
    let running =
        elohim_device_runtime::bin_store::file_cid(Path::new(&format!("/proc/{child2}/exe")))
            .unwrap();
    let current = elohim_device_runtime::bin_store::file_cid(&fx.current().1).unwrap();
    assert_eq!(
        running, current,
        "the new child executes the landed current"
    );
    assert!(fx
        .ok(&["device", "supervise"])
        .contains("at current manifest"));
}

/// A launcher candidate key (`EPR_BIN`, or any `candidateEnv` key the registry names) in a
/// `bin:` process's environment would make the child execute a raw candidate and report its file
/// CID instead of the release CID. Declaring one refuses and writes nothing; a manifest that
/// already carries one (here adopted from a base) refuses at supervise and starts nothing; the
/// value is never echoed. Ordinary keys are unaffected.
#[test]
fn a_launcher_candidate_key_is_refused_at_declaration_and_at_supervise_offline() {
    let fx = fixture_with(PathBuf::from("/nonexistent/ark"));
    let secret = "/somewhere/secret-candidate";
    for (tool, key) in [("epr", "EPR_BIN"), ("epr", "BRIT_BIN"), ("brit", "EPR_BIN")] {
        let entry = format!("{key}={secret}");
        let refused = fx.epr(&[
            "device", "run", tool, "--name", "peer", "--env", &entry, "--", "peer", "serve",
        ]);
        assert!(!refused.status.success(), "{tool} {key}");
        let text = stderr(&refused);
        assert!(
            text.contains("REFUSED launcher-env-declared")
                && text.contains(key)
                && text.contains(&format!("bin:{tool}"))
                && text.contains("file CID")
                && text.contains("bin:<tool> channel"),
            "{text}"
        );
        assert!(!text.contains(secret), "the value is never echoed: {text}");
    }
    let shown: Value = serde_json::from_str(&fx.ok(&["device", "show"])).unwrap();
    assert_eq!(shown["processes"], json!([]), "a refusal writes nothing");

    // An ordinary key is unaffected, at declaration and at supervise (which goes on to look
    // for ark).
    fx.ok(&[
        "device", "run", "epr", "--name", "peer", "--env", "A=1", "--", "peer", "serve",
    ]);
    let unaffected = fx.epr(&["device", "supervise"]);
    assert!(
        stderr(&unaffected).contains("ARK_BIN"),
        "{}",
        stderr(&unaffected)
    );

    // A manifest that already carries the key: a base declaring it, adopted by apply.
    let mut base: Value =
        serde_json::from_str(&fx.ok(&["device", "show", "--render", "manifest"])).unwrap();
    base["processes"][0]["env"]["EPR_BIN"] = json!(secret);
    base.as_object_mut().unwrap().remove("supersedes");
    let base_path = fx.base.join("base-with-epr-bin.json");
    fs::write(&base_path, base.to_string()).unwrap();
    fx.ok(&["device", "run", "epr", "--name", "peer", "--stop"]);
    fx.ok(&["device", "apply", "--base", base_path.to_str().unwrap()]);
    let carried: Value =
        serde_json::from_str(&fx.ok(&["device", "show", "--render", "manifest"])).unwrap();
    assert_eq!(carried["processes"][0]["env"]["EPR_BIN"], secret);

    let refused = fx.epr(&["device", "supervise"]);
    assert!(!refused.status.success());
    let text = stderr(&refused);
    assert!(
        text.contains("REFUSED launcher-env-declared")
            && text.contains("EPR_BIN")
            && text.contains("nothing starts"),
        "{text}"
    );
    assert!(!text.contains(secret), "the value is never echoed: {text}");
    assert!(
        !text.contains("ARK_BIN"),
        "refused before ark is looked for: {text}"
    );
    assert_eq!(fx.status()["running"], false, "nothing started");
}

/// The likeliest live state: ark already runs the current head, and a hand-started daemon holds
/// the serve lock, so the declared peer can only wait behind it. A current head is no reason to
/// stand aside: supervise refuses, and `--handover` interrupts the daemon and restarts ark, after
/// which the declared peer takes the lock and serves.
#[test]
fn a_current_ark_does_not_hide_an_unowned_daemon_from_supervise() {
    let Some(fx) = fixture() else { return };
    let Some(python) = python3() else { return };
    let config = fx.base.join("config");
    declare_peer(&fx, &[&format!("XDG_CONFIG_HOME={}", config.display())]);
    // The declared child (bash, the fixture's `epr` bytes) runs a python waiter that takes the
    // serve lock only once `go` exists, retrying while another process holds it.
    let data_root = fx.data_root();
    fs::create_dir_all(&data_root).unwrap();
    fs::write(
        data_root.join("peer"),
        format!(
            "trap 'kill \"$py\" 2>/dev/null; exit 0' INT TERM\n\
             {} \"$PWD/peer.py\" &\npy=$!\nwait \"$py\"\n",
            python.display()
        ),
    )
    .unwrap();
    fs::write(
        data_root.join("peer.py"),
        "import fcntl, os, signal, sys, time\n\
         signal.signal(signal.SIGTERM, lambda *_: sys.exit(0))\n\
         while not os.path.exists('go'):\n    time.sleep(0.05)\n\
         path = os.path.join(os.environ['XDG_CONFIG_HOME'], 'epr', 'peer', 'serve.lock')\n\
         os.makedirs(os.path.dirname(path), exist_ok=True)\n\
         lock = open(path, 'a')\n\
         while True:\n    try:\n        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)\n        break\n    except BlockingIOError:\n        time.sleep(0.1)\n\
         print('epr peer: serving', flush=True)\n\
         while True:\n    time.sleep(0.2)\n",
    )
    .unwrap();
    let proc = [(REAL_PROC.0, OsStr::new(REAL_PROC.1))];
    let started = fx.epr_with(&["device", "supervise"], &proc);
    assert!(started.status.success(), "{}", stderr(&started));
    let ark1 = wait_for("ark at the head", || {
        let status = fx.status();
        status["processes"][0]["pid"].as_u64().map(|_| status)
    })["pid"]
        .as_u64()
        .unwrap();

    // The hand-started daemon takes the lock first; only then may the declared peer try.
    let Some(mut holder) = Holder::start(&fx, &fx.repo) else {
        return;
    };
    fs::write(data_root.join("go"), "").unwrap();
    thread::sleep(Duration::from_millis(500));
    assert_ne!(fx.status()["processes"][0]["ready"], true, "the peer waits");

    let refused = fx.epr_with(&["device", "supervise"], &proc);
    assert!(!refused.status.success(), "a current head hid the holder");
    let text = stderr(&refused);
    assert!(text.contains("REFUSED peer-serve-unowned"), "{text}");
    assert!(holder.running());
    assert_eq!(fx.status()["pid"].as_u64().unwrap(), ark1, "ark untouched");

    fx.lease(holder.pid());
    let output = fx.epr_with(&["device", "supervise", "--handover"], &proc);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{stdout}\n{}", stderr(&output));
    assert!(stdout.contains("handing over, then restarting"), "{stdout}");
    assert_eq!(holder.exit().code(), Some(0), "SIGINT only");
    let ready = wait_for("the declared peer to serve", || {
        let status = fx.status();
        (status["processes"][0]["ready"] == true).then_some(status)
    });
    assert_ne!(ready["pid"].as_u64().unwrap(), ark1, "ark was restarted");
}

// ---------------------------------------------------------------------------------------------
// Row 35 (A-min): a landing runs the hand command `epr device supervise` for the person, with
// the failure behaviour that command has.
//
// These stories land through `epr bin land` and `epr bin follow` themselves, so every landing
// passes the store's real health checks: the releases are copies of this build's own `epr`
// (each with a different tail, so each is new bytes), and the resident is that `epr` running
// `lsp serve --device`, whose ready line is `epr-lsp: listening`. The lsp mux claims its berth
// through `<lsp root>/genesis/agentic/bin/berth`; that stand-in refuses the claim of any release
// named in `<lsp root>/bad`, so a chosen release starts and never prints its ready line. The
// device's own berth is a second stand-in (`EPR_BERTH_BIN`) that grants the device-ark lease,
// or refuses it as held by another session or with no session resolvable, and logs every call.
//
// They need a built `ark` and never pass without one: `ARK_BIN`, else this device's pool slot;
// a missing or stale ark fails them with the build command.
// ---------------------------------------------------------------------------------------------

const LSP_READY: &str = "epr-lsp: listening";
/// The resident's declared readiness patience, (ready line, identity) in milliseconds: room
/// for a loaded host (CI #197 ran four stories out on a 12 s floor) in stories that expect it
/// to come up.
const RESIDENT_PATIENCE: (u64, u64) = (60_000, 10_000);

struct Lane {
    fx: Fixture,
    lsp: PathBuf,
    /// The first release and its commit.
    x: String,
    c1: String,
}

/// The ark these stories run: `ARK_BIN`, else this device's pool slot. Never `None`: a story
/// that cannot run fails naming the cure.
fn story_ark() -> PathBuf {
    let pool = elohim_device_runtime::layout::resolve()
        .ok()
        .and_then(|layout| {
            layout
                .cargo_pool()
                .map(|pool| pool.join("family/dev/elohim/dev/debug/ark"))
        });
    let ark = std::env::var_os("ARK_BIN")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or(pool)
        .unwrap_or_else(|| PathBuf::from("<cargo pool>/family/dev/elohim/dev/debug/ark"));
    assert!(ark.is_file(), "{}", ark_cure(&ark));
    ark
}

/// What a caller's environment could redirect a fixture's git with: the repository locations
/// the crate's own runner removes (`process::GIT_LOCATION_ENV`, crate-private), and
/// configuration injected through the environment.
const CALLER_GIT_ENV: [&str; 12] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_COMMON_DIR",
    "GIT_NAMESPACE",
    "GIT_PREFIX",
    "GIT_CONFIG",
    "GIT_CONFIG_PARAMETERS",
    "GIT_CONFIG_COUNT",
    "GIT_CEILING_DIRECTORIES",
];

fn git_in(dir: &Path, args: &[&str]) -> String {
    let mut command = Command::new("git");
    command
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Fixture")
        .env("GIT_AUTHOR_EMAIL", "fixture@example.test")
        .env("GIT_COMMITTER_NAME", "Fixture")
        .env("GIT_COMMITTER_EMAIL", "fixture@example.test");
    for key in CALLER_GIT_ENV {
        command.env_remove(key);
    }
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

/// Commit `text` to the epr source closure, so a follow sees an epr change.
fn commit_source(repo: &Path, text: &str) -> String {
    fs::write(repo.join("elohim/eprfs/source.txt"), text).unwrap();
    git_in(repo, &["add", "-A"]);
    git_in(repo, &["commit", "-q", "-m", text]);
    git_in(repo, &["rev-parse", "HEAD"])
}

/// Stage a release built from this test's own `epr`, with `tag` appended so its bytes are new.
///
/// The release is that `epr` without its symbols and debug information. Ark hashes a `bin:`
/// child's bytes three times per spawn (twice before exec, once for the identity rung) with the
/// gate's debug build of SHA-256: about 11 s each for the 158 MB debug `epr` on a loaded device,
/// about 4.8 s for the stripped 66 MB. The stories prove which release runs and when it reads
/// ready, never its symbols; with no `strip` on PATH the release is the unstripped copy.
///
/// A release's bytes are a function of `tag` alone, so every story's release `x` is the same
/// release (as it always was: each story has its own bin store), and only releases within one
/// story must differ. The process makes each tag's bytes once ([`shared_release`]) and a story
/// hard-links them into its own release directory, copying when the link fails.
fn release_dir(fx: &Fixture, tag: &str) -> PathBuf {
    let dir = fx.base.join(format!("release-{tag}"));
    fs::create_dir_all(&dir).unwrap();
    let (epr, launch) = shared_release(tag);
    for (shared, name) in [(epr, "epr"), (launch, "bin-launch")] {
        let own = dir.join(name);
        // Never copy onto an existing name: if it were a link to the shared bytes, the copy
        // would truncate and rewrite them for every story.
        let _ = fs::remove_file(&own);
        if fs::hard_link(&shared, &own).is_err() {
            fs::copy(&shared, &own).unwrap();
        }
    }
    dir
}

/// This process's read-only release bytes for `tag`: the stripped `epr` with `tag` appended,
/// and the `bin-launch` beside it (a copy of bash), each made once and never written again.
///
/// Every story's release directory hard-links these files, so they are immutable once made:
/// they are published mode 0555 by a rename after their last write, nothing in a story opens a
/// release directory except `epr bin ingest`, and ingest only reads its source (it copies the
/// bytes into the store's own staging and executes that copy, never the source). A story that
/// needs different bytes asks for a different tag; none writes into a release.
fn shared_release(tag: &str) -> (PathBuf, PathBuf) {
    use std::io::Write;
    static ROOT: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);
    // The lock is held while bytes are made, so two stories never make the same tag at once.
    let mut root = ROOT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let root = root.get_or_insert_with(shared_release_root).clone();
    let publish = |name: &str, make: &dyn Fn(&Path)| {
        let path = root.join(name);
        if !path.is_file() {
            let partial = root.join(format!(".{name}.partial"));
            let _ = fs::remove_file(&partial);
            make(&partial);
            fs::set_permissions(&partial, fs::Permissions::from_mode(0o555)).unwrap();
            fs::rename(&partial, &path).unwrap();
        }
        path
    };
    let launch = publish("bin-launch", &|partial| {
        fs::copy("/bin/bash", partial).unwrap();
    });
    let epr = publish(&format!("epr-{tag}"), &|partial| {
        let stripped = Command::new("strip")
            .arg("--strip-all")
            .arg("-o")
            .arg(partial)
            .arg(env!("CARGO_BIN_EXE_epr"))
            .stdout(Stdio::null())
            .status()
            .is_ok_and(|status| status.success());
        if !stripped {
            eprintln!("device_supervise: strip unavailable; the release is the unstripped epr");
            fs::copy(env!("CARGO_BIN_EXE_epr"), partial).unwrap();
        }
        fs::OpenOptions::new()
            .append(true)
            .open(partial)
            .unwrap()
            .write_all(format!("\n# release {tag}\n").as_bytes())
            .unwrap();
    });
    (epr, launch)
}

/// The directory holding this process's shared release bytes, beside the stories' own temp
/// directories so a hard link from one to the other stays on one filesystem.
///
/// A static is never dropped, so the directory is named by this process's pid and outlives it;
/// each new process first removes the directories of processes that no longer run.
fn shared_release_root() -> PathBuf {
    const PREFIX: &str = "epr-device-supervise-releases-";
    let temp = std::env::temp_dir();
    for entry in fs::read_dir(&temp).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(pid) = name.strip_prefix(PREFIX) else {
            continue;
        };
        if pid.parse::<u32>().is_ok() && !Path::new("/proc").join(pid).exists() {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
    let root = temp.join(format!("{PREFIX}{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    root
}

/// `epr bin ingest` a release for `commit` in `repo`, returning its CID.
fn ingest_in(fx: &Fixture, repo: &Path, tag: &str, commit: &str) -> String {
    let dir = release_dir(fx, tag);
    let out = fx.ok(&[
        "bin",
        "--tool",
        "epr",
        "ingest",
        dir.join("epr").to_str().unwrap(),
        "--source-commit",
        commit,
        "--tree-clean",
        "true",
        "--repo",
        repo.to_str().unwrap(),
    ]);
    let record: Value = serde_json::from_str(out.trim()).unwrap();
    record["cid"].as_str().unwrap().to_owned()
}

fn rows(fx: &Fixture) -> Vec<Value> {
    fs::read_to_string(fx.data_root().join("restarts.jsonl"))
        .unwrap_or_default()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn text(output: &Output) -> String {
    format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn row_named(fx: &Fixture, name: &str) -> Value {
    let rows: Vec<Value> =
        serde_json::from_slice(&fx.epr(&["device", "status", "--json"]).stdout).unwrap();
    rows.into_iter()
        .find(|row| row["name"] == name)
        .unwrap_or_else(|| panic!("a {name} line"))
}

/// The ark's pid and its first child's, once that child is ready under a live ark.
fn ready_child(fx: &Fixture, what: &str) -> (u64, u64) {
    let status = wait_for(what, || {
        let status = fx.status();
        (status["running"] == true && status["processes"][0]["ready"] == true).then_some(status)
    });
    (
        status["pid"].as_u64().unwrap(),
        status["processes"][0]["pid"].as_u64().unwrap(),
    )
}

/// The release a live child executes, by its directory in the bin store.
fn running_release(child: u64) -> String {
    let exe = fs::read_link(format!("/proc/{child}/exe")).unwrap();
    exe.parent()
        .unwrap()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned()
}

/// The device's berth stand-in: grants `claim` unless `<base>/berth-held-by` names a holder
/// (exit 3, as berth refuses a live holder) or `<base>/berth-no-session` exists (exit 4), and
/// logs every call to `<base>/berth.log`.
fn device_berth(base: &Path) -> PathBuf {
    let path = base.join("device-berth");
    let (log, held, nosession) = (
        base.join("berth.log"),
        base.join("berth-held-by"),
        base.join("berth-no-session"),
    );
    fs::write(
        &path,
        format!(
            "#!/bin/sh\n[ \"$1\" = --exec-probe ] && exit 0\nPATH=/usr/bin:/bin\nprintf '%s\\n' \"$*\" >> {log}\n\
             if [ \"$1\" = claim ]; then\n\
             if [ -f {held} ]; then h=$(cat {held}); \
             echo \"device-ark: REFUSED — held by $h since 01:02:03Z. Ask them, or wait\" >&2; exit 3; fi\n\
             if [ -f {nosession} ]; then echo \"berth: no session resolvable\" >&2; exit 4; fi\n\
             fi\nexit 0\n",
            log = log.display(),
            held = held.display(),
            nosession = nosession.display(),
        ),
    )
    .unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    // The probe arm exits before the log line (row 156).
    exec_settle::settle_exec(&path, &["--exec-probe"]);
    path
}

/// A device on release X at commit C1, following `bin:epr`, with ark running the resident
/// `peer` on X and ready. `policy` is `device_restart` in the checkout's pool-policy.json;
/// `patience` shortens the declared readiness rungs (ready line, identity) in milliseconds.
fn lane(policy: Option<Value>, patience: Option<(u64, u64)>) -> Lane {
    lane_with(policy, patience, &[])
}

/// [`lane`], with `extra` declared after `peer` as `(name, tool, ready line, script)`.
fn lane_with(
    policy: Option<Value>,
    patience: Option<(u64, u64)>,
    extra: &[(&str, &str, &str, &str)],
) -> Lane {
    let mut fx = fixture_bare(story_ark());
    fx.berth = Some(device_berth(&fx.base));
    let repo = fx.repo.clone();
    git_in(&repo, &["symbolic-ref", "HEAD", "refs/heads/dev"]);
    fs::create_dir_all(repo.join("elohim/eprfs")).unwrap();
    fs::write(repo.join("elohim/eprfs/Cargo.toml"), "[workspace]\n").unwrap();
    fs::create_dir_all(repo.join("genesis/agentic")).unwrap();
    let mut record = json!({ "_comment": "fixture" });
    if let Some(policy) = policy {
        record["device_restart"] = policy;
    }
    fs::write(
        repo.join("genesis/agentic/pool-policy.json"),
        record.to_string(),
    )
    .unwrap();
    // The device data root is device-private and never part of the checkout.
    fs::write(repo.join(".gitignore"), ".eprfs/\n").unwrap();
    let c1 = commit_source(&repo, "one");
    let x = ingest_in(&fx, &repo, "x", &c1);
    fx.ok(&[
        "bin",
        "--tool",
        "epr",
        "land",
        &x,
        "--commit",
        &c1,
        "--expect",
        "none",
        "--repo",
        repo.to_str().unwrap(),
    ]);

    let lsp = fx.base.join("lsp");
    fs::create_dir_all(lsp.join("genesis/agentic/bin")).unwrap();
    let berth = lsp.join("genesis/agentic/bin/berth");
    fs::write(
        &berth,
        format!(
            "#!/bin/sh\nPATH=/usr/bin:/bin\n[ \"$1\" = claim ] || exit 0\n\
             cid=$(basename \"$(dirname \"$(readlink /proc/$PPID/exe)\")\")\n\
             if grep -qx \"$cid\" {bad} 2>/dev/null; then echo \"fixture: $cid may not serve\" >&2; exit 1; fi\n\
             exit 0\n",
            bad = lsp.join("bad").display()
        ),
    )
    .unwrap();
    fs::set_permissions(&berth, fs::Permissions::from_mode(0o755)).unwrap();
    // Anything but `claim` exits 0 at once (row 156).
    exec_settle::settle_exec(&berth, &["--exec-probe"]);

    fx.ok(&["device", "follow", "bin:epr", "--mode", "apply"]);
    fx.ok(&[
        "device",
        "run",
        "epr",
        "--name",
        "peer",
        "--ready-line",
        LSP_READY,
        "--",
        "lsp",
        "serve",
        "--device",
        "--root",
        lsp.to_str().unwrap(),
    ]);
    for (name, tool, ready, script) in extra {
        fx.ok(&[
            "device",
            "run",
            tool,
            "--name",
            name,
            "--ready-line",
            ready,
            "--",
            "-c",
            script,
        ]);
    }
    // The resident always declares its readiness patience here, so no story rests on a floor
    // of the product's choosing; stories that expect a failure pass a shorter one.
    {
        let (line, identity) = patience.unwrap_or(RESIDENT_PATIENCE);
        let mut base: Value =
            serde_json::from_str(&fx.ok(&["device", "show", "--render", "manifest"])).unwrap();
        base["processes"][0]["readiness"][0]["stdout_line"]["patience_ms"] = json!(line);
        base["processes"][0]["readiness"][1]["executable_identity"]["patience_ms"] =
            json!(identity);
        base.as_object_mut().unwrap().remove("supersedes");
        let path = fx.base.join("base-patience.json");
        fs::write(&path, base.to_string()).unwrap();
        fx.ok(&["device", "run", "epr", "--name", "peer", "--stop"]);
        fx.ok(&["device", "apply", "--base", path.to_str().unwrap()]);
    }
    assert!(fx.ok(&["device", "supervise"]).contains("started pid"));
    let (_, child) = wait_for("the resident on X", || {
        let status = fx.status();
        let peer = status["processes"]
            .as_array()?
            .iter()
            .find(|p| p["name"] == "peer")?
            .clone();
        (status["running"] == true && peer["ready"] == true)
            .then(|| json!([status["pid"], peer["pid"]]))
    })
    .as_array()
    .map(|pair| (pair[0].as_u64().unwrap(), pair[1].as_u64().unwrap()))
    .unwrap();
    assert_eq!(running_release(child), x);
    Lane { fx, lsp, x, c1 }
}

impl Lane {
    /// A new commit and its ingested (not landed) release.
    fn next(&self, tag: &str) -> (String, String) {
        let commit = commit_source(&self.fx.repo, tag);
        let cid = ingest_in(&self.fx, &self.fx.repo, tag, &commit);
        (commit, cid)
    }

    fn follow_with(&self, extra: &[(&str, &OsStr)]) -> Output {
        self.fx.epr_with(
            &[
                "bin",
                "--tool",
                "epr",
                "follow",
                "--repo",
                self.fx.repo.to_str().unwrap(),
            ],
            extra,
        )
    }

    fn follow(&self) -> Output {
        self.follow_with(&[])
    }

    fn land_args(&self, cid: &str, commit: &str, expect: &str, repo: &Path) -> Vec<String> {
        [
            "bin", "--tool", "epr", "land", cid, "--commit", commit, "--expect", expect, "--repo",
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .chain([repo.display().to_string()])
        .collect()
    }

    fn land(&self, cid: &str, commit: &str, expect: &str) -> Output {
        let args = self.land_args(cid, commit, expect, &self.fx.repo);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        self.fx.epr(&args)
    }

    fn never_serves(&self, cid: &str) {
        let mut bad = fs::read_to_string(self.lsp.join("bad")).unwrap_or_default();
        bad.push_str(cid);
        bad.push('\n');
        fs::write(self.lsp.join("bad"), bad).unwrap();
    }

    fn berth_log(&self) -> String {
        fs::read_to_string(self.fx.base.join("berth.log")).unwrap_or_default()
    }
}

/// A follow onto a new release, by a session that holds (here: is granted) the device-ark lease,
/// restarts the landed tool's child onto it with no supervise call, waits for it to be ready on
/// ark's clock, and writes one ready row naming the follow and its session. Stdout stays the
/// follow's record; status reads the receipt; a second follow at the same head restarts nothing.
#[test]
fn a_follow_restarts_the_landed_tools_child_when_the_lease_is_held() {
    let lane = lane(None, None);
    let fx = &lane.fx;
    let (ark1, child1) = ready_child(fx, "the resident on X");
    let (_, y) = lane.next("y");

    let followed = lane.follow();
    let said = text(&followed);
    assert!(followed.status.success(), "{said}");
    assert!(
        said.contains(&format!(
            "device ark: peer runs {}, current is {y}; restarting the ark (after follow, session ",
            lane.x
        )),
        "{said}"
    );
    assert!(
        said.contains(&format!("device ark: peer ready on {y} in ")),
        "{said}"
    );
    let record: Value = serde_json::from_slice(&followed.stdout).unwrap();
    assert_eq!(
        record["cid"],
        y.as_str(),
        "stdout is still the follow's record"
    );
    assert_eq!(record["restart"]["outcome"], "ready", "{record}");
    assert_eq!(record["restart"]["to"], y.as_str(), "{record}");
    assert!(
        lane.berth_log()
            .contains("claim device-ark --class device-ark"),
        "{}",
        lane.berth_log()
    );

    let (ark2, child2) = ready_child(fx, "the resident on Y");
    assert_ne!(ark2, ark1, "ark was restarted");
    assert!(!alive(child1));
    assert_eq!(running_release(child2), y, "the new child executes Y");
    let rows = rows(fx);
    assert_eq!(rows.len(), 1, "{rows:?}");
    let row = &rows[0];
    assert_eq!(row["trigger"], "follow");
    assert_eq!(row["outcome"], "ready");
    assert_eq!(row["from"], lane.x.as_str());
    assert_eq!(row["to"], y.as_str());
    assert_eq!(row["session"], "supervise-fixture");
    assert!(row["seconds"].as_u64().is_some() && row["at"].is_string());

    let again = lane.follow();
    assert!(again.status.success(), "{}", text(&again));
    assert_eq!(self::rows(fx).len(), 1);
    assert_eq!(fx.status()["pid"].as_u64().unwrap(), ark2);

    // Status reads the receipt on the peer daemon line while a peer serves at current.
    let Some(mut holder) = Holder::start(fx, &fx.repo) else {
        return;
    };
    fx.lease(holder.pid());
    let line = row_named(fx, "peer daemon");
    assert_eq!(line["state"], "ok", "{line}");
    let detail = line["detail"].as_str().unwrap();
    assert!(
        detail.starts_with("serving at current (restarted by follow at ") && detail.contains(" s)"),
        "{detail}"
    );
    assert!(holder.running());
}

/// A forward land made from a linked worktree restarts the device's ark too: the device root
/// comes from the main checkout through git's common directory.
#[test]
fn a_forward_land_from_a_linked_worktree_restarts_too() {
    let lane = lane(None, None);
    let fx = &lane.fx;
    let (ark1, _) = ready_child(fx, "the resident on X");
    let (c2, y) = lane.next("y");
    let linked = fx.base.join("linked");
    git_in(
        &fx.repo,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            linked.to_str().unwrap(),
            &c2,
        ],
    );
    let args = lane.land_args(&y, &c2, &lane.x, &linked);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let landed = fx.epr(&args);
    let said = text(&landed);
    assert!(landed.status.success(), "{said}");
    assert!(
        said.contains("restarting the ark (after land, session "),
        "{said}"
    );
    let (ark2, child2) = ready_child(fx, "the resident on Y");
    assert_ne!(ark2, ark1);
    assert_eq!(running_release(child2), y);
    let rows = rows(fx);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0]["trigger"], "land");
    assert_eq!(rows[0]["outcome"], "ready");
    assert!(!linked
        .join(".eprfs/status/ark/device/restarts.jsonl")
        .exists());
}

/// A revert and a bootstrap move current but restart nothing. (The forward land before them
/// restarts, which is what makes this story fail before row 35.)
#[test]
fn a_revert_and_a_bootstrap_restart_nothing() {
    let lane = lane(None, None);
    let fx = &lane.fx;
    let (c2, y) = lane.next("y");
    assert!(lane.land(&y, &c2, &lane.x).status.success());
    let (ark_y, child_y) = ready_child(fx, "the resident on Y");
    assert_eq!(running_release(child_y), y);
    assert_eq!(rows(fx).len(), 1);

    let at_c1 = fx.base.join("at-c1");
    git_in(
        &fx.repo,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            at_c1.to_str().unwrap(),
            &lane.c1,
        ],
    );
    let reverted = fx.epr(&[
        "bin",
        "--tool",
        "epr",
        "land",
        &lane.x,
        "--commit",
        &lane.c1,
        "--expect",
        &y,
        "--revert",
        "--repo",
        at_c1.to_str().unwrap(),
    ]);
    let said = text(&reverted);
    assert!(reverted.status.success(), "{said}");
    assert!(!said.contains("restarting the ark"), "{said}");
    assert_eq!(fx.current().0, lane.x);
    assert_eq!(fx.status()["pid"].as_u64().unwrap(), ark_y);
    assert_eq!(rows(fx).len(), 1, "a revert writes no restart row");

    fs::remove_file(fx.store().root().join("current.json")).unwrap();
    let _ = fs::remove_file(fx.store().root().join("current"));
    let booted = fx.epr(&[
        "bin",
        "--tool",
        "epr",
        "bootstrap",
        "--repo",
        fx.repo.to_str().unwrap(),
    ]);
    let said = text(&booted);
    assert!(booted.status.success(), "{said}");
    assert!(!said.contains("restarting the ark"), "{said}");
    assert_eq!(fx.status()["pid"].as_u64().unwrap(), ark_y);
    assert_eq!(rows(fx).len(), 1, "a bootstrap writes no restart row");
}

/// `device_restart.on_landing = "off"`: the follow lands, says the switch is off, restarts
/// nothing, and the receipt says it skipped and why.
#[test]
fn on_landing_off_lands_and_restarts_nothing() {
    let lane = lane(Some(json!({ "on_landing": "off" })), None);
    let fx = &lane.fx;
    let (ark1, child1) = ready_child(fx, "the resident on X");
    let (_, y) = lane.next("y");
    let followed = lane.follow();
    let said = text(&followed);
    assert!(followed.status.success(), "{said}");
    assert_eq!(fx.current().0, y, "the follow landed");
    assert!(said.contains("device_restart.on_landing is off"), "{said}");
    assert!(!said.contains("restarting the ark"), "{said}");
    assert_eq!(fx.status()["pid"].as_u64().unwrap(), ark1);
    assert_eq!(running_release(child1), lane.x);
    let rows = rows(fx);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0]["outcome"], "skipped");
    assert!(rows[0]["reason"]
        .as_str()
        .unwrap()
        .contains("on_landing is off"));
}

/// Without the lease the follow lands and restarts nothing, saying why on stderr: no berth on
/// this device, no session berth can resolve (exit 4), or another live session holding
/// device-ark, which is sent a berth note naming the one command to run.
#[test]
fn without_the_lease_a_follow_lands_and_restarts_nothing() {
    let lane = lane(None, None);
    let fx = &lane.fx;
    let (ark1, child1) = ready_child(fx, "the resident on X");
    let unchanged = |said: &str| {
        assert_eq!(fx.status()["pid"].as_u64().unwrap(), ark1, "{said}");
        assert_eq!(running_release(child1), lane.x, "{said}");
        assert!(!said.contains("restarting the ark"), "{said}");
    };

    let (_, y) = lane.next("y");
    let followed = lane.follow_with(&[("EPR_BERTH_BIN", OsStr::new(""))]);
    let said = text(&followed);
    assert!(followed.status.success(), "{said}");
    assert_eq!(fx.current().0, y);
    assert!(said.contains("no berth on this device"), "{said}");
    assert!(said.contains("epr device supervise"), "{said}");
    unchanged(&said);

    fs::write(fx.base.join("berth-no-session"), "").unwrap();
    let (_, z) = lane.next("z");
    let followed = lane.follow();
    let said = text(&followed);
    assert!(followed.status.success(), "{said}");
    assert_eq!(fx.current().0, z);
    assert!(said.contains("no berth session"), "{said}");
    unchanged(&said);
    fs::remove_file(fx.base.join("berth-no-session")).unwrap();

    fs::write(fx.base.join("berth-held-by"), "other-session").unwrap();
    let (_, w) = lane.next("w");
    let followed = lane.follow();
    let said = text(&followed);
    assert!(followed.status.success(), "{said}");
    assert_eq!(fx.current().0, w);
    assert!(said.contains("held by other-session"), "{said}");
    unchanged(&said);
    let log = lane.berth_log();
    let note = log
        .lines()
        .find(|line| line.starts_with("say "))
        .unwrap_or_else(|| panic!("a note to the holder: {log}"));
    assert!(
        note.contains("--session supervise-fixture") && note.contains("--to other-session"),
        "{note}"
    );
    assert!(note.contains("epr device supervise"), "{note}");

    let rows = rows(fx);
    assert_eq!(rows.len(), 3, "{rows:?}");
    assert!(
        rows.iter().all(|row| row["outcome"] == "skipped"),
        "{rows:?}"
    );
}

/// F1: a carrier's follow restarts nothing under its own caller. With `--restart-after P` the
/// follow lands, answers at once with a deferred restart and leaves the ark and its child alone
/// while P runs; a worker in its own session waits for P to exit and then restarts as the follow
/// would have, under the same lease claim and with the same receipt. Without the lease it
/// restarts nothing and the receipt says so; a release that never comes up is a failed restart
/// in the receipt. Two workers behind one P both settle and leave the device on its head; a P
/// that never exits is not restarted under. The landing stands each time. P is a real process in
/// its own process group, and its whole group is killed, as a supervisor stops a watcher. The
/// follow runs from R, a real linked worktree, with S, the fixture's main worktree, as its health
/// root; this device declares itself a builder, and no caller's pin or repository root applies.
#[test]
fn carrier_restart_survives_parent_exit() {
    use std::os::unix::process::CommandExt;
    // Readiness patience of tens of seconds: a restart that should come up is never failed by a
    // loaded machine, and the release that never serves fails when its patience is spent.
    let lane = lane(None, Some((30_000, 10_000)));
    let fx = &lane.fx;
    // A builder by its own declaration (the record `epr device build-role` writes).
    let role = fx.base.join("config/elohim/device/build-role.json");
    fs::create_dir_all(role.parent().unwrap()).unwrap();
    fs::write(
        &role,
        json!({"version": 1, "role": "builder", "until": "2099-01-01T00:00:00Z"}).to_string(),
    )
    .unwrap();
    let s = fx.repo.to_str().unwrap();
    let r_path = fx.base.join("code-root");
    git_in(
        &fx.repo,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            r_path.to_str().unwrap(),
        ],
    );
    let r = r_path.to_str().unwrap();
    let (ark, child) = ready_child(fx, "the resident on X");
    let field = |pid: u64, index: usize| -> u64 {
        let stat = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
        let after = stat.rsplit_once(')').map_or("", |(_, rest)| rest);
        after
            .split_whitespace()
            .nth(index)
            .and_then(|v| v.parse().ok())
            .unwrap_or(0)
    };
    let parent = || {
        Command::new("sleep")
            .arg("600")
            .process_group(0)
            .spawn()
            .unwrap()
    };
    // One follow of the next release from R behind `pid`; its worker's pid.
    let follow_behind = |tag: &str, prepare: &dyn Fn(&str), pid: u32| -> (String, u64) {
        let (commit, cid) = lane.next(tag);
        git_in(&r_path, &["checkout", "-q", "--detach", &commit]);
        prepare(&cid);
        let followed = fx.epr(&[
            "bin",
            "--tool",
            "epr",
            "follow",
            "--repo",
            r,
            "--health-repo",
            s,
            "--restart-after",
            &pid.to_string(),
        ]);
        let said = text(&followed);
        assert!(followed.status.success(), "{said}");
        let record: Value = serde_json::from_slice(&followed.stdout).unwrap();
        assert_eq!(record["attempt"]["outcome"], "landed", "{record}");
        assert_eq!(record["attempt"]["head"], cid.as_str(), "{record}");
        assert_eq!(record["restart"]["outcome"], "deferred", "{record}");
        assert_eq!(fx.current().0, cid, "the landing stands");
        let worker: u64 = record["restart"]["reason"]
            .as_str()
            .and_then(|r| {
                r.rsplit_once("worker pid ")?
                    .1
                    .strip_suffix(')')?
                    .parse()
                    .ok()
            })
            .unwrap_or_else(|| panic!("the worker's pid: {record}"));
        // Field 3 after the command is the process group, 4 the session: the worker leads its own.
        assert_eq!(field(worker, 3), worker, "the worker leads its own session");
        assert_ne!(
            field(worker, 2),
            u64::from(pid),
            "and is outside the caller's group"
        );
        (cid, worker)
    };
    let kill_group = |mut parent: Child| {
        let pid = parent.id();
        let killed = Command::new("kill")
            .args(["-KILL", "--", &format!("-{pid}")])
            .status()
            .unwrap();
        assert!(killed.success());
        parent.wait().unwrap();
    };
    let deferred = |tag: &str, prepare: &dyn Fn(&str), ark: u64, child: u64| -> (String, Value) {
        let parent = parent();
        let (cid, worker) = follow_behind(tag, prepare, parent.id());
        thread::sleep(Duration::from_secs(1));
        assert_eq!(
            fx.status()["pid"].as_u64().unwrap(),
            ark,
            "nothing restarts under P"
        );
        assert!(alive(child));
        let before = rows(fx).len();
        kill_group(parent);
        let row = wait_for("the worker's receipt", || rows(fx).get(before).cloned());
        wait_for("the worker to end", || {
            (!alive(worker)).then_some(json!(true))
        });
        (cid, row)
    };

    // The lease is held: after P exits the worker restarts the ark onto Y.
    let (y, row) = deferred("y", &|_| {}, ark, child);
    assert_eq!(row["trigger"], "follow", "{row}");
    assert_eq!(row["outcome"], "ready", "{row}");
    assert_eq!(row["to"], y.as_str(), "{row}");
    let (ark2, child2) = ready_child(fx, "the resident on Y");
    assert_ne!(ark2, ark, "the worker restarted the ark");
    // AJ 3: what the worker said is in restart-after.log, beside ark.log, and nowhere else.
    let worker_said =
        fs::read_to_string(fx.data_root().join("restart-after.log")).unwrap_or_default();
    assert!(
        worker_said.contains("device ark:"),
        "the worker's lines land in restart-after.log: {worker_said:?}"
    );
    assert_eq!(running_release(child2), y);

    // No session resolves the lease: the worker restarts nothing and says so.
    fs::write(fx.base.join("berth-no-session"), "").unwrap();
    let (z, row) = deferred("z", &|_| {}, ark2, child2);
    assert_eq!(row["outcome"], "skipped", "{row}");
    assert_eq!(fx.status()["pid"].as_u64().unwrap(), ark2);
    assert_eq!(running_release(child2), y);
    fs::remove_file(fx.base.join("berth-no-session")).unwrap();

    // The ark stays where it is, and a child it starts again resolves the device head at that
    // start: killed, the resident comes back executing Z under the same ark. A carry watcher's
    // exit 4 after an adoption relies on exactly this.
    let killed = Command::new("kill")
        .args(["-KILL", &child2.to_string()])
        .status()
        .unwrap();
    assert!(killed.success());
    let child3 = wait_for("the resident started again", || {
        let status = fx.status();
        let peer = &status["processes"][0];
        (status["pid"].as_u64() == Some(ark2)
            && peer["ready"] == true
            && peer["pid"].as_u64().is_some_and(|pid| pid != child2))
        .then(|| peer["pid"].clone())
    })
    .as_u64()
    .unwrap();
    assert_eq!(
        running_release(child3),
        z,
        "the restarted child executes the head"
    );

    // Two workers behind one P (two follows by one watcher): nothing restarts while P runs;
    // after it exits both settle with a receipt each, and the device ends on the newer head.
    let p = parent();
    let before = rows(fx).len();
    let (_, first) = follow_behind("u", &|_| {}, p.id());
    let (v, second) = follow_behind("v", &|_| {}, p.id());
    assert_ne!(first, second, "one worker per follow");
    thread::sleep(Duration::from_secs(1));
    assert_eq!(
        fx.status()["pid"].as_u64().unwrap(),
        ark2,
        "nothing restarts under P"
    );
    assert_eq!(rows(fx).len(), before, "no receipt while P runs");
    kill_group(p);
    wait_for("both workers to end", || {
        (!alive(first) && !alive(second)).then_some(json!(true))
    });
    let settled: Vec<Value> = rows(fx).into_iter().skip(before).collect();
    assert_eq!(settled.len(), 2, "{settled:?}");
    assert!(
        settled.iter().all(|row| row["trigger"] == "follow"),
        "{settled:?}"
    );
    assert_eq!(fx.current().0, v, "the newer landing stands");
    let (ark3, child4) = ready_child(fx, "the resident on V");
    assert_eq!(running_release(child4), v, "the device runs its head");

    // A P that never exits: the worker waits out its bound, restarts nothing and says so.
    let p = parent();
    let ticks = field(u64::from(p.id()), 19);
    let before = rows(fx).len();
    let began = Instant::now();
    let waited = fx.epr(&[
        "bin",
        "restart-after",
        "--tool",
        "epr",
        "--repo",
        r,
        "--wait-pid",
        &p.id().to_string(),
        "--wait-start",
        &ticks.to_string(),
        "--cid",
        &v,
        "--wait-seconds",
        "1",
    ]);
    assert!(waited.status.success(), "{}", text(&waited));
    assert!(began.elapsed() >= Duration::from_secs(1));
    let report: Value = serde_json::from_slice(&waited.stdout).unwrap();
    assert_eq!(report["outcome"], "skipped", "{report}");
    assert!(
        report["reason"]
            .as_str()
            .is_some_and(|r| r.contains("still ran after 1 s")),
        "{report}"
    );
    let row = rows(fx).get(before).cloned().expect("a receipt");
    assert_eq!(row["outcome"], "skipped", "{row}");
    assert_eq!(
        fx.status()["pid"].as_u64().unwrap(),
        ark3,
        "nothing restarted"
    );
    assert!(alive(child4));
    kill_group(p);

    // A release that never comes up: the worker's restart fails and the receipt says so.
    let (w, row) = deferred("w", &|cid| lane.never_serves(cid), ark3, child4);
    assert_eq!(row["outcome"], "not-ready", "{row}");
    // The ark gives up on a child that never serves, or the worker's wait does first; a wait that
    // fires names its bound, its value and the time waited.
    let reason = row["reason"].as_str().unwrap_or_default();
    assert!(
        reason == "ark exited"
            || (reason.starts_with("not ready: peer (readiness budget 42000 ms from its spawn")
                && reason.contains("; waited ")),
        "{row}"
    );
    assert_eq!(row["to"], w.as_str(), "{row}");
    assert_eq!(fx.current().0, w, "nothing is reverted");
}

/// A release whose child never prints its ready line: the follow waits out that child's own
/// readiness on ark's clock. The landing happened, so the follow exits 0 and its record carries
/// the restart's outcome; the device's degradation is said once on stderr with the cure, and
/// written to the receipt and to status. Nothing is reverted or held (row 35, F1).
#[test]
fn a_release_that_never_comes_up_degrades_the_device_and_the_follow_still_lands() {
    let lane = lane(None, Some((4_000, 2_000)));
    let fx = &lane.fx;
    let (_, y) = lane.next("y");
    lane.never_serves(&y);
    let followed = lane.follow();
    let said = text(&followed);
    assert_eq!(
        followed.status.code(),
        Some(0),
        "a landing's exit is the landing's: {said}"
    );
    assert_eq!(
        said.matches("; the device is degraded; cure: epr device supervise --status")
            .count(),
        1,
        "one line with the cure: {said}"
    );
    assert!(
        said.contains(&format!("device ark: {y} not ready after ")),
        "{said}"
    );
    assert_eq!(fx.current().0, y, "nothing is reverted");
    let record: Value = serde_json::from_slice(&followed.stdout)
        .unwrap_or_else(|e| panic!("stdout is the follow's record ({e}): {said}"));
    assert_eq!(record["cid"], y.as_str(), "{said}");
    let restart = &record["restart"];
    assert_eq!(restart["outcome"], "not-ready", "{record}");
    assert_eq!(restart["from"], lane.x.as_str(), "{record}");
    assert_eq!(restart["to"], y.as_str(), "{record}");
    assert!(restart["seconds"].as_u64().unwrap() >= 4, "{record}");
    assert!(
        restart["reason"].as_str().is_some_and(|r| !r.is_empty()),
        "{record}"
    );
    assert_eq!(restart["cure"], "epr device supervise --status", "{record}");
    let rows = rows(fx);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0]["outcome"], "not-ready");
    let line = row_named(fx, "peer daemon");
    assert_eq!(line["state"], "degraded", "{line}");
    assert!(
        line["detail"]
            .as_str()
            .unwrap()
            .contains(&format!("{y} not ready after")),
        "{line}"
    );
}

/// A forward land whose restart does not come up still exits 0 with the restart in its record,
/// and status reads degraded with the restart's cure while a peer serves (row 35, F1).
#[test]
fn a_forward_land_with_a_degraded_restart_exits_zero() {
    let lane = lane(None, Some((4_000, 2_000)));
    let fx = &lane.fx;
    let (c2, y) = lane.next("y");
    lane.never_serves(&y);
    let landed = lane.land(&y, &c2, &lane.x);
    let said = text(&landed);
    assert_eq!(landed.status.code(), Some(0), "{said}");
    let record: Value = serde_json::from_slice(&landed.stdout)
        .unwrap_or_else(|e| panic!("stdout is the land's record ({e}): {said}"));
    assert_eq!(record["cid"], y.as_str(), "{said}");
    assert_eq!(record["restart"]["outcome"], "not-ready", "{record}");
    let Some(mut holder) = Holder::start(fx, &fx.repo) else {
        return;
    };
    fx.lease(holder.pid());
    let line = row_named(fx, "peer daemon");
    assert_eq!(line["state"], "degraded", "{line}");
    assert_eq!(line["cure"], "epr device supervise --status", "{line}");
    assert!(holder.running());
}

/// Landing one tool restarts the whole ark, as the hand command does (ark cannot restart one
/// child): an unrelated child on another channel restarts with it and its state is reported,
/// but only the landed tool's child is judged, so the unrelated child, never ready, neither
/// fails nor delays the follow (row 35, F5).
#[test]
fn only_the_landed_tools_children_are_judged() {
    let base = tempfile::tempdir().unwrap();
    let dir = base.path().join("brit");
    fs::create_dir_all(&dir).unwrap();
    let registry = manifest_store::registry(&manifest_store::workspace_base().unwrap()).unwrap();
    let lane = {
        // The unrelated child runs `bin:brit`, so the device needs a verified brit current
        // first; the lane's own store is created inside it.
        let lane = lane_with(None, None, &[]);
        for bin in [
            "brit",
            "brit-build-ref",
            "brit-rebase-retained",
            "brit-verify",
        ] {
            fs::copy("/bin/bash", dir.join(bin)).unwrap();
            fs::set_permissions(dir.join(bin), fs::Permissions::from_mode(0o755)).unwrap();
        }
        let store = Store::new(lane.fx.base.join("bins/brit"), "brit", &registry)
            .unwrap()
            .with_runner(std::sync::Arc::new(IdentityRunner));
        let release = store
            .ingest(
                &dir.join("brit"),
                &IngestOptions {
                    source_commit: Some("fixture".into()),
                    tree_clean: Some(false),
                    gate_run: Some("fixture".into()),
                    ..Default::default()
                },
            )
            .unwrap();
        symlink(&release.cid, store.root().join("current")).unwrap();
        fs::write(
            store.root().join("current.json"),
            json!({ "cid": release.cid }).to_string(),
        )
        .unwrap();
        lane.fx.ok(&[
            "device",
            "run",
            "brit",
            "--name",
            "side",
            "--ready-line",
            "never-printed",
            "--",
            "-c",
            // The trap lets ark's stop signal end it within a second. A bare loop ignores a
            // SIGINT sent to bash alone (bash waits out its foreground `sleep` and continues),
            // so every ark stop waited out the 20 s default grace for a child this story only
            // needs to run, never print its ready line, and restart with the ark.
            "trap 'exit 0' INT TERM; while :; do sleep 1; done",
        ]);
        // The head moved: one hand supervise reloads ark under it.
        assert!(lane.fx.ok(&["device", "supervise"]).contains("reloading"));
        lane
    };
    let fx = &lane.fx;
    let (ark1, _) = ready_child(fx, "the resident on X under the new head");
    let side_pid = |status: &Value| {
        status["processes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["name"] == "side")
            .and_then(|p| p["pid"].as_u64())
    };
    let side1 = wait_for("the unrelated child to run", || {
        side_pid(&fx.status()).map(Value::from)
    })
    .as_u64()
    .unwrap();
    let (_, y) = lane.next("y");
    let followed = lane.follow();
    let said = text(&followed);
    assert!(followed.status.success(), "{said}");
    assert!(
        said.contains("restarting the ark (after follow") && said.contains("every child restarts"),
        "{said}"
    );
    assert!(
        said.contains(&format!("device ark: peer ready on {y} in ")),
        "{said}"
    );
    assert!(
        said.contains("device ark: side (bin:brit) restarted with the ark: ")
            && said.contains("; not judged for this landing"),
        "the unrelated child's state is reported: {said}"
    );
    assert_ne!(fx.status()["pid"].as_u64().unwrap(), ark1);
    let side2 = wait_for("the unrelated child under the new ark", || {
        side_pid(&fx.status()).map(Value::from)
    })
    .as_u64()
    .unwrap();
    assert_ne!(side2, side1, "the unrelated child restarted with the ark");
    assert!(!alive(side1));
    let rows = rows(fx);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0]["outcome"], "ready");
}

/// A failure after the old ark was stopped (here the ark that would start in its place exits at
/// once) leaves the device down: it is said once with the cure and reported in the record, and
/// the follow, whose landing happened, exits 0 (row 35, F1).
#[test]
fn a_failure_after_the_old_ark_stopped_is_reported_and_the_follow_still_lands() {
    let lane = lane(None, None);
    let fx = &lane.fx;
    let slot = slot_ark(fx);
    let (_, y) = lane.next("y");
    break_ark(&slot);
    let followed = lane.follow();
    let said = text(&followed);
    assert_eq!(followed.status.code(), Some(0), "{said}");
    assert_eq!(fx.current().0, y);
    assert_eq!(
        said.matches("; the device is degraded; cure: epr device supervise")
            .count(),
        1,
        "{said}"
    );
    assert!(!said.contains("stands"), "{said}");
    assert!(!said.contains("none started"), "{said}");
    assert_eq!(fx.status()["running"], false, "{said}");
    let record: Value = serde_json::from_slice(&followed.stdout)
        .unwrap_or_else(|e| panic!("stdout is the follow's record ({e}): {said}"));
    assert_eq!(record["cid"], y.as_str(), "{said}");
    assert_eq!(record["restart"]["outcome"], "failed", "{record}");
    assert_eq!(
        record["restart"]["cure"], "epr device supervise",
        "{record}"
    );
    assert_eq!(rows(fx).last().unwrap()["outcome"], "failed");
}

/// An `epr` with the fixture's environment, spawned with piped output.
fn spawn_epr(fx: &Fixture, args: &[String], extra: &[(&str, &OsStr)]) -> Child {
    let mut command = Command::new(env!("CARGO_BIN_EXE_epr"));
    command
        .args(args)
        .current_dir(&fx.repo)
        .env("HOME", &fx.base)
        .env("CARGO_HOME", fx.base.join("cargo-home"))
        .env("XDG_CONFIG_HOME", fx.base.join("config"))
        .env("XDG_CACHE_HOME", fx.base.join("cache-home"))
        .env("ELOHIM_DEVICE_KEY_FILE", fx.base.join("device/seed"))
        .env("BIN_STORE", fx.base.join("bins"))
        .env("ARK_BIN", &fx.ark)
        .env("EPR_BERTH_BIN", fx.berth.as_ref().unwrap())
        .env("EPR_PROC_ROOT", fx.base.join("proc"))
        .env("ELOHIM_SESSION_ID", "supervise-fixture")
        .env_remove("ELOHIM_SESSION_OWNER_PID")
        .env("DEVWORKSPACE_ID", "supervise-fixture")
        .env("CLAUDE_CONFIG_DIR", fx.base.join("berth-config"))
        .env("PATH", "/usr/bin:/bin")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env_remove("EPR_SESSION_LAZY")
        .env_remove("EPR_BIN_TOOLS")
        .env_remove("EPR_STORE")
        .env_remove("BRIT_STORE")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (key, value) in extra {
        command.env(key, value);
    }
    command.spawn().unwrap()
}

/// Take `<data root>/restart.lock` from this process, as another restart would hold it.
fn hold_restart_lock(fx: &Fixture) -> fs::File {
    use std::os::fd::AsRawFd;
    let lock = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(fx.data_root().join("restart.lock"))
        .unwrap();
    // SAFETY: the fd is open for this call and flock retains no pointer.
    assert_eq!(unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX) }, 0);
    lock
}

/// Two landings racing to restart the same ark restart it once: the restart is serialised per
/// device, and the second decides from the child under that serialisation, waits for it to be
/// ready, and says what it actually runs, naming what it landed itself when that differs (row
/// 35, F2 and F3).
#[test]
fn two_landings_restart_once() {
    let lane = lane(None, None);
    let fx = &lane.fx;
    let lock = hold_restart_lock(fx);
    let (c2, y) = lane.next("y");
    let first = spawn_epr(fx, &lane.land_args(&y, &c2, &lane.x, &fx.repo), &[]);
    wait_for("the first landing", || {
        (fx.current().0 == y).then_some(Value::Null)
    });
    let (c3, z) = lane.next("z");
    let second = spawn_epr(fx, &lane.land_args(&z, &c3, &y, &fx.repo), &[]);
    wait_for("the second landing", || {
        (fx.current().0 == z).then_some(Value::Null)
    });
    thread::sleep(Duration::from_millis(1_000));
    drop(lock);
    let first = first.wait_with_output().unwrap();
    let second = second.wait_with_output().unwrap();
    let said = format!("{}\n{}", text(&first), text(&second));
    assert!(first.status.success() && second.status.success(), "{said}");
    assert_eq!(
        said.matches("restarting the ark (after land").count(),
        1,
        "{said}"
    );
    assert!(said.contains("was already restarted"), "{said}");
    assert_eq!(
        said.matches(&format!("device ark: peer ready on {z} in "))
            .count(),
        2,
        "both report what the child runs: {said}"
    );
    assert!(said.contains(&format!("(this act landed {y})")), "{said}");
    let (_, child) = ready_child(fx, "the resident on Z");
    assert_eq!(running_release(child), z);
    for output in [&first, &second] {
        let record: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(record["restart"]["outcome"], "ready", "{record}");
        assert_eq!(record["restart"]["to"], z.as_str(), "{record}");
    }
    let rows = rows(fx);
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert!(rows.iter().all(|row| row["outcome"] == "ready"), "{rows:?}");
}

/// The second of two racing landings never says "already current" for a child that is not
/// ready: when the winner's restart does not come up, the second waits for that child too and
/// reports it not ready (row 35, F2).
#[test]
fn a_racing_landing_waits_for_the_winners_child() {
    let lane = lane(None, Some((4_000, 2_000)));
    let fx = &lane.fx;
    let lock = hold_restart_lock(fx);
    let (c2, y) = lane.next("y");
    let first = spawn_epr(fx, &lane.land_args(&y, &c2, &lane.x, &fx.repo), &[]);
    wait_for("the first landing", || {
        (fx.current().0 == y).then_some(Value::Null)
    });
    let (c3, z) = lane.next("z");
    lane.never_serves(&z);
    let second = spawn_epr(fx, &lane.land_args(&z, &c3, &y, &fx.repo), &[]);
    wait_for("the second landing", || {
        (fx.current().0 == z).then_some(Value::Null)
    });
    thread::sleep(Duration::from_millis(1_000));
    drop(lock);
    let first = first.wait_with_output().unwrap();
    let second = second.wait_with_output().unwrap();
    let said = format!("{}\n{}", text(&first), text(&second));
    assert!(!said.contains("already runs current"), "{said}");
    assert_eq!(said.matches("not ready after").count(), 2, "{said}");
    let rows = rows(fx);
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert!(
        rows.iter().all(|row| row["outcome"] == "not-ready"),
        "{rows:?}"
    );
}

/// What authorised the stop is judged again at the stop boundary: a landing that waited for
/// its turn does not restart when, meanwhile, another session took device-ark or the switch was
/// turned off (row 35, F4).
#[test]
fn the_lease_and_the_switch_are_judged_again_under_the_lock() {
    let lane = lane(None, None);
    let fx = &lane.fx;
    let (ark1, child1) = ready_child(fx, "the resident on X");
    let claims = || lane.berth_log().matches("claim device-ark").count();

    let lock = hold_restart_lock(fx);
    let before = claims();
    let (_, y) = lane.next("y");
    let follow = spawn_epr(
        fx,
        &["bin", "--tool", "epr", "follow", "--repo"]
            .iter()
            .map(|s| (*s).to_owned())
            .chain([fx.repo.display().to_string()])
            .collect::<Vec<_>>(),
        &[],
    );
    wait_for("the follow to claim and wait its turn", || {
        (fx.current().0 == y && claims() > before).then_some(Value::Null)
    });
    fs::write(fx.base.join("berth-held-by"), "other-session").unwrap();
    thread::sleep(Duration::from_millis(500));
    drop(lock);
    let followed = follow.wait_with_output().unwrap();
    let said = text(&followed);
    assert!(followed.status.success(), "{said}");
    assert!(said.contains("held by other-session"), "{said}");
    assert!(!said.contains("restarting the ark"), "{said}");
    assert_eq!(fx.status()["pid"].as_u64().unwrap(), ark1);
    assert_eq!(running_release(child1), lane.x);
    fs::remove_file(fx.base.join("berth-held-by")).unwrap();

    let lock = hold_restart_lock(fx);
    let before = claims();
    let (_, z) = lane.next("z");
    let follow = spawn_epr(
        fx,
        &["bin", "--tool", "epr", "follow", "--repo"]
            .iter()
            .map(|s| (*s).to_owned())
            .chain([fx.repo.display().to_string()])
            .collect::<Vec<_>>(),
        &[],
    );
    wait_for("the follow to claim and wait its turn", || {
        (fx.current().0 == z && claims() > before).then_some(Value::Null)
    });
    fs::write(
        fx.repo.join("genesis/agentic/pool-policy.json"),
        json!({ "device_restart": { "on_landing": "off" } }).to_string(),
    )
    .unwrap();
    git_in(&fx.repo, &["commit", "-q", "-am", "turn restarts off"]);
    drop(lock);
    let followed = follow.wait_with_output().unwrap();
    let said = text(&followed);
    assert!(followed.status.success(), "{said}");
    assert!(said.contains("device_restart.on_landing is off"), "{said}");
    assert!(!said.contains("restarting the ark"), "{said}");
    assert_eq!(fx.status()["pid"].as_u64().unwrap(), ark1);
    let rows = rows(fx);
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert!(
        rows.iter().all(|row| row["outcome"] == "skipped"),
        "{rows:?}"
    );
}

/// Arrival's own restart honours `device_restart.on_landing = "off"` and writes its row; and a
/// failure after it stopped the ark says the device is degraded with the cure rather than only
/// "continuing" (row 35, F6).
#[test]
fn arrival_honours_the_switch_and_says_a_failed_restart() {
    let lane = lane(Some(json!({ "on_landing": "off" })), None);
    let fx = &lane.fx;
    let slot = slot_ark(fx);
    let (ark1, child1) = ready_child(fx, "the resident on X");
    let (_, y) = lane.next("y");
    assert!(lane.follow().status.success());
    assert_eq!(fx.current().0, y);
    let arrive = |extra: &[(&str, &OsStr)]| {
        let args: Vec<String> = ["device", "arrive", "--worker", "--root"]
            .iter()
            .map(|s| (*s).to_owned())
            .chain([fx.repo.display().to_string()])
            .collect();
        spawn_epr(fx, &args, extra).wait_with_output().unwrap()
    };
    let arrived = arrive(&[]);
    let said = text(&arrived);
    assert!(said.contains("device_restart.on_landing is off"), "{said}");
    assert_eq!(fx.status()["pid"].as_u64().unwrap(), ark1, "{said}");
    assert_eq!(running_release(child1), lane.x, "{said}");
    let rows = rows(fx);
    assert_eq!(rows.last().unwrap()["trigger"], "arrival", "{rows:?}");
    assert_eq!(rows.last().unwrap()["outcome"], "skipped", "{rows:?}");

    // Restarts on, and the ark that would start exits at once.
    fs::write(
        fx.repo.join("genesis/agentic/pool-policy.json"),
        json!({ "device_restart": { "on_landing": "restart" } }).to_string(),
    )
    .unwrap();
    git_in(&fx.repo, &["commit", "-q", "-am", "turn restarts on"]);
    break_ark(&slot);
    let arrived = arrive(&[]);
    let said = text(&arrived);
    assert!(
        said.contains("; the device is degraded; cure: epr device supervise"),
        "{said}"
    );
    assert_eq!(fx.status()["running"], false, "{said}");
    assert_eq!(self::rows(fx).last().unwrap()["outcome"], "failed");
}

/// Each child's readiness budget is its own: a landed child past its budget fails the wait
/// even while a sibling on the same channel still has a long one (row 35, F7).
#[test]
fn an_overdue_child_fails_the_wait_whatever_time_a_sibling_has() {
    let lane = lane(None, Some((4_000, 2_000)));
    let fx = &lane.fx;
    // A sibling on the same channel that runs and never prints its ready line, with the
    // default (two-minute) patience.
    let quiet = fx.base.join("quiet");
    fs::create_dir_all(quiet.join("genesis/agentic/bin")).unwrap();
    let berth = quiet.join("genesis/agentic/bin/berth");
    fs::write(&berth, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&berth, fs::Permissions::from_mode(0o755)).unwrap();
    exec_settle::settle_exec(&berth, &[]);
    fx.ok(&[
        "device",
        "run",
        "epr",
        "--name",
        "quiet",
        "--ready-line",
        "never-printed",
        "--",
        "lsp",
        "serve",
        "--device",
        "--root",
        quiet.to_str().unwrap(),
    ]);
    assert!(fx.ok(&["device", "supervise"]).contains("reloading"));
    ready_child(fx, "the resident on X under the new head");
    let (_, y) = lane.next("y");
    lane.never_serves(&y);
    let begun = Instant::now();
    let followed = lane.follow();
    let said = text(&followed);
    assert!(
        begun.elapsed() < Duration::from_secs(60),
        "the overdue peer failed the wait at once: {said}"
    );
    assert!(said.contains(&format!("{y} not ready after ")), "{said}");
    let record: Value = serde_json::from_slice(&followed.stdout).unwrap();
    assert!(
        record["restart"]["reason"]
            .as_str()
            .unwrap()
            .contains("peer")
            || record["restart"]["reason"] == "ark exited",
        "{record}"
    );
}

/// An ark run under a custom `--data-root` is never restarted by a landing; the follow says so.
#[test]
fn a_custom_data_root_gets_no_automatic_restart() {
    let lane = lane(None, None);
    let fx = &lane.fx;
    assert!(fx
        .ok(&["device", "supervise", "--stop"])
        .contains("stopped"));
    let custom = fx.base.join("custom-root");
    let custom_arg = custom.to_str().unwrap();
    assert!(fx
        .ok(&["device", "supervise", "--data-root", custom_arg])
        .contains("started pid"));
    let custom_status = || -> Value {
        serde_json::from_str(&fx.ok(&[
            "device",
            "supervise",
            "--status",
            "--json",
            "--data-root",
            custom_arg,
        ]))
        .unwrap()
    };
    let ark1 = wait_for("the resident under the custom root", || {
        let status = custom_status();
        (status["processes"][0]["ready"] == true).then_some(status)
    })["pid"]
        .as_u64()
        .unwrap();
    let (_, y) = lane.next("y");
    let followed = lane.follow();
    let said = text(&followed);
    assert!(followed.status.success(), "{said}");
    assert_eq!(fx.current().0, y);
    assert!(said.contains("custom data root"), "{said}");
    assert!(!said.contains("restarting the ark"), "{said}");
    assert_eq!(custom_status()["pid"].as_u64().unwrap(), ark1);
    let _ = fx.epr(&["device", "supervise", "--stop", "--data-root", custom_arg]);
}

fn locks_free(paths: &[PathBuf]) -> Result<(), String> {
    use std::os::fd::AsRawFd;
    for path in paths {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .unwrap();
        // SAFETY: the fd is open for the duration of this call and flock retains no pointer.
        let got = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
        if got != 0 {
            return Err(format!("{} is held", path.display()));
        }
        // SAFETY: as above; releases the lock just taken.
        unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_UN) };
    }
    Ok(())
}

/// While a follow waits for readiness it holds no lock a follow, a land, `epr session open` or
/// another restart could want: the bin store's lock, its follow lock, the sessions guard and the
/// device's restart lock are each granted at once to this process during the wait.
#[test]
fn the_readiness_wait_holds_no_lock() {
    let lane = lane(None, Some((8_000, 2_000)));
    let fx = &lane.fx;
    let (_, y) = lane.next("y");
    lane.never_serves(&y);
    let mut command = Command::new(env!("CARGO_BIN_EXE_epr"));
    command
        .args(["bin", "--tool", "epr", "follow", "--repo"])
        .arg(&fx.repo)
        .current_dir(&fx.repo)
        .env("HOME", &fx.base)
        .env("XDG_CONFIG_HOME", fx.base.join("config"))
        .env("XDG_CACHE_HOME", fx.base.join("cache-home"))
        .env("ELOHIM_DEVICE_KEY_FILE", fx.base.join("device/seed"))
        .env("BIN_STORE", fx.base.join("bins"))
        .env("ARK_BIN", &fx.ark)
        .env("EPR_BERTH_BIN", fx.berth.as_ref().unwrap())
        .env("EPR_PROC_ROOT", fx.base.join("proc"))
        .env("ELOHIM_SESSION_ID", "supervise-fixture")
        .env_remove("ELOHIM_SESSION_OWNER_PID")
        .env("DEVWORKSPACE_ID", "supervise-fixture")
        .env("CLAUDE_CONFIG_DIR", fx.base.join("berth-config"))
        .env("PATH", "/usr/bin:/bin")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env_remove("EPR_SESSION_LAZY")
        .env_remove("EPR_BIN_TOOLS")
        .env_remove("EPR_STORE")
        .env_remove("BRIT_STORE")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut child = command.spawn().unwrap();
    let stderr = BufReader::new(child.stderr.take().unwrap());
    let mut seen = String::new();
    let mut checked = false;
    for line in stderr.lines() {
        let line = line.unwrap();
        seen.push_str(&line);
        seen.push('\n');
        // The new ark is up: the wait begins after this line.
        if !checked && line.contains("device ark: started pid") {
            thread::sleep(Duration::from_millis(1_000));
            assert!(child.try_wait().unwrap().is_none(), "still waiting: {seen}");
            let started = Instant::now();
            let free = locks_free(&[
                fx.base.join("bins/epr/.lock"),
                fx.base.join("bins/epr/.follow.lock"),
                fx.base.join("device/sessions/.lock"),
                fx.data_root().join("restart.lock"),
            ]);
            assert!(free.is_ok(), "{free:?}\n{seen}");
            assert!(started.elapsed() < Duration::from_millis(500));
            assert!(
                child.try_wait().unwrap().is_none(),
                "the locks were granted during the wait, not after it: {seen}"
            );
            checked = true;
        }
    }
    let status = child.wait().unwrap();
    assert!(checked, "the restart never began: {seen}");
    assert!(
        status.success(),
        "a landing exits as the landing did: {seen}"
    );
}

/// A replacement ark that is slow to spawn its first child (here an `ark` that sleeps 15 s
/// before it runs, as a loaded host can be) still reads ready: until the landed
/// tool's first child is seen, the wait is for the first spawn, up to 60 s, not a 12 s floor
/// (CI #197 read four healthy restarts as not ready on that floor).
#[test]
fn a_first_spawn_slower_than_twelve_seconds_still_reads_ready() {
    let lane = lane(None, None);
    let fx = &lane.fx;
    // Supervise records a pid only once it runs the ark binary it was given (a script's exe is
    // its interpreter), so the slow ark is a copied binary: a copy of /bin/sh given `run
    // --manifest …` runs `<data root>/run` in the data root, which sleeps, then execs the real
    // ark with ark's own arguments.
    let slow = fx.base.join("slow-ark");
    fs::copy("/bin/sh", &slow).unwrap();
    fs::create_dir_all(fx.data_root()).unwrap();
    let script = fx.data_root().join("run");
    fs::write(
        &script,
        format!("sleep 15\nexec {} run \"$@\"\n", fx.ark.display()),
    )
    .unwrap();
    exec_settle::settle_exec(&slow, &["-c", "exit 0"]);
    let slot = slot_ark(fx);
    fs::rename(&slow, &slot).unwrap();
    let (_, y) = lane.next("y");
    let followed = lane.follow();
    let said = text(&followed);
    assert!(followed.status.success(), "{said}");
    let record: Value = serde_json::from_slice(&followed.stdout)
        .unwrap_or_else(|e| panic!("stdout is the follow's record ({e}): {said}"));
    assert_eq!(record["restart"]["outcome"], "ready", "{said}");
    assert!(
        record["restart"]["seconds"].as_u64().unwrap() >= 12,
        "the first spawn really came late: {record}"
    );
    assert!(
        said.contains(&format!("device ark: peer ready on {y} in ")),
        "{said}"
    );
}

/// The receipt holds every restart, whoever caused it: a hand `epr device supervise` that
/// restarts a child onto a newer current writes a row with trigger `hand` (what the child runs
/// read from the child), and a hand supervise with nothing stale writes none.
#[test]
fn a_hand_supervise_onto_a_newer_current_writes_a_hand_row() {
    let lane = lane(None, None);
    let fx = &lane.fx;
    let (_, y) = lane.next("y");
    // No berth for the follow: it lands Y and restarts nothing, leaving the child behind.
    let followed = lane.follow_with(&[("EPR_BERTH_BIN", OsStr::new(""))]);
    assert!(followed.status.success(), "{}", text(&followed));
    let before = rows(fx).len();
    let said = fx.ok(&["device", "supervise"]);
    assert!(
        said.contains(&format!("current is {y}; restarting")),
        "{said}"
    );
    let rows = rows(fx);
    assert_eq!(rows.len(), before + 1, "{rows:?}");
    let row = rows.last().unwrap();
    assert_eq!(row["trigger"], "hand", "{row}");
    assert_eq!(row["outcome"], "ready", "{row}");
    assert_eq!(row["from"], lane.x.as_str(), "{row}");
    assert_eq!(row["to"], y.as_str(), "{row}");
    assert_eq!(row["session"], "supervise-fixture", "{row}");
    assert!(
        row["seconds"].as_u64().is_some() && row["at"].is_string(),
        "{row}"
    );

    let again = fx.ok(&["device", "supervise"]);
    assert!(again.contains("at current manifest"), "{again}");
    assert_eq!(self::rows(fx).len(), before + 1, "nothing stale, no row");
}

// ---------------------------------------------------------------------------------------------
// C3 defect: `epr flow carry watch` declared as the runbook declares it. A ready line gives the
// child two readiness rungs, the line and then the executable identity, which compares the bytes
// of `/proc/<pid>/exe` with the artifact ark launched. The verb used to exec Python, so the
// identity rung could never hold and ark killed every supervised watcher five seconds after its
// ready line. This story runs the real `epr` under the real ark with the runbook's declaration.
// ---------------------------------------------------------------------------------------------

/// The watcher pass stand-in: prints the runbook's ready line, records its pid, sleeps.
#[cfg(feature = "peer")]
const CARRY_WATCH_STUB: &str = "import os, sys, time\n\
     open('watcher.pid', 'w').write(str(os.getpid()))\n\
     print(f'ready under grant {sys.argv[3]}', flush=True)\n\
     while True:\n    time.sleep(0.2)\n";

/// Ingest this build's own `epr` (not bash) as the store's verified current, as `land` does.
#[cfg(feature = "peer")]
fn land_this_epr(fx: &Fixture) -> String {
    let source = fx.base.join("source-epr");
    fs::create_dir_all(&source).unwrap();
    fs::copy(env!("CARGO_BIN_EXE_epr"), source.join("epr")).unwrap();
    fs::copy("/bin/bash", source.join("bin-launch")).unwrap();
    for bin in ["epr", "bin-launch"] {
        fs::set_permissions(source.join(bin), fs::Permissions::from_mode(0o755)).unwrap();
    }
    let store = fx.store();
    let release = store
        .ingest(
            &source.join("epr"),
            &IngestOptions {
                source_commit: Some("c".repeat(40)),
                tree_clean: Some(true),
                gate_run: Some("fixture".into()),
                ..Default::default()
            },
        )
        .unwrap();
    let link = store.root().join("current");
    let _ = fs::remove_file(&link);
    symlink(&release.cid, &link).unwrap();
    fs::write(
        store.root().join("current.json"),
        json!({ "cid": release.cid }).to_string(),
    )
    .unwrap();
    release.cid
}

#[cfg(feature = "peer")]
#[test]
fn a_supervised_carry_watch_stays_ready_past_its_identity_rung_and_stops_with_its_watcher() {
    let fx = fixture_bare(story_ark());
    let Some(python) = python3() else { return };
    land_this_epr(&fx);

    // The served store the verb reads, and a code root holding the watcher pass stand-in.
    let store = fx.base.join("served");
    fs::create_dir_all(&store).unwrap();
    eprfs_peer::HeadTable {
        store: Some(eprfs_peer::StorePlace {
            root: store.clone(),
            log: store.join(".eprfs/status/flows.jsonl"),
        }),
        ..eprfs_peer::HeadTable::default()
    }
    .save(&fx.base.join("config/epr/peer"))
    .unwrap();
    let code = fx.base.join("code");
    fs::create_dir_all(code.join("genesis/agentic/bin")).unwrap();
    fs::write(
        code.join("genesis/agentic/bin/held-tool-watch"),
        CARRY_WATCH_STUB,
    )
    .unwrap();
    let grant = elohim_device_runtime::bin_store::file_cid(
        &code.join("genesis/agentic/bin/held-tool-watch"),
    )
    .unwrap()
    .to_string();
    let path = format!("{}:/usr/bin:/bin", python.parent().unwrap().display());

    // Runbook step 4, verbatim but for the values.
    fx.ok(&[
        "device",
        "run",
        "epr",
        "--name",
        "carry-watch",
        "--restart",
        "transient",
        "--ready-line",
        "ready under grant",
        "--env",
        &format!("PATH={path}"),
        "--",
        "flow",
        "carry",
        "watch",
        "--grant",
        &grant,
        "--code-root",
        &code.to_string_lossy(),
    ]);
    let started = fx.epr(&["device", "supervise"]);
    assert!(started.status.success(), "{}", stderr(&started));

    // Both rungs hold: the ready line, then the identity of the bytes ark launched.
    let ready = wait_for("the watcher to pass both readiness rungs", || {
        let status = fx.status();
        (status["processes"][0]["ready"] == true).then_some(status)
    });
    let verb = ready["processes"][0]["pid"].as_u64().unwrap();
    let running =
        elohim_device_runtime::bin_store::file_cid(Path::new(&format!("/proc/{verb}/exe")))
            .unwrap();
    let current = elohim_device_runtime::bin_store::file_cid(&fx.current().1).unwrap();
    assert_eq!(running, current, "the supervised process is still epr");
    let watcher: u64 = fs::read_to_string(code.join("watcher.pid"))
        .unwrap()
        .parse()
        .unwrap();
    assert_ne!(watcher, verb, "the watcher runs as the verb's child");

    // `ready` is reported only once both rungs held, and the identity rung is the one the exec'd
    // watcher failed (ark killed it 5 s after its ready line): reaching it is the condition, so no
    // fixed wait follows. The same child still holds it.
    let later = fx.status();
    assert_eq!(
        later["processes"][0]["pid"].as_u64(),
        Some(verb),
        "{later:#}"
    );
    assert_eq!(later["processes"][0]["ready"], true, "{later:#}");
    assert!(alive(verb) && alive(watcher));

    // ark's stop reaches the watcher through the verb, and nothing is left running.
    assert!(fx
        .ok(&["device", "supervise", "--stop"])
        .contains("stopped"));
    wait_for("the verb and its watcher to be gone", || {
        (!alive(verb) && !alive(watcher)).then_some(Value::Null)
    });
}

/// The operator's switches over ark (`ARK_ENFORCEMENT`, `EPR_ARK_SCOPE`) are arguments of one
/// `epr device supervise`, never a process declaration: declaring either refuses and writes
/// nothing, and a manifest that already carries one refuses at supervise, naming the key, before
/// ark is looked for.
#[test]
fn a_supervise_switch_is_refused_as_a_declared_env_offline() {
    let fx = fixture_with(PathBuf::from("/nonexistent/ark"));
    for key in ["ARK_ENFORCEMENT", "EPR_ARK_SCOPE"] {
        let entry = format!("{key}=off");
        let refused = fx.epr(&[
            "device", "run", "epr", "--name", "peer", "--env", &entry, "--", "peer", "serve",
        ]);
        assert!(!refused.status.success(), "{key}");
        let text = stderr(&refused);
        assert!(
            text.contains("REFUSED supervise-switch-declared")
                && text.contains(key)
                && text.contains("--no-enforcement"),
            "{text}"
        );
    }
    let shown: Value = serde_json::from_str(&fx.ok(&["device", "show"])).unwrap();
    assert_eq!(shown["processes"], json!([]), "a refusal writes nothing");

    fx.ok(&[
        "device", "run", "epr", "--name", "peer", "--env", "A=1", "--", "peer", "serve",
    ]);
    let declared: Value =
        serde_json::from_str(&fx.ok(&["device", "show", "--render", "manifest"])).unwrap();
    fx.ok(&["device", "run", "epr", "--name", "peer", "--stop"]);
    for key in ["ARK_ENFORCEMENT", "EPR_ARK_SCOPE"] {
        // A base that already declares the switch, adopted by apply (as with a launcher key).
        let mut base = declared.clone();
        base["processes"][0]["env"] = json!({ key: "off" });
        base.as_object_mut().unwrap().remove("supersedes");
        let base_path = fx.base.join(format!("base-with-{key}.json"));
        fs::write(&base_path, base.to_string()).unwrap();
        fx.ok(&[
            "device",
            "apply",
            "--base",
            base_path.to_str().unwrap(),
            "--replace-processes",
        ]);
        let refused = fx.epr(&["device", "supervise"]);
        assert!(!refused.status.success());
        let text = stderr(&refused);
        assert!(
            text.contains("REFUSED supervise-switch-declared")
                && text.contains(key)
                && text.contains("nothing starts"),
            "{text}"
        );
        assert!(
            !text.contains("ARK_BIN"),
            "refused before ark is looked for: {text}"
        );
        assert_eq!(fx.status()["running"], false, "nothing started");
    }
}

/// E3 through a real landing: an ark the operator started with `--no-enforcement` is restarted
/// by the landing (after_landed) with enforcement on, the follow says once that the earlier
/// decline is not carried and how to decline again, and the record no longer carries it.
#[test]
fn a_landing_restart_drops_an_earlier_decline_and_says_so() {
    let lane = lane(None, None);
    let fx = &lane.fx;
    let declined = fx.ok(&["device", "supervise", "--no-enforcement"]);
    assert!(declined.contains("restarting it as asked"), "{declined}");
    let record = |fx: &Fixture| -> Value {
        serde_json::from_slice(&fs::read(fx.data_root().join("supervise.json")).unwrap()).unwrap()
    };
    assert_eq!(record(fx)["declinedEnforcement"], true);
    let (_, y) = lane.next("y");
    // The declined ark's child is up before the landing, so the landing has a child to move.
    ready_child(fx, "the declined ark's child");
    let followed = lane.follow_with(&[]);
    let said = text(&followed);
    assert!(followed.status.success(), "{said}");
    assert!(
        said.contains(&format!("current is {y}; restarting")),
        "{said}"
    );
    assert!(
        said.contains(
            "the earlier start declined enforcement (--no-enforcement); this start does not \
             carry it — decline again with `epr device supervise --no-enforcement`"
        ),
        "{said}"
    );
    let after = record(fx);
    assert!(after.get("declinedEnforcement").is_none(), "{after}");
    let pid = after["pid"].as_u64().unwrap();
    let environ = fs::read(format!("/proc/{pid}/environ")).unwrap();
    assert!(
        !environ
            .split(|b| *b == 0)
            .any(|kv| kv.starts_with(b"ARK_ENFORCEMENT=")),
        "the restarted ark runs with enforcement on"
    );
}

/// W6: `supervise()` refuses a child of the running ark what only an outsider may ask. A declared
/// child runs the real `epr device supervise --no-enforcement` once ark has recorded itself, and
/// is refused in one line naming ark's pid; ark keeps running and its record is unchanged.
#[test]
fn a_child_of_ark_asking_supervise_for_a_decline_is_refused() {
    let Some(fx) = fixture() else {
        eprintln!(
            "a_child_of_ark_asking_supervise_for_a_decline_is_refused: SKIPPED, no built ark \
             (ARK_BIN unset)"
        );
        return;
    };
    let out = fx.base.join("child-asked.txt");
    let child = format!(
        "echo {READY} w; while [ ! -s '{record}' ]; do sleep 0.1; done; cd '{repo}'; \
         '{epr}' device supervise --no-enforcement > '{out}.part' 2>&1; echo \"exit=$?\" >> \
         '{out}.part'; mv '{out}.part' '{out}'; trap 'exit 0' INT TERM; while :; do sleep 1; done",
        record = fx.data_root().join("supervise.json").display(),
        repo = fx.repo.display(),
        epr = env!("CARGO_BIN_EXE_epr"),
        out = out.display(),
    );
    fx.ok(&[
        "device",
        "run",
        "epr",
        "--ready-line",
        READY,
        "--",
        "-c",
        &child,
    ]);
    fx.ok(&["device", "supervise"]);
    let record = fs::read(fx.data_root().join("supervise.json")).unwrap();
    let pid = serde_json::from_slice::<Value>(&record).unwrap()["pid"]
        .as_u64()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    while !out.exists() {
        assert!(Instant::now() < deadline, "the child never answered");
        thread::sleep(Duration::from_millis(100));
    }
    let said = fs::read_to_string(&out).unwrap();
    assert!(
        said.contains(&format!(
            "REFUSED: this runs under ark pid {pid}, and a child of ark may not ask for \
             --no-enforcement; run it from outside ark"
        )),
        "{said}"
    );
    assert!(!said.contains("exit=0"), "{said}");
    assert!(alive(pid), "ark pid {pid} was stopped");
    assert_eq!(
        fs::read(fx.data_root().join("supervise.json")).unwrap(),
        record,
        "the record moved"
    );
    assert!(fx
        .ok(&["device", "supervise", "--stop"])
        .contains("stopped"));
}

/// P: the switches reach ark only as this start's own arguments. Supervise run with
/// `EPR_ARK_SCOPE=off` and `ARK_ENFORCEMENT=off` in its environment (a real process, never an
/// in-process `set_var`) declines neither: the record carries no decline, and ark's own
/// environment carries neither switch.
#[test]
fn switches_in_supervises_environment_decline_nothing() {
    let Some(fx) = fixture() else {
        eprintln!(
            "switches_in_supervises_environment_decline_nothing: SKIPPED, no built ark \
             (ARK_BIN unset); the decline-by-environment proof did not run"
        );
        return;
    };
    fx.ok(&[
        "device",
        "run",
        "epr",
        "--ready-line",
        READY,
        "--",
        "-c",
        &script("p"),
    ]);
    let started = fx.epr_with(
        &["device", "supervise"],
        &[
            ("EPR_ARK_SCOPE", OsStr::new("off")),
            ("ARK_ENFORCEMENT", OsStr::new("off")),
        ],
    );
    assert!(started.status.success(), "{}", stderr(&started));
    let record: Value =
        serde_json::from_slice(&fs::read(fx.data_root().join("supervise.json")).unwrap()).unwrap();
    assert!(record.get("declinedEnforcement").is_none(), "{record}");
    assert!(record.get("declinedScope").is_none(), "{record}");
    let pid = record["pid"].as_u64().unwrap();
    let environ = fs::read(format!("/proc/{pid}/environ")).unwrap();
    for switch in [&b"ARK_ENFORCEMENT="[..], &b"EPR_ARK_SCOPE="[..]] {
        assert!(
            !environ.split(|b| *b == 0).any(|kv| kv.starts_with(switch)),
            "ark inherited {}",
            String::from_utf8_lossy(switch)
        );
    }
    assert!(fx
        .ok(&["device", "supervise", "--stop"])
        .contains("stopped"));
}

/// Y: a carried restart whose head is not the one its asker judged refuses before any stop, in
/// one line naming both CIDs, writes a `refused` row, and the running ark keeps running.
#[test]
fn a_carried_restart_on_a_head_its_asker_did_not_judge_stops_nothing() {
    let Some(fx) = fixture() else {
        eprintln!(
            "a_carried_restart_on_a_head_its_asker_did_not_judge_stops_nothing: SKIPPED, no \
             built ark (ARK_BIN unset)"
        );
        return;
    };
    fx.ok(&[
        "device",
        "run",
        "epr",
        "--ready-line",
        READY,
        "--",
        "-c",
        &script("y"),
    ]);
    let head = fx.head();
    assert!(fx.ok(&["device", "supervise"]).contains("started pid"));
    let pid = fx.status()["pid"].as_u64().unwrap();
    let judged = "bafyreiaskerjudgedanotherhead";
    let args = carried_args(&fx, judged, "arrival");
    let output = fx.epr(&args.iter().map(String::as_str).collect::<Vec<_>>());
    assert!(!output.status.success(), "{}", text(&output));
    let said = stderr(&output);
    let line = said
        .lines()
        .find(|l| l.contains("REFUSED"))
        .unwrap_or_else(|| panic!("{said}"));
    assert!(line.contains(&head) && line.contains(judged), "{line}");
    assert!(
        line.contains(&format!("ark pid {pid} still runs")),
        "{line}"
    );
    assert!(alive(pid), "the refusal stopped ark pid {pid}");
    assert_eq!(fx.status()["pid"].as_u64(), Some(pid));
    let row = rows(&fx).pop().expect("a refused row");
    assert_eq!(
        (row["outcome"].as_str(), row["trigger"].as_str()),
        (Some("refused"), Some("arrival"))
    );
}

/// AC: a carried restart keeps the record's declines: an ark started with `--no-scope` is
/// current, and a carried supervise at the judged head neither restarts it nor drops the
/// decline (a hand supervise asking for no decline would restart it to drop it).
#[test]
fn a_carried_restart_keeps_the_recorded_decline() {
    let Some(fx) = fixture() else {
        eprintln!(
            "a_carried_restart_keeps_the_recorded_decline: SKIPPED, no built ark (ARK_BIN unset)"
        );
        return;
    };
    fx.ok(&[
        "device",
        "run",
        "epr",
        "--ready-line",
        READY,
        "--",
        "-c",
        &script("ac"),
    ]);
    assert!(fx
        .ok(&["device", "supervise", "--no-scope"])
        .contains("started pid"));
    let pid = fx.status()["pid"].as_u64().unwrap();
    wait_for("the resident to become ready", || {
        let status = fx.status();
        (status["processes"][0]["ready"] == true).then_some(status)
    });
    let head = fx.head();
    let args = carried_args(&fx, &head, "hand");
    let carried = fx.ok(&args.iter().map(String::as_str).collect::<Vec<_>>());
    assert!(carried.contains("current manifest"), "{carried}");
    assert_eq!(fx.status()["pid"].as_u64(), Some(pid), "{carried}");
    let record: Value =
        serde_json::from_slice(&fs::read(fx.data_root().join("supervise.json")).unwrap()).unwrap();
    assert_eq!(record["declinedScope"], true, "{record}");
    // AA step 4: the carried unit wrote its own final row.
    let row = rows(&fx).pop().expect("the carried unit's own row");
    assert_eq!(
        (row["trigger"].as_str(), row["outcome"].as_str()),
        (Some("hand"), Some("skipped")),
        "{row}"
    );
}

/// AF: a supervise whose stdout and stderr are pipes nobody reads any more (its watcher died)
/// still brings up the new ark and writes its own row: a line that cannot be written is never a
/// reason to stop between the old ark's stop and the new one's start.
#[test]
fn a_supervise_whose_reader_is_gone_still_brings_up_the_new_ark() {
    let Some(fx) = fixture() else {
        eprintln!(
            "a_supervise_whose_reader_is_gone_still_brings_up_the_new_ark: SKIPPED, no built ark"
        );
        return;
    };
    let run = |tag: &str| {
        fx.ok(&[
            "device",
            "run",
            "epr",
            "--ready-line",
            READY,
            "--",
            "-c",
            &script(tag),
        ])
    };
    run("af1");
    assert!(fx
        .ok(&["device", "supervise", "--no-scope"])
        .contains("started pid"));
    let ark1 = wait_for("the resident to become ready", || {
        let status = fx.status();
        (status["processes"][0]["ready"] == true).then_some(status)
    })["pid"]
        .as_u64()
        .unwrap();
    run("af2");
    let head2 = fx.head();
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let args = carried_args(&fx, &head2, "hand");
    let status = fx
        .command(&args.iter().map(String::as_str).collect::<Vec<_>>(), &[])
        .stdout(writer.try_clone().unwrap())
        .stderr(writer)
        .status()
        .expect("run epr");
    assert!(status.success(), "{status:?}");
    let reloaded = wait_for("the new ark under the moved head", || {
        let status = fx.status();
        (status["manifestCid"] == head2.as_str() && status["processes"][0]["ready"] == true)
            .then_some(status)
    });
    assert_ne!(reloaded["pid"].as_u64(), Some(ark1));
    assert!(!alive(ark1));
    let row = rows(&fx).pop().expect("the unit's own row");
    assert_eq!(
        (row["trigger"].as_str(), row["outcome"].as_str()),
        (Some("hand"), Some("ready")),
        "{row}"
    );
    fx.ok(&["device", "supervise", "--stop"]);
}

/// The arguments a carried `device supervise` unit runs with, as its asker builds them, for
/// a judged `head` under `trigger`, with the asker's `carried` row naming the unit written (AI 1:
/// the hand-over). The asker it waits for is a process that already exited, so the unit goes on
/// at once.
fn carried_args(fx: &Fixture, head: &str, trigger: &str) -> Vec<String> {
    let args = unhanded_args(head, trigger);
    hand_over(fx, &exited_asker_unit(&args), trigger);
    args
}

/// AK 5: the unit a carried restart's arguments name, derived as the product derives it: after
/// its asker, `--asker-pid` and `--asker-start` where given (a deferral's unit), else the pid it
/// waits for (`--wait-pid`, `--wait-start`).
fn exited_asker_unit(args: &[String]) -> String {
    let after = |flag: &str| {
        let at = args.iter().position(|a| a == flag)?;
        args.get(at + 1).cloned()
    };
    let (pid, start) = match (after("--asker-pid"), after("--asker-start")) {
        (Some(pid), Some(start)) => (pid, start),
        _ => (after("--wait-pid").unwrap(), after("--wait-start").unwrap()),
    };
    format!("epr-device-restart-{pid}-{start}.service")
}

/// The asker's `carried` row naming `unit`, as the asker writes it before it exits.
fn hand_over(fx: &Fixture, unit: &str, trigger: &str) {
    fs::create_dir_all(fx.data_root()).unwrap();
    let row = json!({
        "at": "2026-12-13T00:00:00Z",
        "trigger": trigger,
        "session": null,
        "from": null,
        "to": null,
        "outcome": "carried",
        "reason": unit,
        "seconds": 0,
    });
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(fx.data_root().join("restarts.jsonl"))
        .unwrap();
    std::io::Write::write_all(&mut file, format!("{row}\n").as_bytes()).unwrap();
}

/// A pid that ran and exited, for a unit's `--wait-pid`.
fn exited_pid() -> String {
    let mut asker = Command::new("true").spawn().unwrap();
    let pid = asker.id().to_string();
    asker.wait().unwrap();
    pid
}

/// [`carried_args`] with no `carried` row written: a unit its asker did not hand over.
fn unhanded_args(head: &str, trigger: &str) -> Vec<String> {
    let pid = exited_pid();
    [
        "device",
        "supervise",
        "--expect-head",
        head,
        "--carried",
        trigger,
        "--wait-pid",
        &pid,
        "--wait-start",
        "1",
    ]
    .map(str::to_owned)
    .to_vec()
}

/// AG 4: a carried unit takes its restart turn first and only then reads the head; a head that
/// moved while it waited for the turn is refused, and nothing is stopped.
#[test]
fn a_carried_restart_reads_the_head_after_it_takes_its_turn() {
    let Some(fx) = fixture() else {
        eprintln!(
            "a_carried_restart_reads_the_head_after_it_takes_its_turn: SKIPPED, no built ark"
        );
        return;
    };
    let run = |tag: &str| {
        fx.ok(&[
            "device",
            "run",
            "epr",
            "--ready-line",
            READY,
            "--",
            "-c",
            &script(tag),
        ])
    };
    run("ag1");
    assert!(fx
        .ok(&["device", "supervise", "--no-scope"])
        .contains("started pid"));
    let ark = wait_for("the resident to become ready", || {
        let status = fx.status();
        (status["processes"][0]["ready"] == true).then_some(status)
    })["pid"]
        .as_u64()
        .unwrap();
    let judged = fx.head();
    // Another restart holds the turn while the unit starts.
    let lock = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(fx.data_root().join("restart.lock"))
        .unwrap();
    lock.lock().unwrap();
    let args = carried_args(&fx, &judged, "hand");
    let unit = fx
        .command(&args.iter().map(String::as_str).collect::<Vec<_>>(), &[])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    thread::sleep(Duration::from_secs(3));
    run("ag2");
    let moved = fx.head();
    assert_ne!(moved, judged);
    lock.unlock().unwrap();
    drop(lock);
    let output = unit.wait_with_output().unwrap();
    let said = text(&output);
    assert!(!output.status.success(), "{said}");
    assert!(
        said.contains(&format!(
            "REFUSED: the device head is {moved}, not {judged} that this restart's asker judged"
        )),
        "{said}"
    );
    assert!(alive(ark), "{said}");
    assert_eq!(fx.status()["pid"].as_u64(), Some(ark), "{said}");
    let row = rows(&fx).pop().expect("the unit's refused row");
    assert_eq!(row["outcome"], "refused", "{row}");
    fx.ok(&["device", "supervise", "--stop"]);
}

/// AI 1: a carried unit whose asker wrote no `carried` row naming it (its carry refused at the
/// deadline, say) stops nothing: it writes its own `refused` row saying its asker did not hand
/// over, and the ark that ran still runs.
#[test]
fn a_carried_unit_its_asker_did_not_hand_over_stops_nothing() {
    let Some(fx) = fixture() else {
        eprintln!(
            "a_carried_unit_its_asker_did_not_hand_over_stops_nothing: SKIPPED, no built ark"
        );
        return;
    };
    let run = |tag: &str| {
        fx.ok(&[
            "device",
            "run",
            "epr",
            "--ready-line",
            READY,
            "--",
            "-c",
            &script(tag),
        ])
    };
    run("ai1");
    assert!(fx
        .ok(&["device", "supervise", "--no-scope"])
        .contains("started pid"));
    let ark = wait_for("the resident to become ready", || {
        let status = fx.status();
        (status["processes"][0]["ready"] == true).then_some(status)
    })["pid"]
        .as_u64()
        .unwrap();
    // The head moves, so a unit that acted would restart ark onto it.
    run("ai2");
    let judged = fx.head();
    let args = unhanded_args(&judged, "hand");
    let unit = exited_asker_unit(&args);
    let output = fx.epr(&args.iter().map(String::as_str).collect::<Vec<_>>());
    let said = text(&output);
    assert!(!output.status.success(), "{said}");
    assert!(
        said.contains(&format!(
            "REFUSED: no carried row names {unit}, so its asker did not hand this restart over; \
             nothing was stopped"
        )),
        "{said}"
    );
    assert!(alive(ark), "{said}");
    assert_eq!(fx.status()["pid"].as_u64(), Some(ark), "{said}");
    let row = rows(&fx).pop().expect("the unit's own row");
    assert_eq!(row["outcome"], "refused", "{row}");
    assert_eq!(row["unit"], unit.trim_end_matches(".service"), "{row}");
    fx.ok(&["device", "supervise", "--stop"]);
}

/// AN: a carried unit whose receipt is a FIFO (planted, with no writer) never blocks on it: the
/// receipt hands nothing over, the unit refuses saying the receipt is not a regular file, and the
/// ark that ran still runs. The unit is bounded by a timeout so a regression fails, not hangs.
#[test]
fn a_carried_unit_whose_receipt_is_a_fifo_refuses_and_stops_nothing() {
    let Some(fx) = fixture() else {
        eprintln!(
            "a_carried_unit_whose_receipt_is_a_fifo_refuses_and_stops_nothing: SKIPPED, no built \
             ark"
        );
        return;
    };
    let run = |tag: &str| {
        fx.ok(&[
            "device",
            "run",
            "epr",
            "--ready-line",
            READY,
            "--",
            "-c",
            &script(tag),
        ])
    };
    run("an1");
    assert!(fx
        .ok(&["device", "supervise", "--no-scope"])
        .contains("started pid"));
    let ark = wait_for("the resident to become ready", || {
        let status = fx.status();
        (status["processes"][0]["ready"] == true).then_some(status)
    })["pid"]
        .as_u64()
        .unwrap();
    run("an2");
    let judged = fx.head();
    let args = unhanded_args(&judged, "hand");
    let unit = exited_asker_unit(&args);
    let receipt = fx.data_root().join("restarts.jsonl");
    let _ = fs::remove_file(&receipt);
    let fifo = std::ffi::CString::new(receipt.as_os_str().as_encoded_bytes()).unwrap();
    // SAFETY: a NUL-terminated path and a mode.
    assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
    let mut child = fx
        .command(&args.iter().map(String::as_str).collect::<Vec<_>>(), &[])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run the unit");
    let started = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if started.elapsed() > Duration::from_secs(60) {
            let _ = child.kill();
            let _ = child.wait();
            fs::remove_file(&receipt).unwrap();
            fx.ok(&["device", "supervise", "--stop"]);
            panic!("the carried unit blocked on a FIFO receipt");
        }
        thread::sleep(Duration::from_millis(100));
    }
    let output = child.wait_with_output().unwrap();
    let said = text(&output);
    assert!(!output.status.success(), "{said}");
    assert!(
        said.contains(&format!(
            "REFUSED: the restart receipt cannot be read ({} is not a regular file), so no \
             carried row hands {unit} this restart; nothing was stopped",
            receipt.display()
        )),
        "{said}"
    );
    assert!(alive(ark), "{said}");
    assert_eq!(fx.status()["pid"].as_u64(), Some(ark), "{said}");
    fs::remove_file(&receipt).unwrap();
    fx.ok(&["device", "supervise", "--stop"]);
}

/// AI 1, AJ 3: a landing unit (`bin restart-after` given the head its asker judged) acts only
/// when its asker's `carried` row names it, and then only on that head: with no row it refuses
/// saying its asker did not hand over; handed over but on a head that moved it refuses naming
/// both. Ark is untouched either way.
#[test]
fn a_landing_unit_acts_only_when_handed_over_and_on_the_judged_head() {
    let lane = lane(Some(json!({ "on_landing": "off" })), None);
    let fx = &lane.fx;
    let (ark, child) = ready_child(fx, "the resident on X");
    let (c2, y) = lane.next("y");
    let landed = lane.land(&y, &c2, &lane.x);
    assert!(landed.status.success(), "{}", text(&landed));
    let r = fx.repo.to_str().unwrap();
    let restart_after = |pid: &str, expect: &str| {
        let output = fx.epr(&[
            "bin",
            "restart-after",
            "--tool",
            "epr",
            "--repo",
            r,
            "--trigger",
            "land",
            "--wait-pid",
            pid,
            "--wait-start",
            "1",
            "--cid",
            &y,
            "--expect-head",
            expect,
        ]);
        assert!(output.status.success(), "{}", text(&output));
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        report
    };
    let head = fx.head();
    let pid = exited_pid();
    let unit = format!("epr-device-restart-{pid}-1.service");
    let report = restart_after(&pid, &head);
    assert_eq!(report["outcome"], "refused", "{report}");
    assert_eq!(
        report["reason"],
        format!(
            "REFUSED: no carried row names {unit}, so its asker did not hand this restart over; \
             nothing was stopped"
        ),
        "{report}"
    );
    let row = rows(fx).pop().unwrap();
    assert_eq!(row["outcome"], "refused", "{row}");
    assert_eq!(fx.status()["pid"].as_u64(), Some(ark));
    assert!(alive(child));

    let pid = exited_pid();
    hand_over(fx, &format!("epr-device-restart-{pid}-1.service"), "land");
    let report = restart_after(&pid, "bafy-not-the-head");
    assert_eq!(report["outcome"], "refused", "{report}");
    assert!(
        report["reason"]
            .as_str()
            .is_some_and(|r| r.starts_with(&format!(
            "REFUSED: the device head is {head}, not bafy-not-the-head that this restart's asker \
             judged; nothing was stopped and ark pid {ark} still runs"
        ))),
        "{report}"
    );
    assert_eq!(fx.status()["pid"].as_u64(), Some(ark));
    assert!(alive(child));
}

/// Where the carried restart of this test's landing could not run: no built ark, or no user
/// manager this process can reach and that outlives a logout (the carry refuses there).
fn carry_unreachable() -> Option<String> {
    if std::env::var_os("ARK_BIN")
        .filter(|v| !v.is_empty())
        .is_none()
    {
        return Some("no built ark (ARK_BIN unset)".into());
    }
    let status = fs::read_to_string("/proc/self/status").unwrap_or_default();
    let uid = status
        .lines()
        .find_map(|line| line.strip_prefix("Uid:"))
        .and_then(|ids| ids.split_whitespace().next())
        .unwrap_or("0")
        .to_owned();
    if !Path::new(&format!("/run/user/{uid}/systemd/private")).exists() {
        return Some("no systemd user manager is reachable".into());
    }
    if !["/usr/bin/systemd-run", "/bin/systemd-run"]
        .iter()
        .any(|path| Path::new(path).is_file())
    {
        return Some("no systemd-run".into());
    }
    let cgroup = fs::read_to_string("/proc/self/cgroup").unwrap_or_default();
    let user = std::env::var("USER").unwrap_or_default();
    if !cgroup.contains("/user@") && !Path::new("/var/lib/systemd/linger").join(&user).exists() {
        return Some("the user manager here does not outlive a logout (no linger)".into());
    }
    None
}

/// Stops, on drop, the user unit a carried restart named in its row: only that unit, by name.
/// AJ 4: stops, at the end of a test, every carried unit it may have started: the units named by
/// `carried` rows, and the unit derived from the asker's pid and start tick, which may have
/// started before its row was written.
struct CarriedUnit(PathBuf, std::sync::Mutex<Vec<String>>);

impl CarriedUnit {
    fn new(data_root: PathBuf) -> Self {
        Self(data_root, std::sync::Mutex::default())
    }

    /// The unit the process `pid` would carry its restart in, named as the device names it.
    fn derive(&self, pid: u64) {
        let stat = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
        let ticks = stat
            .rsplit_once(')')
            .and_then(|(_, rest)| rest.split_whitespace().nth(19))
            .and_then(|v| v.parse::<u64>().ok());
        if let Some(ticks) = ticks {
            self.1
                .lock()
                .unwrap()
                .push(format!("epr-device-restart-{pid}-{ticks}.service"));
        }
    }
}

impl Drop for CarriedUnit {
    fn drop(&mut self) {
        let rows = fs::read_to_string(self.0.join("restarts.jsonl")).unwrap_or_default();
        let mut units: Vec<String> = self.1.lock().map(|u| u.clone()).unwrap_or_default();
        for row in rows.lines() {
            let Ok(row) = serde_json::from_str::<Value>(row) else {
                continue;
            };
            if row["outcome"] == "carried" {
                if let Some(unit) = row["reason"].as_str() {
                    units.push(unit.to_owned());
                }
            }
        }
        units.sort();
        units.dedup();
        for unit in units
            .iter()
            .filter(|unit| unit.starts_with("epr-device-restart-"))
        {
            let _ = Command::new("systemctl")
                .args(["--user", "stop", unit])
                .status();
        }
    }
}

/// The device's current `bin:brit` is bash bytes, so a declared `brit` child can be a script.
fn brit_is_bash(fx: &Fixture) {
    // The lander runs `bin:brit`, bash bytes, so it can be a script.
    let registry = manifest_store::registry(&manifest_store::workspace_base().unwrap()).unwrap();
    let brit = fx.base.join("brit-release");
    fs::create_dir_all(&brit).unwrap();
    for bin in [
        "brit",
        "brit-build-ref",
        "brit-rebase-retained",
        "brit-verify",
    ] {
        fs::copy("/bin/bash", brit.join(bin)).unwrap();
        fs::set_permissions(brit.join(bin), fs::Permissions::from_mode(0o755)).unwrap();
    }
    let store = Store::new(fx.base.join("bins/brit"), "brit", &registry)
        .unwrap()
        .with_runner(std::sync::Arc::new(IdentityRunner));
    let release = store
        .ingest(
            &brit.join("brit"),
            &IngestOptions {
                source_commit: Some("fixture".into()),
                tree_clean: Some(false),
                gate_run: Some("fixture".into()),
                ..Default::default()
            },
        )
        .unwrap();
    symlink(&release.cid, store.root().join("current")).unwrap();
    fs::write(
        store.root().join("current.json"),
        json!({ "cid": release.cid }).to_string(),
    )
    .unwrap();
}

/// AD 6: the in-line landing from a declared child of ark with `ARK_BIN` set (the shape of the
/// d2 run). The declared child (a shell, as `bin:brit` here is bash) execs `epr bin follow`
/// itself once told to, so the landing runs as that very child. Its `ARK_BIN` is ignored, with
/// the line; the restart is carried by a user unit, because ark's stop would end the child with
/// it; the unit waits for the child to exit, stops ark and starts a new one, and writes the final
/// row. The test waits for that row and for the unit to be gone.
#[test]
fn a_landing_from_a_declared_child_with_ark_bin_is_carried_and_a_new_ark_comes_up() {
    if let Some(why) = carry_unreachable() {
        eprintln!(
            "a_landing_from_a_declared_child_with_ark_bin_is_carried_and_a_new_ark_comes_up: \
             SKIPPED, {why}"
        );
        return;
    }
    let lane = lane_with(None, None, &[]);
    let fx = &lane.fx;
    let carried_unit = CarriedUnit::new(fx.data_root());
    brit_is_bash(fx);
    let not_ark = fx.base.join("not-ark");
    fs::copy("/bin/sh", &not_ark).unwrap();
    let (go, done, out) = (
        fx.base.join("go"),
        fx.base.join("done"),
        fx.base.join("lander.out"),
    );
    let b = fx.base.display();
    let script = format!(
        "echo {READY} lander; trap 'exit 0' INT TERM\n\
         if [ -e '{done}' ]; then while :; do sleep 1; done; fi\n\
         while [ ! -e '{go}' ]; do sleep 0.1; done\n\
         : > '{done}'; cd '{b}/repo'\n\
         exec env -i HOME='{b}' CARGO_HOME='{b}/cargo-home' XDG_CONFIG_HOME='{b}/config' \
         XDG_CACHE_HOME='{b}/cache-home' ELOHIM_DEVICE_KEY_FILE='{b}/device/seed' \
         BIN_STORE='{b}/bins' ARK_BIN='{not_ark}' EPR_BERTH_BIN='{berth}' \
         ELOHIM_SESSION_ID=supervise-fixture DEVWORKSPACE_ID=supervise-fixture \
         CLAUDE_CONFIG_DIR='{b}/berth-config' PATH=/usr/bin:/bin GIT_CONFIG_GLOBAL=/dev/null \
         GIT_CONFIG_NOSYSTEM=1 '{epr}' bin --tool epr follow --repo '{b}/repo' > '{out}' 2>&1\n",
        done = done.display(),
        go = go.display(),
        out = out.display(),
        not_ark = not_ark.display(),
        berth = fx.berth.as_ref().unwrap().display(),
        epr = env!("CARGO_BIN_EXE_epr"),
    );
    fx.ok(&[
        "device",
        "run",
        "brit",
        "--name",
        "lander",
        "--ready-line",
        READY,
        "--",
        "-c",
        &script,
    ]);
    // The head moved: one hand supervise, from outside ark, reloads ark under it.
    assert!(fx.ok(&["device", "supervise"]).contains("reloading"));
    let (_, y) = lane.next("y");
    // Both children are up before the landing: the peer is the landed tool's child the restart
    // moves (with none live there is nothing to restart), the lander is the asker.
    let old = wait_for("the peer and the lander under the reloaded ark", || {
        let status = fx.status();
        let processes = status["processes"].as_array()?;
        (status["running"] == true
            && processes.len() == 2
            && processes.iter().all(|p| p["ready"] == true))
        .then(|| status["pid"].clone())
    })
    .as_u64()
    .unwrap();
    // AJ 4: the lander's unit is known by name before it starts.
    let lander = fx.status()["processes"]
        .as_array()
        .and_then(|ps| ps.iter().find(|p| p["name"] == "lander"))
        .and_then(|p| p["pid"].as_u64())
        .expect("the lander's pid");
    carried_unit.derive(lander);
    let rows_before = rows(fx).len();
    fs::write(&go, "").unwrap();
    // The unit writes the final row once the new ark is up; a timeout says what the lander said,
    // the rows since, and the end of ark.log.
    let deadline = Instant::now() + Duration::from_secs(180);
    let last = loop {
        let since = rows(fx).get(rows_before..).map(<[Value]>::to_vec);
        if let Some(row) = since.iter().flatten().find(|row| row["outcome"] == "ready") {
            break row.clone();
        }
        if Instant::now() >= deadline {
            let log = fs::read_to_string(fx.data_root().join("ark.log")).unwrap_or_default();
            let tail: Vec<&str> = log.lines().rev().take(30).collect();
            panic!(
                "timed out waiting for the carried unit's own row\nlander said:\n{}\nrows \
                 since: {since:?}\nark.log (newest first):\n{}",
                fs::read_to_string(&out).unwrap_or_default(),
                tail.join("\n")
            );
        }
        thread::sleep(Duration::from_millis(200));
    };
    let said = fs::read_to_string(&out).unwrap_or_default();
    assert!(
        said.contains(&format!("ARK_BIN={} ignored", not_ark.display())),
        "{said}"
    );
    let new_rows = rows(fx)[rows_before..].to_vec();
    let carried = new_rows
        .iter()
        .find(|row| row["outcome"] == "carried")
        .unwrap_or_else(|| panic!("a carried row: {new_rows:?}"));
    let unit = carried["reason"].as_str().unwrap().to_owned();
    assert!(
        unit.starts_with("epr-device-restart-") && unit.ends_with(".service"),
        "{unit}"
    );
    assert!(
        said.contains(&format!("the restart continues in user unit {unit}")),
        "{said}"
    );
    assert_eq!(
        (last["trigger"].as_str(), last["to"].as_str()),
        (Some("follow"), Some(y.as_str())),
        "{last}"
    );
    let now = fx.status();
    let pid = now["pid"].as_u64().unwrap();
    assert_ne!(pid, old, "a new ark is up");
    assert!(alive(pid) && !alive(old), "{now}");
    // The unit is gone once its restart has ended.
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let active = Command::new("systemctl")
            .args(["--user", "is-active", "--quiet", &unit])
            .status()
            .is_ok_and(|s| s.success());
        if !active {
            break;
        }
        assert!(Instant::now() < deadline, "unit {unit} is still active");
        thread::sleep(Duration::from_millis(200));
    }
}

/// The cgroup `pid` sits in (its `0::` line).
fn cgroup_of(pid: u64) -> String {
    fs::read_to_string(format!("/proc/{pid}/cgroup"))
        .unwrap_or_default()
        .lines()
        .find_map(|line| line.strip_prefix("0::"))
        .unwrap_or_default()
        .to_owned()
}

/// AK 4: a landing followed from inside a bounded child's leaf with `--restart-after` (the shape
/// of the carry watcher's follow). The bounded child (`lander`, a shell under a memory bound, so
/// ark gives it a leaf of its own, which ark kills when the child exits) runs `epr bin follow
/// --restart-after <its own pid>` and exits. The deferral cannot wait in that leaf, so it is
/// carried at the ask by a user unit named after the follow (its asker), which waits for the
/// lander and the follow to exit, finds the follow's `carried` row naming it, restarts ark, and
/// writes its own `ready` row under that same name.
#[test]
fn a_deferral_from_a_bounded_childs_leaf_is_carried_and_a_new_ark_comes_up() {
    if let Some(why) = carry_unreachable() {
        eprintln!(
            "a_deferral_from_a_bounded_childs_leaf_is_carried_and_a_new_ark_comes_up: SKIPPED, \
             {why}"
        );
        return;
    }
    let lane = lane_with(None, None, &[]);
    let fx = &lane.fx;
    let _carried_unit = CarriedUnit::new(fx.data_root());
    brit_is_bash(fx);
    let (go, done, out) = (
        fx.base.join("go"),
        fx.base.join("done"),
        fx.base.join("lander.out"),
    );
    let b = fx.base.display();
    let script = format!(
        "echo {READY} lander; trap 'exit 0' INT TERM\n\
         if [ -e '{done}' ]; then while :; do sleep 1; done; fi\n\
         while [ ! -e '{go}' ]; do sleep 0.1; done\n\
         : > '{done}'; cd '{b}/repo'\n\
         env -i HOME='{b}' CARGO_HOME='{b}/cargo-home' XDG_CONFIG_HOME='{b}/config' \
         XDG_CACHE_HOME='{b}/cache-home' ELOHIM_DEVICE_KEY_FILE='{b}/device/seed' \
         BIN_STORE='{b}/bins' EPR_BERTH_BIN='{berth}' \
         ELOHIM_SESSION_ID=supervise-fixture DEVWORKSPACE_ID=supervise-fixture \
         CLAUDE_CONFIG_DIR='{b}/berth-config' PATH=/usr/bin:/bin GIT_CONFIG_GLOBAL=/dev/null \
         GIT_CONFIG_NOSYSTEM=1 '{epr}' bin --tool epr follow --repo '{b}/repo' --restart-after $$ \
         > '{out}' 2>&1\n\
         exit 0\n",
        done = done.display(),
        go = go.display(),
        out = out.display(),
        berth = fx.berth.as_ref().unwrap().display(),
        epr = env!("CARGO_BIN_EXE_epr"),
    );
    fx.ok(&[
        "device",
        "run",
        "brit",
        "--name",
        "lander",
        "--ready-line",
        READY,
        "--",
        "-c",
        &script,
    ]);
    // The lander is bounded: a memory quota gives it a leaf of its own under a scoped ark.
    let mut base: Value =
        serde_json::from_str(&fx.ok(&["device", "show", "--render", "manifest"])).unwrap();
    for process in base["processes"].as_array_mut().unwrap() {
        if process["name"] == "lander" {
            process["quota"] = json!({ "memory_max_bytes": 512 * 1024 * 1024 });
        }
    }
    base.as_object_mut().unwrap().remove("supersedes");
    let path = fx.base.join("bounded.json");
    fs::write(&path, base.to_string()).unwrap();
    fx.ok(&[
        "device",
        "apply",
        "--base",
        path.to_str().unwrap(),
        "--replace-processes",
    ]);
    assert!(fx.ok(&["device", "supervise"]).contains("reloading"));
    let (_, y) = lane.next("y");
    let old = wait_for(
        "the peer and the bounded lander under the reloaded ark",
        || {
            let status = fx.status();
            let processes = status["processes"].as_array()?;
            (status["running"] == true
                && processes.len() == 2
                && processes.iter().all(|p| p["ready"] == true))
            .then(|| status["pid"].clone())
        },
    )
    .as_u64()
    .unwrap();
    let lander = fx.status()["processes"]
        .as_array()
        .and_then(|ps| ps.iter().find(|p| p["name"] == "lander"))
        .and_then(|p| p["pid"].as_u64())
        .expect("the lander's pid");
    let leaf = cgroup_of(lander);
    let leaf_name = leaf.rsplit('/').next().unwrap_or_default();
    assert!(
        leaf_name.starts_with("ark-") && !leaf_name.ends_with("-supervisor"),
        "the bounded lander sits in a leaf of its own, not {leaf} (ark {old} in {})",
        cgroup_of(old)
    );
    let rows_before = rows(fx).len();
    fs::write(&go, "").unwrap();
    // The unit writes its own final row once the new ark is up; a timeout says what the follow
    // said, the rows since, and the end of ark.log.
    let deadline = Instant::now() + Duration::from_secs(180);
    let (carried, last) = loop {
        let since = rows(fx).get(rows_before..).map(<[Value]>::to_vec);
        let carried = since
            .iter()
            .flatten()
            .find(|row| row["outcome"] == "carried")
            .cloned();
        let own = carried.as_ref().and_then(|carried| {
            let unit = carried["reason"].as_str()?.trim_end_matches(".service");
            since
                .iter()
                .flatten()
                .find(|row| row["unit"] == unit)
                .cloned()
        });
        if let (Some(carried), Some(own)) = (carried, own) {
            break (carried, own);
        }
        if Instant::now() >= deadline {
            let log = fs::read_to_string(fx.data_root().join("ark.log")).unwrap_or_default();
            let tail: Vec<&str> = log.lines().rev().take(30).collect();
            panic!(
                "timed out waiting for the carried unit's own row\nthe follow said:\n{}\nrows \
                 since: {since:?}\nark.log (newest first):\n{}",
                fs::read_to_string(&out).unwrap_or_default(),
                tail.join("\n")
            );
        }
        thread::sleep(Duration::from_millis(200));
    };
    let said = fs::read_to_string(&out).unwrap_or_default();
    let unit = carried["reason"].as_str().unwrap().to_owned();
    assert!(
        said.contains(&format!("the deferred restart waits in user unit {unit}")),
        "{said}"
    );
    assert_eq!(last["outcome"], "ready", "the unit's own row: {last}");
    assert_eq!(
        (last["trigger"].as_str(), last["to"].as_str()),
        (Some("follow"), Some(y.as_str())),
        "{last}"
    );
    let now = fx.status();
    let pid = now["pid"].as_u64().unwrap();
    assert_ne!(pid, old, "a new ark is up");
    assert!(alive(pid) && !alive(old), "{now}");
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let active = Command::new("systemctl")
            .args(["--user", "is-active", "--quiet", &unit])
            .status()
            .is_ok_and(|s| s.success());
        if !active {
            break;
        }
        assert!(Instant::now() < deadline, "unit {unit} is still active");
        thread::sleep(Duration::from_millis(200));
    }
    fx.ok(&["device", "supervise", "--stop"]);
}

/// AO 1, the R variant: a bare `epr device supervise` run by a grandchild of ark (a subshell of
/// the unbounded declared child `lander`, which ark's stop would take with it) after the head
/// moved. It is carried before anything stops (`hand_carry`): its own `carried` row names a user
/// unit named after it, the unit waits for it to exit, restarts ark onto the head, and writes its
/// own `ready` row under that name; a new ark is up. AS: that `ready` means what a landing's
/// does: every declared child of the new ark became ready, with the seconds it took, so the
/// status read the moment the row is seen already shows each of the three ready.
#[test]
fn a_hand_supervise_from_a_grandchild_of_ark_is_carried_and_a_new_ark_comes_up() {
    if let Some(why) = carry_unreachable() {
        eprintln!(
            "a_hand_supervise_from_a_grandchild_of_ark_is_carried_and_a_new_ark_comes_up: \
             SKIPPED, {why}"
        );
        return;
    }
    let lane = lane_with(None, None, &[]);
    let fx = &lane.fx;
    let _carried_unit = CarriedUnit::new(fx.data_root());
    brit_is_bash(fx);
    let (go, done, out) = (
        fx.base.join("go"),
        fx.base.join("done"),
        fx.base.join("caller.out"),
    );
    let b = fx.base.display();
    // The caller is `( exec epr … )`: a fork of the declared child, so a grandchild of ark, in
    // ark's own leaf, group and session. No ARK_BIN: a child of ark may not choose its ark.
    let script = format!(
        "echo {READY} lander; trap 'exit 0' INT TERM\n\
         if [ -e '{done}' ]; then while :; do sleep 1; done; fi\n\
         while [ ! -e '{go}' ]; do sleep 0.1; done\n\
         : > '{done}'; cd '{b}/repo'\n\
         ( exec env -i HOME='{b}' CARGO_HOME='{b}/cargo-home' XDG_CONFIG_HOME='{b}/config' \
         XDG_CACHE_HOME='{b}/cache-home' ELOHIM_DEVICE_KEY_FILE='{b}/device/seed' \
         BIN_STORE='{b}/bins' EPR_BERTH_BIN='{berth}' \
         ELOHIM_SESSION_ID=supervise-fixture DEVWORKSPACE_ID=supervise-fixture \
         CLAUDE_CONFIG_DIR='{b}/berth-config' PATH=/usr/bin:/bin GIT_CONFIG_GLOBAL=/dev/null \
         GIT_CONFIG_NOSYSTEM=1 '{epr}' device supervise > '{out}' 2>&1 )\n\
         while :; do sleep 1; done\n",
        done = done.display(),
        go = go.display(),
        out = out.display(),
        berth = fx.berth.as_ref().unwrap().display(),
        epr = env!("CARGO_BIN_EXE_epr"),
    );
    fx.ok(&[
        "device",
        "run",
        "brit",
        "--name",
        "lander",
        "--ready-line",
        READY,
        "--",
        "-c",
        &script,
    ]);
    assert!(fx.ok(&["device", "supervise"]).contains("reloading"));
    let old = wait_for("the peer and the lander under the reloaded ark", || {
        let status = fx.status();
        let processes = status["processes"].as_array()?;
        (status["running"] == true
            && processes.len() == 2
            && processes.iter().all(|p| p["ready"] == true))
        .then(|| status["pid"].clone())
    })
    .as_u64()
    .unwrap();
    // The head moves from outside ark: a third declared process.
    fx.ok(&[
        "device",
        "run",
        "brit",
        "--name",
        "idle",
        "--ready-line",
        READY,
        "--",
        "-c",
        &format!("echo {READY} idle; while :; do sleep 1; done"),
    ]);
    let head = fx.head();
    let rows_before = rows(fx).len();
    fs::write(&go, "").unwrap();
    let deadline = Instant::now() + Duration::from_secs(180);
    let (carried, last) = loop {
        let since = rows(fx).get(rows_before..).map(<[Value]>::to_vec);
        let carried = since
            .iter()
            .flatten()
            .find(|row| row["outcome"] == "carried")
            .cloned();
        let own = carried.as_ref().and_then(|carried| {
            let unit = carried["reason"].as_str()?.trim_end_matches(".service");
            since
                .iter()
                .flatten()
                .find(|row| row["unit"] == unit)
                .cloned()
        });
        if let (Some(carried), Some(own)) = (carried, own) {
            break (carried, own);
        }
        if Instant::now() >= deadline {
            let log = fs::read_to_string(fx.data_root().join("ark.log")).unwrap_or_default();
            let tail: Vec<&str> = log.lines().rev().take(30).collect();
            panic!(
                "timed out waiting for the carried unit's own row\nthe caller said:\n{}\nrows \
                 since: {since:?}\nark.log (newest first):\n{}",
                fs::read_to_string(&out).unwrap_or_default(),
                tail.join("\n")
            );
        }
        thread::sleep(Duration::from_millis(200));
    };
    let said = fs::read_to_string(&out).unwrap_or_default();
    let unit = carried["reason"].as_str().unwrap().to_owned();
    assert!(
        unit.starts_with("epr-device-restart-") && unit.ends_with(".service"),
        "{unit}"
    );
    assert_eq!(carried["trigger"], "hand", "{carried}");
    assert!(
        said.contains(&format!("the restart continues in user unit {unit}")),
        "{said}"
    );
    assert_eq!(last["outcome"], "ready", "the unit's own row: {last}");
    let at_row = fx.status();
    let children = at_row["processes"].as_array().cloned().unwrap_or_default();
    assert!(
        at_row["running"] == true
            && at_row["manifestCid"] == json!(head)
            && children.len() == 3
            && children.iter().all(|p| p["ready"] == true),
        "the unit's ready row was written before every child of the new ark was ready: \
         {last}\nstatus then: {at_row}"
    );
    assert!(last["seconds"].is_u64(), "{last}");
    let now = wait_for("the new ark on the moved head", || {
        let status = fx.status();
        (status["running"] == true && status["manifestCid"] == json!(head)).then_some(status)
    });
    let pid = now["pid"].as_u64().unwrap();
    assert_ne!(pid, old, "a new ark is up");
    assert!(alive(pid) && !alive(old), "{now}");
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let active = Command::new("systemctl")
            .args(["--user", "is-active", "--quiet", &unit])
            .status()
            .is_ok_and(|s| s.success());
        if !active {
            break;
        }
        assert!(Instant::now() < deadline, "unit {unit} is still active");
        thread::sleep(Duration::from_millis(200));
    }
    fx.ok(&["device", "supervise", "--stop"]);
}

/// AO 4: a deferral unit handed a restart with nothing to restart writes its own `skipped` row
/// saying the actual cause (here: no ark runs), not that nothing is on the tool's channel.
#[test]
fn a_deferral_unit_with_nothing_to_restart_says_why() {
    let Some(fx) = fixture() else {
        eprintln!("a_deferral_unit_with_nothing_to_restart_says_why: SKIPPED, no built ark");
        return;
    };
    fx.ok(&[
        "device",
        "run",
        "epr",
        "--ready-line",
        READY,
        "--",
        "-c",
        &script("ao4"),
    ]);
    let args: Vec<String> = [
        "bin",
        "restart-after",
        "--repo",
        fx.repo.to_str().unwrap(),
        "--tool",
        "epr",
        "--trigger",
        "follow",
        "--wait-pid",
        &exited_pid(),
        "--wait-start",
        "1",
        "--asker-pid",
        &exited_pid(),
        "--asker-start",
        "1",
        "--carried",
    ]
    .map(str::to_owned)
    .to_vec();
    let unit = exited_asker_unit(&args);
    hand_over(&fx, &unit, "follow");
    let output = fx.epr(&args.iter().map(String::as_str).collect::<Vec<_>>());
    let said = text(&output);
    assert!(output.status.success(), "{said}");
    let row = rows(&fx).pop().expect("the unit's own row");
    assert_eq!(row["unit"], unit.trim_end_matches(".service"), "{row}");
    assert_eq!(row["outcome"], "skipped", "{row}");
    assert_eq!(
        row["reason"].as_str(),
        Some(
            format!(
                "no ark runs {}; nothing to restart",
                fx.data_root().display()
            )
            .as_str()
        ),
        "{row}"
    );
}

// ---------------------------------------------------------------------------------------------
// The supervisor follows its own tool: `bin:ark` decides which ark holds the device.
// ---------------------------------------------------------------------------------------------

/// Commit a change and ingest a copy of `program` (made new bytes by `tag`) as an ark release of
/// it: the commit and the release.
fn next_ark(fx: &Fixture, tag: &str, program: &Path) -> (String, String) {
    let commit = commit_source(&fx.repo, tag);
    let source = fx.base.join(format!("ark-{tag}/ark"));
    fs::create_dir_all(source.parent().unwrap()).unwrap();
    let mut bytes = fs::read(program).unwrap();
    bytes.extend_from_slice(format!("\n# ark {tag}\n").as_bytes());
    fs::write(&source, bytes).unwrap();
    fs::set_permissions(&source, fs::Permissions::from_mode(0o755)).unwrap();
    let registry = manifest_store::registry(&manifest_store::workspace_base().unwrap()).unwrap();
    let release = Store::new(fx.base.join("bins/ark"), "ark", &registry)
        .unwrap()
        .with_runner(std::sync::Arc::new(SourceHead(commit.clone())))
        .ingest(
            &source,
            &IngestOptions {
                source_commit: Some(commit.clone()),
                tree_clean: Some(true),
                gate_run: Some("fixture".into()),
                ..Default::default()
            },
        )
        .unwrap();
    (commit, release.cid)
}

/// Answers `--version` as an ark built from this commit does.
struct SourceHead(String);
impl Runner for SourceHead {
    fn run(&self, _command: &CommandSpec) -> Result<CommandOutput, Refusal> {
        Ok(CommandOutput {
            success: true,
            stdout: format!("ark fixture\nsource HEAD: {}\n", self.0),
            stderr: String::new(),
        })
    }
}

/// Elect `cid` as the device's `bin:ark` and restart as a follow does that a process under the
/// ark itself asked for: after the asker has exited, by a worker that names no ark of its own.
/// `epr bin land` runs the release for its source commit first, which a copy of whatever ark
/// this device built cannot answer for; the store's own tests cover that refusal.
fn follow_ark(fx: &Fixture, cid: &str) -> Value {
    follow_ark_with(fx, cid, OsStr::new(""))
}

/// [`follow_ark`] by a worker that inherited `inherited` as `ARK_BIN`.
fn follow_ark_with(fx: &Fixture, cid: &str, inherited: &OsStr) -> Value {
    elect_ark(fx, cid);
    let args = restart_after_args(fx, cid);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let restarted = fx.epr_with(&args, &[("ARK_BIN", inherited)]);
    let said = text(&restarted);
    assert_eq!(restarted.status.code(), Some(0), "{said}");
    let mut report: Value = serde_json::from_slice(&restarted.stdout)
        .unwrap_or_else(|e| panic!("stdout is the restart's report ({e}): {said}"));
    assert_eq!(report["to"], cid, "{said}");
    report["said"] = json!(said);
    report
}

/// Make `cid` the device's current `bin:ark`.
fn elect_ark(fx: &Fixture, cid: &str) {
    let store = fx.base.join("bins/ark");
    let link = store.join("current");
    let _ = fs::remove_file(&link);
    symlink(cid, &link).unwrap();
    fs::write(
        store.join("current.json"),
        json!({ "cid": cid }).to_string(),
    )
    .unwrap();
}

/// The restart a follow of `cid` asks for, behind an asker that has exited.
fn restart_after_args(fx: &Fixture, cid: &str) -> Vec<String> {
    let repo = fx.repo.to_str().unwrap();
    [
        "bin",
        "restart-after",
        "--tool",
        "ark",
        "--cid",
        cid,
        "--repo",
        repo,
        "--wait-pid",
        &exited_pid(),
        "--wait-start",
        "1",
    ]
    .map(str::to_owned)
    .to_vec()
}

/// Whether `ark` runs these bytes, from whatever file.
fn runs_bytes_of(ark: u64, path: &Path) -> bool {
    fs::read(format!("/proc/{ark}/exe")).unwrap() == fs::read(path).unwrap()
}

/// Have the resident's berth run `act` in place of its claim under the ark release `release`,
/// with that ark's pid in `$pid`.
fn under_ark(lane: &Lane, release: &str, act: &str) {
    let berth = lane.lsp.join("genesis/agentic/bin/berth");
    let next = berth.with_extension("next");
    fs::write(
        &next,
        format!(
            "#!/bin/sh\nPATH=/usr/bin:/bin\n[ \"$1\" = claim ] || exit 0\npid=$PPID\n\
             while [ \"$pid\" -gt 1 ]; do\n\
             case \"$(readlink /proc/$pid/exe)\" in */{release}/*) {act};; esac\n\
             pid=$(sed 's/.*) . //; s/ .*//' /proc/$pid/stat)\ndone\n\
             [ ! -e \"$0.refuses\" ]\n"
        ),
    )
    .unwrap();
    fs::set_permissions(&next, fs::Permissions::from_mode(0o755)).unwrap();
    exec_settle::settle_exec(&next, &["--exec-probe"]);
    fs::rename(&next, &berth).unwrap();
}

/// The device's ark now runs from a build slot of its own, named by a hand supervise.
fn slot_ark(fx: &Fixture) -> PathBuf {
    let slot = fx.base.join("slot-ark");
    let mut own = fs::read(&fx.ark).unwrap();
    own.extend_from_slice(b"\n# the slot's first build\n");
    fs::write(&slot, own).unwrap();
    fs::set_permissions(&slot, fs::Permissions::from_mode(0o755)).unwrap();
    exec_settle::settle_exec(&slot, &["--version"]);
    supervise_with(fx, slot.as_os_str());
    ready_child(fx, "the resident under the slot's ark");
    slot
}

/// A build replaces the slot's ark with one that exits at once. The test runner is an ELF
/// executable that rejects ark's `--manifest`; /bin/false may be a script, which would be
/// refused before the old ark was stopped.
fn break_ark(slot: &Path) {
    let built = slot.with_extension("next");
    fs::copy(std::env::current_exe().unwrap(), &built).unwrap();
    fs::rename(&built, slot).unwrap();
}

/// `epr device supervise` with `ARK_BIN` as given (empty: unset), and what it said.
fn supervise_with(fx: &Fixture, ark: &OsStr) -> String {
    let output = fx.epr_with(&["device", "supervise"], &[("ARK_BIN", ark)]);
    let said = text(&output);
    assert!(output.status.success(), "{said}");
    said
}

/// A landed ark takes over from the one that landed it, with every child, and stays the device's
/// ark: a later supervise finds it current, and a stop and a start choose it again.
#[test]
fn a_landed_ark_release_takes_over_the_device() {
    let lane = lane(None, None);
    let fx = &lane.fx;
    let (ark1, child1) = ready_child(fx, "the resident under the first ark");
    let (_, release) = next_ark(fx, "next", &fx.ark);

    let record = follow_ark(fx, &release);
    let said = record["said"].as_str().unwrap();
    assert_eq!(record["outcome"], "ready", "{said}");
    assert!(said.contains("the ark runs "), "{said}");
    let (ark2, child2) = ready_child(fx, "the resident under the landed ark");
    assert_eq!(running_release(ark2), release);
    assert!(!alive(ark1) && !alive(child1), "nothing of the old ark");
    assert_eq!(running_release(child2), lane.x, "the child's own release");
    let written = rows(fx);
    assert_eq!(written.len(), 1, "{written:?}");
    assert_eq!(written[0]["outcome"], "ready");
    assert_eq!(written[0]["trigger"], "follow");
    assert_eq!(written[0]["to"], release.as_str());

    let again = supervise_with(fx, OsStr::new(""));
    assert!(again.contains("at current manifest"), "{again}");
    assert_eq!(fx.status()["pid"].as_u64(), Some(ark2));

    fx.ok(&["device", "supervise", "--stop"]);
    let started = supervise_with(fx, OsStr::new(""));
    assert!(
        started.contains("the device's current bin:ark release"),
        "{started}"
    );
    let (ark3, _) = ready_child(fx, "the resident after a stop");
    assert_eq!(running_release(ark3), release);
}

/// A landed ark that does not start leaves the device on the one before it: the row says so, the
/// failed release is not tried again by itself, and the next release is followed.
#[test]
fn an_ark_that_does_not_start_gives_way_to_the_one_before_it() {
    let lane = lane(None, None);
    let fx = &lane.fx;
    // An executable that rejects ark's arguments and exits.
    let (_, broken) = next_ark(fx, "broken", &std::env::current_exe().unwrap());

    let record = follow_ark(fx, &broken);
    let said = record["said"].as_str().unwrap();
    assert_eq!(record["outcome"], "fell-back", "{said}");
    assert!(
        said.contains(&format!(
            "bin:ark {broken} did not come up; the ark that ran before it runs again"
        )),
        "{said}"
    );
    let (ark, _) = ready_child(fx, "the resident under the ark before");
    assert!(runs_bytes_of(ark, &fx.ark));
    let status = fx.status();
    assert_eq!(status["setAside"]["release"], broken.as_str(), "{status}");
    assert!(status["setAside"]["failed"].is_string(), "{status}");
    assert_eq!(rows(fx).last().unwrap()["outcome"], "fell-back");
    assert_eq!(rows(fx).last().unwrap()["to"], broken.as_str());

    let again = supervise_with(fx, OsStr::new(""));
    assert!(again.contains("at current manifest"), "{again}");
    // Nor after a stop: the ark that is known to start is the one that starts.
    fx.ok(&["device", "supervise", "--stop"]);
    let started = supervise_with(fx, OsStr::new(""));
    assert!(started.contains("is set aside"), "{started}");
    ready_child(fx, "the resident after a stop");
    assert!(fx.status()["setAside"]["failed"].is_string());

    let (_, good) = next_ark(fx, "good", &fx.ark);
    let record = follow_ark(fx, &good);
    assert_eq!(record["outcome"], "ready", "{record}");
    let (ark, _) = ready_child(fx, "the resident under the next release");
    assert_eq!(running_release(ark), good);
    assert_eq!(fx.status()["setAside"], Value::Null);
}

/// An ark that runs and brings nothing up is not the device's ark either.
#[test]
fn an_ark_under_which_no_child_gets_ready_gives_way_to_the_one_before_it() {
    let lane = lane(None, Some((4_000, 2_000)));
    let fx = &lane.fx;
    let (_, barren) = next_ark(fx, "barren", &fx.ark);
    // The resident's berth refuses under that release, as `never_serves` refuses an epr's.
    under_ark(&lane, &barren, "exit 1");

    let record = follow_ark(fx, &barren);
    let said = record["said"].as_str().unwrap();
    assert_eq!(record["outcome"], "fell-back", "{said}");
    let (ark, _) = ready_child(fx, "the resident under the ark before");
    assert!(runs_bytes_of(ark, &fx.ark));
    assert_eq!(fx.status()["setAside"]["release"], barren.as_str());
}

/// The way back is one command: a hand supervise that names an ark restarts onto it although
/// everything is current, and the device stays there until `bin:ark` moves again.
#[test]
fn a_hand_supervise_that_names_an_ark_goes_back_to_it() {
    let lane = lane(None, None);
    let fx = &lane.fx;
    let (_, release) = next_ark(fx, "next", &fx.ark);
    follow_ark(fx, &release);
    ready_child(fx, "the resident under the landed ark");

    let said = supervise_with(fx, fx.ark.as_os_str());
    assert!(said.contains("the ark runs"), "{said}");
    let (back, _) = ready_child(fx, "the resident under the named ark");
    assert_eq!(
        fs::read_link(format!("/proc/{back}/exe")).unwrap(),
        fx.ark.canonicalize().unwrap()
    );
    let row = rows(fx).pop().unwrap();
    assert_eq!(
        (&row["trigger"], &row["outcome"]),
        (&json!("hand"), &json!("ready"))
    );
    assert_eq!(fx.status()["setAside"], json!({ "release": release }));

    let again = supervise_with(fx, OsStr::new(""));
    assert!(again.contains("at current manifest"), "{again}");
    // An epr landing restarts the same ark, not the release set aside.
    let (c2, y) = lane.next("y");
    let args = lane.land_args(&y, &c2, &lane.x, &fx.repo);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let landed = fx.epr_with(&args, &[("ARK_BIN", OsStr::new(""))]);
    assert!(landed.status.success(), "{}", text(&landed));
    let (after, child) = ready_child(fx, "the resident on Y");
    assert_ne!(after, back);
    assert_eq!(running_release(child), y);
    assert_eq!(
        fs::read_link(format!("/proc/{after}/exe")).unwrap(),
        fx.ark.canonicalize().unwrap()
    );
    assert_eq!(fx.status()["setAside"]["release"], release.as_str());
}

/// A second child beside the resident, on a stand-in tool, that runs and never gets ready.
fn never_ready_side(fx: &Fixture) {
    brit_is_bash(fx);
    fx.ok(&[
        "device",
        "run",
        "brit",
        "--name",
        "side",
        "--ready-line",
        "never-printed",
        "--",
        "-c",
        "trap 'exit 0' INT TERM; while :; do sleep 1; done",
    ]);
    assert!(fx.ok(&["device", "supervise"]).contains("reloading"));
}

/// A child that was not ready under the ark before says nothing about the new one: the release
/// is judged by the child that was, and stays.
#[test]
fn a_child_that_never_was_ready_is_not_held_against_a_new_ark() {
    let lane = lane(None, None);
    let fx = &lane.fx;
    never_ready_side(fx);
    ready_child(fx, "the resident beside a child that never gets ready");
    let (_, release) = next_ark(fx, "next", &fx.ark);

    let record = follow_ark(fx, &release);
    assert_eq!(record["outcome"], "ready", "{record}");
    let (ark, _) = ready_child(fx, "the resident under the new ark");
    assert_eq!(running_release(ark), release);
    let status = fx.status();
    assert_eq!(
        (&status["setAside"], &status["trial"]),
        (&Value::Null, &Value::Null)
    );
}

/// With no child ready before, a release has nothing to be measured by but itself: it passes by
/// staying up, and the restart says so.
#[test]
fn with_no_child_ready_before_a_new_ark_passes_by_staying_up() {
    let lane = lane(None, None);
    let fx = &lane.fx;
    // Under any ark: the resident's own executable is in the bin store.
    under_ark(&lane, "bins", "sleep 600; exit 1");
    fx.ok(&["device", "supervise", "--stop"]);
    supervise_with(fx, OsStr::new(""));
    let (_, release) = next_ark(fx, "next", &fx.ark);

    let record = follow_ark(fx, &release);
    let said = record["said"].as_str().unwrap();
    assert_eq!(record["outcome"], "ready", "{said}");
    assert!(said.contains("is judged by staying up for"), "{said}");
    let ark = fx.status()["pid"].as_u64().unwrap();
    assert_eq!(running_release(ark), release);
}

/// An ark that dies after it started a child leaves that child running, and a second ark never
/// starts beside it. The child is stopped, and the ark before comes back. The child is known by
/// what the dead ark wrote down of it, so the ark lives for the two seconds that takes.
#[test]
fn an_ark_that_dies_after_starting_a_child_gives_way_to_the_one_before_it() {
    let lane = lane(None, None);
    let fx = &lane.fx;
    let (_, dying) = next_ark(fx, "dying", &fx.ark);
    let left = fx.base.join("left-behind");
    under_ark(
        &lane,
        &dying,
        &format!(
            "echo $PPID >> {}; sleep 2; kill -9 $pid; sleep 60; exit 1",
            left.display()
        ),
    );

    let record = follow_ark(fx, &dying);
    let said = record["said"].as_str().unwrap();
    assert_eq!(record["outcome"], "fell-back", "{said}");
    let (ark, child) = ready_child(fx, "the resident under the ark before");
    assert!(runs_bytes_of(ark, &fx.ark));
    let orphan: u64 = fs::read_to_string(left).unwrap().trim().parse().unwrap();
    assert!(orphan != child && !alive(orphan), "{said}");
    assert!(
        said.contains(&format!("stopping peer (pid {orphan})")),
        "{said}"
    );
}

/// The wait can last minutes. Another restart, or a supervise at arrival, has its turn meanwhile.
#[test]
fn the_wait_for_a_new_ark_holds_no_lock() {
    let lane = lane(None, Some((12_000, 4_000)));
    let fx = &lane.fx;
    let (_, barren) = next_ark(fx, "barren", &fx.ark);
    // Alive and never ready, so the wait lasts as long as the budget.
    under_ark(&lane, &barren, "sleep 60; exit 1");
    elect_ark(fx, &barren);
    let mut restarter = spawn_epr(
        fx,
        &restart_after_args(fx, &barren),
        &[("ARK_BIN", OsStr::new(""))],
    );
    wait_for("the release to run", || {
        let status = fx.status();
        let ark = status["ark"].as_str()?.contains(&barren);
        (status["running"] == true && ark).then_some(status)
    });
    // The turn is given up once the ark is copied and written down, which a busy host stretches.
    let begun = Instant::now();
    let free = loop {
        let free = locks_free(&[fx.data_root().join("restart.lock")]);
        if free.is_ok() || begun.elapsed() > Duration::from_secs(15) {
            break free;
        }
        thread::sleep(Duration::from_millis(100));
    };
    let waiting = restarter.try_wait().unwrap().is_none();
    restarter.wait().unwrap();
    assert!(
        free.is_ok() && waiting,
        "{free:?}, still waiting: {waiting}"
    );
}

/// The restart may end at any point of the wait (a closed terminal, a time limit). The release
/// it started keeps running, unjudged and written down as such, and the next supervise judges
/// it and goes back.
#[test]
fn a_restarter_killed_during_the_wait_leaves_the_way_back() {
    let lane = lane(None, Some((12_000, 4_000)));
    let fx = &lane.fx;
    let (_, barren) = next_ark(fx, "barren", &fx.ark);
    // Alive and never ready, so the wait lasts as long as the budget.
    under_ark(&lane, &barren, "sleep 60; exit 1");
    elect_ark(fx, &barren);
    let mut restarter = spawn_epr(
        fx,
        &restart_after_args(fx, &barren),
        &[("ARK_BIN", OsStr::new(""))],
    );
    let status = wait_for("the release to run", || {
        let status = fx.status();
        let ark = status["ark"].as_str()?.contains(&barren);
        (status["running"] == true && ark).then_some(status)
    });
    let trial = status["pid"].as_u64().unwrap();
    // The wait has begun.
    thread::sleep(Duration::from_millis(1_000));
    assert!(restarter.try_wait().unwrap().is_none());
    restarter.kill().unwrap();
    restarter.wait().unwrap();
    assert!(alive(trial), "the ark outlives the act that started it");

    let output = fx.epr_with(&["device", "supervise"], &[("ARK_BIN", OsStr::new(""))]);
    let said = text(&output);
    assert_eq!(output.status.code(), Some(1), "{said}");
    let (ark, _) = ready_child(fx, "the resident under the ark before");
    assert!(runs_bytes_of(ark, &fx.ark), "{said}");
    assert_eq!(fx.status()["setAside"]["release"], barren.as_str());
    let row = rows(fx).pop().unwrap();
    assert_eq!(
        (&row["outcome"], &row["to"]),
        (&json!("fell-back"), &json!(barren))
    );
}

/// The restart may also end between starting an ark and writing it down. That ark is known by
/// what the record says was about to start, so the device is not left refusing it.
#[test]
fn an_ark_started_and_never_recorded_is_found_again() {
    let lane = lane(None, None);
    let fx = &lane.fx;
    let (_, release) = next_ark(fx, "next", &fx.ark);
    elect_ark(fx, &release);
    fx.ok(&["device", "supervise", "--stop"]);
    let root = fx.data_root();
    let record = root.join("supervise.json");
    let ark = fx.base.join("bins/ark").join(&release).join("ark");
    let mut written: Value = serde_json::from_slice(&fs::read(&record).unwrap()).unwrap();
    written["starting"] = json!(ark);
    fs::write(&record, written.to_string()).unwrap();
    let mut stray = Command::new(&ark)
        .arg("run")
        .arg("--manifest")
        .arg(root.join("manifest.json"))
        .arg("--berth")
        .arg(root.join("berth.json"))
        .env("EPR_BIN_TOOLS", root.join("manifest.json"))
        .env("BIN_STORE", fx.base.join("bins"))
        .current_dir(&root)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    thread::sleep(Duration::from_secs(2));
    // Its parent is this test; it is reaped as it ends, as init would.
    let reaped = thread::spawn(move || stray.wait());

    let said = supervise_with(fx, OsStr::new(""));
    assert!(said.contains("ended before recording it"), "{said}");
    reaped.join().unwrap().unwrap();
    let (ark, _) = ready_child(fx, "the resident under the release");
    assert_eq!(running_release(ark), release);
}

/// The file an ark was started from is not the way back: a build in the same slot, or the
/// launcher installed over it, may have replaced it by the time the new release fails.
#[test]
fn the_way_back_is_the_old_arks_own_bytes() {
    let lane = lane(None, None);
    let fx = &lane.fx;
    let slot = slot_ark(fx);
    let own = fs::read(&slot).unwrap();

    let (_, broken) = next_ark(fx, "broken", &std::env::current_exe().unwrap());
    break_ark(&slot);

    let record = follow_ark(fx, &broken);
    assert_eq!(record["outcome"], "fell-back", "{record}");
    let (ark, _) = ready_child(fx, "the resident under the ark before");
    assert!(fs::read(format!("/proc/{ark}/exe")).unwrap() == own);
}

/// A release that failed is named as such even when the ark before cannot get the child ready
/// again either: the row never says that the old ark was tried.
#[test]
fn a_failed_release_is_named_although_the_ark_before_brings_nothing_up_either() {
    let lane = lane(None, Some((4_000, 2_000)));
    let fx = &lane.fx;
    let (_, barren) = next_ark(fx, "barren", &fx.ark);
    under_ark(&lane, &barren, ": > \"$0.refuses\"; exit 1");

    let record = follow_ark(fx, &barren);
    assert_eq!(record["outcome"], "fell-back", "{record}");
    let row = rows(fx).pop().unwrap();
    assert_eq!(
        (&row["outcome"], &row["to"]),
        (&json!("fell-back"), &json!(barren))
    );
    let reason = row["reason"].as_str().unwrap();
    assert!(reason.contains("under the ark before it"), "{reason}");
}

/// A landing whose environment happens to carry `ARK_BIN` follows the landed release all the
/// same: only a supervise run by hand names an ark.
#[test]
fn a_landing_that_inherited_ark_bin_still_follows_the_release() {
    let lane = lane(None, None);
    let fx = &lane.fx;
    let (_, release) = next_ark(fx, "next", &fx.ark);
    let record = follow_ark_with(fx, &release, fx.ark.as_os_str());
    let said = record["said"].as_str().unwrap();
    assert_eq!(record["outcome"], "ready", "{said}");
    assert!(said.contains("ignored"), "{said}");
    let (ark, _) = ready_child(fx, "the resident under the landed ark");
    assert_eq!(running_release(ark), release);
}

/// The ark that came back may be a release the store no longer needs. Collecting the store
/// while the device is stopped takes nothing from it.
#[test]
fn the_ark_that_came_back_survives_a_collection_of_the_store() {
    let lane = lane(None, None);
    let fx = &lane.fx;
    let (_, good) = next_ark(fx, "good", &fx.ark);
    assert_eq!(follow_ark(fx, &good)["outcome"], "ready");
    let own = fs::read(fx.base.join("bins/ark").join(&good).join("ark")).unwrap();
    let broken = std::env::current_exe().unwrap();
    let (_, first) = next_ark(fx, "first", &broken);
    assert_eq!(follow_ark(fx, &first)["outcome"], "fell-back");
    let (_, second) = next_ark(fx, "second", &broken);
    assert_eq!(follow_ark(fx, &second)["outcome"], "fell-back");
    fx.ok(&["device", "supervise", "--stop"]);

    let registry = manifest_store::registry(&manifest_store::workspace_base().unwrap()).unwrap();
    let later = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
        + 60 * 24 * 3600;
    let collected = Store::new(fx.base.join("bins/ark"), "ark", &registry)
        .unwrap()
        .gc(&fx.base.join("proc"), Some(later))
        .unwrap();
    assert!(
        collected["removed"].to_string().contains(&good),
        "{collected}"
    );

    supervise_with(fx, OsStr::new(""));
    let (ark, _) = ready_child(fx, "the resident after the collection");
    assert!(fs::read(format!("/proc/{ark}/exe")).unwrap() == own);
}

/// A second child beside the resident, on a stand-in tool, that takes `stop` to end when it is
/// asked to. The resident has gone by then, and the ark is still stopping.
fn slow_to_stop_side(fx: &Fixture, stop: &str) {
    brit_is_bash(fx);
    let script =
        format!("trap '{stop}; exit 0' INT TERM; echo side is up; while :; do sleep 0.2; done");
    fx.ok(&[
        "device",
        "run",
        "brit",
        "--name",
        "side",
        "--ready-line",
        "side is up",
        "--",
        "-c",
        &script,
    ]);
    assert!(fx.ok(&["device", "supervise"]).contains("reloading"));
    both_ready(fx, "the resident and the side child");
}

/// The ark that runs both the resident and the side child, ready.
fn both_ready(fx: &Fixture, what: &str) -> u64 {
    wait_for(what, || {
        let status = fx.status();
        let rows = status["processes"].as_array()?;
        (status["running"] == true && rows.len() == 2 && rows.iter().all(|p| p["ready"] == true))
            .then(|| status["pid"].clone())
    })
    .as_u64()
    .unwrap()
}

/// Kill a restart onto `release` while the ark it asked to stop waits for its last child.
fn cut_off_during_the_stop(fx: &Fixture, release: &str) -> u64 {
    let ark = fx.status()["pid"].as_u64().unwrap();
    elect_ark(fx, release);
    let mut restarter = spawn_epr(
        fx,
        &restart_after_args(fx, release),
        &[("ARK_BIN", OsStr::new(""))],
    );
    wait_for("the resident to stop", || {
        let status = fx.status();
        let rows = status["processes"].as_array()?;
        let peer = rows.iter().find(|p| p["name"] == "peer")?;
        (peer["ready"] != true).then_some(Value::Null)
    });
    restarter.kill().unwrap();
    restarter.wait().unwrap();
    assert!(alive(ark), "cut off during the stop, not after it");
    ark
}

fn wait_until_gone(ark: u64) {
    wait_for("the ark to end", || (!alive(ark)).then_some(Value::Null));
}

fn supervise_record(fx: &Fixture) -> Value {
    serde_json::from_slice(&fs::read(fx.data_root().join("supervise.json")).unwrap()).unwrap()
}

/// One arrival of this device, as its session hook runs it.
fn arrive(fx: &Fixture) -> String {
    let args = ["device", "arrive", "--worker", "--root"].map(str::to_owned);
    let args: Vec<String> = args
        .into_iter()
        .chain([fx.repo.display().to_string()])
        .collect();
    let arrived = spawn_epr(fx, &args, &[("ARK_BIN", OsStr::new(""))]);
    text(&arrived.wait_with_output().unwrap())
}

/// A start refused before any ark ran says nothing about the release it was to start. With the
/// refusal's cause gone, the release runs.
#[test]
fn a_release_that_was_never_started_is_not_given_up_on() {
    let lane = lane(None, None);
    let fx = &lane.fx;
    let (ark, child) = ready_child(fx, "the resident under the first ark");
    let (_, release) = next_ark(fx, "next", &fx.ark);
    elect_ark(fx, &release);
    let kill = |pid: u64| {
        let sent = Command::new("kill").args(["-9", &pid.to_string()]).status();
        assert!(sent.unwrap().success());
        wait_until_gone(pid);
    };
    kill(ark);
    assert!(alive(child), "the child outlives an ark killed hard");

    let refused = fx.epr_with(&["device", "supervise"], &[("ARK_BIN", OsStr::new(""))]);
    let said = text(&refused);
    assert!(!refused.status.success(), "{said}");
    assert!(said.contains("from an earlier ark still runs"), "{said}");
    kill(child);

    supervise_with(fx, OsStr::new(""));
    let (ark, _) = ready_child(fx, "the resident under the release");
    assert_eq!(running_release(ark), release, "{said}");
    assert_eq!(fx.status()["setAside"], Value::Null);
}

/// An ark that is stopping has cleared the children that already ended. A second restart that
/// finds it so still judges the release by every child that ran before the first ask.
#[test]
fn a_restart_cut_off_during_the_stop_does_not_shorten_what_the_release_is_judged_by() {
    let lane = lane(None, Some((4_000, 2_000)));
    let fx = &lane.fx;
    slow_to_stop_side(fx, "sleep 15");
    let (_, barren) = next_ark(fx, "barren", &fx.ark);
    // The resident never comes up under that release; the side child does.
    under_ark(&lane, &barren, "sleep 60; exit 1");
    cut_off_during_the_stop(fx, &barren);

    let output = fx.epr_with(&["device", "supervise"], &[("ARK_BIN", OsStr::new(""))]);
    let said = text(&output);
    assert_eq!(output.status.code(), Some(1), "{said}");
    let ark = both_ready(fx, "both children under the ark before");
    assert!(runs_bytes_of(ark, &fx.ark), "{said}");
    assert_eq!(fx.status()["setAside"]["release"], barren.as_str());
}

/// A restart that ends after the stop leaves no ark. Arrival finishes it, and so does a landing.
/// After a person's stop neither starts anything.
#[test]
fn a_restart_cut_off_after_the_stop_is_finished_and_a_persons_stop_is_not() {
    let lane = lane(None, None);
    let fx = &lane.fx;
    slow_to_stop_side(fx, "sleep 4");
    let (_, first) = next_ark(fx, "first", &fx.ark);
    wait_until_gone(cut_off_during_the_stop(fx, &first));
    fx.ok(&["device", "supervise", "--stop"]);
    let said = arrive(fx);
    assert_eq!(fx.status()["running"], false, "{said}");
    let said = follow_ark_quietly(fx, &first);
    assert_eq!(fx.status()["running"], false, "{said}");
    supervise_with(fx, OsStr::new(""));
    let ark = both_ready(fx, "both children under the first release");
    assert_eq!(running_release(ark), first);

    let (_, second) = next_ark(fx, "second", &fx.ark);
    wait_until_gone(cut_off_during_the_stop(fx, &second));
    let said = arrive(fx);
    assert_eq!(fx.status()["running"], true, "{said}");
    let ark = both_ready(fx, "both children under the second release");
    assert_eq!(running_release(ark), second, "{said}");

    let (_, third) = next_ark(fx, "third", &fx.ark);
    wait_until_gone(cut_off_during_the_stop(fx, &third));
    let said = follow_ark_quietly(fx, &third);
    assert_eq!(fx.status()["running"], true, "{said}");
    let ark = both_ready(fx, "both children under the third release");
    assert_eq!(running_release(ark), third, "{said}");
}

/// The restart a landing of `cid` asks for, which may have nothing of its own to report.
fn follow_ark_quietly(fx: &Fixture, cid: &str) -> String {
    let landed = spawn_epr(
        fx,
        &restart_after_args(fx, cid),
        &[("ARK_BIN", OsStr::new(""))],
    );
    text(&landed.wait_with_output().unwrap())
}

/// The same when the restart ends while it goes back: the release is written down as failed and
/// no ark runs. Arrival starts the ark before it.
#[test]
fn a_way_back_cut_off_after_the_stop_is_finished_by_arrival() {
    let lane = lane(None, Some((4_000, 2_000)));
    let fx = &lane.fx;
    slow_to_stop_side(fx, "sleep 4");
    let (_, barren) = next_ark(fx, "barren", &fx.ark);
    under_ark(&lane, &barren, "sleep 60; exit 1");
    elect_ark(fx, &barren);
    let mut restarter = spawn_epr(
        fx,
        &restart_after_args(fx, &barren),
        &[("ARK_BIN", OsStr::new(""))],
    );
    wait_for("the release to be given up on", || {
        supervise_record(fx)["trial"]["failed"]
            .is_string()
            .then_some(Value::Null)
    });
    let ark = fx.status()["pid"].as_u64().unwrap();
    restarter.kill().unwrap();
    restarter.wait().unwrap();
    // Cut off just before or just after it asked the failed ark to stop; it ends either way.
    let _ = Command::new("kill")
        .args(["-INT", &ark.to_string()])
        .status();
    wait_until_gone(ark);

    let said = arrive(fx);
    assert_eq!(fx.status()["running"], true, "{said}");
    let ark = both_ready(fx, "both children under the ark before");
    assert!(runs_bytes_of(ark, &fx.ark), "{said}");
    assert_eq!(fx.status()["setAside"]["release"], barren.as_str());
}

/// A person's stop while a release is on trial says nothing about the release: the waiting
/// restart starts nothing, and the next supervise tries the release again.
#[test]
fn a_persons_stop_during_a_trial_stays_a_stop() {
    let lane = lane(None, Some((12_000, 4_000)));
    let fx = &lane.fx;
    let (_, slow) = next_ark(fx, "slow", &fx.ark);
    under_ark(&lane, &slow, "sleep 60; exit 1");
    elect_ark(fx, &slow);
    let mut restarter = spawn_epr(
        fx,
        &restart_after_args(fx, &slow),
        &[("ARK_BIN", OsStr::new(""))],
    );
    wait_for("the release to run", || {
        let status = fx.status();
        let ark = status["ark"].as_str()?.contains(&slow);
        (status["running"] == true && ark).then_some(status)
    });
    fx.ok(&["device", "supervise", "--stop"]);
    restarter.wait().unwrap();
    let status = fx.status();
    assert_eq!(
        (&status["running"], &status["setAside"]),
        (&json!(false), &Value::Null)
    );
    assert!(rows(fx).iter().all(|row| row["outcome"] != "fell-back"));

    under_ark(&lane, &slow, "true");
    supervise_with(fx, OsStr::new(""));
    let (ark, _) = ready_child(fx, "the resident under the release");
    assert_eq!(running_release(ark), slow);
}

/// Declares, and has the running ark take, that it restarts the resident however often it dies.
/// By default ark gives up on it after three deaths and, with no other child, ends by itself: a
/// story that asks whether ark was stopped must not meet that end.
fn never_give_up(fx: &Fixture) {
    let mut base: Value =
        serde_json::from_str(&fx.ok(&["device", "show", "--render", "manifest"])).unwrap();
    let policy = &mut base["processes"][0]["policy"];
    policy["same_cause_limit"] = json!(1_000);
    policy["intensity"]["max_deaths"] = json!(1_000);
    base.as_object_mut().unwrap().remove("supersedes");
    let path = fx.base.join("base-never-give-up.json");
    fs::write(&path, base.to_string()).unwrap();
    fx.ok(&["device", "apply", "--base", path.to_str().unwrap()]);
    // The running ark takes a moved declaration from a hand supervise only.
    fx.ok(&["device", "supervise"]);
    ready_child(fx, "the resident under the declaration that never gives up");
}

/// Two restarts may wait for one release. When the other one accepted it, this one leaves it
/// alone whatever it saw.
#[test]
fn a_release_accepted_by_another_run_is_not_stopped() {
    let lane = lane(None, Some((4_000, 2_000)));
    let fx = &lane.fx;
    never_give_up(fx);
    let (_, release) = next_ark(fx, "next", &fx.ark);
    // The resident does not come up in this run's time.
    under_ark(&lane, &release, "sleep 60; exit 1");
    elect_ark(fx, &release);
    let mut restarter = spawn_epr(
        fx,
        &restart_after_args(fx, &release),
        &[("ARK_BIN", OsStr::new(""))],
    );
    let status = wait_for("the release to run", || {
        let status = fx.status();
        let kept = supervise_record(fx)["kept"].as_str()?.to_owned();
        let ark = status["ark"].as_str()?.contains(&release);
        (status["running"] == true && ark && !kept.is_empty()).then_some(status)
    });
    let ark = status["pid"].as_u64().unwrap();
    let mut record = supervise_record(fx);
    assert!(record["trial"]["failed"].is_null(), "{record}");
    record.as_object_mut().unwrap().remove("trial").unwrap();
    fs::write(fx.data_root().join("supervise.json"), record.to_string()).unwrap();

    restarter.wait().unwrap();
    assert_eq!(fx.status()["pid"].as_u64(), Some(ark));
    assert!(alive(ark));
    assert!(rows(fx).iter().all(|row| row["outcome"] != "fell-back"));
}

/// Without a copy of the ark that runs there is no way back, so another ark does not start and
/// the one that runs is not stopped.
#[test]
fn an_ark_that_cannot_be_kept_is_not_stopped_for_another() {
    let lane = lane(None, None);
    let fx = &lane.fx;
    let (ark, _) = ready_child(fx, "the resident under the first ark");
    let mut record = supervise_record(fx);
    record.as_object_mut().unwrap().remove("kept").unwrap();
    fs::write(fx.data_root().join("supervise.json"), record.to_string()).unwrap();
    let kept = fx.data_root().join("kept-arks");
    fs::remove_dir_all(&kept).unwrap();
    // No copy can be written below a file.
    fs::write(&kept, "").unwrap();
    let (_, release) = next_ark(fx, "next", &fx.ark);

    let landed = follow_ark(fx, &release);
    assert_eq!(landed["outcome"], "skipped", "{landed}");
    assert!(
        landed["said"]
            .as_str()
            .unwrap()
            .contains("nothing was stopped"),
        "{landed}"
    );
    let by_hand = fx.epr_with(&["device", "supervise"], &[("ARK_BIN", OsStr::new(""))]);
    assert!(!by_hand.status.success(), "{}", text(&by_hand));
    assert_eq!(fx.status()["pid"].as_u64(), Some(ark));
}

/// An installed release whose file was damaged is refused and never runs: the copy kept of it
/// brings the device up, and the refusal is said.
#[test]
fn a_damaged_release_never_runs_and_its_kept_copy_does() {
    let lane = lane(None, None);
    let fx = &lane.fx;
    let (_, release) = next_ark(fx, "next", &fx.ark);
    follow_ark(fx, &release);
    ready_child(fx, "the resident under the landed ark");
    fx.ok(&["device", "supervise", "--stop"]);
    let installed = fx.base.join("bins/ark").join(&release).join("ark");
    let own = fs::read(&installed).unwrap();
    let marker = fx.base.join("damaged-ark-ran");
    fs::set_permissions(&installed, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(
        &installed,
        format!("#!/bin/sh\n: > {}\nsleep 60\n", marker.display()),
    )
    .unwrap();

    let supervised = fx.epr_with(&["device", "supervise"], &[("ARK_BIN", OsStr::new(""))]);
    let said = text(&supervised);
    assert!(!marker.exists(), "{said}");
    assert!(supervised.status.success(), "{said}");
    assert!(said.contains("release is refused"), "{said}");
    let (ark, _) = ready_child(fx, "the resident under the kept copy");
    assert!(fs::read(format!("/proc/{ark}/exe")).unwrap() == own);
    assert!(!marker.exists(), "{said}");
}
