//! Native arrival and trust acceptance: no live key, roster, launcher, or other worktree is touched.
use serde_json::{json, Value};
use std::{
    fs,
    path::Path,
    process::{Command, Output},
    time::{Duration, Instant},
};

/// The forecast budget the two `--would` timing tests set. One deadline covers the changed-file
/// read (a `bash` + `git` child) and gate selection, so 100 ms was too small: on a loaded CI pod
/// the changed-file read alone outran it and the forecast stopped before the gate selection these
/// tests assert on (eprfs builds 264 and 271). 1000 ms still lies far under the 10 s that the
/// stalled input and the slow fake gate-runner each take.
const WOULD_TIMEOUT_MS: u64 = 1000;

/// How much the stalled forecast may add to an ordinary `device status`. The budget is 1 s and
/// the stalled input holds for 10 s, so any bound well under 10 s shows the forecast stopped at
/// its deadline. The bound was 2 s until a device at load 20, running three cargo jobs, added
/// 2.030 s (2026-12-20: ordinary 2.888 s, forecast 4.918 s): each side of the subtraction is a
/// whole process run, and on a loaded device two such runs differ by more than a second.
const WOULD_STALL_OVERHEAD_BOUND: Duration = Duration::from_secs(5);

/// The budget as the forecast names it.
fn would_label() -> String {
    if WOULD_TIMEOUT_MS.is_multiple_of(1000) {
        format!("{}s", WOULD_TIMEOUT_MS / 1000)
    } else {
        format!("{WOULD_TIMEOUT_MS}ms")
    }
}

fn epr(base: &Path, args: &[&str]) -> Output {
    epr_with_env(base, args, &[])
}

fn epr_with_env(base: &Path, args: &[&str], extra_env: &[(&str, &str)]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_epr"));
    command
        .args(args)
        .current_dir(base.join("repo"))
        .env("HOME", base)
        .env("XDG_CONFIG_HOME", base.join("config"))
        .env("XDG_CACHE_HOME", base.join("cache-home"))
        .env("ELOHIM_DEVICE_KEY_FILE", base.join("device/seed"))
        .env("EPR_BIN_TOOLS", base.join("registry.json"))
        .env("BIN_STORE", base.join("store"))
        .env("CARGO_TARGET_POOL_ROOT", base.join("cargo-pool"))
        .env("EPR_UNDER_TEST", "1")
        .env_remove("EPR_WOULD_TIMEOUT_MS")
        .env("EPR_PROC_ROOT", base.join("proc"))
        // The limit chain is sensed under this root: its proc/ and sys/fs/cgroup/ are the fixture's.
        .env("EPR_HOST_ROOT", base)
        .env_remove("ELOHIM_SESSION_OWNER_PID")
        .env_remove("EPR_SESSION_LAZY")
        .env("EPR_STORE", base.join("store/epr"))
        .env("BRIT_STORE", base.join("store/brit"))
        .env("EPR_BIN", env!("CARGO_BIN_EXE_epr"))
        .env("BRIT_BIN", env!("CARGO_BIN_EXE_epr"))
        .env("CLAUDE_CONFIG_DIR", base.join("berth-config"))
        // An arrival remembers its sysroot here, never in this host's real state directory.
        .env("ELOHIM_STATE_DIR", base.join("state"))
        .env("BIN_STORE_SKIP_TOOLS", "epr,brit")
        .env("ELOHIM_SESSION_ID", "arrival-test")
        .env(
            "PATH",
            std::env::join_paths([
                base.join("test-bin"),
                "/usr/local/bin".into(),
                "/usr/bin".into(),
                "/bin".into(),
            ])
            .unwrap(),
        )
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_COUNT", "0")
        // `git -c safe.directory=*` reaches children through this; the fixture owns its trust.
        .env_remove("GIT_CONFIG_PARAMETERS")
        .env("GIT_TEST_ASSUME_DIFFERENT_OWNER", "1");
    for (name, value) in extra_env {
        command.env(name, value);
    }
    command.output().unwrap()
}

const PUSH_CHANGED_FILES: &str =
    include_str!("../../../../genesis/orchestrator/push-changed-files.sh");

fn install_push_changed_files(base: &Path) {
    // Expose only the Node executable the forecast needs on the fixture's restricted PATH.
    let node = Command::new("node")
        .args(["-p", "process.execPath"])
        .output()
        .expect("node runs");
    assert!(node.status.success());
    let bin = base.join("test-bin");
    fs::create_dir(&bin).unwrap();
    std::os::unix::fs::symlink(
        String::from_utf8(node.stdout).unwrap().trim_end(),
        bin.join("node"),
    )
    .unwrap();
    let orchestrator = base.join("repo/genesis/orchestrator");
    fs::create_dir_all(&orchestrator).unwrap();
    fs::write(
        orchestrator.join("push-changed-files.sh"),
        PUSH_CHANGED_FILES,
    )
    .unwrap();
}
/// A user-scope cgroup chain under `base`: the scope caps memory at 1 MiB and cpu at one core,
/// and the user slice caps pids at 500, all tighter than the 4 MiB, two-core machine.
fn write_cgroup_fixture(base: &Path) {
    let leaf = "user.slice/user-1000.slice/work.scope";
    fs::create_dir_all(base.join("proc/self")).unwrap();
    fs::write(base.join("proc/self/cgroup"), format!("0::/{leaf}\n")).unwrap();
    let cgroup = base.join("sys/fs/cgroup");
    fs::create_dir_all(cgroup.join(leaf)).unwrap();
    fs::write(cgroup.join("cgroup.controllers"), "cpu memory pids\n").unwrap();
    for (level, memory, cpu, pids) in [
        ("user.slice", "max", "max 100000", "max"),
        ("user.slice/user-1000.slice", "max", "max 100000", "500"),
        (leaf, "1048576", "100000 100000", "max"),
    ] {
        let dir = cgroup.join(level);
        for (name, text) in [
            ("cgroup.controllers", "cpu memory pids"),
            ("memory.max", memory),
            ("memory.high", "max"),
            ("cpu.max", cpu),
            ("pids.max", pids),
        ] {
            fs::write(dir.join(name), format!("{text}\n")).unwrap();
        }
    }
}

fn fixture() -> tempfile::TempDir {
    let temp = tempfile::tempdir().unwrap();
    fs::create_dir(temp.path().join("repo")).unwrap();
    fs::create_dir(temp.path().join("cargo-pool")).unwrap();
    fs::create_dir(temp.path().join("proc")).unwrap();
    fs::write(
        temp.path().join("proc/cpuinfo"),
        "processor: 0\nprocessor: 1\n",
    )
    .unwrap();
    fs::write(temp.path().join("proc/meminfo"), "MemTotal: 4096 kB\n").unwrap();
    write_cgroup_fixture(temp.path());
    assert!(Command::new("git")
        .args(["init", "-q"])
        .current_dir(temp.path().join("repo"))
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .status()
        .unwrap()
        .success());
    let registry = json!({"version":1,"tools":{
        "epr":{"bins":["epr"],"candidateEnv":{"epr":["EPR_BIN"]},
            "source":{"publishedRef":["refs/heads/dev","refs/remotes/origin/dev"]}},
        "brit":{"bins":["brit"],"candidateEnv":{"brit":["BRIT_BIN"]}}
    }});
    fs::write(temp.path().join("registry.json"), registry.to_string()).unwrap();
    temp
}
fn checks(base: &Path) -> (Output, Vec<Value>) {
    let output = epr(base, &["device", "status", "--json"]);
    let checks = serde_json::from_slice(&output.stdout).unwrap();
    (output, checks)
}
#[test]
fn declared_trust_cures_ownership_for_exact_checkout_only() {
    let temp = fixture();
    let base = temp.path();
    let (_, before) = checks(base);
    assert_eq!(before[7]["state"], "refused");
    let result = epr(base, &["device", "trust", "."]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(epr(base, &["device", "trust", "."]).status.success());
    let trusted = fs::read_to_string(base.join("device/trusted-checkouts")).unwrap();
    assert_eq!(
        trusted.lines().collect::<Vec<_>>(),
        [base.join("repo").canonicalize().unwrap().to_str().unwrap()]
    );
    assert!(
        !base.join("device/seed").exists(),
        "trust must never mint a key"
    );
    let (_, after) = checks(base);
    assert_eq!(after[7]["state"], "ok");
    fs::create_dir(base.join("repo/nested")).unwrap();
    assert!(Command::new("git")
        .args(["init", "-q"])
        .current_dir(base.join("repo/nested"))
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .status()
        .unwrap()
        .success());
    let output = epr(base, &["device", "status", "--json", "--root", "nested"]);
    let nested: Vec<Value> = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        nested[7]["state"], "refused",
        "parent trust must not confer nested trust"
    );
}
#[test]
fn status_keeps_dependency_order_and_does_not_mint_a_key() {
    let temp = fixture();
    let (output, checks) = checks(temp.path());
    assert_eq!(output.status.code(), Some(1));
    let names: Vec<_> = checks.iter().map(|c| c["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        [
            "epr binary",
            "brit binary",
            "device key",
            "roster bound",
            "embed model",
            "fold attested",
            "berth moored",
            "repository trusted",
            "peer daemon",
            "peer rules",
            "sibling exchange",
            "device supervisor",
            "rust toolchain",
            "node version",
            "sysroot",
            "git hooks",
            "brit trust",
            "object packs",
            "device layout",
            "device capacity",
            "deferred feedback",
            "feedback recorder",
            "updates",
            "next step"
        ]
    );
    // A status read runs no probe: with nothing recorded, the sysroot is not yet observed.
    assert_eq!(checks[14]["state"], "unknown");
    assert!(checks[14]["detail"]
        .as_str()
        .unwrap()
        .starts_with("not yet observed; an arrival records it"));
    assert_eq!(checks[14]["cure"], "epr device arrive");
    // No serve lock is held: siblings read this device as silent.
    assert_eq!(checks[8]["state"], "degraded");
    assert!(checks[8]["detail"].as_str().unwrap().contains("silent"));
    assert_eq!(checks[9]["state"], "unknown");
    // No device stands here, so there is no sibling to exchange with; never a refusal.
    assert_eq!(checks[10]["state"], "degraded");
    assert!(checks[10]["detail"]
        .as_str()
        .unwrap()
        .contains("stands on no roster"));
    // The fixture pins no toolchain, and declares no Node version and no governed hooks.
    assert_eq!(checks[12]["state"], "ok");
    assert_eq!(checks[13]["state"], "ok");
    assert_eq!(
        checks[13]["detail"],
        "this checkout declares no Node version"
    );
    assert_eq!(checks[15]["state"], "ok");
    assert_eq!(checks[2]["state"], "refused");
    assert_eq!(checks[4]["state"], "degraded");
    assert_eq!(checks[5]["state"], "degraded");
    assert_eq!(checks[6]["state"], "degraded");
    // The committed base declares no process: nothing to supervise is not a lack.
    assert_eq!(checks[11]["state"], "ok");
    assert!(checks[11]["cure"].is_null());
    let capacity = &checks[19];
    assert_eq!(capacity["state"], "ok");
    assert_eq!(capacity["capacity"]["cargoPoolPresent"], true);
    assert!(capacity["capacity"]["cargoPoolFreeBytes"].is_u64());
    // Admission reads the governing limits; the machine's own numbers stay visible as hard.
    assert_eq!(capacity["capacity"]["cores"], 1);
    assert_eq!(capacity["capacity"]["memoryBytes"], 1_048_576);
    let limits = &capacity["capacity"]["limits"];
    assert_eq!(limits["hard"]["memoryBytes"], 4096 * 1024);
    assert_eq!(limits["hard"]["cores"], 2);
    assert_eq!(
        limits["governing"]["memory"]["level"],
        "service-manager-scope"
    );
    assert_eq!(limits["governing"]["cpuMillis"]["value"], 1000);
    assert_eq!(limits["governing"]["pids"]["value"], 500);
    assert_eq!(
        limits["governing"]["pids"]["level"],
        "service-manager-slice"
    );
    assert_eq!(limits["boundaryCount"], 3);
    assert!(capacity["detail"]
        .as_str()
        .unwrap()
        .contains("pool present"));
    // A device that never looked says so, and does not claim to be up to date.
    assert_eq!(checks[22]["state"], "unknown");
    assert!(checks[22]["detail"]
        .as_str()
        .unwrap()
        .contains("not looked"));
    // The last line repeats the first owed ceremony cure, and never refuses.
    let next = checks.last().unwrap();
    assert_ne!(next["state"], "refused");
    let owed = [
        "epr binary",
        "device key",
        "roster bound",
        "peer daemon",
        "sibling exchange",
    ]
    .iter()
    .filter_map(|name| checks.iter().find(|c| c["name"] == *name))
    .find(|c| c["state"] != "ok" && !c["cure"].is_null())
    .unwrap();
    assert_eq!(next["detail"], owed["name"]);
    assert_eq!(next["cure"], owed["cure"]);
    assert!(!temp.path().join("device/seed").exists());
}

#[test]
fn only_an_explicit_non_builder_makes_a_missing_pin_ok() {
    let temp = fixture();
    let base = temp.path();
    first_device(base);
    let policy = base.join("repo/genesis/agentic/pool-policy.json");
    fs::create_dir_all(policy.parent().unwrap()).unwrap();
    fs::write(
        policy,
        r#"{"cargo_env_overrides":{"*":{"RUSTUP_TOOLCHAIN":"99.0.0"}}}"#,
    )
    .unwrap();
    let rust = |base: &Path| {
        checks(base)
            .1
            .into_iter()
            .find(|check| check["name"] == "rust toolchain")
            .unwrap()
    };
    assert_eq!(rust(base)["state"], "degraded", "undeclared stays degraded");
    let builder = epr(
        base,
        &[
            "device",
            "build-role",
            "builder",
            "--until",
            "2099-01-01T00:00:00Z",
        ],
    );
    assert!(
        builder.status.success(),
        "{}",
        String::from_utf8_lossy(&builder.stderr)
    );
    assert_eq!(
        rust(base)["state"],
        "degraded",
        "builder still needs the pin"
    );
    let neither = epr(base, &["device", "build-role", "neither"]);
    assert!(
        neither.status.success(),
        "{}",
        String::from_utf8_lossy(&neither.stderr)
    );
    let rust = rust(base);
    assert_eq!(rust["state"], "ok");
    assert!(rust["detail"].as_str().unwrap().contains("does not build"));
    assert!(base.join("device/build-role.json").is_file());
    assert!(
        !base.join("device/manifest/head").exists(),
        "a build role never enters the runtime manifest chain"
    );
}

#[test]
fn a_node_other_than_the_declared_one_degrades_and_names_the_cure() {
    let temp = fixture();
    let base = temp.path();
    let bin = base.join("test-bin");
    fs::create_dir(&bin).unwrap();
    // Written by a child, so no sibling test thread's fork can hold the program open for writing.
    assert!(Command::new("/bin/sh")
        .args([
            "-c",
            r#"printf '#!/bin/sh\necho v1.2.3\n' > "$0" && chmod 755 "$0""#,
        ])
        .arg(bin.join("node"))
        .status()
        .unwrap()
        .success());
    let node = |pin: &str| {
        fs::write(base.join("repo/.nvmrc"), pin).unwrap();
        checks(base)
            .1
            .into_iter()
            .find(|check| check["name"] == "node version")
            .unwrap()
    };
    let same = node("1.2.3\n");
    assert_eq!(same["state"], "ok", "{same}");
    let other = node("1.2.4\n");
    assert_eq!(other["state"], "degraded", "{other}");
    assert!(other["cure"]
        .as_str()
        .unwrap()
        .starts_with("nvm install 1.2.4 "));
}

#[test]
fn would_uses_the_pre_push_range_and_reports_selection_only() {
    let temp = fixture();
    let base = temp.path();
    first_device(base);
    let orchestrator = base.join("repo/genesis/orchestrator");
    install_push_changed_files(base);
    fs::write(
        orchestrator.join("gate-runner.mjs"),
        "process.stdin.resume(); process.stdin.on('end', () => { console.log('alpha'); console.log('beta'); });\n",
    )
    .unwrap();
    fs::write(base.join("repo/changed.txt"), "selected\n").unwrap();
    fixture_git(
        base,
        &[
            "add",
            "genesis/orchestrator/gate-runner.mjs",
            "genesis/orchestrator/push-changed-files.sh",
            "changed.txt",
        ],
    );
    fixture_git(base, &["commit", "-q", "-m", "fixture gate selection"]);
    let commit = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(base.join("repo"))
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(commit.status.success());
    let commit = String::from_utf8(commit.stdout).unwrap();
    let report = epr(
        base,
        &[
            "device",
            "status",
            "--would",
            commit.trim(),
            "--target",
            "HEAD~1",
        ],
    );
    let text = String::from_utf8(report.stdout).unwrap();
    assert!(text.contains("FORECAST"), "{text}");
    assert!(
        text.contains("selection only; reuse, attestation and hand-over can change what runs"),
        "{text}"
    );
    assert!(text.contains("selected gates:\n  alpha\n  beta"), "{text}");
    assert!(
        !text.contains("run here") && !text.contains("leave as miss"),
        "the runner provides selection, not role-based execution placement"
    );

    assert!(epr(base, &["device", "build-role", "neither"])
        .status
        .success());
    let report = epr(
        base,
        &[
            "device",
            "status",
            "--would",
            commit.trim(),
            "--target",
            "HEAD~1",
        ],
    );
    let text = String::from_utf8(report.stdout).unwrap();
    assert!(text.contains("selected gates:\n  alpha\n  beta"), "{text}");
}

#[test]
fn build_role_refuses_an_arbitrary_root_and_reads_expiry_at_status_time() {
    let temp = fixture();
    let base = temp.path();
    first_device(base);
    let foreign = tempfile::tempdir().unwrap();
    let refused = epr(
        base,
        &[
            "device",
            "build-role",
            "neither",
            "--root",
            foreign.path().to_str().unwrap(),
        ],
    );
    assert!(!refused.status.success());
    assert!(!foreign.path().join("build-role.json").exists());

    let expired = epr(
        base,
        &[
            "device",
            "build-role",
            "builder",
            "--until",
            "2000-01-01T00:00:00Z",
        ],
    );
    assert!(expired.status.success());
    let capacity = line(base, "device capacity");
    assert!(capacity["detail"]
        .as_str()
        .unwrap()
        .contains("role builder, expired 2000-01-01T00:00:00Z: declare again"));
}

#[test]
fn would_timeout_is_reported_without_changing_status_exit() {
    let temp = fixture();
    let base = temp.path();
    first_device(base);
    let orchestrator = base.join("repo/genesis/orchestrator");
    install_push_changed_files(base);
    fs::write(
        orchestrator.join("gate-runner.mjs"),
        "setTimeout(() => console.log('too-late'), 10000);\n",
    )
    .unwrap();
    fs::write(base.join("repo/changed.txt"), "selected\n").unwrap();
    fixture_git(
        base,
        &[
            "add",
            "genesis/orchestrator/gate-runner.mjs",
            "genesis/orchestrator/push-changed-files.sh",
            "changed.txt",
        ],
    );
    fixture_git(base, &["commit", "-q", "-m", "fixture slow selection"]);
    let ordinary = epr(base, &["device", "status"]);
    let forecast = epr_with_env(
        base,
        &["device", "status", "--would", "HEAD", "--target", "HEAD~1"],
        &[("EPR_WOULD_TIMEOUT_MS", &WOULD_TIMEOUT_MS.to_string())],
    );
    assert_eq!(forecast.status.code(), ordinary.status.code());
    let forecast_stdout = String::from_utf8_lossy(&forecast.stdout);
    assert!(
        forecast_stdout.contains(&format!(
            "timed out after {} while running gate selection",
            would_label()
        )),
        "forecast stdout:\n{forecast_stdout}\nforecast stderr:\n{}",
        String::from_utf8_lossy(&forecast.stderr)
    );
}

#[test]
fn would_input_stall_is_reported_within_deadline_without_changing_status_exit() {
    let temp = fixture();
    let base = temp.path();
    first_device(base);
    let orchestrator = base.join("repo/genesis/orchestrator");
    install_push_changed_files(base);
    fs::write(
        orchestrator.join("gate-runner.mjs"),
        "console.log('too-late');\n",
    )
    .unwrap();
    fs::write(base.join("repo/changed.txt"), "selected\n").unwrap();
    fixture_git(
        base,
        &[
            "add",
            "genesis/orchestrator/gate-runner.mjs",
            "genesis/orchestrator/push-changed-files.sh",
            "changed.txt",
        ],
    );
    fixture_git(
        base,
        &["commit", "-q", "-m", "fixture stalled selection input"],
    );
    let ordinary_started = Instant::now();
    let ordinary = epr(base, &["device", "status"]);
    let ordinary_elapsed = ordinary_started.elapsed();
    let started = Instant::now();
    let forecast = epr_with_env(
        base,
        &["device", "status", "--would", "HEAD", "--target", "HEAD~1"],
        &[
            ("EPR_WOULD_TIMEOUT_MS", &WOULD_TIMEOUT_MS.to_string()),
            ("EPR_WOULD_STALL_INPUT", "1"),
        ],
    );
    let forecast_elapsed = started.elapsed();
    let forecast_overhead = forecast_elapsed.saturating_sub(ordinary_elapsed);
    eprintln!(
        "would stall: ordinary {ordinary_elapsed:?}, forecast {forecast_elapsed:?}, overhead \
         {forecast_overhead:?} (bound {WOULD_STALL_OVERHEAD_BOUND:?}, budget {WOULD_TIMEOUT_MS} \
         ms)"
    );
    assert!(
        forecast_overhead < WOULD_STALL_OVERHEAD_BOUND,
        "forecast added {forecast_overhead:?}: ordinary {ordinary_elapsed:?}, forecast \
         {forecast_elapsed:?}"
    );
    let forecast_stdout = String::from_utf8_lossy(&forecast.stdout);
    let forecast_stderr = String::from_utf8_lossy(&forecast.stderr);
    assert_eq!(
        forecast.status.code(),
        ordinary.status.code(),
        "forecast stdout:\n{forecast_stdout}\nforecast stderr:\n{forecast_stderr}"
    );
    assert!(
        forecast_stdout.contains(&format!(
            "timed out after {} while running gate selection",
            would_label()
        )),
        "forecast stdout:\n{forecast_stdout}\nforecast stderr:\n{forecast_stderr}"
    );
}

#[test]
fn would_range_error_is_reported_on_stdout_without_changing_status_exit() {
    let temp = fixture();
    let base = temp.path();
    first_device(base);
    install_push_changed_files(base);
    let ordinary = epr(base, &["device", "status"]);
    let forecast = epr(
        base,
        &[
            "device",
            "status",
            "--would",
            "missing-tip",
            "--target",
            "missing-destination",
        ],
    );
    assert_eq!(forecast.status.code(), ordinary.status.code());
    let text = String::from_utf8_lossy(&forecast.stdout);
    assert!(text.contains("FORECAST"), "{text}");
    assert!(text.contains("capacity:"), "{text}");
    assert!(
        text.contains("changed-file range unreadable (exit 4)"),
        "{text}"
    );
}
#[test]
fn arrive_bad_registry_fails_open_but_strict_refuses() {
    let temp = fixture();
    fs::write(temp.path().join("registry.json"), "invalid").unwrap();
    let open = epr(temp.path(), &["device", "arrive"]);
    assert!(open.status.success());
    assert!(String::from_utf8_lossy(&open.stderr).contains("continuing"));
    let strict = epr(temp.path(), &["device", "arrive", "--strict"]);
    assert_eq!(strict.status.code(), Some(1));
}
#[test]
fn detached_arrival_closes_parent_pipes_and_returns_summary() {
    let temp = fixture();
    let start = std::time::Instant::now();
    let result = epr(temp.path(), &["device", "arrive"]);
    assert!(result.status.success());
    assert!(start.elapsed() < std::time::Duration::from_secs(10));
    assert!(String::from_utf8_lossy(&result.stdout).contains("repository trusted:"));
    // Only skipped fixture tools exist: no cargo process or live tool installation can start.
}

#[test]
#[cfg(feature = "peer")] // the live daemon holds `peer::ServeLock`
fn peer_daemon_status_compares_release_record_cids_not_binary_blob_cids() {
    use std::os::unix::{fs::symlink, fs::PermissionsExt};
    let temp = fixture();
    let base = temp.path();
    let store = base.join("store/epr");
    let current = eprfs_core::BlobCid::compute_bytes(b"current").to_string();
    let older = eprfs_core::BlobCid::compute_bytes(b"older").to_string();
    let current_blob = eprfs_core::BlobCid::compute_bytes(b"current binary blob").to_string();
    let older_blob = eprfs_core::BlobCid::compute_bytes(b"older binary blob").to_string();
    fs::create_dir_all(store.join(&current)).unwrap();
    fs::create_dir_all(store.join("sessions")).unwrap();
    let executable = store.join(&current).join("epr");
    fs::write(&executable, "fixture").unwrap();
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o755)).unwrap();
    symlink(&current, store.join("current")).unwrap();
    let pid = 42;
    let start = 77;
    fs::create_dir_all(base.join("proc/42")).unwrap();
    let mut fields = vec!["0".to_owned(); 20];
    fields[0] = "S".into();
    fields[1] = "1".into();
    fields[19] = start.to_string();
    fs::write(
        base.join("proc/42/stat"),
        format!("42 (epr) {}", fields.join(" ")),
    )
    .unwrap();
    let lease = store.join("sessions/daemon-fixture");
    let write = |release_cid: &str, blob_cid: &str, start: u64| {
        fs::write(
            &lease,
            json!({"cid":release_cid,"runningCid":blob_cid,"session":"daemon-fixture",
            "pinnedAt":"2026-10-24T00:00:00Z","ownerPid":pid,"ownerStartTime":start.to_string()})
            .to_string(),
        )
        .unwrap();
    };
    write(&older, &older_blob, start);
    // A live daemon holds its serve lock; liveness is the lock, never a recorded pid.
    let _serving = elohim_epr_cli::peer::ServeLock::acquire(&base.join("config/epr/peer")).unwrap();
    let (_, rows) = checks(base);
    let peer = rows.iter().find(|r| r["name"] == "peer daemon").unwrap();
    assert_eq!(peer["state"], "degraded");
    assert!(peer["detail"]
        .as_str()
        .unwrap()
        .contains("release-record CID"));
    assert!(peer["cure"].as_str().unwrap().contains("restart"));
    let peer = |base: &Path| {
        checks(base)
            .1
            .into_iter()
            .find(|r| r["name"] == "peer daemon")
            .unwrap()
    };
    write(&current, &current_blob, start);
    let current_peer = peer(base);
    assert_eq!(current_peer["state"], "ok");
    assert!(current_peer["detail"]
        .as_str()
        .unwrap()
        .contains("running and current release-record CIDs"));
    write(&older, &current_blob, start);
    assert_eq!(
        peer(base)["state"],
        "degraded",
        "a current binary-blob CID cannot make an older release-record CID current"
    );
    write(&older, &older_blob, start + 1);
    assert_eq!(peer(base)["state"], "ok");
}

#[test]
#[cfg(feature = "peer")]
fn explicit_epr_bin_inside_store_reads_peer_daemon_current() {
    use elohim_device_runtime::bin_store::{IngestOptions, Registry, Store};
    use std::os::unix::{fs::symlink, fs::PermissionsExt};

    let temp = fixture();
    let base = temp.path();
    let store_root = base.join("store/epr");
    let registry: Registry = serde_json::from_value(json!({
        "version": 1,
        "tools": {"epr": {"bins": ["epr"], "candidateEnv": {"epr": ["EPR_BIN"]}}}
    }))
    .unwrap();
    let store = Store::new(&store_root, "epr", &registry).unwrap();
    let source = base.join("candidate");
    fs::create_dir(&source).unwrap();
    let source_epr = source.join("epr");
    fs::copy(env!("CARGO_BIN_EXE_epr"), &source_epr).unwrap();
    fs::set_permissions(&source_epr, fs::Permissions::from_mode(0o755)).unwrap();
    let release = store
        .ingest(
            &source,
            &IngestOptions {
                source_commit: Some("a".repeat(40)),
                tree_clean: Some(true),
                gate_run: Some("device-arrival-test".into()),
                ..Default::default()
            },
        )
        .unwrap();
    symlink(&release.cid, store_root.join("current")).unwrap();
    fs::write(
        store_root.join("current.json"),
        json!({"cid": release.cid, "commit": "a".repeat(40)}).to_string(),
    )
    .unwrap();

    let pid = 42;
    let start = 77;
    fs::create_dir_all(base.join("proc/42")).unwrap();
    let mut fields = vec!["0".to_owned(); 20];
    fields[0] = "S".into();
    fields[1] = "1".into();
    fields[19] = start.to_string();
    fs::write(
        base.join("proc/42/stat"),
        format!("42 (epr) {}", fields.join(" ")),
    )
    .unwrap();
    let executable = store_root.join(&release.cid).join("epr");
    store
        .record_running_daemon(&executable, pid, &base.join("proc"), Some(&executable))
        .unwrap();

    let _serving = elohim_epr_cli::peer::ServeLock::acquire(&base.join("config/epr/peer")).unwrap();
    let peer = line(base, "peer daemon");
    assert_eq!(peer["state"], "ok", "{peer}");
    assert!(peer["detail"].as_str().unwrap().contains(&release.cid));
}

/// Plain git in the fixture repository, as its owner (no assumed foreign ownership).
fn fixture_git(base: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args([
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
        ])
        .args(args)
        .current_dir(base.join("repo"))
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}
/// The device's own verb, `epr device offer`, declares a share of its governing limit and its
/// availability in `device-offer.json`, independent of its role, and status shows the role, the
/// share, the availability and the exact offered capacity on the capacity line: the fixture
/// governs memory at 1 MiB, cpu at one core and pids at 500, so a share of 333 per thousand
/// offers 349175 bytes, 333 millis and 166 pids (rounded down). `build-role.json` is never
/// touched by it.
#[test]
fn a_declared_share_shows_its_offer_on_the_capacity_line() {
    let temp = fixture();
    let base = temp.path();
    first_device(base);
    let capacity = |base: &Path| line(base, "device capacity");
    let offer_file = base.join("device/device-offer.json");
    let read = |path: &Path| -> Value { serde_json::from_slice(&fs::read(path).unwrap()).unwrap() };

    let undeclared = capacity(base);
    let detail = undeclared["detail"].as_str().unwrap().to_owned();
    assert!(detail.contains("role undeclared"), "{detail}");
    assert!(
        detail.contains("share undeclared; offers nothing to carried work"),
        "{detail}"
    );
    assert!(detail.contains("availability undeclared"), "{detail}");
    assert_eq!(undeclared["capacity"]["sharePerMille"], Value::Null);
    // With nothing declared, the verb prints an empty declaration and writes nothing.
    let shown = epr(base, &["device", "offer"]);
    assert!(shown.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&shown.stdout).unwrap(),
        json!({"version": 1})
    );
    assert!(!offer_file.exists());

    // An offer needs no role.
    let declared = epr(
        base,
        &[
            "device",
            "offer",
            "--share",
            "333",
            "--availability",
            "always-on",
        ],
    );
    assert!(
        declared.status.success(),
        "{}",
        String::from_utf8_lossy(&declared.stderr)
    );
    assert_eq!(
        read(&offer_file),
        json!({"version": 1, "sharePerMille": 333, "availability": "always-on"})
    );
    assert!(!base.join("device/build-role.json").exists());
    let shown = epr(base, &["device", "offer"]);
    assert_eq!(
        serde_json::from_slice::<Value>(&shown.stdout).unwrap(),
        read(&offer_file)
    );

    assert!(epr(base, &["device", "build-role", "carrier"])
        .status
        .success());
    assert_eq!(
        read(&base.join("device/build-role.json")),
        json!({"version": 1, "role": "carrier"}),
        "the role record is exactly what it was before an offer existed"
    );
    let check = capacity(base);
    let detail = check["detail"].as_str().unwrap();
    assert!(detail.contains("role carrier"), "{detail}");
    assert!(
        detail.contains(
            "share 333/1000 offers memory 349175 bytes, cpu 333 millis, pids 166 to carried work"
        ),
        "{detail}"
    );
    assert!(detail.contains("· always-on"), "{detail}");
    let json = &check["capacity"];
    assert_eq!(json["sharePerMille"], 333);
    assert_eq!(json["availability"], "always-on");
    assert_eq!(json["offer"]["memoryBytes"], 349_175);
    assert_eq!(json["offer"]["cpuMillis"], 333);
    assert_eq!(json["offer"]["pids"], 166);

    // Human output: the offer on the capacity line, at most one more line, and no cgroup path.
    let human = epr(base, &["device", "status"]);
    let human = String::from_utf8_lossy(&human.stdout);
    let at = human
        .lines()
        .position(|line| line.contains("device capacity:"))
        .unwrap();
    let lines: Vec<&str> = human.lines().collect();
    assert!(
        lines[at].contains("offers memory 349175 bytes, cpu 333 millis, pids 166"),
        "{human}"
    );
    assert!(
        lines[at + 1].starts_with("  "),
        "the one limits line follows"
    );
    assert!(
        !lines.get(at + 2).is_some_and(|line| line.starts_with("  ")),
        "{human}"
    );
    assert!(!human.contains("/sys/fs/cgroup"), "{human}");

    // A call keeps what it does not name; re-declaring the role leaves the offer alone; a
    // declared zero offers nothing.
    assert!(epr(base, &["device", "offer", "--share", "0"])
        .status
        .success());
    assert!(epr(base, &["device", "build-role", "neither"])
        .status
        .success());
    assert_eq!(
        read(&offer_file),
        json!({"version": 1, "sharePerMille": 0, "availability": "always-on"})
    );
    let detail = capacity(base)["detail"].as_str().unwrap().to_owned();
    assert!(
        detail.contains("share 0/1000; offers nothing to carried work"),
        "{detail}"
    );
    assert!(detail.contains("· always-on"), "{detail}");

    // Refused on write, never reaching the file: out of range, an unknown availability, and the
    // share or availability given to build-role, which no longer takes them.
    for args in [
        &["device", "offer", "--share", "1001"][..],
        &["device", "offer", "--availability", "often-on"][..],
        &["device", "build-role", "carrier", "--share", "500"][..],
        &[
            "device",
            "build-role",
            "carrier",
            "--availability",
            "always-on",
        ][..],
    ] {
        let refused = epr(base, args);
        assert!(!refused.status.success(), "{args:?}");
    }
    assert_eq!(read(&offer_file)["sharePerMille"], 0);
    assert_eq!(
        read(&base.join("device/build-role.json")),
        json!({"version": 1, "role": "neither"})
    );

    // An unreadable offer is a degraded line with its cure, read as nothing offered, and the
    // device still does not build because its role says so, not because of the offer.
    fs::write(&offer_file, r#"{"version":2,"sharePerMille":500}"#).unwrap();
    let offer_line = line(base, "device offer");
    assert_eq!(offer_line["state"], "degraded", "{offer_line}");
    let detail = offer_line["detail"].as_str().unwrap();
    assert!(
        detail.contains("device-offer.json") && detail.contains("version 2 is unsupported"),
        "{detail}"
    );
    assert!(offer_line["cure"]
        .as_str()
        .unwrap()
        .starts_with("epr device offer"));
    let check = capacity(base);
    assert!(check["detail"]
        .as_str()
        .unwrap()
        .contains("offers nothing to carried work"));
    assert_eq!(check["capacity"]["buildRole"], "neither");
    assert_eq!(check["capacity"]["offer"]["memoryBytes"], 0);
    // Keeping a field of an unreadable file is refused; naming both replaces it.
    assert!(!epr(base, &["device", "offer", "--share", "10"])
        .status
        .success());
    assert!(epr(
        base,
        &[
            "device",
            "offer",
            "--share",
            "10",
            "--availability",
            "undeclared"
        ]
    )
    .status
    .success());
    assert_eq!(
        read(&offer_file),
        json!({"version": 1, "sharePerMille": 10})
    );
}

/// `epr device admit` answers a request read-only, against the fixture's chain: memory governed at
/// the leaf scope (1 MiB, 256 KiB in use), cpu at the leaf (one core), pids at the user slice (500,
/// 100 in use). It writes nothing, and its default output names levels by kind and enforcer only.
#[test]
fn admit_answers_a_request_and_names_whose_limit_refuses_it() {
    let temp = fixture();
    let base = temp.path();
    first_device(base);
    let cgroup = base.join("sys/fs/cgroup");
    let leaf = cgroup.join("user.slice/user-1000.slice/work.scope");
    fs::write(leaf.join("memory.current"), "393216\n").unwrap();
    // 128 KiB of it is inactive file cache: the working set is 256 KiB.
    fs::write(
        leaf.join("memory.stat"),
        "anon 262144\ninactive_file 131072\n",
    )
    .unwrap();
    fs::write(
        cgroup.join("user.slice/user-1000.slice/pids.current"),
        "100\n",
    )
    .unwrap();
    let listing = |base: &Path| {
        let mut names: Vec<_> = fs::read_dir(base.join("device"))
            .map(|dir| dir.map(|entry| entry.unwrap().file_name()).collect())
            .unwrap_or_default();
        names.sort();
        names
    };
    let before = listing(base);
    let admit = |args: &[&str]| {
        let mut all = vec!["device", "admit"];
        all.extend_from_slice(args);
        let output = epr(base, &all);
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        assert!(!stdout.contains("/sys/fs/cgroup"), "{stdout}");
        assert!(!stdout.contains("work.scope"), "{stdout}");
        assert!(!stdout.contains(&base.display().to_string()), "{stdout}");
        (output.status.code(), stdout)
    };

    let (code, out) = admit(&["--memory", "524288", "--cpu", "1000", "--pids", "100"]);
    assert_eq!(code, Some(0), "{out}");
    assert_eq!(
        out,
        "admit: asked as own work (a hypothetical run; this decides nothing) — admitted\n\
         \x20 memory: fits — limit 1048576 bytes (memory.max by service-manager at \
         service-manager-scope); in use (working set) 262144 bytes\n\
         \x20 cpu: fits — limit 1000 millis (cpu.max by service-manager at service-manager-scope); \
         load not compared\n\
         \x20 tasks: fits — limit 500 tasks (pids.max by service-manager at service-manager-slice); \
         in use 100 tasks\n\
         \x20 nothing is reserved: runs admitted together can jointly exceed the limit\n\
         plain: This run fits now. Nothing is held for it, so another run started at the same \
         moment could take the same room.\n"
    );

    let (code, out) = admit(&["--memory", "2000000"]);
    assert_eq!(code, Some(1), "{out}");
    assert!(
        out.contains(
            "  memory: never fits — requested 2000000 bytes; limit 1048576 bytes (memory.max by \
             service-manager at service-manager-scope); in use (working set) 262144 bytes\n"
        ),
        "{out}"
    );
    assert!(out.contains("plain: This run asks for more memory than this device's limit allows"));

    let (code, out) = admit(&["--memory", "900000"]);
    assert_eq!(code, Some(1), "{out}");
    assert!(
        out.contains("  memory: does not fit now — requested 900000 bytes"),
        "{out}"
    );
    assert!(
        out.contains("plain: Not enough memory is free right now"),
        "{out}"
    );

    let (code, out) = admit(&["--carried", "--cpu", "100"]);
    assert_eq!(code, Some(1), "{out}");
    assert!(
        out.starts_with(
            "admit: asked as carried work (a hypothetical run; this decides nothing) — refused\n"
        ),
        "{out}"
    );
    assert!(
        out.contains(
            "  cpu: nothing offered — requested 100 millis; limit 0 millis (no share declared); \
             load not compared\n"
        ),
        "{out}"
    );
    assert!(out.contains("plain: This device offers nothing to work carried for others: no share"));

    assert!(epr(base, &["device", "offer", "--share", "500"])
        .status
        .success());
    let (code, out) = admit(&["--carried", "--cpu", "400"]);
    assert_eq!(code, Some(0), "{out}");
    assert!(
        out.contains(
            "  cpu: fits — limit 500 millis (this device's share 500/1000 of cpu.max by \
             service-manager at service-manager-scope); load not compared\n"
        ),
        "{out}"
    );
    // What carried work already uses is not sensed yet: it is unknown, so carried memory refuses.
    let (code, out) = admit(&["--carried", "--memory", "1"]);
    assert_eq!(code, Some(1), "{out}");
    assert!(
        out.contains("memory: unknown: what carried work already uses"),
        "{out}"
    );

    assert!(epr(base, &["device", "offer", "--share", "0"])
        .status
        .success());
    let (_, out) = admit(&["--carried", "--cpu", "1"]);
    assert!(out.contains("(the declared share is 0/1000)"), "{out}");
    assert!(out.contains("its declared share is zero"), "{out}");

    // Read-only: only the offer the test itself declared was written.
    let mut expected = before;
    expected.push("device-offer.json".into());
    expected.sort();
    expected.dedup();
    assert_eq!(listing(base), expected);
}

/// The fixture's device becomes its person's first device: the chain root of a roster here.
fn first_device(base: &Path) {
    assert!(epr(base, &["device", "trust", "."]).status.success());
    fs::write(base.join("repo/README.md"), "# fixture\n").unwrap();
    fixture_git(base, &["add", "README.md"]);
    fixture_git(base, &["commit", "-q", "-m", "before the roster"]);
    let witnessed = epr(
        base,
        &[
            "actor",
            "witness",
            "--subject",
            "human:matthew",
            "--as",
            "agent:reader@fixture",
            "--session",
            "arrival-test",
            "--basis",
            "the person is present at the fixture",
            "--json",
        ],
    );
    assert!(
        witnessed.status.success(),
        "{}",
        String::from_utf8_lossy(&witnessed.stderr)
    );
}
/// A device actor store that is there and cannot be read stops no command that needs no identity:
/// the lazy session open warns and the command runs, while `epr session open` still refuses
/// (review 2 of the one-note store, finding 10).
#[test]
fn an_unreadable_actor_store_warns_a_lazy_open_and_refuses_an_explicit_one() {
    let temp = fixture();
    let base = temp.path();
    first_device(base);
    let actors = base.join("repo/.eprfs/status/actors.jsonl");
    assert!(
        actors.is_file(),
        "the fixture device witnessed into its store"
    );
    fs::remove_file(&actors).unwrap();
    fs::create_dir(&actors).unwrap();
    // The fixture's key and config live under its $HOME, which an open refuses as ephemeral before
    // standing is read; here $HOME is elsewhere, and a workspace host's markers are cleared.
    let away = base.join("home-elsewhere");
    fs::create_dir(&away).unwrap();
    let away = away.to_str().unwrap();
    let host = [
        ("HOME", away),
        ("DEVWORKSPACE_ID", ""),
        ("CHE_WORKSPACE_ID", ""),
        ("DEVWORKSPACE_NAMESPACE", ""),
    ];
    let mut lazy_env = host.to_vec();
    lazy_env.push(("EPR_SESSION_LAZY", "1"));
    let lazy = epr_with_env(base, &["flow", "--help"], &lazy_env);
    let stderr = String::from_utf8_lossy(&lazy.stderr);
    assert!(lazy.status.success(), "{stderr}");
    assert!(
        stderr.contains("envelope-actor-store-unreadable"),
        "{stderr}"
    );
    let explicit = epr_with_env(base, &["session", "open", "--model", "fixture"], &host);
    let stderr = String::from_utf8_lossy(&explicit.stderr);
    assert!(!explicit.status.success(), "{stderr}");
    assert!(
        stderr.contains("envelope-actor-store-unreadable"),
        "{stderr}"
    );
    // Any other refusal still stops a lazy open: the ephemeral home's (the fixture's own $HOME),
    // with the store unreadable all the same.
    let refused = epr_with_env(
        base,
        &["flow", "--help"],
        &[("EPR_SESSION_LAZY", "1"), ("DEVWORKSPACE_ID", "fixture")],
    );
    assert!(
        !refused.status.success(),
        "{}",
        String::from_utf8_lossy(&refused.stderr)
    );
}

fn line(base: &Path, name: &str) -> Value {
    checks(base)
        .1
        .into_iter()
        .find(|c| c["name"] == name)
        .unwrap()
}

/// The laptop's case: bound in a local commit and never published reads as local only, never
/// as arrived; publication is read from the last fetch of the declared remote-tracking ref.
#[test]
fn roster_bound_names_whether_the_shared_branch_carries_the_row() {
    let temp = fixture();
    let base = temp.path();
    first_device(base);
    let never = line(base, "roster bound");
    assert_eq!(never["state"], "unknown", "{never}");
    assert!(never["detail"]
        .as_str()
        .unwrap()
        .contains("origin/dev has never been fetched"));
    assert_eq!(never["cure"], "fetch the integration branch");
    // The shared branch as last fetched: the commit before the roster existed.
    fixture_git(base, &["update-ref", "refs/remotes/origin/dev", "HEAD"]);
    let uncommitted = line(base, "roster bound");
    assert_eq!(uncommitted["state"], "degraded", "{uncommitted}");
    assert!(uncommitted["detail"]
        .as_str()
        .unwrap()
        .contains("matthew's roster row for this device is local only (in the working tree)"));
    fixture_git(base, &["add", ".eprfs/status/participants/matthew.jsonl"]);
    fixture_git(base, &["commit", "-q", "-m", "matthew's roster"]);
    let committed = line(base, "roster bound");
    assert_eq!(committed["state"], "degraded");
    let detail = committed["detail"].as_str().unwrap();
    assert!(detail.contains("(in a local commit), not on origin/dev (as of the last fetch)"));
    assert!(committed["cure"]
        .as_str()
        .unwrap()
        .starts_with("publish the roster rows through the normal gate"));
    let (output, rows) = checks(base);
    assert_eq!(rows.last().unwrap()["name"], "next step");
    // Local only is degraded, so the exit stays the refusals' to set.
    assert!(rows.iter().all(|r| r["state"] != "refused") == output.status.success());
    fixture_git(base, &["update-ref", "refs/remotes/origin/dev", "HEAD"]);
    let published = line(base, "roster bound");
    assert_eq!(published["state"], "ok", "{published}");
    assert!(published["detail"]
        .as_str()
        .unwrap()
        .ends_with("published on origin/dev (as of the last fetch)"));
    // One device: no sibling, said plainly, and no exchange is claimed.
    let sibling = line(base, "sibling exchange");
    assert_eq!(sibling["state"], "degraded");
    assert_eq!(
        sibling["detail"],
        "this device has no sibling in the roster"
    );
}

/// Every file under the fixture, with its bytes: a status run must leave it identical.
fn tree(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut files = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(next) = stack.pop() {
        for entry in fs::read_dir(&next).unwrap() {
            let path = entry.unwrap().path();
            let meta = fs::symlink_metadata(&path).unwrap();
            let name = path.strip_prefix(dir).unwrap().display().to_string();
            if meta.is_dir() {
                files.push((format!("{name}/"), Vec::new()));
                stack.push(path);
            } else {
                files.push((name, fs::read(&path).unwrap_or_default()));
            }
        }
    }
    files.sort();
    files
}

#[test]
fn status_is_a_read_that_leaves_the_fixture_byte_identical() {
    let temp = fixture();
    let base = temp.path();
    first_device(base);
    fixture_git(base, &["update-ref", "refs/remotes/origin/dev", "HEAD"]);
    let before = tree(base);
    let (_, rows) = checks(base);
    assert_eq!(rows.last().unwrap()["name"], "next step");
    let text = epr(base, &["device", "status"]);
    assert!(!text.stdout.is_empty());
    let after = tree(base);
    let changed: Vec<_> = before
        .iter()
        .zip(after.iter())
        .filter(|(b, a)| b != a)
        .map(|(b, _)| b.0.clone())
        .collect();
    assert_eq!(
        before.len(),
        after.len(),
        "a status run created or removed a file"
    );
    assert!(changed.is_empty(), "a status run changed {changed:?}");
}

/// RUSTSEC-2026-0620 follow-up, the ruling on read: `device status` over a degenerate genesis
/// planted in a second, brand-new roster file and in the steward's own file keeps the roster
/// line's state and the exit it has without the row, names the row on that line as a warning
/// (ignored: remove the row), and says it once on stderr. A binding in which a real signer
/// vouched for a degenerate controller is refused alone and said the same way.
#[test]
fn roster_bound_is_ok_with_a_warning_for_a_set_aside_row() {
    use elohim_epr_rea::{ParticipantRow, Roster};
    let roster_path = ".eprfs/status/participants/matthew.jsonl";
    let stranger_path = ".eprfs/status/participants/stranger.jsonl";
    let degenerate = |identity: bool| {
        let mut key = [0u8; 32];
        key[0] = u8::from(identity);
        did_bridge::codec::core32_to_did_key(&key)
    };
    let genesis_of = |handle: &str, key: &str| {
        let row = ParticipantRow::Genesis {
            handle: handle.into(),
            chain_root: key.into(),
            record_cid: elohim_epr::cid::compute_cid(b"a founding record").to_string(),
            signer: key.into(),
            signature: "01".repeat(64),
        };
        (
            row.cid().unwrap().to_string(),
            Roster::line_for(&row).unwrap(),
        )
    };
    let stderr_lines = |output: &std::process::Output, prefix: &str| -> Vec<String> {
        String::from_utf8_lossy(&output.stderr)
            .lines()
            .filter(|line| line.starts_with(prefix))
            .map(str::to_owned)
            .collect()
    };

    for steward_file in [false, true] {
        let temp = fixture();
        let base = temp.path();
        first_device(base);
        let (without_output, without) = checks(base);
        let without_line = without
            .iter()
            .find(|c| c["name"] == "roster bound")
            .unwrap()
            .clone();
        let honest = fs::read_to_string(base.join("repo").join(roster_path)).unwrap();
        let (cid, key, file) = if steward_file {
            let key = degenerate(true);
            let (cid, line) = genesis_of("matthew", &key);
            fs::write(
                base.join("repo").join(roster_path),
                format!("{line}\n{honest}"),
            )
            .unwrap();
            (cid, key, roster_path)
        } else {
            let key = degenerate(false);
            let (cid, line) = genesis_of("stranger", &key);
            fs::write(base.join("repo").join(stranger_path), format!("{line}\n")).unwrap();
            (cid, key, stranger_path)
        };
        let (output, rows) = checks(base);
        let roster = rows.iter().find(|c| c["name"] == "roster bound").unwrap();
        assert_eq!(
            roster["state"], without_line["state"],
            "{file}: the state it has without the row: {roster}"
        );
        assert_ne!(roster["state"], "refused", "{roster}");
        let detail = roster["detail"].as_str().unwrap();
        assert!(
            detail.starts_with(without_line["detail"].as_str().unwrap()),
            "{file}: the answer first, as without the row: {detail}"
        );
        for needle in [
            "warning: ignored: ",
            cid.as_str(),
            key.as_str(),
            file,
            "can never sign",
            "remove the row; it was not written by this checkout's verbs",
        ] {
            assert!(detail.contains(needle), "names {needle}: {detail}");
        }
        assert!(!detail.contains("generate a new device key"), "{detail}");
        assert_eq!(
            output.status.code(),
            without_output.status.code(),
            "{file}: the exit it has without the row"
        );
        let warnings = stderr_lines(&output, "warning: ignored: ");
        assert_eq!(warnings.len(), 1, "said once on stderr: {warnings:?}");
        assert!(warnings[0].contains(&cid), "{warnings:?}");
    }

    // A binding A vouched for over a degenerate controller: refused alone, the line still ok.
    let temp = fixture();
    let base = temp.path();
    first_device(base);
    let (without_output, without) = checks(base);
    let without_state = without
        .iter()
        .find(|c| c["name"] == "roster bound")
        .unwrap()["state"]
        .clone();
    let device = elohim_epr_cli::device_key::DeviceKey::load(&base.join("device/seed")).unwrap();
    let key = degenerate(true);
    let mut row = ParticipantRow::Binding {
        handle: "matthew".into(),
        chain_root: device.did_key(),
        controller: key.clone(),
        authorized_by: device.did_key(),
        sig_a: String::new(),
        sig_b: "01".repeat(64),
        nonce: "ef".repeat(16),
    };
    let half: String = device
        .sign(&row.signing_message().unwrap())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if let ParticipantRow::Binding { sig_a, .. } = &mut row {
        *sig_a = half;
    }
    let cid = row.cid().unwrap().to_string();
    fs::write(
        base.join("repo").join(roster_path),
        format!(
            "{}{}\n",
            fs::read_to_string(base.join("repo").join(roster_path)).unwrap(),
            Roster::line_for(&row).unwrap()
        ),
    )
    .unwrap();
    let (output, rows) = checks(base);
    let roster = rows.iter().find(|c| c["name"] == "roster bound").unwrap();
    assert_eq!(roster["state"], without_state, "{roster}");
    let detail = roster["detail"].as_str().unwrap();
    for needle in [
        "warning: refused: ",
        cid.as_str(),
        key.as_str(),
        device.did_key().as_str(),
        "that binding is refused",
    ] {
        assert!(detail.contains(needle), "names {needle}: {detail}");
    }
    assert_eq!(output.status.code(), without_output.status.code());
    assert_eq!(stderr_lines(&output, "warning: refused: ").len(), 1);
}

/// Cgroup paths carry a uid and session names, and status output is pasted into notes that
/// leave the device: default status names where each limit sits by kind only, and the full chain
/// with its paths appears only under `--limits`.
#[test]
fn status_shows_cgroup_paths_only_under_the_limits_flag() {
    let temp = fixture();
    let base = temp.path();
    let leaks = |text: &str| text.contains("sys/fs/cgroup/") || text.contains("user-1000");

    let human = epr(base, &["device", "status"]);
    let human = String::from_utf8_lossy(&human.stdout);
    assert!(
        !leaks(&human),
        "default status names a cgroup path:\n{human}"
    );
    assert!(
        human.contains("pids 500 at a service-manager slice"),
        "{human}"
    );
    let json = epr(base, &["device", "status", "--json"]);
    let json = String::from_utf8_lossy(&json.stdout);
    assert!(!leaks(&json), "default --json names a cgroup path:\n{json}");

    let human = epr(base, &["device", "status", "--limits"]);
    let human = String::from_utf8_lossy(&human.stdout);
    assert!(
        human.contains("sys/fs/cgroup/user.slice/user-1000.slice/work.scope"),
        "{human}"
    );
    let json = epr(base, &["device", "status", "--json", "--limits"]);
    let checks: Vec<Value> = serde_json::from_slice(&json.stdout).unwrap();
    let capacity = checks
        .iter()
        .find(|check| check["name"] == "device capacity")
        .unwrap();
    let boundaries = capacity["capacity"]["limits"]["boundaries"]
        .as_array()
        .unwrap();
    assert_eq!(boundaries.len(), 3);
    assert!(boundaries[0]["source"]
        .as_str()
        .unwrap()
        .ends_with("sys/fs/cgroup/user.slice/user-1000.slice/work.scope"));
}
