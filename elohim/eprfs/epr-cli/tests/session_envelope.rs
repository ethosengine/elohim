//! The shipped CLI and hooks share the a2o fixture, including real flow claims and closure.

#[path = "support/exec_settle.rs"]
mod exec_settle;

/// The `epr` every Python run of the fixture executes and ingests: this process's one stripped
/// copy of the debug build (66 MB, not 160 MB), with `bin-launch` beside it where the fixture
/// looks for it. Each fixture's setup copied that file and `epr bin ingest` wrote it again,
/// synced, into the fixture's store, so 14 fixtures here wrote about 4.5 GB of debug bytes. Now
/// setup hard-links the shared file and ingest writes the stripped bytes.
///
/// It is the file Python runs, not only the one it ingests: cases mix launcher calls (the pinned,
/// ingested bytes) with direct calls, and recall refuses `executor bytes changed` unless both are
/// the same bytes (`session_envelope::executor_cid`). The fixture's parallel runner strips for
/// the same reason. Nothing the cases run reads symbols. Rust's own direct calls below keep
/// `CARGO_BIN_EXE_epr`. The files are published mode 0555 by a rename and never written again:
/// fixtures link them, and nothing in a fixture writes its candidate or launcher in place.
///
/// A static is never dropped, so the directory is named by this process's pid and outlives it;
/// each new process first removes the directories of processes that no longer run.
fn fixture_epr() -> &'static std::path::Path {
    use std::os::unix::fs::PermissionsExt;
    static EPR: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    EPR.get_or_init(|| {
        const PREFIX: &str = "epr-session-envelope-release-";
        let temp = std::env::temp_dir();
        for entry in std::fs::read_dir(&temp).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some(pid) = name.strip_prefix(PREFIX) else {
                continue;
            };
            if pid.parse::<u32>().is_ok() && !std::path::Path::new("/proc").join(pid).exists() {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
        let root = temp.join(format!("{PREFIX}{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let built = std::path::Path::new(env!("CARGO_BIN_EXE_epr"));
        let publish = |name: &str, make: &dyn Fn(&std::path::Path)| {
            let partial = root.join(format!(".{name}.partial"));
            make(&partial);
            std::fs::set_permissions(&partial, std::fs::Permissions::from_mode(0o555)).unwrap();
            std::fs::rename(&partial, root.join(name)).unwrap();
        };
        publish("bin-launch", &|partial| {
            std::fs::copy(built.with_file_name("bin-launch"), partial).unwrap();
        });
        publish("epr", &|partial| {
            let stripped = std::process::Command::new("strip")
                .arg("--strip-all")
                .arg("-o")
                .arg(partial)
                .arg(built)
                .stdout(std::process::Stdio::null())
                .status()
                .is_ok_and(|status| status.success());
            if !stripped {
                eprintln!(
                    "session_envelope: strip unavailable; the fixture runs the unstripped epr"
                );
                std::fs::copy(built, partial).unwrap();
            }
        });
        // The copies above held write descriptors a sibling's fork may inherit, and the rename
        // keeps the inode: settle both before any fixture runs them (row 156). `--version` only
        // prints; a bare `resolve` is refused as launcher usage before any store is opened.
        exec_settle::settle_exec(&root.join("epr"), &["--version"]);
        exec_settle::settle_exec(&root.join("bin-launch"), &["resolve"]);
        root.join("epr")
    })
}

// The audit follows what the fixture and berth import and each `REPO / '<path>'` they name. What the
// fixture reaches another way (a directory, a loop, the script it writes) is declared here, once for
// the three statements that run it: a key holds every declaration of the file.
fn run_fixture_stage(base: &std::path::Path, stage: &str) {
    // gate-reads: genesis/agentic/session_envelope_test.py
    // gate-reads: .epr-meta/elohim/lenses
    // gate-reads: .epr-meta/elohim/algorithms/recall-contract.json
    // gate-reads: .epr-meta/collective.json
    // gate-reads: .eprfs/status/affiliations.jsonl
    // gate-reads: .claude/hooks/_observation.py
    // gate-reads: .claude/hooks/load-project-context.py
    // gate-reads: .claude/hooks/run-projection.py
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let result = std::process::Command::new("python3")
        .arg(root.join("genesis/agentic/session_envelope_test.py"))
        .args(["--stage", stage, "--base"])
        .arg(base)
        .env("EPR_BIN", fixture_epr())
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn runtime_child_resumes_without_inheriting_authority() {
    // gate-reads: genesis/agentic/session_envelope_test.py
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let result = std::process::Command::new("python3")
        .arg(root.join("genesis/agentic/session_envelope_test.py"))
        .arg("ResumeEnvelopeTest.test_runtime_child_resumes_without_inheriting_authority")
        .env("EPR_BIN", fixture_epr())
        .output()
        .expect("native resume fixture starts");
    assert!(
        result.status.success(),
        "{}{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
}

/// Every other case of the fixture, each once in its own process, four at a time: the cases
/// share no mutable state (each builds its own temporary base; see `case_ids` there), and run
/// serially they were one 184 s chain. The resume case is excluded because the test above runs
/// it. A failure's own unittest output and the failing case ids are in the assertion message.
#[test]
fn session_envelope_native_facets_and_hook_pin_regressions() {
    // gate-reads: genesis/agentic/session_envelope_test.py
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let result = std::process::Command::new("python3")
        .arg(root.join("genesis/agentic/session_envelope_test.py"))
        .args([
            "--parallel",
            "--exclude",
            "ResumeEnvelopeTest.test_runtime_child_resumes_without_inheriting_authority",
        ])
        .env("EPR_BIN", fixture_epr())
        .output()
        .expect("python fixture starts");
    assert!(
        result.status.success(),
        "{}{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn native_session_views_match_the_wire_schema() {
    // gate-reads: elohim/sdk/schemas/v1/views
    // gate-reads: elohim/sdk/schemas/v1/views
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let fixture = tempfile::tempdir().unwrap();
    for stage in [
        "setup",
        "acquire",
        "joined",
        "close_claude",
        "collect",
        "resume_schema",
    ] {
        run_fixture_stage(fixture.path(), stage);
    }
    let schema: serde_json::Value = serde_json::from_str(include_str!(
        "../../../sdk/schemas/v1/views/session-envelope.schema.json"
    ))
    .unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    for runtime in ["claude", "codex", "successor"] {
        let view: serde_json::Value = serde_json::from_slice(
            &std::fs::read(fixture.path().join(format!("view-{runtime}.json"))).unwrap(),
        )
        .unwrap();
        validator.validate(&view).unwrap();
        if runtime == "successor" {
            assert_eq!(view["envelope"]["generation"], 2);
            assert!(view["envelope"]["predecessor"]["recordCid"].is_string());
            assert!(view["envelope"]["predecessor"]["covenantSeal"].is_string());
            let mut malformed = view.clone();
            malformed["envelope"]["predecessor"]["recordCid"] = serde_json::json!(42);
            assert!(validator.validate(&malformed).is_err());
        }
    }
    for (verb, output) in [
        ("open", "open-claude.json"),
        ("open", "open-successor.json"),
        ("close", "close.json"),
        ("gc", "gc.json"),
    ] {
        let contract: serde_json::Value = serde_json::from_slice(
            &std::fs::read(root.join(format!(
                "elohim/sdk/schemas/v1/views/session-envelope-{verb}.schema.json"
            )))
            .unwrap(),
        )
        .unwrap();
        let validator = jsonschema::options()
            .with_resource(
                "epr:schema:view:session-envelope",
                jsonschema::Resource::from_contents(schema.clone()).unwrap(),
            )
            .build(&contract)
            .unwrap();
        let actual: serde_json::Value =
            serde_json::from_slice(&std::fs::read(fixture.path().join(output)).unwrap()).unwrap();
        validator.validate(&actual).unwrap();
    }
}

#[test]
fn gc_continues_after_one_dead_owner_record_cannot_close() {
    let fixture = tempfile::tempdir().unwrap();
    run_fixture_stage(fixture.path(), "setup");
    run_fixture_stage(fixture.path(), "acquire");

    let sessions = fixture.path().join("config-home/elohim/device/sessions");
    let failed_session = "claude-code-4101-77";
    let closed_session = "codex-4102-77";
    let failed_path = sessions.join(format!("{failed_session}.json"));
    let mut failed_record: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&failed_path).unwrap()).unwrap();
    let non_repository = fixture.path().join("not-a-repository");
    std::fs::create_dir(&non_repository).unwrap();
    failed_record["repository"] = serde_json::json!(non_repository);
    std::fs::write(&failed_path, serde_json::to_vec(&failed_record).unwrap()).unwrap();
    std::fs::remove_dir_all(fixture.path().join("proc/4101")).unwrap();
    std::fs::remove_dir_all(fixture.path().join("proc/4102")).unwrap();

    let root = fixture.path().join("repo");
    let output = Command::new(env!("CARGO_BIN_EXE_epr"))
        .args(["session", "gc", "--json"])
        .current_dir(&root)
        .env("EPR_UNDER_TEST", "1")
        .env(
            "EPR_AGENT_RUNTIMES",
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../../genesis/agentic/agent-runtimes.json"),
        )
        .env("BIN_STORE", fixture.path().join("stores"))
        .env("EPR_PROC_ROOT", fixture.path().join("proc"))
        .env("XDG_CONFIG_HOME", fixture.path().join("config-home"))
        .env("XDG_CACHE_HOME", fixture.path().join("cache-home"))
        .env("CLAUDE_PROJECT_DIR", &root)
        .env("CLAUDE_CONFIG_DIR", fixture.path().join("config"))
        // GC must release the fixture's leases even when this test runs inside a shift.
        .env_remove("ELOHIM_SHIFT_BERTH_ADDRESS")
        .env_remove("ELOHIM_SHIFT_BERTH_TOKEN")
        .env("BERTH_DIR", fixture.path().join("berth"))
        .env("BERTH_UNDER_TEST", "1")
        .env("BRIT_BUILD_REF_BIN", fixture.path().join("brit-stub"))
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();

    assert!(!output.status.success());
    let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(result["closed"]
        .as_array()
        .unwrap()
        .iter()
        .any(|record| record["identity"]["session"] == closed_session));
    assert!(result["failed"].as_array().unwrap().iter().any(|failure| {
        failure["session"] == failed_session
            && failure["error"]
                .as_str()
                .is_some_and(|error| !error.is_empty())
    }));
    let closed_record: serde_json::Value = serde_json::from_slice(
        &std::fs::read(sessions.join(format!("{closed_session}.json"))).unwrap(),
    )
    .unwrap();
    assert!(closed_record["closedAt"].is_string());
}

// ---------------------------------------------------------------------------
// Direct CLI paths: retire, restart successor, re-offer, holder arming. These build their
// fixture with the shared Python `setup` stage but never call `berth verify-released`: every
// envelope here has no bound berth store, so closure needs no berth facet.
// ---------------------------------------------------------------------------

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const CLAUDE_ID: &str = "claude-code-4101-77";

// The brit covenant stub the covenant tests use: clauses as JSON files per session namespace.
const COVENANT_STUB: &str = r#"#!/usr/bin/env python3
import datetime, hashlib, json, os, sys
args = sys.argv[1:]
if args and args[0] == "--repo":
    args = args[2:]
assert args[0] == "covenant", args
verb, rest = args[1], args[2:]
opts, k = {}, 0
while k < len(rest):
    if rest[k] == "--output-json":
        opts["output-json"] = True
        k += 1
    else:
        opts[rest[k][2:]] = rest[k + 1]
        k += 2
store = os.environ["COVENANT_STUB_STORE"]
os.makedirs(store, exist_ok=True)
def path(session):
    return os.path.join(store, session.replace("/", "__") + ".json")
def load(session):
    try:
        return json.load(open(path(session)))
    except FileNotFoundError:
        return []
if verb == "put":
    rows = load(opts["session"])
    now = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.%f+00:00")
    clause = {"kind": opts["kind"], "session": opts["session"], "party": opts["party"],
        "quote": opts["quote"], "payload": json.loads(opts.get("payload-json", "{}")),
        "validFrom": now, "validUntil": opts.get("valid-until"), "supersedes": None,
        "agentId": "00", "signature": "00"}
    cid = "bafy" + hashlib.sha256((json.dumps(clause, sort_keys=True) + str(len(rows))).encode()).hexdigest()[:40]
    rows.append({"cid": cid, "clause": clause})
    json.dump(rows, open(path(opts["session"]), "w"))
    print(json.dumps({"cid": cid, "clause": clause}) if opts.get("output-json") else cid)
elif verb == "list":
    print(json.dumps(load(opts["session"])))
elif verb == "show":
    sys.exit(1)
else:
    sys.exit(2)
"#;

struct Cli {
    base: tempfile::TempDir,
}

impl Cli {
    fn new() -> Self {
        let base = tempfile::tempdir().unwrap();
        run_fixture_stage(base.path(), "setup");
        let stub = base.path().join("brit-stub");
        std::fs::write(&stub, COVENANT_STUB).unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
        // The stub's first assert refuses this probe before it reads or writes anything.
        exec_settle::settle_exec(&stub, &["--exec-probe"]);
        // The collective and its stewards, as the covenant tests carry them.
        let repo = base.path().join("repo");
        std::fs::write(
            repo.join(".epr-meta/collective.json"),
            include_str!("../../../../.epr-meta/collective.json"),
        )
        .unwrap();
        std::fs::create_dir_all(repo.join(".eprfs/status")).unwrap();
        std::fs::write(
            repo.join(".eprfs/status/affiliations.jsonl"),
            include_str!("../../../../.eprfs/status/affiliations.jsonl"),
        )
        .unwrap();
        Self { base }
    }
    fn sessions(&self) -> PathBuf {
        self.base.path().join("config-home/elohim/device/sessions")
    }
    fn proc(&self, pid: u32) -> PathBuf {
        self.base.path().join(format!("proc/{pid}"))
    }
    /// Run `epr` as a child of the fake runtime process `owner`, with the fixture's isolation.
    fn epr(&self, owner: u32, args: &[&str], extra: &[(&str, &str)]) -> Output {
        let base = self.base.path();
        // gate-reads: genesis/agentic/agent-runtimes.json
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let mut command = Command::new("python3");
        command
            .arg(base.join("exec.py"))
            .arg(env!("CARGO_BIN_EXE_epr"))
            .args(args)
            .current_dir(base.join("repo"))
            .env_clear()
            .env("PATH", std::env::var("PATH").unwrap_or_default())
            .env("HOME", std::env::var("HOME").unwrap_or_default())
            .env("TMPDIR", std::env::var("TMPDIR").unwrap_or_default())
            .env("FIXTURE_OWNER", owner.to_string())
            .env("EPR_UNDER_TEST", "1")
            .env(
                "EPR_AGENT_RUNTIMES",
                root.join("genesis/agentic/agent-runtimes.json"),
            )
            .env("BIN_STORE", base.join("stores"))
            .env("EPR_PROC_ROOT", base.join("proc"))
            .env("XDG_CONFIG_HOME", base.join("config-home"))
            .env("XDG_CACHE_HOME", base.join("cache-home"))
            .env("CLAUDE_PROJECT_DIR", base.join("repo"))
            .env("CLAUDE_CONFIG_DIR", base.join("config"))
            .env("BERTH_DIR", base.join("berth"))
            .env("BERTH_UNDER_TEST", "1")
            .env("BRIT_BUILD_REF_BIN", base.join("brit-stub"))
            .env("COVENANT_STUB_STORE", base.join("covenant-store"))
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "Fixture")
            .env("GIT_COMMITTER_NAME", "Fixture")
            .env("GIT_AUTHOR_EMAIL", "fixture@example.test")
            .env("GIT_COMMITTER_EMAIL", "fixture@example.test");
        for (key, value) in extra {
            command.env(key, value);
        }
        command.output().unwrap()
    }
    fn ok(&self, owner: u32, args: &[&str], extra: &[(&str, &str)]) -> serde_json::Value {
        let out = self.epr(owner, args, extra);
        assert!(
            out.status.success(),
            "{args:?}: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap_or(serde_json::Value::Null)
    }
    fn refused(&self, owner: u32, args: &[&str], reason: &str) {
        let out = self.epr(owner, args, &[]);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            !out.status.success() && stderr.contains(reason),
            "{args:?} expected `{reason}`: {}{stderr}",
            String::from_utf8_lossy(&out.stdout)
        );
    }
    fn record(&self) -> serde_json::Value {
        serde_json::from_slice(
            &std::fs::read(self.sessions().join(format!("{CLAUDE_ID}.json"))).unwrap(),
        )
        .unwrap()
    }
    fn record_cid(&self) -> String {
        let bytes = std::fs::read(self.sessions().join(format!("{CLAUDE_ID}.json"))).unwrap();
        eprfs_core::BlobCid::compute_raw(&bytes).to_string()
    }
    /// The resumed runtime: a new owner process that exports the same session id.
    fn successor_env() -> Vec<(&'static str, &'static str)> {
        vec![("FIXTURE_OWNER", "4201"), ("CLAUDE_SESSION_ID", CLAUDE_ID)]
    }
    fn successor_process(&self) {
        let mut fields = vec!["0"; 20];
        fields[0] = "S";
        fields[19] = "88";
        std::fs::create_dir_all(self.proc(4201)).unwrap();
        std::fs::write(
            self.proc(4201).join("stat"),
            format!("4201 (claude) {}", fields.join(" ")),
        )
        .unwrap();
        std::fs::write(self.proc(4201).join("environ"), "").unwrap();
    }
    fn retire_args<'a>(
        &self,
        generation: &'a str,
        record: &'a str,
        party: &'a str,
        quote: &'a str,
    ) -> Vec<&'a str> {
        vec![
            "session",
            "retire",
            "--session",
            CLAUDE_ID,
            "--expect-generation",
            generation,
            "--expect-record",
            record,
            "--party",
            party,
            "--quote",
            quote,
            "--admit-successor",
        ]
    }
}

#[test]
fn retire_refuses_a_wrong_generation_record_party_quote_and_a_live_owner() {
    let cli = Cli::new();
    let opened = cli.ok(4101, &["session", "open", "--json"], &[]);
    assert_eq!(opened["generation"], 1);
    let cid = cli.record_cid();
    // The owner (fake pid 4101) is alive in this very namespace for every refusal below.
    let words = "the steward retires this stranded session";
    cli.refused(
        4102,
        &cli.retire_args("2", &cid, "human:matthew", words),
        "envelope-generation-mismatch",
    );
    cli.refused(
        4102,
        &cli.retire_args("1", "bafkr4iwrongrecord", "human:matthew", words),
        "envelope-record-mismatch",
    );
    cli.refused(
        4102,
        &cli.retire_args("1", &cid, "human:adam", words),
        "retire-party-refused",
    );
    cli.refused(
        4102,
        &cli.retire_args("1", &cid, "human:matthew", "   "),
        "retire-quote-blank",
    );
    cli.refused(
        4102,
        &cli.retire_args("1", &cid, "human:matthew", words),
        "envelope-owner-live",
    );
    // Nothing was written by any refusal.
    assert_eq!(cli.record_cid(), cid);
    assert!(!cli.sessions().join(format!("{CLAUDE_ID}.gen")).exists());
}

#[test]
fn gc_seals_an_unreaped_owner_once_before_admitting_its_successor() {
    let cli = Cli::new();
    cli.ok(4101, &["session", "open", "--json"], &[]);
    cli.successor_process();
    let env = Cli::successor_env();
    let gc = || cli.ok(4102, &["session", "gc", "--json"], &[]);
    let mut fields = ["0"; 20];
    fields[0] = "Z";
    fields[19] = "77";
    for threads in ["2", "1"] {
        fields[17] = threads;
        std::fs::write(
            cli.proc(4101).join("stat"),
            format!("4101 (claude) {}", fields.join(" ")),
        )
        .unwrap();
        let result = gc();
        let closed = result["closed"].as_array().unwrap();
        if threads == "2" {
            assert!(closed.is_empty());
            assert!(!cli.epr(4201, &["session", "open"], &env).status.success());
        } else {
            assert_eq!(closed.len(), 1);
            assert!(closed[0]["releaseReceipt"].is_string());
            assert!(closed[0]["covenantSeal"].is_string());
        }
    }
    assert!(gc()["closed"].as_array().unwrap().is_empty());
    let resumed = cli.ok(4201, &["session", "open", "--json"], &env);
    assert_eq!(resumed["generation"], 2);
}
/// Backlog row 355: a worktree is deleted before its session record is closed.
#[test]
fn gc_closes_a_record_whose_worktree_was_deleted_from_its_main_checkout() {
    for leftover in [false, true] {
        let cli = Cli::new();
        cli.ok(4101, &["session", "open", "--json"], &[]);
        let main = cli.base.path().join("repo");
        let gone = main.join(".worktrees/gone");
        if leftover {
            std::fs::create_dir_all(gone.join(".eprfs/status")).unwrap();
        }
        let path = cli.sessions().join(format!("{CLAUDE_ID}.json"));
        let mut record = cli.record();
        record["repository"] = serde_json::json!(gone);
        std::fs::write(&path, serde_json::to_vec(&record).unwrap()).unwrap();
        std::fs::remove_dir_all(cli.proc(4101)).unwrap();

        let result = cli.ok(4102, &["session", "gc", "--json"], &[]);
        assert_eq!(result["failed"], serde_json::json!([]));
        let closed = cli.record();
        assert!(closed["closedAt"].is_string());
        assert!(closed["covenantSeal"].is_string());
        assert_eq!(closed["repository"], serde_json::json!(gone));
        // The witness is in the main checkout's log, and nothing is written where the worktree was.
        let witness = closed["witness"].as_str().unwrap();
        assert!(String::from_utf8(flows(&cli)).unwrap().contains(witness));
        assert_eq!(gone.exists(), leftover);
        assert!(!gone.join(".eprfs/status/flows.jsonl").exists());
        assert!(!gone.join(".eprfs/status/actors.jsonl").exists());
    }
}

/// A missing checkout outside `<main checkout>/.worktrees/` is not guessed at.
#[test]
fn gc_leaves_a_record_open_when_its_missing_checkout_has_no_known_main() {
    let cli = Cli::new();
    cli.ok(4101, &["session", "open", "--json"], &[]);
    let path = cli.sessions().join(format!("{CLAUDE_ID}.json"));
    for missing in ["repo/elsewhere/gone", "other/.worktrees/gone"] {
        let mut record = cli.record();
        record["repository"] = serde_json::json!(cli.base.path().join(missing));
        std::fs::write(&path, serde_json::to_vec(&record).unwrap()).unwrap();
        let _ = std::fs::remove_dir_all(cli.proc(4101));
        let out = cli.epr(4102, &["session", "gc", "--json"], &[]);
        assert!(!out.status.success(), "{missing}");
        assert!(cli.record()["closedAt"].is_null(), "{missing}");
    }
}

#[test]
fn retire_closes_without_a_berth_store_and_the_successor_is_generation_two_with_re_offer() {
    let cli = Cli::new();
    cli.ok(4101, &["session", "open", "--json"], &[]);
    // Generation one's steward affirms; that sealed view is what the successor is offered.
    cli.ok(
        4101,
        &[
            "covenant",
            "record",
            "--kind",
            "affirmsStewardOfRecord",
            "--party",
            "human:matthew",
            "--quote",
            "yes, I stand",
            "--json",
        ],
        &[],
    );
    let cid = cli.record_cid();
    std::fs::remove_dir_all(cli.proc(4101)).unwrap();
    let closed = cli.ok(
        4102,
        &cli.retire_args("1", &cid, "human:matthew", "the container is gone"),
        &[],
    );
    assert!(closed["closedAt"].is_string() && closed["covenantSeal"].is_string());
    assert!(closed["retirement"].is_string() && closed["releaseReceipt"].is_string());
    let directory = cli.sessions().join(format!("{CLAUDE_ID}.gen"));
    let retirement: serde_json::Value = serde_json::from_slice(
        &std::fs::read(directory.join(format!(
            "1.retirement.{}.json",
            closed["retirement"].as_str().unwrap()
        )))
        .unwrap(),
    )
    .unwrap();
    assert_eq!(retirement["party"], "human:matthew");
    assert_eq!(retirement["recordCid"], cid);
    assert_eq!(retirement["admitSuccessor"], true);
    assert_eq!(retirement["observedLiveness"], "dead");
    let receipt: serde_json::Value =
        serde_json::from_slice(&std::fs::read(directory.join("1.release.json")).unwrap()).unwrap();
    assert!(receipt["berthStore"].is_null());
    assert_eq!(receipt["verifier"], "berth verify-released");

    // The resumed runtime, a RuntimeAncestor, is admitted as generation two.
    cli.successor_process();
    let env = Cli::successor_env();
    let opened = cli.ok(4201, &["session", "open", "--json"], &env);
    assert_eq!(opened["generation"], 2);
    assert_eq!(
        opened["predecessor"]["covenantSeal"],
        closed["covenantSeal"]
    );
    let claim = cli.ok(
        4201,
        &[
            "actor",
            "claim",
            "--as",
            "human:matthew",
            "--session",
            CLAUDE_ID,
            "--json",
        ],
        &env,
    );
    assert_eq!(claim["session"], format!("{CLAUDE_ID}/generations/2"));

    // The re-offer shows generation one's held clauses as history and leaves pending pending.
    let offer = cli.ok(4201, &["covenant", "offer", "--json"], &env);
    assert_eq!(offer["predecessor"]["generation"], 1);
    assert_eq!(offer["predecessor"]["sealCid"], closed["covenantSeal"]);
    let history = offer["predecessor"]["clauses"].as_array().unwrap();
    assert!(history
        .iter()
        .any(|c| c["kind"] == "affirmsStewardOfRecord" && c["cid"].is_string()));
    let pending: Vec<_> = offer["pending"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["kind"].clone())
        .collect();
    assert!(
        pending.contains(&serde_json::json!("affirmsStewardOfRecord")),
        "{offer}"
    );
    assert!(
        pending.contains(&serde_json::json!("declaresPurpose")),
        "{offer}"
    );
    assert!(offer["held"].as_array().unwrap().is_empty());
}

#[test]
fn prepare_berth_prints_its_generation() {
    let cli = Cli::new();
    let store = cli.base.path().join("berth-store");
    std::fs::create_dir_all(&store).unwrap();
    let printed = cli.ok(
        4101,
        &[
            "session",
            "prepare-berth",
            "--store",
            store.to_str().unwrap(),
        ],
        &[],
    );
    assert_eq!(printed, serde_json::json!({"generation": 1}));
}

// Holders of THIS fixture only: parallel fixtures share the session id, so match the
// holder's own XDG_CONFIG_HOME too.
fn holder_pids(session: &str, config_home: &Path) -> Vec<u32> {
    let needle = format!("session\0hold\0--session\0{session}\0");
    let marker = format!("XDG_CONFIG_HOME={}\0", config_home.display());
    std::fs::read_dir("/proc")
        .unwrap()
        .filter_map(|e| e.ok()?.file_name().to_str()?.parse::<u32>().ok())
        .filter(|pid| {
            std::fs::read(format!("/proc/{pid}/cmdline"))
                .is_ok_and(|c| String::from_utf8_lossy(&c).contains(&needle))
                && std::fs::read(format!("/proc/{pid}/environ"))
                    .is_ok_and(|e| String::from_utf8_lossy(&e).contains(&marker))
        })
        .collect()
}

fn lock_held(lock: &Path) -> bool {
    let file = std::fs::File::open(lock).unwrap();
    rustix::fs::flock(&file, rustix::fs::FlockOperation::NonBlockingLockShared).is_err()
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    for _ in 0..200 {
        if done() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    panic!("timed out waiting for {what}");
}

#[test]
fn open_arms_the_holder_and_re_arms_it_once_the_lock_is_not_held() {
    let cli = Cli::new();
    let first = cli.ok(4101, &["session", "open", "--json"], &[]);
    let holder = first["ownerHolder"].clone();
    assert_eq!(holder["generation"], 1);
    let lock = PathBuf::from(holder["lock"].as_str().unwrap());
    assert!(lock_held(&lock), "the spawned holder holds the lock");
    // Free the lock by stopping the real holder process; the owner (fake 4101) lives on.
    for pid in holder_pids(CLAUDE_ID, &cli.base.path().join("config-home")) {
        Command::new("kill").arg(pid.to_string()).status().unwrap();
    }
    wait_for("holder to release", || !lock_held(&lock));
    assert!(cli.proc(4101).exists());
    // The same owner re-opens: the unheld holder is armed again.
    let again = cli.ok(4101, &["session", "open", "--json"], &[]);
    assert_eq!(again["openedAt"], first["openedAt"]);
    assert!(again["ownerHolder"]["armedAt"].is_string());
    wait_for("re-armed holder to hold", || lock_held(&lock));
    assert_eq!(cli.record()["ownerHolder"]["lock"], holder["lock"]);
}

// A first open initializes recall while it still holds the exclusive lifecycle guard. Recall's
// reader lens resolves the session's claim; it must read through the guard `open` holds, not ask
// for a second (shared) one, which `flock` refuses across two descriptions of one file even in one
// process. That cost every first open a 5 s `lock-timeout`, swallowed into an unknown reader, and
// charged the wait to the session's own recall budget. The fixture's `actor witness` stage writes
// the actor log, so the lens lookup runs here exactly as it does in a real checkout.
#[test]
fn a_first_open_does_not_wait_on_its_own_lifecycle_guard() {
    let cli = Cli::new();
    assert!(cli
        .base
        .path()
        .join("repo/.eprfs/status/actors.jsonl")
        .is_file());
    let began = std::time::Instant::now();
    let opened = cli.ok(4101, &["session", "open", "--json"], &[]);
    let wall = began.elapsed();
    assert_eq!(opened["generation"], 1);
    // The store's own wait is 5 s; anything that reaches it cannot pass these bounds.
    let continuation = cli
        .base
        .path()
        .join("repo/.eprfs/status/recall")
        .join(CLAUDE_ID)
        .join("continuation.json");
    let state: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&continuation).unwrap()).unwrap();
    let charged = state["totals"]["elapsed_seconds"].as_f64().unwrap();
    assert!(
        charged < 3.0,
        "recall's first operation was charged {charged}s: {state}"
    );
    assert!(
        wall < std::time::Duration::from_secs(4),
        "a first open took {wall:?}"
    );
}

#[test]
fn the_real_holder_releases_when_the_owner_start_changes_or_its_proc_entry_vanishes() {
    for how in ["start-changes", "entry-vanishes"] {
        let cli = Cli::new();
        std::fs::create_dir_all(cli.sessions()).unwrap();
        let lock = cli.sessions().join(format!("{CLAUDE_ID}.gen1.owner.lock"));
        let args = [
            "session",
            "hold",
            "--session",
            CLAUDE_ID,
            "--generation",
            "1",
            "--owner-pid",
            "4101",
            "--owner-start",
            "77",
        ];
        // Run the holder directly (no exec wrapper, which would rewrite the fake proc tree).
        let base = cli.base.path();
        let mut child = Command::new(env!("CARGO_BIN_EXE_epr"))
            .args(args)
            .env_clear()
            .env("EPR_PROC_ROOT", base.join("proc"))
            .env("XDG_CONFIG_HOME", base.join("config-home"))
            .env("XDG_CACHE_HOME", base.join("cache-home"))
            .env("HOME", std::env::var("HOME").unwrap_or_default())
            .spawn()
            .unwrap();
        wait_for("holder to hold", || lock.exists() && lock_held(&lock));
        assert!(
            child.try_wait().unwrap().is_none(),
            "{how}: holder must keep holding"
        );
        if how == "start-changes" {
            let stat = cli.proc(4101).join("stat");
            let text = std::fs::read_to_string(&stat).unwrap();
            std::fs::write(&stat, text.replace(" 77", " 78")).unwrap();
        } else {
            std::fs::remove_dir_all(cli.proc(4101)).unwrap();
        }
        wait_for("holder to exit", || child.try_wait().unwrap().is_some());
        assert!(child.wait().unwrap().success(), "{how}");
        assert!(!lock_held(&lock), "{how}: the lock is released");
    }
}

#[test]
fn a_superseding_retirement_keeps_the_record_it_cites() {
    let cli = Cli::new();
    cli.ok(4101, &["session", "open", "--json"], &[]);
    let cid = cli.record_cid();
    std::fs::remove_dir_all(cli.proc(4101)).unwrap();
    let args = |cid: &str, admit: bool| {
        let mut a = cli.retire_args("1", cid, "human:matthew", "the container is gone");
        if !admit {
            a.pop();
        }
        a.into_iter().map(str::to_owned).collect::<Vec<String>>()
    };
    let run = |a: Vec<String>| {
        let refs: Vec<&str> = a.iter().map(String::as_str).collect();
        cli.ok(4102, &refs, &[])
    };
    let first = run(args(&cid, false));
    let first_cid = first["retirement"].as_str().unwrap().to_owned();
    // The record's bytes moved with the first retirement: name its current CID.
    let second = run(args(&cli.record_cid(), true));
    let second_cid = second["retirement"].as_str().unwrap().to_owned();
    assert_ne!(first_cid, second_cid);
    let directory = cli.sessions().join(format!("{CLAUDE_ID}.gen"));
    let read = |cid: &str| -> serde_json::Value {
        serde_json::from_slice(
            &std::fs::read(directory.join(format!("1.retirement.{cid}.json"))).unwrap(),
        )
        .unwrap()
    };
    assert_eq!(read(&first_cid)["admitSuccessor"], false);
    assert_eq!(read(&second_cid)["admitSuccessor"], true);
    assert_eq!(read(&second_cid)["supersedes"], first_cid);
}

#[test]
fn retire_authorizes_by_the_acting_sessions_own_generation_namespace() {
    let cli = Cli::new();
    cli.ok(4101, &["session", "open", "--json"], &[]);
    // A generation-one claim naming someone other than the steward.
    cli.ok(
        4101,
        &[
            "actor",
            "claim",
            "--as",
            "human:adam",
            "--session",
            CLAUDE_ID,
            "--json",
        ],
        &[],
    );
    // The target: another session, stranded.
    let codex_id = "codex-4102-77";
    cli.ok(4102, &["session", "open", "--json"], &[]);
    let target = std::fs::read(cli.sessions().join(format!("{codex_id}.json"))).unwrap();
    let target_cid = eprfs_core::BlobCid::compute_raw(&target).to_string();
    // Generation two of the acting session: its namespace holds no claim.
    std::fs::remove_dir_all(cli.proc(4101)).unwrap();
    cli.ok(
        4102,
        &["session", "gc", "--json"],
        &[("FIXTURE_OWNER", "4102")],
    );
    cli.successor_process();
    let env = Cli::successor_env();
    let opened = cli.ok(4201, &["session", "open", "--json"], &env);
    assert_eq!(opened["generation"], 2);
    std::fs::remove_dir_all(cli.proc(4102)).unwrap();
    // Standing is the device's human (matthew), not generation one's stale claim (adam).
    let args = [
        "session",
        "retire",
        "--session",
        codex_id,
        "--expect-generation",
        "1",
        "--expect-record",
        target_cid.as_str(),
        "--party",
        "human:matthew",
        "--quote",
        "the steward retires the stranded codex session",
        "--admit-successor",
    ];
    let closed = cli.ok(4201, &args, &env);
    assert!(closed["retirement"].is_string());
}

// ---------------------------------------------------------------------------
// P2c: a station fulfil under real envelopes — the owner check `claim` applies (ruling 2), and a
// successor generation fulfilling its own claim (ruling 7).
// ---------------------------------------------------------------------------

const STATION_LINE: &str = "- [ ] **S — a station under an envelope** (serves h)";

/// Declare habit `h` and station `h/S` in the fixture repository, with a report to fulfil it by.
fn declare_station(cli: &Cli) {
    let repo = cli.base.path().join("repo");
    std::fs::write(
        repo.join(".epr-meta/h.habit.md"),
        "---\nepr-habit-version: 1\nid: h\nstatus: red\nactive: false\ninvariant: Stations keep their records\nretire-when: The design retires\nchecks: [echo fixture]\n---\n",
    )
    .unwrap();
    std::fs::write(
        repo.join("docs/plan.md"),
        format!("---\nid: plan\ntitle: Plan\n---\n\n{STATION_LINE}\n\nVerify: it holds.\n"),
    )
    .unwrap();
    std::fs::create_dir_all(repo.join("reports")).unwrap();
    std::fs::write(repo.join("reports/s.md"), "# S\n\nDone.\n").unwrap();
    for args in [
        &["add", ".epr-meta", "docs", "reports"][..],
        &["commit", "-qm", "declare a station"],
    ] {
        let out = Command::new("git")
            .args(args)
            .current_dir(&repo)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "Fixture")
            .env("GIT_COMMITTER_NAME", "Fixture")
            .env("GIT_AUTHOR_EMAIL", "fixture@example.test")
            .env("GIT_COMMITTER_EMAIL", "fixture@example.test")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

const FULFIL_S: [&str; 11] = [
    "flow",
    "fulfill",
    "--on",
    "h/S",
    "--report",
    "reports/s.md",
    "--status",
    "DONE",
    "--session",
    CLAUDE_ID,
    "--json",
];

fn flows(cli: &Cli) -> Vec<u8> {
    std::fs::read(cli.base.path().join("repo/.eprfs/status/flows.jsonl")).unwrap_or_default()
}

fn plan(cli: &Cli) -> String {
    std::fs::read_to_string(cli.base.path().join("repo/docs/plan.md")).unwrap()
}

/// P2c ruling 2: fulfil applies `claim`'s owner check. Another live caller naming the claimant's
/// session label is refused before anything is read or written; the owner fulfils.
#[test]
fn p2c_a_fulfil_naming_a_session_the_caller_does_not_own_is_refused() {
    let cli = Cli::new();
    declare_station(&cli);
    cli.ok(4101, &["session", "open", "--json"], &[]);
    cli.ok(
        4101,
        &[
            "actor",
            "claim",
            "--as",
            "agent:implementer@fixture",
            "--session",
            CLAUDE_ID,
            "--json",
        ],
        &[],
    );
    cli.ok(
        4101,
        &[
            "flow",
            "claim",
            "--on",
            "h/S",
            "--session",
            CLAUDE_ID,
            "--json",
        ],
        &[],
    );
    cli.ok(4102, &["session", "open", "--json"], &[]);
    let before = flows(&cli);
    let out = cli.epr(4102, &FULFIL_S, &[]);
    assert!(
        !out.status.success(),
        "another caller fulfilled the claimant's station: {}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert_eq!(before, flows(&cli), "nothing is recorded");
    assert!(plan(&cli).contains(STATION_LINE), "nothing is ticked");
    let done = cli.ok(4101, &FULFIL_S, &[]);
    assert_eq!(done["appended"], true, "{done}");
}

/// P2c ruling 7: a successor generation registers its claim under `<id>/generations/2`; sessions
/// compare the way the envelope compares them, so it fulfils its own station claim.
#[test]
fn p2c_a_successor_generation_fulfils_its_own_station_claim() {
    let cli = Cli::new();
    declare_station(&cli);
    cli.ok(4101, &["session", "open", "--json"], &[]);
    let cid = cli.record_cid();
    std::fs::remove_dir_all(cli.proc(4101)).unwrap();
    cli.ok(
        4102,
        &cli.retire_args("1", &cid, "human:matthew", "the container is gone"),
        &[],
    );
    cli.successor_process();
    let env = Cli::successor_env();
    assert_eq!(
        cli.ok(4201, &["session", "open", "--json"], &env)["generation"],
        2
    );
    let claim = cli.ok(
        4201,
        &[
            "actor",
            "claim",
            "--as",
            "agent:implementer@fixture",
            "--session",
            CLAUDE_ID,
            "--json",
        ],
        &env,
    );
    assert_eq!(claim["session"], format!("{CLAUDE_ID}/generations/2"));
    cli.ok(
        4201,
        &[
            "flow",
            "claim",
            "--on",
            "h/S",
            "--session",
            CLAUDE_ID,
            "--json",
        ],
        &env,
    );
    let done = cli.ok(4201, &FULFIL_S, &env);
    assert_eq!(done["appended"], true, "{done}");
    assert!(!plan(&cli).contains(STATION_LINE), "its box is ticked");
}

/// P2d ruling 2: a fresh session taking over a station registers its own actor, the old claim's
/// role and the model its own envelope declares, never the previous claimant's model.
#[test]
fn p2d_the_cure_registers_the_acting_sessions_own_model() {
    let cli = Cli::new();
    declare_station(&cli);
    cli.ok(4101, &["session", "open", "--json"], &[]);
    cli.ok(
        4101,
        &[
            "actor",
            "claim",
            "--as",
            "agent:implementer@fixture",
            "--session",
            CLAUDE_ID,
            "--json",
        ],
        &[],
    );
    cli.ok(
        4101,
        &[
            "flow",
            "claim",
            "--on",
            "h/S",
            "--session",
            CLAUDE_ID,
            "--json",
        ],
        &[],
    );
    let opened = cli.ok(
        4102,
        &["session", "open", "--model", "fresh-model", "--json"],
        &[],
    );
    let fresh = opened["identity"]["session"].as_str().unwrap().to_string();
    assert_ne!(fresh, CLAUDE_ID);
    let mut fulfil = FULFIL_S;
    fulfil[9] = &fresh;
    let out = cli.epr(4102, &fulfil, &[]);
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    let register = err
        .lines()
        .find(|line| line.trim_start().starts_with("epr actor claim"))
        .unwrap_or_else(|| panic!("no registration printed: {err}"));
    assert!(
        register.contains("agent:implementer@fresh-model"),
        "{register}"
    );
    assert!(!register.contains("@fixture"), "{register}");
}

/// T7: arrival names the session's stations. A restarted session is shown its predecessor
/// generation's claim as the predecessor's and not inherited, both before its successor opens and
/// after, with the command that makes the claim its own; that command works, and the next
/// headline pass shows the station as its own.
#[test]
fn t7_a_successor_is_shown_its_predecessors_station_claim_with_the_claim_command() {
    let cli = Cli::new();
    declare_station(&cli);
    cli.ok(4101, &["session", "open", "--json"], &[]);
    cli.ok(
        4101,
        &[
            "actor",
            "claim",
            "--as",
            "agent:implementer@fixture",
            "--session",
            CLAUDE_ID,
            "--json",
        ],
        &[],
    );
    cli.ok(
        4101,
        &[
            "flow",
            "claim",
            "--on",
            "h/S",
            "--session",
            CLAUDE_ID,
            "--json",
        ],
        &[],
    );
    // The arrival pass runs before the report, whatever the report then makes of this fixture's
    // bound registry.
    let pass = cli
        .base
        .path()
        .join("repo/.eprfs/status/stations-arrival.json");
    let headline = |owner: u32, env: &[(&str, &str)]| {
        let _ = std::fs::remove_file(&pass);
        cli.epr(owner, &["flow", "report", "--headline"], env);
        assert!(pass.is_file(), "the headline pass wrote no arrival rows");
    };
    let arrival = |owner: u32, env: &[(&str, &str)]| {
        let out = cli.epr(
            owner,
            &["flow", "stations", "--arrival", "--session", CLAUDE_ID],
            env,
        );
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };
    headline(4101, &[]);
    assert!(
        arrival(4101, &[]).contains("yours: h/S (docs/plan.md:6)"),
        "the live first generation holds its own claim"
    );

    let cid = cli.record_cid();
    std::fs::remove_dir_all(cli.proc(4101)).unwrap();
    cli.ok(
        4102,
        &cli.retire_args("1", &cid, "human:matthew", "the container is gone"),
        &[],
    );
    let predecessor =
        format!("your predecessor's ({CLAUDE_ID}), not inherited: h/S (docs/plan.md:6)");
    let command = format!("epr flow claim --on h/S --session {CLAUDE_ID} --supersede");
    // Arrival can run before the successor's `session open`: the closed record's rows are the
    // predecessor's.
    let pending = arrival(4102, &[]);
    assert!(pending.contains(&predecessor), "{pending}");
    assert!(pending.contains(&command), "{pending}");
    assert!(!pending.contains("yours:"), "{pending}");

    cli.successor_process();
    let env = Cli::successor_env();
    assert_eq!(
        cli.ok(4201, &["session", "open", "--json"], &env)["generation"],
        2
    );
    let live = arrival(4201, &env);
    assert!(live.contains(&predecessor), "{live}");
    assert!(live.contains(&command), "{live}");
    assert!(!live.contains("yours:"), "{live}");

    // The printed command is the one that works: a plain claim refuses over the predecessor's
    // standing claim.
    cli.ok(
        4201,
        &[
            "actor",
            "claim",
            "--as",
            "agent:implementer@fixture",
            "--session",
            CLAUDE_ID,
            "--json",
        ],
        &env,
    );
    let plain = cli.epr(
        4201,
        &["flow", "claim", "--on", "h/S", "--session", CLAUDE_ID],
        &env,
    );
    assert!(!plain.status.success(), "a plain claim took over silently");
    assert!(String::from_utf8_lossy(&plain.stderr).contains("--supersede"));
    let words: Vec<&str> = command.split_whitespace().skip(1).collect();
    cli.ok(4201, &[&words[..], &["--json"]].concat(), &env);
    headline(4201, &env);
    let own = arrival(4201, &env);
    assert!(own.contains("yours: h/S (docs/plan.md:6)"), "{own}");
    assert!(!own.contains("predecessor"), "{own}");
}

/// T7b: after a workspace restart nothing runs `session gc` before the hook, so the resumed
/// session finds its newest generation still open with a dead owner. That generation's claims are
/// a predecessor's: shown as not inherited, with the claim command, and never as the session's own.
#[test]
fn t7b_an_unclosed_generation_whose_owner_died_reads_as_a_predecessors() {
    let cli = Cli::new();
    declare_station(&cli);
    cli.ok(4101, &["session", "open", "--json"], &[]);
    cli.ok(
        4101,
        &[
            "actor",
            "claim",
            "--as",
            "agent:implementer@fixture",
            "--session",
            CLAUDE_ID,
            "--json",
        ],
        &[],
    );
    cli.ok(
        4101,
        &[
            "flow",
            "claim",
            "--on",
            "h/S",
            "--session",
            CLAUDE_ID,
            "--json",
        ],
        &[],
    );
    cli.epr(4101, &["flow", "report", "--headline"], &[]);
    // The owner dies; nothing closes its record.
    std::fs::remove_dir_all(cli.proc(4101)).unwrap();
    let out = cli.epr(
        4102,
        &["flow", "stations", "--arrival", "--session", CLAUDE_ID],
        &[],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let shown = String::from_utf8(out.stdout).unwrap();
    assert!(
        shown.contains(&format!(
            "your predecessor's ({CLAUDE_ID}), not inherited: h/S (docs/plan.md:6)"
        )),
        "{shown}"
    );
    assert!(
        shown.contains(&format!(
            "epr flow claim --on h/S --session {CLAUDE_ID} --supersede"
        )),
        "{shown}"
    );
    assert!(!shown.contains("yours:"), "{shown}");
}

/// Block only the fixture ledger. No device-wide lifecycle lock may follow it
/// into the wait. Replay the exact checkpoint a killed collector would leave.
#[test]
fn gc_waits_for_the_ledger_without_holding_sessions_and_reuses_an_interrupted_witness() {
    use std::time::{Duration, Instant};
    let cli = Cli::new();
    cli.ok(4101, &["session", "open", "--json"], &[]);
    std::fs::remove_dir_all(cli.proc(4101)).unwrap();
    let flow =
        elohim_epr_cli::flow::ledger_view::LocalFlowStore::open(&cli.base.path().join("repo"))
            .unwrap();
    let checkpoint = std::thread::scope(|scope| {
        let gc = || cli.ok(4102, &["session", "gc", "--json"], &[]);
        // Dropped before the thread is joined even if a fixture assertion fails.
        let block = flow.transaction().unwrap();
        let worker = scope.spawn(gc);
        let deadline = Instant::now() + Duration::from_secs(20);
        let checkpoint = loop {
            let record = cli.record();
            if record["releaseReceipt"].is_string() {
                assert!(record["closedAt"].is_null());
                break record;
            }
            assert!(
                !worker.is_finished() && Instant::now() < deadline,
                "release checkpoint missing"
            );
            std::thread::sleep(Duration::from_millis(10));
        };
        let lock = std::fs::File::open(cli.sessions().join(".lock")).unwrap();
        let until = Instant::now() + Duration::from_secs(2);
        loop {
            match lock.try_lock() {
                Ok(()) => break,
                Err(std::fs::TryLockError::WouldBlock) if Instant::now() < until => {
                    std::thread::sleep(Duration::from_millis(10))
                }
                Err(error) => panic!("ledger wait retained session lock: {error}"),
            }
        }
        drop(lock);
        assert!(!worker.is_finished());
        drop(block);
        assert_eq!(
            worker.join().unwrap()["closed"].as_array().unwrap().len(),
            1
        );
        checkpoint
    });
    let witness = cli.record()["witness"].clone();
    assert!(witness.is_string());
    let before = flows(&cli);
    std::fs::write(
        cli.sessions().join(format!("{CLAUDE_ID}.json")),
        serde_json::to_vec(&checkpoint).unwrap(),
    )
    .unwrap();
    cli.ok(4102, &["session", "gc", "--json"], &[]);
    assert_eq!(cli.record()["witness"], witness);
    assert_eq!(flows(&cli), before);
}

#[test]
fn expected_session_asserts_the_mounted_owner_and_cannot_select_another_session() {
    let cli = Cli::new();
    cli.ok(4101, &["session", "open", "--json"], &[]);
    cli.refused(
        4101,
        &["session", "close", "--expect-session", "pre-push-42-1-2"],
        "expected session differs",
    );
    assert!(cli.record()["covenantSeal"].is_null());
    let closed = cli.ok(
        4101,
        &["session", "close", "--expect-session", CLAUDE_ID, "--json"],
        &[],
    );
    assert!(closed["witness"].is_string());
}

#[cfg(target_os = "linux")]
#[test]
fn opening_a_claimed_session_reads_the_ledger_outside_the_lifecycle_guard() {
    assert_open_releases_guard(true);
}

#[test]
#[cfg(target_os = "linux")]
fn first_open_projects_concerns_outside_the_lifecycle_guard() {
    assert_open_releases_guard(false);
}

#[cfg(target_os = "linux")]
fn assert_open_releases_guard(claimed: bool) {
    use std::os::unix::fs::MetadataExt;
    let cli = Cli::new();
    let status = cli.base.path().join("repo/.eprfs/status");
    std::fs::create_dir_all(&status).unwrap();
    if claimed {
        cli.ok(4101, &["session", "open", "--json"], &[]);
        cli.ok(
            4101,
            &[
                "actor",
                "claim",
                "--as",
                "agent:implementer@fixture",
                "--session",
                CLAUDE_ID,
                "--json",
            ],
            &[],
        );
        // A claimed session whose first recall did not complete must resolve its reader again.
        std::fs::remove_file(
            status
                .join("recall")
                .join(CLAUDE_ID)
                .join("continuation.json"),
        )
        .unwrap();
    }
    std::thread::scope(|scope| {
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(status.join("flows.jsonl"))
            .unwrap();
        let inode = format!(":{} ", file.metadata().unwrap().ino());
        file.lock().unwrap();
        let worker = scope.spawn(|| cli.ok(4101, &["session", "open", "--json"], &[]));
        // Synchronize on the blocked fixture read, not a timing guess about the opener.
        wait_for("fixture flow reader", || {
            std::fs::read_to_string("/proc/locks")
                .unwrap()
                .lines()
                .any(|line| line.contains("->") && line.contains(&inode))
        });
        let guard = std::fs::File::open(cli.sessions().join(".lock")).unwrap();
        guard
            .try_lock()
            .expect("ledger reader retained lifecycle guard");
        drop(guard);
        drop(file);
        assert_eq!(worker.join().unwrap()["generation"], 1);
    });
}

#[test]
fn concurrent_openers_complete_one_interrupted_recall_without_losing_the_first_attempt() {
    let cli = Cli::new();
    let open = || cli.ok(4101, &["session", "open", "--json"], &[]);
    open();
    let path = cli
        .base
        .path()
        .join("repo/.eprfs/status/recall")
        .join(CLAUDE_ID)
        .join("continuation.json");
    let read =
        || serde_json::from_slice::<serde_json::Value>(&std::fs::read(&path).unwrap()).unwrap();
    let mut partial = read();
    partial.as_object_mut().unwrap().remove("ceremony");
    partial["totals"] = serde_json::json!({});
    partial["unmetered_attempts"] = serde_json::json!(1);
    std::fs::write(&path, serde_json::to_vec(&partial).unwrap()).unwrap();
    std::thread::scope(|scope| {
        let other = scope.spawn(open);
        open();
        assert!(read()["ceremony"].is_object());
        other.join().unwrap();
    });
    let complete = read();
    assert_eq!(complete["attempts"], 2);
    assert_eq!(complete["unmetered_attempts"], 1);
    open();
    assert_eq!(read(), complete);
    let mut pending = complete.clone();
    pending["unmetered_attempts"] = serde_json::json!(2);
    std::fs::write(&path, serde_json::to_vec(&pending).unwrap()).unwrap();
    open();
    assert_eq!(read()["attempts"], 3);
    assert_eq!(read()["unmetered_attempts"], 2);
    let mut invalid = complete;
    invalid["ceremony"] = serde_json::json!({});
    std::fs::write(&path, serde_json::to_vec(&invalid).unwrap()).unwrap();
    assert!(!cli.epr(4101, &["session", "open"], &[]).status.success());
    assert_eq!(read(), invalid);
    std::fs::write(&path, b"{").unwrap();
    assert!(!cli.epr(4101, &["session", "open"], &[]).status.success());
    assert_eq!(std::fs::read(&path).unwrap(), b"{");
}

#[test]
fn lazy_commands_do_not_contend_with_or_parse_a_recall_packet() {
    let cli = Cli::new();
    cli.ok(4101, &["session", "open", "--json"], &[]);
    let repo = cli.base.path().join("repo");
    let path = repo
        .join(".eprfs/status/recall")
        .join(CLAUDE_ID)
        .join("continuation.json");
    let lazy = || {
        cli.ok(
            4101,
            &["flow", "concerns", "--json"],
            &[("EPR_SESSION_LAZY", "1")],
        )
    };
    let packet = std::fs::File::open(&path).unwrap();
    packet.lock().unwrap();
    lazy();
    drop(packet);
    let contract = repo.join(".epr-meta/elohim/algorithms/recall-contract.json");
    let original = std::fs::read(&contract).unwrap();
    std::fs::write(&contract, b"{").unwrap();
    lazy();
    std::fs::write(&contract, original).unwrap();
    std::fs::write(&path, b"{").unwrap();
    lazy();
    assert_eq!(std::fs::read(&path).unwrap(), b"{");
    assert!(!cli.epr(4101, &["session", "open"], &[]).status.success());
}
