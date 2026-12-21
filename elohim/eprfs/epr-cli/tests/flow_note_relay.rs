//! Contract `flow-note-relay@1` (station `agents-arrive-briefed/Sandboxed-step-writes-notes`):
//! a note made in a linked worktree whose device store the process cannot write is checked in
//! full, left as one request in the relay directory the shift launcher declared inside the
//! worktree, and the verb exits 0 saying it is deferred. Only a finding or a correction relays
//! (`--on`, `--kind observation|correction`, `--reason`; never `--closes`); any other kind or
//! flag, no relay, a relay outside the worktree, or any other write verb refuses with the message
//! that names the launcher's relay, never a writable root.
//!
//! The session is the runtime's, declared through `ELOHIM_SESSION_ID` as a runtime would export
//! it; a relayed note names no `--session` of its own.
//!
//! The sandbox is real: each sandboxed run is `unshare -rm` with the main checkout's
//! `.eprfs/status` bind-mounted read-only, the same refusal (EROFS) a Codex workspace-write
//! sandbox gives. Where the host cannot make a user namespace, the tests print SKIP and pass.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use tempfile::TempDir;

const FIXTURE_DATE: &str = "2026-12-20T00:00:00+00:00";
const SESSION: &str = "relay-fixture-session";
const RELAY_ENV: &str = "EPR_FLOW_NOTE_RELAY";

fn git(root: &Path, args: &[&str]) {
    let out = elohim_epr_cli::process::build_command("git", args, root, &[])
        .env("GIT_AUTHOR_NAME", "Fixture Author")
        .env("GIT_COMMITTER_NAME", "Fixture Author")
        .env("GIT_AUTHOR_EMAIL", "fixture@example.test")
        .env("GIT_COMMITTER_EMAIL", "fixture@example.test")
        .env("GIT_AUTHOR_DATE", FIXTURE_DATE)
        .env("GIT_COMMITTER_DATE", FIXTURE_DATE)
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

struct Fixture {
    _dir: TempDir,
    main: PathBuf,
    worktree: PathBuf,
    relay: PathBuf,
    outside: PathBuf,
    key: PathBuf,
    proc_root: PathBuf,
}

/// A committed main checkout with a flow log, a linked worktree of it, and an empty relay
/// directory inside the worktree where a shift launcher would put it.
fn fixture() -> Fixture {
    let dir = tempfile::tempdir().expect("tempdir");
    let main = dir.path().join("main");
    std::fs::create_dir_all(main.join(".epr-meta")).unwrap();
    std::fs::write(
        main.join(".epr-meta/repository.yaml"),
        "version: 1\nagent: repo:ethosengine/elohim\n",
    )
    .unwrap();
    std::fs::create_dir_all(main.join("docs")).unwrap();
    std::fs::write(main.join("docs/a.md"), "# A\nbody\n").unwrap();
    git(&main, &["init", "-q"]);
    git(&main, &["add", "-A"]);
    git(&main, &["commit", "-qm", "fixture"]);
    let worktree = dir.path().join("wt");
    git(
        &main,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            worktree.to_str().unwrap(),
        ],
    );
    let relay = worktree.join(".shift/operations/step/note-relay-1");
    std::fs::create_dir_all(&relay).unwrap();
    let outside = dir.path().join("outside-relay");
    std::fs::create_dir_all(&outside).unwrap();
    let key = dir.path().join("keys/ed25519.seed");
    let proc_root = dir.path().join("no-proc");
    std::fs::create_dir_all(&proc_root).unwrap();
    let fixture = Fixture {
        main: main.canonicalize().unwrap(),
        worktree: worktree.canonicalize().unwrap(),
        relay: relay.canonicalize().unwrap(),
        outside,
        key,
        proc_root,
        _dir: dir,
    };
    // One note from the main checkout, so the device log exists before the sandbox.
    let first = fixture.epr(&fixture.main, false, None, &note_args("first, from main"));
    assert!(first.status.success(), "{}", text(&first));
    fixture
}

impl Fixture {
    /// `epr <args>` in `cwd`, sandboxed (the main checkout's status directory read-only) or not,
    /// with `relay` as the launcher's declared relay.
    fn epr(&self, cwd: &Path, sandboxed: bool, relay: Option<&Path>, args: &[&str]) -> Output {
        let epr = env!("CARGO_BIN_EXE_epr");
        let status = self.main.join(".eprfs/status");
        let mut command = if sandboxed {
            let mut command = Command::new("unshare");
            command.args(["-rm", "sh", "-c"]).arg(
                "mount --bind \"$1\" \"$1\" && mount -o remount,bind,ro \"$1\" && shift && exec \"$@\"",
            );
            command.arg("sh").arg(&status).arg(epr);
            command
        } else {
            Command::new(epr)
        };
        command
            .args(args)
            .current_dir(cwd)
            .env(elohim_epr_cli::device_key::DEVICE_KEY_ENV, &self.key)
            .env("EPR_PROC_ROOT", &self.proc_root)
            .env("EPR_UNDER_TEST", "1")
            .env_remove("CLAUDE_CODE_SESSION_ID")
            .env_remove("CLAUDE_SESSION_ID")
            // The step's own session, as its runtime declares it: a relayed note names none.
            .env("ELOHIM_SESSION_ID", SESSION)
            .env_remove("ELOHIM_SESSION_OWNER_PID")
            .env_remove("EPR_SESSION_LAZY")
            .env_remove("EPR_SESSION_ID")
            .env_remove("CODEX_SESSION_ID")
            .env_remove("CODEX_THREAD_ID")
            .env_remove(RELAY_ENV);
        if let Some(relay) = relay {
            command.env(RELAY_ENV, relay);
        }
        command.output().expect("epr runs")
    }

    fn main_log(&self) -> Vec<u8> {
        std::fs::read(self.main.join(".eprfs/status/flows.jsonl")).unwrap()
    }

    fn requests(&self) -> Vec<PathBuf> {
        let mut found: Vec<PathBuf> = std::fs::read_dir(&self.relay)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        found.sort();
        found
    }
}

fn note_args(reason: &str) -> Vec<&str> {
    vec![
        "flow",
        "note",
        "--on",
        "docs/a.md",
        "--kind",
        "observation",
        "--reason",
        reason,
    ]
}

fn text(output: &Output) -> String {
    format!(
        "exit {:?}\nstdout: {}\nstderr: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

/// Whether this host can make the read-only sandbox the tests stand in for Codex's.
fn sandbox_available() -> bool {
    let probe = Command::new("unshare").args(["-rm", "true"]).output();
    let ok = probe.is_ok_and(|output| output.status.success());
    if !ok {
        eprintln!("SKIP: no user namespace here (unshare -rm); the relay sandbox cannot be built");
    }
    ok
}

fn assert_relay_refusal(output: &Output) {
    assert!(!output.status.success(), "{}", text(output));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("shift launcher"), "{}", text(output));
    assert!(stderr.contains(RELAY_ENV), "{}", text(output));
    assert!(stderr.contains("outside the sandbox"), "{}", text(output));
    assert!(!stderr.contains("writable_roots"), "{}", text(output));
}

#[test]
fn a_sandboxed_note_with_a_relay_is_checked_deferred_and_left_as_one_request() {
    if !sandbox_available() {
        return;
    }
    let fx = fixture();
    let before = fx.main_log();
    let args = note_args("RELAY-PROBE fixture: deferred from the sandbox");
    let output = fx.epr(&fx.worktree, true, Some(&fx.relay), &args);
    assert!(output.status.success(), "{}", text(&output));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.starts_with("DEFERRED:"), "{}", text(&output));
    assert!(stdout.contains("no CID exists yet"), "{}", text(&output));

    // Nothing reached either store; one request waits in the relay.
    assert_eq!(fx.main_log(), before, "the device store is untouched");
    assert!(!fx.worktree.join(".eprfs/status/flows.jsonl").exists());
    let requests = fx.requests();
    assert_eq!(requests.len(), 1, "{requests:?}");
    let request: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&requests[0]).unwrap()).unwrap();
    assert_eq!(request["contract"], "flow-note-relay@1", "{request}");
    let given: Vec<&str> = args[2..].to_vec();
    assert_eq!(request["args"], serde_json::json!(given), "{request}");
    assert_eq!(request["session"], SESSION, "{request}");
    assert_eq!(
        request["worktree"],
        fx.worktree.display().to_string(),
        "{request}"
    );
    assert!(request["requestedAt"].is_string(), "{request}");

    // What the launcher does after the step: the request's own arguments, outside the sandbox,
    // in the worktree, land the note in the device store.
    let mut replay: Vec<String> = vec!["flow".into(), "note".into()];
    replay.extend(
        request["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(|arg| arg.as_str().unwrap().to_string()),
    );
    replay.extend(["--session".into(), SESSION.into(), "--json".into()]);
    let replay: Vec<&str> = replay.iter().map(String::as_str).collect();
    let landed = fx.epr(&fx.worktree, false, None, &replay);
    assert!(landed.status.success(), "{}", text(&landed));
    let outcome: serde_json::Value = serde_json::from_slice(&landed.stdout).unwrap();
    let cid = outcome["record_cid"].as_str().unwrap().to_string();
    assert!(outcome["appended"].as_bool().unwrap(), "{outcome}");
    let log = String::from_utf8(fx.main_log()).unwrap();
    assert!(
        log.contains(&cid),
        "the note is in the main checkout's store"
    );
}

#[test]
fn a_bad_note_is_refused_in_the_sandbox_and_leaves_no_request() {
    if !sandbox_available() {
        return;
    }
    let fx = fixture();
    let before = fx.main_log();
    let mut bad_kind = note_args("RELAY-PROBE fixture: bad kind");
    bad_kind[5] = "not-a-kind";
    let output = fx.epr(&fx.worktree, true, Some(&fx.relay), &bad_kind);
    assert!(!output.status.success(), "{}", text(&output));
    let mut bad_target = note_args("RELAY-PROBE fixture: no such target");
    bad_target[3] = "docs/missing.md";
    let output = fx.epr(&fx.worktree, true, Some(&fx.relay), &bad_target);
    assert!(!output.status.success(), "{}", text(&output));
    assert!(
        !String::from_utf8_lossy(&output.stdout).contains("DEFERRED"),
        "{}",
        text(&output)
    );
    assert!(fx.requests().is_empty(), "{:?}", fx.requests());
    assert_eq!(fx.main_log(), before);
}

#[test]
fn without_a_relay_in_the_worktree_the_sandboxed_note_refuses_naming_the_launcher() {
    if !sandbox_available() {
        return;
    }
    let fx = fixture();
    let before = fx.main_log();
    let args = note_args("RELAY-PROBE fixture: no relay");

    let none = fx.epr(&fx.worktree, true, None, &args);
    assert_relay_refusal(&none);

    let outside = fx.epr(&fx.worktree, true, Some(&fx.outside), &args);
    assert_relay_refusal(&outside);
    assert!(
        String::from_utf8_lossy(&outside.stderr).contains("not inside the worktree"),
        "{}",
        text(&outside)
    );
    assert_eq!(std::fs::read_dir(&fx.outside).unwrap().count(), 0);

    let mut rooted = args.clone();
    let worktree = fx.worktree.display().to_string();
    rooted.extend(["--root", worktree.as_str()]);
    let rooted = fx.epr(&fx.worktree, true, Some(&fx.relay), &rooted);
    assert_relay_refusal(&rooted);
    assert!(
        String::from_utf8_lossy(&rooted.stderr).contains("--root"),
        "{}",
        text(&rooted)
    );

    assert!(fx.requests().is_empty(), "{:?}", fx.requests());
    assert_eq!(fx.main_log(), before);
    assert!(!fx.worktree.join(".eprfs/status/flows.jsonl").exists());
}

#[test]
fn only_the_note_defers_every_other_write_verb_refuses_in_the_sandbox() {
    if !sandbox_available() {
        return;
    }
    let fx = fixture();
    let before = fx.main_log();
    for args in [
        vec![
            "flow",
            "claim",
            "--on",
            "docs/a.md",
            "--as",
            "agent:fixture@test",
            "--session",
            SESSION,
        ],
        vec![
            "flow",
            "fulfill",
            "--on",
            "docs/a.md",
            "--report",
            "docs/a.md",
            "--session",
            SESSION,
        ],
        vec![
            "actor",
            "claim",
            "--as",
            "agent:fixture@test",
            "--session",
            SESSION,
        ],
    ] {
        let output = fx.epr(&fx.worktree, true, Some(&fx.relay), &args);
        assert_relay_refusal(&output);
    }
    assert!(fx.requests().is_empty(), "{:?}", fx.requests());
    assert_eq!(fx.main_log(), before);
}

#[test]
fn only_a_finding_or_a_correction_defers_and_any_other_note_refuses_at_ask_time() {
    if !sandbox_available() {
        return;
    }
    let fx = fixture();
    let before = fx.main_log();
    let mut correction = note_args("RELAY-PROBE fixture: a correction relays");
    correction[5] = "correction";
    let output = fx.epr(&fx.worktree, true, Some(&fx.relay), &correction);
    assert!(output.status.success(), "{}", text(&output));
    assert_eq!(fx.requests().len(), 1, "{:?}", fx.requests());
    std::fs::remove_file(&fx.requests()[0]).unwrap();

    let note = note_args("RELAY-PROBE fixture: refused at ask time");
    let mut ruling = note.clone();
    ruling[5] = "ruling";
    let mut verdict = note.clone();
    verdict[5] = "verdict";
    verdict.extend(["--verdict", "approved"]);
    let with = |extra: &[&'static str]| {
        let mut args = note.clone();
        args.extend_from_slice(extra);
        args
    };
    for args in [
        ruling,
        verdict,
        with(&["--bind-actor", "bafyclaim", "--session", SESSION]),
        with(&["--session", SESSION]),
        with(&["--report", "docs/a.md"]),
        with(&["--closes", "bafyreigarbagenotacid"]),
        with(&["--as", "human:fixture"]),
        with(&["--json"]),
        with(&["--dated-by", "HEAD"]),
        with(&["--on", "docs/a.md"]),
    ] {
        let output = fx.epr(&fx.worktree, true, Some(&fx.relay), &args);
        assert!(!output.status.success(), "{args:?}: {}", text(&output));
        assert!(
            !String::from_utf8_lossy(&output.stdout).contains("DEFERRED"),
            "{args:?}: {}",
            text(&output)
        );
        assert!(fx.requests().is_empty(), "{args:?}: {:?}", fx.requests());
    }
    // The refusal says where such a record is made, as every other sandboxed write does.
    let mut ruling = note.clone();
    ruling[5] = "ruling";
    assert_relay_refusal(&fx.epr(&fx.worktree, true, Some(&fx.relay), &ruling));
    assert_eq!(fx.main_log(), before);
}
