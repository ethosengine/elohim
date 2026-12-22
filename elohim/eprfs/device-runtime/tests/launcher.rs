//! Real exec tests: no mock resolver, PATH store layout or shell launcher.
use elohim_device_runtime::bin_store::{
    file_cid, CommandOutput, CommandSpec, IngestOptions, Refusal, Registry, Runner, Store,
};
use serde_json::json;
use std::{
    fs,
    os::unix::{ffi::OsStringExt, fs::symlink},
    path::Path,
    process::Command,
    sync::Arc,
};
struct Identity;
impl Runner for Identity {
    fn run(&self, c: &CommandSpec) -> Result<CommandOutput, Refusal> {
        let stdout = if Path::new(&c.program)
            .file_name()
            .is_some_and(|n| n == "brit")
        {
            "brit fixture\n".into()
        } else {
            json!({"cid":file_cid(Path::new(&c.program))?,"version":"fixture"}).to_string()
        };
        Ok(CommandOutput {
            success: true,
            stdout,
            stderr: String::new(),
        })
    }
}
fn setup(tool: &str, binary: &Path) -> (tempfile::TempDir, Store, std::path::PathBuf, String) {
    let tmp = tempfile::tempdir().unwrap();
    let registry:Registry=serde_json::from_value(json!({"version":1,"tools":{tool:{"bins":[tool],"aliases":if tool=="brit" {json!({"rakia":"brit"})}else{json!({})},"longRunning":[["-c"]],"candidateEnv":{tool:[format!("{}_BIN",tool.to_uppercase())]}}}})).unwrap();
    let store = Store::new(tmp.path().join("store").join(tool), tool, &registry)
        .unwrap()
        .with_runner(Arc::new(Identity));
    let release = store
        .ingest(
            binary,
            &IngestOptions {
                source_commit: Some("fixture".into()),
                tree_clean: Some(false),
                ..Default::default()
            },
        )
        .unwrap();
    symlink(&release.cid, store.root().join("current")).unwrap();
    let bin = tmp.path().join("launch");
    fs::create_dir_all(&bin).unwrap();
    fs::copy(env!("CARGO_BIN_EXE_bin-launch"), bin.join("bin-launch")).unwrap();
    symlink("bin-launch", bin.join(tool)).unwrap();
    if tool == "brit" {
        symlink("bin-launch", bin.join("rakia")).unwrap();
    }
    fs::write(
        bin.join("bin-tools.json"),
        serde_json::to_vec(&registry).unwrap(),
    )
    .unwrap();
    settle_exec(
        &bin.join("bin-launch"),
        store.root().parent().unwrap(),
        tool,
    );
    (tmp, store, bin, release.cid)
}
/// Wait out ETXTBSY on a freshly copied launcher: a sibling test thread that forks while the
/// copy's write descriptor is open holds it until that child execs, and an exec in the window
/// fails with "Text file busy". The probe is the read-only `resolve --current` inspection
/// against this fixture's own store; its output is discarded.
fn settle_exec(launcher: &Path, store_root: &Path, tool: &str) {
    for _ in 0..200 {
        let probe = Command::new(launcher)
            .args(["resolve", "--tool", tool, "--current", "--json"])
            .env_clear()
            .env("BIN_STORE", store_root)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        match probe {
            Err(error) if error.raw_os_error() == Some(ETXTBSY) => {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            _ => return,
        }
    }
    panic!("{} stayed busy for a second", launcher.display());
}
/// Linux `ETXTBSY` ("Text file busy").
const ETXTBSY: i32 = 26;
/// A purpose-built tool for the store to hold: a `/bin/sh` script the test writes itself.
/// Ingesting a host binary such as `/bin/echo` and launching it under the tool's name assumes
/// that binary tolerates a foreign argv[0]; a multicall coreutils (uutils, as Ubuntu 26.04
/// installs it) dispatches on argv[0] and refuses `epr` or `brit`. The script calls the host
/// program by its own name, so the launcher's argv[0] never reaches it.
fn stand_in(dir: &Path, body: &str) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join("stand-in");
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}
#[test]
fn inspect_current_ignores_overrides_and_does_not_publish_a_pin_or_usage_lease() {
    let (tmp, store, bin, cid) = setup("epr", Path::new("/bin/bash"));
    let before = fs::read_link(store.root().join("current")).unwrap();
    let output = Command::new(bin.join("bin-launch"))
        .args(["resolve", "--tool", "epr", "--current", "--json"])
        .env_clear()
        .env("BIN_STORE", store.root().parent().unwrap())
        .env("ELOHIM_SESSION_ID", "inspection-must-not-pin")
        .env("EPR_BIN", "/missing/candidate")
        .env("EPR_PIN_CID", "invalid-override")
        .current_dir(tmp.path())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["cid"], cid);
    assert_eq!(value["source"], "current");
    assert_eq!(
        value["path"],
        store.root().join(&cid).join("epr").to_str().unwrap()
    );
    assert_eq!(fs::read_link(store.root().join("current")).unwrap(), before);
    assert!(!store.root().join("sessions").exists());
    assert!(!store.root().join(cid).join(".used").exists());
}

#[test]
fn inspect_absent_current_refuses_without_creating_store_state() {
    let (tmp, store, bin, _) = setup("epr", Path::new("/bin/bash"));
    fs::remove_file(store.root().join("current")).unwrap();
    let output = Command::new(bin.join("bin-launch"))
        .args(["resolve", "--tool", "epr", "--current", "--json"])
        .env_clear()
        .env("BIN_STORE", store.root().parent().unwrap())
        .env("ELOHIM_SESSION_ID", "inspection-must-not-pin")
        .current_dir(tmp.path())
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("head-absent"));
    assert!(!store.root().join("sessions").exists());
    assert!(!store.root().join("current").exists());
}

#[test]
fn exec_keeps_pid_current_exe_and_daemon_lease_outside_checkout() {
    let (tmp, store, bin, cid) = setup("epr", Path::new("/bin/bash"));
    let child = Command::new(bin.join("epr"))
        .args(["-c", "/usr/bin/readlink /proc/$$/exe; :"])
        .env_clear()
        .env("BIN_STORE", store.root().parent().unwrap())
        .env("ELOHIM_SESSION_ID", "caller")
        .current_dir(tmp.path())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let pid = child.id();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        store.root().join(&cid).join("epr").to_str().unwrap()
    );
    let leases: Vec<_> = fs::read_dir(store.root().join("sessions"))
        .unwrap()
        .map(|p| p.unwrap().path())
        .collect();
    assert_eq!(leases.len(), 1);
    let pin: serde_json::Value = serde_json::from_slice(&fs::read(&leases[0]).unwrap()).unwrap();
    assert_eq!(pin["ownerPid"], pid);
    assert_eq!(pin["cid"], cid);
    assert!(pin["session"].as_str().unwrap().starts_with("daemon-"));
    assert!(store.root().join(cid).join(".used").exists());
}
#[test]
fn the_launcher_invoked_by_its_own_name_refuses_instead_of_exec_looping() {
    let (tmp, store, bin, _) = setup("epr", Path::new("/bin/bash"));
    // Releases list the launcher among epr's bins so install can copy it from current.
    let registry = json!({"version":1,"tools":{"epr":{"bins":["epr","bin-launch"],"aliases":{},"longRunning":[["-c"]],"candidateEnv":{"epr":["EPR_BIN"]}}}});
    fs::write(
        bin.join("bin-tools.json"),
        serde_json::to_vec(&registry).unwrap(),
    )
    .unwrap();
    let mut child = Command::new(bin.join("bin-launch"))
        .arg("--version")
        .env_clear()
        .env("BIN_STORE", store.root().parent().unwrap())
        .current_dir(tmp.path())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if std::time::Instant::now() > deadline {
            child.kill().unwrap();
            panic!("bin-launch invoked by name did not exit within 5 s");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    let mut stderr = String::new();
    std::io::Read::read_to_string(&mut child.stderr.take().unwrap(), &mut stderr).unwrap();
    assert!(!status.success());
    assert!(stderr.contains("launcher-name-invalid"), "{stderr}");
}
#[test]
fn alias_argv_zero_and_non_utf8_arguments_survive_exec() {
    let (tmp, store, bin, _) = setup("brit", Path::new("/bin/bash"));
    let output = Command::new(bin.join("rakia"))
        .args(["-c", "printf '%s' \"$0\""])
        .env_clear()
        .env("BIN_STORE", store.root().parent().unwrap())
        .current_dir(tmp.path())
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(output.stdout, b"rakia");
    let raw = std::ffi::OsString::from_vec(vec![b'x', 0xff]);
    let output = Command::new(bin.join("rakia"))
        .args(["-c", "printf '%s' \"$1\"", "arg0"])
        .arg(raw)
        .env_clear()
        .env("BIN_STORE", store.root().parent().unwrap())
        .current_dir(tmp.path())
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(output.stdout, [b'x', 0xff]);
}
#[test]
fn two_processes_publish_one_pin_using_bin_store_override() {
    let tool = tempfile::tempdir().unwrap();
    let (tmp, store, bin, cid) = setup("epr", &stand_in(tool.path(), "echo \"$@\""));
    let mut children = Vec::new();
    for _ in 0..2 {
        children.push(
            Command::new(bin.join("epr"))
                .arg("hello")
                .env_clear()
                .env("BIN_STORE", store.root().parent().unwrap())
                .env("ELOHIM_SESSION_ID", "same")
                .current_dir(tmp.path())
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap(),
        );
    }
    for mut child in children {
        assert!(child.wait().unwrap().success());
    }
    let value: serde_json::Value =
        serde_json::from_slice(&fs::read(store.root().join("sessions/same")).unwrap()).unwrap();
    assert_eq!(value["cid"], cid);
    assert_eq!(
        fs::read_dir(store.root().join("sessions")).unwrap().count(),
        1
    );
}

#[test]
fn redirected_store_refuses_running_launcher_candidate() {
    let (tmp, store, bin, _) = setup("epr", Path::new("/bin/echo"));
    let output = Command::new("timeout")
        .arg("2")
        .arg(bin.join("epr"))
        .env_clear()
        .env("EPR_STORE", store.root())
        .env("EPR_BIN", bin.join("epr"))
        .current_dir(tmp.path())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(127));
    assert!(String::from_utf8_lossy(&output.stderr).contains("launcher-alias"));
}

#[test]
fn a_release_of_the_store_is_told_its_own_release_address() {
    let (tmp, store, bin, cid) = setup("epr", Path::new("/bin/bash"));
    let output = Command::new(bin.join("epr"))
        .args(["-c", "printf '%s' \"$EPR_BIN_RECORD\""])
        .env_clear()
        .env("BIN_STORE", store.root().parent().unwrap())
        .env("EPR_BIN_RECORD", "release:someone-else")
        .current_dir(tmp.path())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("release:{cid}")
    );
}

#[test]
fn a_launched_tool_that_starts_a_second_launched_tool_gives_it_its_own_address_not_the_parents() {
    let (tmp, store, bin, cid) = setup("epr", Path::new("/bin/bash"));
    let (_child_tmp, child_store, child_bin, child_cid) = setup("brit", Path::new("/bin/bash"));
    assert_ne!(cid, child_cid);
    let output = Command::new(bin.join("epr"))
        .args([
            "-c",
            r#"printf '%s\n' "$EPR_BIN_RECORD"
BIN_STORE="$1" EPR_BIN_TOOLS="$2" "$3" -c 'printf "%s" "$EPR_BIN_RECORD"'"#,
            "parent",
        ])
        .arg(child_store.root().parent().unwrap())
        .arg(child_bin.join("bin-tools.json"))
        .arg(child_bin.join("brit"))
        .env_clear()
        .env("BIN_STORE", store.root().parent().unwrap())
        .current_dir(tmp.path())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("release:{cid}\nrelease:{child_cid}")
    );
}

#[test]
fn a_candidate_named_by_an_override_is_told_no_release_address() {
    let (tmp, store, bin, _) = setup("epr", Path::new("/bin/bash"));
    let output = Command::new(bin.join("epr"))
        // A leading -c is a daemon in this registry and would ignore candidate overrides.
        .args([
            "--noprofile",
            "-c",
            "printf '%s' \"${EPR_BIN_RECORD+present}\"",
        ])
        .env_clear()
        .env("BIN_STORE", store.root().parent().unwrap())
        .env("EPR_BIN", "/bin/bash")
        .env("EPR_BIN_RECORD", "release:inherited")
        .current_dir(tmp.path())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty());
}

/// Whether a `/proc/<pid>/status` text says SIGCHLD is ignored (its `SigIgn` mask).
fn status_ignores_sigchld(status: &[u8]) -> bool {
    let status = String::from_utf8_lossy(status);
    let mask = status
        .lines()
        .find_map(|line| line.strip_prefix("SigIgn:"))
        .map(|mask| u64::from_str_radix(mask.trim(), 16).unwrap())
        .expect("a SigIgn line");
    mask & (1 << (libc::SIGCHLD - 1)) != 0
}

/// Makes `command` start with SIGCHLD ignored, as a parent that ignores it leaves its children
/// across exec.
fn under_ignored_sigchld(command: &mut Command) -> &mut Command {
    use std::os::unix::process::CommandExt;
    // SAFETY: between fork and exec the closure only calls `signal`, which is
    // async-signal-safe, and touches no lock or allocation.
    unsafe {
        command.pre_exec(|| {
            if libc::signal(libc::SIGCHLD, libc::SIG_IGN) == libc::SIG_ERR {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        })
    }
}

/// Set on the stand-in run by [`the_launcher_execs_its_tool_with_sigchld_at_its_default`]: it
/// makes [`sigchld_probe_stand_in`] write this process's `/proc/self/status` and exit.
const SIGCHLD_PROBE: &str = "LAUNCHER_TEST_SIGCHLD_PROBE";

/// The tool the SIGCHLD test launches: this test binary itself, run with only this test
/// selected. Inert in an ordinary run. A host program cannot stand in here: a shell installs
/// its own SIGCHLD disposition (so it would hide what the launcher passes on), and a multicall
/// coreutils refuses to run under the tool's name.
#[test]
fn sigchld_probe_stand_in() {
    use std::io::Write;
    // Act only when both hold: the variable is set and this process was started with exactly
    // the probe's arguments. Either alone (a variable left in the outer environment, or an
    // ordinary run that selects this test) leaves the test a no-op that returns normally.
    let exact = std::env::args().skip(1).eq(PROBE_ARGS.iter().copied());
    if std::env::var_os(SIGCHLD_PROBE).is_none() || !exact {
        return;
    }
    let status = fs::read("/proc/self/status").unwrap();
    std::io::stdout().write_all(&status).unwrap();
    std::io::stdout().flush().unwrap();
    std::process::exit(0);
}

/// Arguments that make a copy of this test binary run only [`sigchld_probe_stand_in`].
const PROBE_ARGS: [&str; 4] = [
    "sigchld_probe_stand_in",
    "--exact",
    "--nocapture",
    "--test-threads=1",
];

/// The probe acts only on its exact arguments: with the variable set in the outer environment,
/// an ordinary run that merely includes the stand-in runs it as a no-op and reports normally,
/// rather than ending the test binary early with exit 0.
#[test]
fn an_ordinary_run_with_the_probe_variable_set_runs_to_its_summary() {
    let ordinary = Command::new(std::env::current_exe().unwrap())
        .args(["sigchld_probe_stand_in", "--test-threads=1"])
        .env(SIGCHLD_PROBE, "1")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&ordinary.stdout);
    assert!(ordinary.status.success(), "{stdout}");
    assert!(
        stdout.contains("test result: ok. 1 passed"),
        "the run reached libtest's summary: {stdout}"
    );
    assert!(
        !stdout.contains("SigIgn:"),
        "the probe stayed inert: {stdout}"
    );
}

/// A launcher started with SIGCHLD ignored execs its tool with SIGCHLD at its default: the
/// tool, here the probe that writes its own `/proc/self/status`, reports no SIGCHLD in
/// `SigIgn`. The same program started directly under the same parent reports it ignored,
/// which is what an exec passes on when nothing resets it.
#[test]
fn the_launcher_execs_its_tool_with_sigchld_at_its_default() {
    let probe = std::env::current_exe().unwrap();
    let (tmp, store, bin, _) = setup("brit", &probe);
    let direct = under_ignored_sigchld(&mut Command::new(&probe))
        .args(PROBE_ARGS)
        .env_clear()
        .env(SIGCHLD_PROBE, "1")
        .output()
        .unwrap();
    assert!(direct.status.success());
    assert!(
        status_ignores_sigchld(&direct.stdout),
        "the parent must leave SIGCHLD ignored across exec"
    );

    let launched = under_ignored_sigchld(&mut Command::new(bin.join("brit")))
        .args(PROBE_ARGS)
        .env_clear()
        .env("BIN_STORE", store.root().parent().unwrap())
        .env(SIGCHLD_PROBE, "1")
        .current_dir(tmp.path())
        .output()
        .unwrap();
    assert!(
        launched.status.success(),
        "{}",
        String::from_utf8_lossy(&launched.stderr)
    );
    assert!(!status_ignores_sigchld(&launched.stdout));
}
