//! `ark run` constructs the bounding driver, and the operator may decline it.
//!
//! Each test runs the real binary over a temporary data root, with one child that prints a line
//! and exits, and reads what ark printed and what its passport recorded. The tests run wherever
//! the test process runs (a terminal's shared scope, a container's root, a delegated scope), so
//! they assert what holds in every one: a bound is applied by SOMETHING (a leaf, or the rlimit
//! fallback) and never reads as "no bounding driver"; the tier and its way are recorded.
#![cfg(target_os = "linux")]

use std::{
    fs,
    io::Read,
    os::{fd::AsRawFd, unix::fs::symlink},
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use ark_core::RuntimeManifest;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

const ARK: &str = env!("CARGO_BIN_EXE_ark");
const SHELL: &str = "/bin/sh";
const MIB: u64 = 1024 * 1024;
/// What `ark run` exits with once its one temporary child has died and is not restarted.
const ENDED: Option<i32> = Some(3);

fn shell_sha256() -> String {
    format!("{:x}", Sha256::digest(fs::read(SHELL).unwrap()))
}

/// A manifest of one temporary child named `child`, with `quota` when given.
fn manifest(quota: Option<Value>) -> Value {
    let schema = if quota
        .as_ref()
        .is_some_and(|quota| quota.get("require_tier").is_some())
    {
        2
    } else {
        1
    };
    let mut child = json!({
        "name": "child",
        "kind": "native",
        "artifact": {"pinned": {"sha256": shell_sha256()}},
        "argv": ["{artifact}", "-c", "echo booted"],
        "policy": {
            "restart": "temporary",
            "shutdown": {"signal": 15, "grace_ms": 1000},
            "backoff": {"min_s": 0, "max_s": 0, "steps": 1}
        }
    });
    if let Some(quota) = quota {
        child["quota"] = quota;
    }
    json!({
        "schema": schema,
        "kind": "runtime-manifest",
        "reach": "trusted",
        "processes": [child]
    })
}

struct Ran {
    code: Option<i32>,
    stderr: String,
    passport: Value,
}

/// Run `ark run` over `root` until it exits (30 s at most), with `env` set and
/// `ARK_ENFORCEMENT` removed unless `env` names it.
fn run(root: &Path, manifest: &Value, env: &[(&str, &str)]) -> Ran {
    run_with_stderr(root, manifest, env, Stdio::piped())
}

/// [`run`], with ark's stderr going to `stderr`; what it said is empty unless that is a pipe.
fn run_with_stderr(root: &Path, manifest: &Value, env: &[(&str, &str)], stderr: Stdio) -> Ran {
    let cid = RuntimeManifest::from_json(&manifest.to_string())
        .unwrap()
        .cid()
        .unwrap();
    let manifest_path = root.join("manifest.json");
    let berth_path = root.join("berth.json");
    fs::write(&manifest_path, manifest.to_string()).unwrap();
    fs::write(
        &berth_path,
        json!({"manifest": cid, "data_root": root, "artifacts": {"child": SHELL}}).to_string(),
    )
    .unwrap();
    let mut command = Command::new(ARK);
    command
        .env_remove("ARK_ENFORCEMENT")
        .env_remove("ARK_LOG")
        .args(["run", "--manifest"])
        .arg(&manifest_path)
        .arg("--berth")
        .arg(&berth_path)
        .stdout(Stdio::null())
        .stderr(stderr);
    for (key, value) in env {
        command.env(key, value);
    }
    let mut child = command.spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("ark run did not end within 30 s");
        }
        thread::sleep(Duration::from_millis(50));
    };
    let mut stderr = String::new();
    if let Some(mut pipe) = child.stderr.take() {
        pipe.read_to_string(&mut stderr).unwrap();
    }
    let passport = fs::read(root.join("ark/passport.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or(Value::Null);
    Ran {
        code: status.code(),
        stderr,
        passport,
    }
}

fn enforcement(ran: &Ran) -> &Value {
    &ran.passport["processes"][0]["enforcement"]
}

fn memory_quota() -> Value {
    json!({"memory_max_bytes": 256 * MIB})
}

/// The applied way of the first declared resource: `leaf`, `rlimit`, `not_applied`, ….
fn applied_by(ran: &Ran) -> String {
    enforcement(ran)["resources"][0]["applied"]["by"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

#[test]
fn run_bounds_a_child_that_declares_a_quota() {
    let root = tempfile::tempdir().unwrap();
    let ran = run(root.path(), &manifest(Some(memory_quota())), &[]);
    assert_eq!(ran.code, ENDED, "{}", ran.stderr);
    assert!(
        matches!(applied_by(&ran).as_str(), "leaf" | "rlimit"),
        "a declared memory bound is held by a leaf or the rlimit: {}\n{}",
        enforcement(&ran),
        ran.stderr
    );
    assert_ne!(enforcement(&ran)["tier"], "none", "{}", ran.stderr);
    assert!(
        ran.stderr.contains("ark: child started at tier"),
        "{}",
        ran.stderr
    );
}

#[test]
fn enforcement_off_runs_the_child_plainly_at_tier_none_and_says_why() {
    let root = tempfile::tempdir().unwrap();
    let ran = run(
        root.path(),
        &manifest(Some(memory_quota())),
        &[("ARK_ENFORCEMENT", "off")],
    );
    assert_eq!(ran.code, ENDED, "{}", ran.stderr);
    assert_eq!(
        ran.stderr
            .lines()
            .filter(|line| line.contains("enforcement declined by the operator"))
            .count(),
        1,
        "{}",
        ran.stderr
    );
    assert_eq!(enforcement(&ran)["tier"], "none");
    assert_eq!(
        enforcement(&ran)["resources"][0]["applied"],
        json!({"by": "not_applied", "why": "declined_by_operator"})
    );
    // Declined, ark never touched a cgroup or took the berth's lock.
    assert!(!root.path().join("ark/enclosure").exists());
}

#[test]
fn enforcement_off_refuses_a_child_that_requires_a_tier() {
    let root = tempfile::tempdir().unwrap();
    let quota = json!({"memory_max_bytes": 256 * MIB, "require_tier": "bounded"});
    let ran = run(
        root.path(),
        &manifest(Some(quota)),
        &[("ARK_ENFORCEMENT", "off")],
    );
    assert_eq!(ran.code, Some(65), "{}", ran.stderr);
    assert_eq!(enforcement(&ran)["refused_below"], "bounded");
    assert_eq!(
        enforcement(&ran)["resources"][0]["applied"]["why"],
        "declined_by_operator"
    );
    assert!(ran.passport["processes"][0]["pid"].is_null());
}

/// The switch is ark's own: on every driver path (declined, and bounding with an unknown
/// value in ark's environment, and bounding with the switch in the child's declared env) the
/// child never sees it, scrubbed or not. Unscrubbed (`env_scrub: false`), the child inherits
/// ark's own environment, so only the removal keeps the switch from it.
#[test]
fn no_child_sees_the_enforcement_switch_on_any_driver_path() {
    let cases: [(&str, &[(&str, &str)], bool, bool); 5] = [
        ("declined", &[("ARK_ENFORCEMENT", "off")], false, true),
        (
            "bounding, unknown value",
            &[("ARK_ENFORCEMENT", "bogus")],
            false,
            true,
        ),
        (
            "declined, unscrubbed: inherited from ark",
            &[("ARK_ENFORCEMENT", "off")],
            false,
            false,
        ),
        (
            "bounding, unscrubbed: inherited from ark",
            &[("ARK_ENFORCEMENT", "bogus")],
            false,
            false,
        ),
        ("bounding, declared by the child", &[], true, true),
    ];
    for (case, env, declared, scrub) in cases {
        let root = tempfile::tempdir().unwrap();
        let seen = root.path().join("seen");
        let mut manifest = manifest(Some(memory_quota()));
        manifest["processes"][0]["argv"] = json!([
            "{artifact}",
            "-c",
            format!(
                // Braces are berth templates, so the probe is printenv, not ${…-default}.
                "if printenv ARK_ENFORCEMENT; then :; else printf absent; fi > {}",
                seen.display()
            )
        ]);
        if declared {
            manifest["processes"][0]["env"] = json!({"ARK_ENFORCEMENT": "off"});
        }
        manifest["processes"][0]["env_scrub"] = json!(scrub);
        let ran = run(root.path(), &manifest, env);
        assert_eq!(ran.code, ENDED, "{case}: {}", ran.stderr);
        assert_eq!(
            fs::read_to_string(&seen).unwrap(),
            "absent",
            "{case}: {}",
            ran.stderr
        );
    }
}

#[test]
fn an_unknown_enforcement_setting_is_named_and_never_read_as_off() {
    for value in ["Off", "no", "", "0"] {
        let root = tempfile::tempdir().unwrap();
        let ran = run(
            root.path(),
            &manifest(Some(memory_quota())),
            &[("ARK_ENFORCEMENT", value)],
        );
        assert_eq!(ran.code, ENDED, "{}", ran.stderr);
        assert_eq!(
            ran.stderr
                .lines()
                .filter(|line| line.starts_with("ark: ARK_ENFORCEMENT="))
                .count(),
            1,
            "{value:?}: {}",
            ran.stderr
        );
        assert!(!ran.stderr.contains("declined by the operator"));
        assert!(
            matches!(applied_by(&ran).as_str(), "leaf" | "rlimit"),
            "{value:?}: {}",
            ran.stderr
        );
    }
}

#[test]
fn a_child_with_no_bound_is_recorded_as_before() {
    let root = tempfile::tempdir().unwrap();
    let ran = run(root.path(), &manifest(None), &[]);
    assert_eq!(ran.code, ENDED, "{}", ran.stderr);
    assert!(enforcement(&ran).is_null());
    assert_eq!(ran.passport["processes"][0]["effective_tier"], "none");
}

/// ark's own log on a full disk: each line is lost, and the child runs as it would have. The
/// first run loses a line of `ark run` itself, the second only lines of the supervisor.
#[test]
fn a_full_stderr_loses_arks_lines_and_nothing_else() {
    for env in [&[][..], &[("ARK_LOG", "error")][..]] {
        let root = tempfile::tempdir().unwrap();
        let full = fs::OpenOptions::new()
            .write(true)
            .open("/dev/full")
            .unwrap();
        let ran = run_with_stderr(
            root.path(),
            &manifest(Some(memory_quota())),
            env,
            full.into(),
        );
        assert_eq!(ran.code, ENDED, "{env:?}: {}", ran.passport);
        let said = fs::read_to_string(root.path().join("ark/logs/child.stdout.log")).unwrap();
        assert_eq!(said, "booted\n", "{env:?}");
    }
}

#[test]
fn a_lock_another_holds_leaves_ark_supervising_without_a_leaf() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("ark/enclosure");
    fs::create_dir_all(&dir).unwrap();
    let held = fs::File::create(dir.join("enclosure.lock")).unwrap();
    // SAFETY: a valid descriptor owned by `held` for the whole test.
    assert_eq!(
        unsafe { nix::libc::flock(held.as_raw_fd(), nix::libc::LOCK_EX | nix::libc::LOCK_NB) },
        0
    );
    let ran = run(root.path(), &manifest(Some(memory_quota())), &[]);
    assert_eq!(ran.code, ENDED, "{}", ran.stderr);
    assert!(
        ran.stderr.contains("enclosure lock is held by"),
        "{}",
        ran.stderr
    );
    assert_eq!(applied_by(&ran), "rlimit", "{}", ran.stderr);
    assert!(!enforcement(&ran)["no_leaf"].is_null(), "{}", ran.stderr);
    drop(held);
}

#[test]
fn a_refused_lock_directory_leaves_ark_supervising_and_names_the_refusal() {
    let root = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    fs::create_dir_all(root.path().join("ark")).unwrap();
    symlink(elsewhere.path(), root.path().join("ark/enclosure")).unwrap();
    let ran = run(root.path(), &manifest(Some(memory_quota())), &[]);
    assert_eq!(ran.code, ENDED, "{}", ran.stderr);
    assert_eq!(
        ran.stderr
            .lines()
            .filter(|line| line.starts_with("ark: the berth's enclosure lock was refused"))
            .count(),
        1,
        "{}",
        ran.stderr
    );
    assert_eq!(applied_by(&ran), "rlimit", "{}", ran.stderr);
    assert_eq!(fs::read_dir(elsewhere.path()).unwrap().count(), 0);
}
