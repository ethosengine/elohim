#[path = "support/exec_settle.rs"]
mod exec_settle;

use elohim_epr_rea::feedback_capacity::Capacity;
use serde_json::{json, Value};
use std::{
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Command, Output},
};

fn fixture() -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("fixture");
    std::fs::create_dir(root.path().join(".epr-meta")).expect("policy directory");
    let parameters = json!({"totalBytes":180000,"activeBytes":50000,"replacementBytes":50000,
        "controlBytes":80000,"recordBytes":12000,"triggerPercent":85,"resetPercent":70,
        "routineDays":7,"resolvedDays":30,"recentReceipts":2,"dwellSeconds":0});
    let precedent = json!({"id":"fixture-retention","version":1,"binding":"binding-local",
        "permits":["reclaim-eligible-feedback"],"parameter-bounds":{"routineDays":{"min":7},
        "resolvedDays":{"min":30},"controlBytes":{"min":65536},"recentReceipts":{"min":1,"max":32}},
        "established_by":"operator-fixture","why":"bounded private evidence","supersedes":null,
        "scope":{"path":".eprfs/status/feedback"},"measure":parameters,"permitted-local-parameters":[]});
    let capacity =
        Capacity::resolve("fixture-retention@1".into(), precedent, json!({})).expect("capacity");
    std::fs::write(root.path().join(".epr-meta/feedback-policy.json"), json!({
        "id":"fixture@1","authority":"human:fixture","participant":null,
        "producers":["human","genesis","brit","brit-guard"],"automaticCapture":true,
        "deliberateEvidence":true,"response":"repair","sharing":"separately-authorized","capacity":capacity
    }).to_string()).expect("policy");
    root
}

fn run(root: &Path, args: &[&str]) -> (Output, Value) {
    let output = Command::new(env!("CARGO_BIN_EXE_epr"))
        .args(["feedback", "qualify"])
        .args(args)
        .arg("--root")
        .arg(root)
        .arg("--json")
        .env("EPR_BIN", "/wrong-epr")
        .env("BRIT_BIN", "/wrong-brit")
        .env("EPR_PIN_CID", "wrong-pin")
        .env("BRIT_PIN_CID", "wrong-pin")
        .output()
        .expect("qualification");
    let value = serde_json::from_slice(&output.stdout).expect("structured witness");
    (output, value)
}

/// The probe contract brit-cli/tests/feedback.rs pins at brit-v0.3.13, brit-v0.3.16 and
/// brit-v0.3.17, as a shell: `status --no-write` exits 0 in a repository with a commit and
/// captures claim brit/command:status, operation status, outcome passed; `log
/// --unknown-secret-option` exits 2 and captures operation log, outcome refused, never the
/// option. A display (`--version`, `--help`) captures nothing, as since brit f3831cc3f.
const CONTRACT: &str = r#"#!/bin/sh
[ "$1" = --exec-probe ] && exit 0
case "$*" in
  "status --no-write")
    git rev-parse --verify --quiet HEAD >/dev/null 2>&1 || exit 1
    code=0; operation=status; outcome=passed; claim=brit/command:status;;
  "log --unknown-secret-option") code=2; operation=log; outcome=refused; claim=;;
  *) exit 0;;
esac
@SUCCESS_CAPTURE@
EPR_FEEDBACK_CLAIM=$claim epr feedback capture --producer brit --operation "$operation" --outcome "$outcome" --invocation "$EPR_FEEDBACK_INVOCATION" --root "$EPR_FEEDBACK_ROOT" --json >/dev/null 2>&1 || @NOTICE@
@MARK@
exit "$code"
"#;

/// Write `body` as an executable Brit, settled past ETXTBSY before anything runs it.
fn write_brit(root: &Path, name: &str, body: &str) -> std::path::PathBuf {
    let script = root.join(name);
    std::fs::write(&script, body).expect("producer");
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).expect("executable");
    exec_settle::settle_exec(&script, &["--exec-probe"]);
    script
}

fn contracted(success_capture: &str, notice: &str, mark: &str) -> String {
    CONTRACT
        .replace("@SUCCESS_CAPTURE@", success_capture)
        .replace("@NOTICE@", notice)
        .replace("@MARK@", mark)
}

fn producer(root: &Path) -> std::path::PathBuf {
    write_brit(
        root,
        "fixture-brit",
        &contracted(":", "echo 'feedback capture gap' >&2", ":"),
    )
}

#[test]
fn recorder_only_is_explicit_and_leaves_the_real_store_untouched() {
    let root = fixture();
    std::fs::create_dir_all(root.path().join(".eprfs/status")).expect("private source");
    let source = root.path().join(".eprfs/status/feedback.jsonl");
    std::fs::write(&source, "untouched-private-evidence\n").expect("private source");
    let (output, witness) = run(root.path(), &["--recorder-only"]);
    assert!(output.status.success(), "{}", witness);
    assert_eq!(witness["checkId"], "private-feedback-loop");
    assert_eq!(witness["outcome"], "passed");
    assert_eq!(witness["observed"]["mode"], "recorder-only");
    assert_eq!(witness["observed"]["pairQualified"], false);
    assert_eq!(witness["observed"]["admitted"], false);
    assert_eq!(
        std::fs::read_to_string(source).expect("preserved"),
        "untouched-private-evidence\n"
    );
    assert!(!root.path().join(".eprfs/status/flows.jsonl").exists());
}

#[test]
fn pair_qualification_exercises_capture_proposal_and_recorder_failure() {
    let root = fixture();
    let brit = producer(root.path());
    let (output, witness) = run(root.path(), &["--brit", brit.to_str().expect("path")]);
    assert!(output.status.success(), "{witness}");
    assert_eq!(witness["observed"]["mode"], "pair");
    assert_eq!(witness["observed"]["pairQualified"], true);
    assert_eq!(witness["observed"]["recorderFailurePreservesExit"], true);
    assert_eq!(
        witness["observed"]["occurrences"]
            .as_array()
            .expect("occurrences")
            .len(),
        2
    );
    assert!(!root.path().join(".eprfs").exists());
}

#[test]
fn a_brit_capturing_on_the_contracted_probes_qualifies_the_pair_in_a_committed_fixture() {
    let root = fixture();
    let brit = producer(root.path());
    let (output, witness) = run(root.path(), &["--brit", brit.to_str().expect("path")]);
    assert!(output.status.success(), "{witness}");
    assert_eq!(witness["outcome"], "passed");
    assert_eq!(witness["observed"]["mode"], "pair");
    assert_eq!(witness["observed"]["pairQualified"], true);
}

#[test]
fn a_brit_that_captures_nothing_on_the_success_probe_fails_the_pair() {
    let root = fixture();
    // Exit 0 on the success probe with no capture, as brit 0.3.17 does on `--version`.
    let brit = write_brit(
        root.path(),
        "fixture-brit-silent",
        &contracted(
            r#"[ "$operation" = status ] && exit 0"#,
            "echo 'feedback capture gap' >&2",
            ":",
        ),
    );
    let (output, witness) = run(root.path(), &["--brit", brit.to_str().expect("path")]);
    assert!(!output.status.success(), "{witness}");
    assert_eq!(witness["outcome"], "failed");
    assert_eq!(
        witness["summary"],
        "The pair did not retain both command outcomes."
    );
    assert_eq!(witness["observed"]["mode"], "pair");
    assert_eq!(witness["observed"]["pairQualified"], false);
}

#[test]
fn two_consecutive_qualifications_in_one_session_both_pass() {
    let root = fixture();
    // Brit records a success once per claim, outcome and session. These markers outlive each
    // qualification's fixture, keyed like Brit's on the inherited session and the invocation,
    // so only a run that is its own session captures its success again.
    let markers = tempfile::tempdir().expect("markers");
    let brit = write_brit(
        root.path(),
        "fixture-brit-marked",
        &contracted(
            r#"key=$(printf '%s|' "$ELOHIM_SESSION_ID" "$CLAUDE_SESSION_ID" "$CLAUDE_CODE_SESSION_ID" "$CODEX_THREAD_ID" "$CODEX_SESSION_ID" "$EPR_FEEDBACK_INVOCATION" "$claim" "$outcome" | cksum | tr ' ' -); [ -n "$claim" ] && [ -e "$FEEDBACK_TEST_MARKERS/$key" ] && exit "$code""#,
            "echo 'feedback capture gap' >&2",
            r#"[ -n "$claim" ] && : > "$FEEDBACK_TEST_MARKERS/$key""#,
        ),
    );
    for attempt in ["first", "second"] {
        let output = Command::new(env!("CARGO_BIN_EXE_epr"))
            .args(["feedback", "qualify", "--brit"])
            .arg(&brit)
            .arg("--root")
            .arg(root.path())
            .arg("--json")
            .env("FEEDBACK_TEST_MARKERS", markers.path())
            .output()
            .expect("qualification");
        let witness: Value = serde_json::from_slice(&output.stdout).expect("structured witness");
        assert!(output.status.success(), "{attempt}: {witness}");
        assert_eq!(witness["observed"]["pairQualified"], true, "{attempt}");
    }
    assert!(
        std::fs::read_dir(markers.path()).expect("markers").count() >= 2,
        "each run kept a success marker of its own"
    );
}

/// A Brit that prints its capture-gap notice once per session, the way brit sprint 5 item 7 does:
/// silent under BRIT_QUIET=1, and otherwise only when it can claim the notice file under
/// $XDG_CACHE_HOME/brit/feedback-notices.
fn once_per_session_producer(root: &Path) -> std::path::PathBuf {
    write_brit(
        root,
        "fixture-brit-once",
        &contracted(
            ":",
            r#"{ [ "$BRIT_QUIET" = 1 ] || { notices="$XDG_CACHE_HOME/brit/feedback-notices"; mkdir -p "$notices" && ( set -C; : > "$notices/session-fixture" ) 2>/dev/null && echo 'feedback capture gap' >&2; }; }"#,
            ":",
        ),
    )
}

#[test]
fn a_brit_that_notices_once_per_session_still_qualifies_from_a_session_that_already_claimed_it() {
    let root = fixture();
    let brit = once_per_session_producer(root.path());
    // The calling session already claimed the notice and asked Brit to be quiet: the probe must
    // not inherit either, or the recorder failure it checks would be invisible.
    let claimed = tempfile::tempdir().expect("claimed cache");
    let notices = claimed.path().join("brit/feedback-notices");
    std::fs::create_dir_all(&notices).expect("notice directory");
    std::fs::write(notices.join("session-fixture"), "").expect("claimed notice");
    let output = Command::new(env!("CARGO_BIN_EXE_epr"))
        .args([
            "feedback",
            "qualify",
            "--brit",
            brit.to_str().expect("path"),
        ])
        .arg("--root")
        .arg(root.path())
        .arg("--json")
        .env("EPR_BIN", "/wrong-epr")
        .env("BRIT_BIN", "/wrong-brit")
        .env("EPR_PIN_CID", "wrong-pin")
        .env("BRIT_PIN_CID", "wrong-pin")
        .env("XDG_CACHE_HOME", claimed.path())
        .env("BRIT_QUIET", "1")
        .output()
        .expect("qualification");
    let witness: Value = serde_json::from_slice(&output.stdout).expect("structured witness");
    assert!(output.status.success(), "{witness}");
    assert_eq!(witness["observed"]["pairQualified"], true);
    assert_eq!(witness["observed"]["recorderFailurePreservesExit"], true);
}

/// Every path under `dir` with its mode, size and modification time, sorted.
fn listing(dir: &Path) -> Vec<String> {
    use std::os::unix::fs::MetadataExt;
    let mut rows = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(path) = pending.pop() {
        let metadata = std::fs::symlink_metadata(&path).expect("listed");
        rows.push(format!(
            "{} {:o} {} {}",
            path.display(),
            metadata.mode(),
            metadata.len(),
            metadata.mtime_nsec() + metadata.mtime() * 1_000_000_000
        ));
        if metadata.is_dir() {
            for entry in std::fs::read_dir(&path).expect("directory") {
                pending.push(entry.expect("entry").path());
            }
        }
    }
    rows.sort();
    rows
}

#[test]
fn qualification_writes_nothing_in_the_device_session_store() {
    let root = fixture();
    // The device's real store as a probe would find it: a key beside a sessions directory.
    let device = tempfile::tempdir().expect("device config home");
    let key_dir = device.path().join("elohim/device");
    std::fs::create_dir_all(key_dir.join("sessions")).expect("sessions");
    std::fs::write(key_dir.join("ed25519.seed"), [7_u8; 32]).expect("seed");
    std::fs::set_permissions(
        key_dir.join("ed25519.seed"),
        std::fs::Permissions::from_mode(0o600),
    )
    .expect("seed mode");
    std::fs::set_permissions(&key_dir, std::fs::Permissions::from_mode(0o700)).expect("mode");
    std::fs::set_permissions(
        key_dir.join("sessions"),
        std::fs::Permissions::from_mode(0o755),
    )
    .expect("sessions mode");
    let before = listing(device.path());
    // A Brit whose probes run other epr verbs, as `brit context` runs `epr flow context`: once
    // with the environment it was given, once asking for a lazy open itself as bin-launch does.
    let seen = tempfile::tempdir().expect("seen");
    let brit = write_brit(
        root.path(),
        "fixture-brit-epr",
        &contracted(
            r#"printf '%s\n' "${EPR_SESSION_LAZY-unset}" >> "$FEEDBACK_TEST_SEEN/lazy"; epr view >/dev/null 2>&1; EPR_SESSION_LAZY=1 epr view >/dev/null 2>&1"#,
            "echo 'feedback capture gap' >&2",
            ":",
        ),
    );
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let output = Command::new(env!("CARGO_BIN_EXE_epr"))
        .args(["feedback", "qualify", "--brit"])
        .arg(&brit)
        .arg("--root")
        .arg(root.path())
        .arg("--json")
        // As bin-launch hands `epr feedback` to a session: lazy, with a fresh session id.
        .env("EPR_SESSION_LAZY", "1")
        .env(
            "ELOHIM_SESSION_ID",
            format!("qualify-fresh-{}-{nanos}", std::process::id()),
        )
        .env("XDG_CONFIG_HOME", device.path())
        .env_remove("ELOHIM_DEVICE_KEY_FILE")
        .env("FEEDBACK_TEST_SEEN", seen.path())
        .output()
        .expect("qualification");
    let witness: Value = serde_json::from_slice(&output.stdout).expect("structured witness");
    assert!(output.status.success(), "{witness}");
    assert_eq!(witness["observed"]["pairQualified"], true);
    let lazy = std::fs::read_to_string(seen.path().join("lazy")).expect("probes ran");
    assert_eq!(lazy.lines().count(), 4, "{lazy}");
    assert!(lazy.lines().all(|line| line == "unset"), "{lazy}");
    assert_eq!(
        listing(device.path()),
        before,
        "a probe wrote the device's session store"
    );
}

#[test]
fn a_success_captured_under_another_operation_or_claim_fails_the_pair() {
    let contracted_success =
        "code=0; operation=status; outcome=passed; claim=brit/command:status;;";
    for (name, success) in [
        // The claim names `log`: the right outcome, under the wrong operation.
        (
            "claim-log",
            "code=0; operation=log; outcome=passed; claim=brit/command:log;;",
        ),
        // An operation capture of `log`.
        (
            "operation-log",
            "code=0; operation=log; outcome=passed; claim=;;",
        ),
        // The right operation, but not the claim the pinned success probe captures.
        (
            "operation-status",
            "code=0; operation=status; outcome=passed; claim=;;",
        ),
        (
            "claim-other",
            "code=0; operation=status; outcome=passed; claim=brit/command:other;;",
        ),
    ] {
        let root = fixture();
        let script = contracted(":", "echo 'feedback capture gap' >&2", ":");
        assert!(script.contains(contracted_success));
        let brit = write_brit(
            root.path(),
            &format!("fixture-brit-{name}"),
            &script.replace(contracted_success, success),
        );
        let (output, witness) = run(root.path(), &["--brit", brit.to_str().expect("path")]);
        assert!(!output.status.success(), "{name}: {witness}");
        assert_eq!(witness["outcome"], "failed", "{name}");
        assert_eq!(
            witness["summary"], "Retained command outcome does not match.",
            "{name}"
        );
        assert_eq!(witness["observed"]["pairQualified"], false, "{name}");
    }
}

#[test]
fn another_runs_capture_of_the_same_operation_and_outcome_is_not_counted() {
    let root = fixture();
    // The success is retained under another run's invocation, with this probe's operation,
    // outcome and claim: two rows, the right words, and only the run attribution is wrong.
    let brit = write_brit(
        root.path(),
        "fixture-brit-foreign",
        &contracted(
            r#"[ "$operation" = status ] && export EPR_FEEDBACK_INVOCATION="success-foreign$$""#,
            "echo 'feedback capture gap' >&2",
            ":",
        ),
    );
    let (output, witness) = run(root.path(), &["--brit", brit.to_str().expect("path")]);
    assert!(!output.status.success(), "{witness}");
    assert_eq!(witness["outcome"], "failed");
    assert_eq!(
        witness["summary"],
        "Retained invocation correlation does not match."
    );
    assert_eq!(witness["observed"]["pairQualified"], false);
}

#[test]
fn qualification_writes_nothing_in_the_berth_store() {
    let root = fixture();
    // berth's real store as a probe would find it: $BERTH_DIR, else $CLAUDE_CONFIG_DIR/berth.
    let real = tempfile::tempdir().expect("berth's real store");
    std::fs::create_dir_all(real.path().join("berth-dir")).expect("BERTH_DIR");
    std::fs::create_dir_all(real.path().join("config/berth")).expect("CLAUDE_CONFIG_DIR");
    let before = listing(real.path());
    // A berth on PATH that writes where berth's own resolution points, as `berth moor` would.
    let bin = tempfile::tempdir().expect("berth on PATH");
    write_brit(
        bin.path(),
        "berth",
        "#!/bin/sh\n[ \"$1\" = --exec-probe ] && exit 0\nstore=\"${BERTH_DIR:-${CLAUDE_CONFIG_DIR:-/nonexistent}/berth}\"\nmkdir -p \"$store\" && echo \"$*\" >> \"$store/moorings.log\"\n",
    );
    let seen = tempfile::tempdir().expect("seen");
    let brit = write_brit(
        root.path(),
        "fixture-brit-berth",
        &contracted(
            r#"printf '%s|%s|%s|%s|%s\n' "${BERTH_DIR-unset}" "${BERTH_SEAT-unset}" "${ELOHIM_SHIFT_BERTH_ADDRESS-unset}" "${ELOHIM_SHIFT_BERTH_TOKEN-unset}" "${EPR_BERTH_BIN-unset}" >> "$FEEDBACK_TEST_SEEN/berth"; berth moor --session probe >/dev/null 2>&1"#,
            "echo 'feedback capture gap' >&2",
            ":",
        ),
    );
    let path = std::env::join_paths(std::iter::once(bin.path().to_path_buf()).chain(
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
    ))
    .expect("PATH");
    let output = Command::new(env!("CARGO_BIN_EXE_epr"))
        .args(["feedback", "qualify", "--brit"])
        .arg(&brit)
        .arg("--root")
        .arg(root.path())
        .arg("--json")
        .env("PATH", path)
        .env("BERTH_DIR", real.path().join("berth-dir"))
        .env("CLAUDE_CONFIG_DIR", real.path().join("config"))
        .env("BERTH_SEAT", "inherited-seat")
        .env("ELOHIM_SHIFT_BERTH_ADDRESS", "127.0.0.1:9")
        .env("ELOHIM_SHIFT_BERTH_TOKEN", "inherited-token")
        .env("EPR_BERTH_BIN", "/wrong-berth")
        .env("FEEDBACK_TEST_SEEN", seen.path())
        .output()
        .expect("qualification");
    let witness: Value = serde_json::from_slice(&output.stdout).expect("structured witness");
    assert!(output.status.success(), "{witness}");
    assert_eq!(witness["observed"]["pairQualified"], true);
    let lines = std::fs::read_to_string(seen.path().join("berth")).expect("probes ran");
    assert_eq!(lines.lines().count(), 4, "{lines}");
    for line in lines.lines() {
        let fields: Vec<&str> = line.split('|').collect();
        assert!(
            fields[0].contains("brit-feedback-qualify-") && fields[0].ends_with("/.berth"),
            "BERTH_DIR is not the fixture's: {line}"
        );
        assert_eq!(fields[1..], ["unset"; 4], "{line}");
    }
    assert_eq!(listing(real.path()), before, "a probe wrote berth's store");
}

/// Pair qualification with PATH holding only `bin`, so the `git` the fixture commit runs is
/// whatever `bin` holds, or none.
fn qualify_with_path(root: &Path, bin: &Path) -> (Output, Value) {
    let brit = producer(root);
    let output = Command::new(env!("CARGO_BIN_EXE_epr"))
        .args(["feedback", "qualify", "--brit"])
        .arg(&brit)
        .arg("--root")
        .arg(root)
        .arg("--json")
        .env("PATH", bin)
        .output()
        .expect("qualification");
    let witness = serde_json::from_slice(&output.stdout).expect("structured witness");
    (output, witness)
}

#[test]
fn a_git_that_cannot_be_run_is_named_and_the_witness_is_skipped() {
    let root = fixture();
    let empty = tempfile::tempdir().expect("a PATH with no git");
    let (output, witness) = qualify_with_path(root.path(), empty.path());
    assert!(!output.status.success(), "{witness}");
    assert_eq!(witness["outcome"], "skipped");
    assert_eq!(
        witness["summary"],
        "Git could not be run; coverage is unmeasured."
    );
    assert_eq!(witness["observed"]["pairQualified"], false);
}

#[test]
fn a_git_that_fails_to_commit_is_named_and_the_witness_is_skipped() {
    let root = fixture();
    let bin = tempfile::tempdir().expect("a PATH with a failing git");
    let git = write_brit(bin.path(), "git", "#!/bin/sh\nexit 1\n");
    assert_eq!(git, bin.path().join("git"));
    let (output, witness) = qualify_with_path(root.path(), bin.path());
    assert!(!output.status.success(), "{witness}");
    assert_eq!(witness["outcome"], "skipped");
    assert_eq!(
        witness["summary"],
        "Git could not commit the private qualification repository; coverage is unmeasured."
    );
    assert_eq!(witness["observed"]["pairQualified"], false);
}

#[test]
fn unavailable_prerequisites_are_unmeasured_and_never_green() {
    let empty = tempfile::tempdir().expect("fixture");
    let (output, witness) = run(empty.path(), &["--recorder-only"]);
    assert!(!output.status.success());
    assert_eq!(witness["outcome"], "skipped");
    assert_eq!(witness["observed"]["pairQualified"], false);
    let root = fixture();
    let (output, witness) = run(root.path(), &["--brit", "/absent-brit"]);
    assert!(!output.status.success());
    assert_eq!(witness["outcome"], "skipped");
}

#[test]
fn incompatible_producer_or_invalid_mode_cannot_qualify() {
    let root = fixture();
    for args in [
        vec!["--brit", "/bin/true"],
        vec!["--recorder-only", "--brit", "/bin/true"],
        vec![],
    ] {
        let (output, witness) = run(root.path(), &args);
        assert!(!output.status.success());
        assert_eq!(witness["outcome"], "failed");
        assert_eq!(witness["observed"]["pairQualified"], false);
    }
}

#[test]
fn disabled_capture_is_a_failed_contract_not_a_qualified_recorder() {
    let root = fixture();
    let path = root.path().join(".epr-meta/feedback-policy.json");
    let mut policy: Value =
        serde_json::from_slice(&std::fs::read(&path).expect("policy")).expect("json");
    policy["automaticCapture"] = json!(false);
    std::fs::write(path, policy.to_string()).expect("policy");
    let (output, witness) = run(root.path(), &["--recorder-only"]);
    assert!(!output.status.success());
    assert_eq!(witness["outcome"], "failed");
}

#[test]
fn another_producers_records_do_not_qualify_brit() {
    let root = fixture();
    let brit = producer(root.path());
    let script = std::fs::read_to_string(&brit).expect("producer");
    std::fs::write(
        &brit,
        script.replace("--producer brit ", "--producer brit-guard "),
    )
    .expect("different producer");
    let (output, witness) = run(root.path(), &["--brit", brit.to_str().expect("path")]);
    assert!(!output.status.success());
    assert_eq!(witness["outcome"], "failed");
    assert_eq!(witness["observed"]["pairQualified"], false);
}

#[test]
fn bounded_command_deadline_includes_descendant_pipe_drain() {
    let mut command = Command::new("sh");
    command.args(["-c", "sleep 30 & exit 0"]);
    let start = std::time::Instant::now();
    let output = elohim_epr_cli::flow::memory::recall::bounded_command(command, 64, 0.1, None)
        .expect("bounded child");
    assert!(output.error.is_some());
    assert!(start.elapsed().as_secs_f64() < 2.0);
}
