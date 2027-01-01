//! `epr covenant`, end to end through the built `epr` binary. Most cases use a contract stub;
//! signer authority has an explicit real-Brit integration case.
//!
//! The stub is a small script written into a tempdir that stores clauses as JSON files and
//! implements `covenant put|list|show` per the brit contract; `BRIT_BUILD_REF_BIN` selects it on the
//! CHILD process only. Standing is the same read `epr actor current` makes: the session's human
//! claim. The collective and its Stewards are the REAL ones (`human:matthew` stands, `human:adam`
//! is a fixture Steward), so the steward predicate under test is the live one.

#[path = "support/exec_settle.rs"]
mod exec_settle;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use chrono::{TimeDelta, Utc};
use elohim_epr_cli::device_key::{DeviceKey, DEVICE_KEY_ENV};
use elohim_epr_rea::{
    decode_flow_records, CommitmentState, FlowRecord, FlowStore, ReaVerb, SidecarFlowStore,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tempfile::TempDir;

const SESSION: &str = "covenant-session";
const MATTHEW: &str = "human:matthew";
const ADAM: &str = "human:adam";
const RULE: &str = "story-review";
const MANIFEST: &str = "area/.epr-meta";
const FLOOR: &str = "one considered fresh read";

const STUB: &str = r#"#!/usr/bin/env python3
import base64, datetime, hashlib, json, os, sys

args = sys.argv[1:]
if args and args[0] == "--repo":
    args = args[2:]
agent_id = os.environ.get("COVENANT_STUB_AGENT_ID", "11" * 32)
if args == ["signer", "--json"]:
    if os.environ.get("COVENANT_STUB_SIGNER_FAIL"):
        print("fixture signer read failed", file=sys.stderr)
        sys.exit(1)
    print(json.dumps({"agentId": None if os.environ.get("COVENANT_STUB_NO_AGENT_KEY") else agent_id}))
    sys.exit(0)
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
    return os.path.join(store, session + ".json")

def load(session):
    try:
        return json.load(open(path(session)))
    except FileNotFoundError:
        return []

if verb == "put":
    rows = load(opts["session"])
    pinned = os.environ.get("COVENANT_STUB_NOW")
    at = (datetime.datetime.fromisoformat(pinned) if pinned
          else datetime.datetime.now(datetime.timezone.utc))
    # Spelled as brit spells it (chrono's `to_rfc3339`: the sub-second width is automatic, so a
    # whole millisecond is three digits and a whole second none), never with a fixed width.
    micros = at.microsecond
    fraction = ("" if micros == 0 else
                f".{micros // 1000:03d}" if micros % 1000 == 0 else f".{micros:06d}")
    now = at.strftime("%Y-%m-%dT%H:%M:%S") + fraction + "+00:00"
    clause = {
        "kind": opts["kind"], "session": opts["session"], "party": opts["party"],
        "quote": opts["quote"], "payload": json.loads(opts.get("payload-json", "{}")),
        "validFrom": now, "validUntil": opts.get("valid-until"), "supersedes": None,
        "agentId": agent_id, "signature": "00",
    }
    if os.environ.get("COVENANT_STUB_NO_CLAUSE_AGENT"):
        del clause["agentId"]
    digest = hashlib.sha256((json.dumps(clause, sort_keys=True) + str(len(rows))).encode()).digest()
    cid = "b" + base64.b32encode(bytes([1, 0x55, 0x12, 0x20]) + digest).decode().lower().rstrip("=")
    rows.append({"cid": cid, "clause": clause})
    json.dump(rows, open(path(opts["session"]), "w"))
    print(json.dumps({"cid": cid, "clause": clause}) if opts.get("output-json") else cid)
elif verb == "list":
    if "kind" in opts:
        rows = []
        for name in os.listdir(store):
            if not name.endswith(".json"):
                continue
            rows.extend(row for row in load(name[:-5]) if row["clause"]["kind"] == opts["kind"])
        print(json.dumps(rows))
    else:
        print(json.dumps(load(opts["session"])))
elif verb == "show":
    if os.environ.get("COVENANT_STUB_UNVERIFIABLE_SHOW"):
        print("unverifiable: fixture reader does not implement this clause scheme", file=sys.stderr)
        sys.exit(1)
    for name in os.listdir(store):
        for row in json.load(open(os.path.join(store, name))):
            if row["cid"] == opts["cid"]:
                print(json.dumps(row))
                sys.exit(0)
    print("no covenant clause with cid " + opts["cid"], file=sys.stderr)
    sys.exit(1)
else:
    sys.exit(2)
"#;

const BERTH_STUB: &str = r#"#!/usr/bin/env python3
# status-json@1
import json, os, sys

assert sys.argv[1:] == ["status", "--json"], sys.argv
if os.environ.get("BERTH_STUB_FAIL"):
    print("fixture berth unavailable", file=sys.stderr)
    sys.exit(1)
runtime = os.environ.get("BERTH_STUB_RUNTIME", "claude-code")
moorings = [] if runtime == "absent" else [{
    "session": "covenant-session", "runtime": runtime, "model": "fixture",
    "task": "grant fixture", "writes": [], "seenS": 0,
}]
print(json.dumps({"moorings": moorings, "siblings": [], "devices": [], "unavailable": []}))
"#;

const MANIFEST_TEXT: &str = "---
epr-meta-version: 1
id: area-governance
covers: subtree
rules:
  - id: story-review
    class: inject
    when: { write: \"*.feature\" }
    parameters:
      review-profile: story
      variance:
        floor: one considered fresh read
        requires: steward-of-record
        offered-when: the session's declared purpose is authoring these stories
  - id: plain-inject
    class: inject
    when: { write: \"*.md\" }
    parameters:
      review-profile: plain
  - id: ask-rule
    class: ask
    when: { write: \"*.sql\" }
    parameters:
      variance:
        floor: ask once
---
";

fn git(root: &Path, args: &[&str]) {
    let out = elohim_epr_cli::process::build_command("git", args, root, &[])
        .env("GIT_AUTHOR_NAME", "Fixture Author")
        .env("GIT_AUTHOR_EMAIL", "author@example.test")
        .env("GIT_COMMITTER_NAME", "Fixture Author")
        .env("GIT_COMMITTER_EMAIL", "author@example.test")
        .output()
        .expect("git runs");
    assert!(out.status.success(), "git {args:?} failed");
}

fn write(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn real_brit(found: PathBuf) -> PathBuf {
    if std::fs::canonicalize(&found)
        .ok()
        .and_then(|path| path.file_name().map(|name| name == "bin-launch"))
        != Some(true)
    {
        return found;
    }
    let Some(store) = found
        .read_link()
        .ok()
        .and_then(|alias| alias.parent()?.parent().map(PathBuf::from))
    else {
        return found;
    };
    let candidate = store.join("brit/current/brit-build-ref");
    if candidate.is_file() {
        candidate
    } else {
        found
    }
}

fn brit_build_ref() -> Option<PathBuf> {
    std::env::var_os("BRIT_BUILD_REF_BIN")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            std::env::var_os("PATH").and_then(|paths| {
                std::env::split_paths(&paths)
                    .map(|dir| dir.join("brit-build-ref"))
                    .find(|candidate| candidate.is_file())
            })
        })
        .map(real_brit)
}

struct Fixture {
    repo: TempDir,
    tools: TempDir,
    did: String,
}

impl Fixture {
    fn new() -> Self {
        let repo = TempDir::new().unwrap();
        let root = repo.path();
        write(
            root,
            ".epr-meta/repository.yaml",
            "version: 1\nagent: repo:ethosengine/elohim\n",
        );
        write(
            root,
            ".epr-meta/collective.json",
            include_str!("../../../../.epr-meta/collective.json"),
        );
        write(
            root,
            ".epr-meta/feedback-policy.json",
            &json!({
                "id": "carry-grant-fixture@1",
                "authority": "human:fixture",
                "participant": null,
                "producers": ["epr"],
                "automaticCapture": true,
                "deliberateEvidence": true,
                "maxBytes": 1_000_000,
                "maxRecordBytes": 65_536,
                "response": "report",
                "sharing": "separately-authorized"
            })
            .to_string(),
        );
        write(
            root,
            ".claude/epr-meta/measures.yaml",
            "measures-version: 1\nmeasures:\n  - id: carry-grant-unverified\n    version: 1\n    family: carry\n    unit: grants\n    procedure: fixture grant audit failure\n    env-sensitivity: [check, clause_session]\n    default-authority: observation\n    status: active\n",
        );
        write(
            root,
            ".eprfs/status/affiliations.jsonl",
            include_str!("../../../../.eprfs/status/affiliations.jsonl"),
        );
        write(root, MANIFEST, MANIFEST_TEXT);
        write(root, "area/features/a.feature", "Feature: a\n");
        git(root, &["init", "-q"]);
        git(root, &["add", "-A"]);
        git(root, &["commit", "-q", "-m", "fixture"]);

        let tools = TempDir::new().unwrap();
        let stub = tools.path().join("brit-build-ref");
        std::fs::write(&stub, STUB).unwrap();
        let berth = tools.path().join("berth");
        std::fs::write(&berth, BERTH_STUB).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
            std::fs::set_permissions(&berth, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        // Each stub's first assert refuses this probe before it reads or writes anything.
        exec_settle::settle_exec(&stub, &["--exec-probe"]);
        exec_settle::settle_exec(&berth, &["--exec-probe"]);
        let key_file = tools.path().join("config/elohim/device/ed25519.seed");
        let did = DeviceKey::load_or_generate(&key_file).unwrap().did_key();
        Self { repo, tools, did }
    }

    fn root(&self) -> &Path {
        self.repo.path()
    }

    fn stand(&self, human: &str) {
        self.stand_session(SESSION, human);
    }

    fn stand_session(&self, session: &str, human: &str) {
        let out = Command::new(env!("CARGO_BIN_EXE_epr"))
            .args(["actor", "claim", "--as", human, "--session", session])
            .arg("--root")
            .arg(self.root())
            .env_remove(DEVICE_KEY_ENV)
            .env("XDG_CONFIG_HOME", self.tools.path().join("config"))
            .env("XDG_CACHE_HOME", self.tools.path().join("cache-home"))
            .env("EPR_STORE", self.root().join(".eprfs"))
            .env_remove("CLAUDE_CODE_SESSION_ID")
            .env_remove("CLAUDE_SESSION_ID")
            .env_remove("ELOHIM_SESSION_ID")
            .output()
            .expect("epr actor claim runs");
        assert!(
            out.status.success(),
            "claim {human}: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn bind_envelope(&self, session: &str, steward: &str) {
        let sessions = self.tools.path().join("config/elohim/device/sessions");
        std::fs::create_dir_all(&sessions).unwrap();
        let envelope = json!({
            "generation": 1,
            "predecessor": null,
            "identity": {
                "runtime": "claude-code",
                "session": session,
                "ownerPid": null,
                "ownerStartTime": null,
                "source": "runtimeAncestor"
            },
            "ownerPidNamespace": null,
            "ownerBootId": null,
            "device": self.did,
            "steward": steward,
            "model": "fixture",
            "repository": self.root(),
            "berthStore": null,
            "openedAt": Utc::now().to_rfc3339(),
            "closedAt": null,
            "covenantSeal": null,
            "witness": null,
            "ownerHolder": null,
            "releaseReceipt": null,
            "retirement": null
        });
        std::fs::write(
            sessions.join(format!("{session}.json")),
            serde_json::to_vec(&envelope).unwrap(),
        )
        .unwrap();
    }

    fn cmd(&self, verb: &str, extra: &[&str]) -> Command {
        self.cmd_session(SESSION, verb, extra)
    }

    fn cmd_session(&self, session: &str, verb: &str, extra: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_epr"));
        command
            .arg("covenant")
            .arg(verb)
            .args(["--repo", self.root().to_str().unwrap()])
            .args(["--session", session])
            .args(extra)
            .arg("--json")
            .env(
                "BRIT_BUILD_REF_BIN",
                self.tools.path().join("brit-build-ref"),
            )
            .env("COVENANT_STUB_STORE", self.tools.path().join("store"))
            .env_remove(DEVICE_KEY_ENV)
            .env("BERTH_BIN", self.tools.path().join("berth"))
            .env("XDG_CONFIG_HOME", self.tools.path().join("config"))
            .env("XDG_CACHE_HOME", self.tools.path().join("cache-home"))
            .env("EPR_STORE", self.root().join(".eprfs"))
            .env_remove("CLAUDE_CODE_SESSION_ID")
            .env_remove("CLAUDE_SESSION_ID")
            .env_remove("ELOHIM_SESSION_ID");
        command
    }

    fn run(&self, verb: &str, extra: &[&str]) -> Output {
        self.cmd(verb, extra).output().expect("epr runs")
    }

    fn flow(&self, extra: &[&str]) -> Output {
        self.flow_cmd(extra).output().expect("epr flow runs")
    }

    fn flow_cmd(&self, extra: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_epr"));
        command
            .arg("flow")
            .args(extra)
            .env(
                "BRIT_BUILD_REF_BIN",
                self.tools.path().join("brit-build-ref"),
            )
            .env("COVENANT_STUB_STORE", self.tools.path().join("store"))
            .env_remove(DEVICE_KEY_ENV)
            .env("BERTH_BIN", self.tools.path().join("berth"))
            .env("XDG_CONFIG_HOME", self.tools.path().join("config"))
            .env("XDG_CACHE_HOME", self.tools.path().join("cache-home"))
            .env("EPR_STORE", self.root().join(".eprfs"))
            .env_remove("CLAUDE_CODE_SESSION_ID")
            .env_remove("CLAUDE_SESSION_ID")
            .env_remove("ELOHIM_SESSION_ID");
        command
    }

    fn json(&self, verb: &str, extra: &[&str]) -> Value {
        self.json_session(SESSION, verb, extra)
    }

    fn json_session(&self, session: &str, verb: &str, extra: &[&str]) -> Value {
        let out = self
            .cmd_session(session, verb, extra)
            .output()
            .expect("epr runs");
        assert!(
            out.status.success(),
            "epr covenant {verb} {extra:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).expect("one JSON object")
    }

    fn real_json(&self, brit: &Path, session: &str, verb: &str, extra: &[&str]) -> Value {
        let out = self
            .cmd_session(session, verb, extra)
            .env("BRIT_BUILD_REF_BIN", brit)
            .output()
            .expect("epr with real Brit runs");
        assert!(
            out.status.success(),
            "real Brit epr covenant {verb}: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).expect("real Brit command prints JSON")
    }

    fn refusal(&self, verb: &str, extra: &[&str]) -> String {
        let out = self.run(verb, extra);
        assert!(
            !out.status.success(),
            "expected a refusal for {extra:?}, got {}",
            String::from_utf8_lossy(&out.stdout)
        );
        assert!(out.stdout.is_empty(), "a refusal prints nothing on stdout");
        String::from_utf8_lossy(&out.stderr).to_string()
    }

    fn stored(&self) -> usize {
        let path = self
            .tools
            .path()
            .join("store")
            .join(format!("{SESSION}.json"));
        std::fs::read_to_string(path)
            .map(|t| serde_json::from_str::<Vec<Value>>(&t).unwrap().len())
            .unwrap_or(0)
    }

    fn affirm(&self) -> String {
        self.record(&[
            "--kind",
            "affirmsStewardOfRecord",
            "--party",
            MATTHEW,
            "--quote",
            "yes, I stand",
        ])
    }

    fn record(&self, extra: &[&str]) -> String {
        self.json("record", extra)["cid"]
            .as_str()
            .unwrap()
            .to_string()
    }

    /// Store a grantsCarry clause with this payload without asking the issuer. Returns its CID.
    fn plant_grant(&self, payload: Value) -> String {
        let out = Command::new(self.tools.path().join("brit-build-ref"))
            .args(["covenant", "put", "--session", SESSION, "--kind"])
            .args(["grantsCarry", "--party", MATTHEW, "--quote", "planted"])
            .args(["--payload-json", &payload.to_string()])
            .args(["--valid-until", &grant_until(TimeDelta::hours(1))])
            .env("COVENANT_STUB_STORE", self.tools.path().join("store"))
            .output()
            .expect("the stub runs");
        assert!(out.status.success());
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    }

    fn throwaway_key(&self, name: &str) -> DeviceKey {
        DeviceKey::load_or_generate(&self.tools.path().join(name).join("ed25519.seed")).unwrap()
    }

    /// What a service's reader answers about one grant.
    fn service_reading(&self, commitment: &str, runner: &str) -> (bool, Value) {
        let out = self.flow(&[
            "carry",
            "verify-grant",
            commitment,
            "--jenkins-runner",
            runner,
            "--root",
            self.root().to_str().unwrap(),
            "--json",
        ]);
        let report = serde_json::from_slice(&out.stdout).expect("one JSON object");
        (out.status.success(), report)
    }

    fn vary(&self, extra: &[&str]) -> String {
        let mut args = vec![
            "--kind",
            "variesRule",
            "--party",
            MATTHEW,
            "--quote",
            "authoring the stories is the work",
            "--rule",
            RULE,
            "--paths",
            "area/features/**/*.feature",
        ];
        args.extend(extra);
        self.record(&args)
    }

    fn check(&self, path: &str) -> Value {
        self.json("check", &["--rule", RULE, "--path", path])
    }
}

#[cfg(feature = "peer")]
fn assert_grant_crossing(event: &elohim_epr_rea::FlowEvent) {
    use eprfs_peer::CrossingAllowList;

    assert_eq!(event.classified_as[0], "dev-landing:grant");
    assert_eq!(event.classified_as[1], event.resource.to_string());
    let policy = CrossingAllowList::new(
        [("dev-landing@1", ["grant"])],
        &elohim_epr_cli::flow::station_crossing::shape_registry(),
    );
    assert!(policy.admits(event));
    assert!(!CrossingAllowList::new(
        [("dev-landing@1", ["carry"])],
        &elohim_epr_cli::flow::station_crossing::shape_registry()
    )
    .admits(event));

    // The old writer omitted the subject on both kinds of Cite. Re-reading its signed
    // bytes must not newly export old statements whose historical voids may be unavailable.
    let mut legacy = event.clone();
    legacy.classified_as.remove(1);
    assert!(!policy.admits(&legacy));
}

fn grant_until(delta: TimeDelta) -> String {
    (Utc::now() + delta).to_rfc3339()
}

fn grant_verification_fixture(quote: &str) -> (Fixture, String) {
    let f = Fixture::new();
    f.stand(MATTHEW);
    f.affirm();
    let until = grant_until(TimeDelta::hours(1));
    let grant = f.json(
        "record",
        &[
            "--kind",
            "grantsCarry",
            "--party",
            MATTHEW,
            "--quote",
            quote,
            "--valid-until",
            &until,
            "--project",
            "eprfs",
            "--ref",
            "self/*",
        ],
    );
    f.bind_envelope(SESSION, MATTHEW);
    let commitment = grant["commitment"].as_str().unwrap().to_string();
    (f, commitment)
}

#[test]
fn verify_grant_jenkins_observation_is_scoped_and_read_only() {
    for (project, branch, allowed) in [
        ("service:jenkins:gate-only:doorway", "review/topic", true),
        ("service:jenkins:gate-only:doorway", "review/*", false),
        ("doorway", "review/topic", false),
    ] {
        // The issuer no longer writes a service scope for this device's own key. One that exists
        // must read as before, so the clause is stored directly and its Commitment repaired.
        let f = Fixture::new();
        f.stand(MATTHEW);
        f.affirm();
        let clause = f.plant_grant(json!({
            "runner": f.did, "projects": [project], "refs": [branch],
        }));
        let repaired = f.json(
            "record",
            &["--kind", "grantsCarry", "--commitment-for", &clause],
        );
        f.bind_envelope(SESSION, MATTHEW);
        let commitment = repaired["commitment"].as_str().unwrap().to_string();
        let ledger = f.root().join(".eprfs/status/flows.jsonl");
        let before = std::fs::read(&ledger).unwrap();
        for runner in [f.did.as_str(), "other"] {
            let out = f.flow(&[
                "carry",
                "verify-grant",
                &commitment,
                "--jenkins-runner",
                runner,
                "--root",
                f.root().to_str().unwrap(),
                "--json",
            ]);
            let report: Value = serde_json::from_slice(&out.stdout).unwrap();
            let succeeds = allowed && runner == f.did;
            assert_eq!(out.status.success(), succeeds, "{report}");
            if succeeds {
                assert_eq!(report["verifiedBound"]["projects"], json!(["doorway"]));
                assert_eq!(report["verifiedBound"]["kind"], "service-grant@1");
            } else {
                assert!(report.get("verifiedBound").is_none());
            }
        }
        assert_eq!(std::fs::read(ledger).unwrap(), before);
    }
}

#[test]
fn verify_grant_cannot_borrow_a_later_codex_envelope_or_successor() {
    let (f, commitment) = grant_verification_fixture("fixture grant before binding");
    let path = f
        .tools
        .path()
        .join(format!("config/elohim/device/sessions/{SESSION}.json"));
    let mut binding: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let store = f.tools.path().join("store").join(format!("{SESSION}.json"));
    let clauses: Vec<Value> = serde_json::from_slice(&std::fs::read(store).unwrap()).unwrap();
    let signed = chrono::DateTime::parse_from_rfc3339(
        clauses.last().unwrap()["clause"]["validFrom"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    let verify = |record: &Value| {
        std::fs::write(&path, serde_json::to_vec(record).unwrap()).unwrap();
        let out = f.flow(&[
            "carry",
            "verify-grant",
            &commitment,
            "--root",
            f.root().to_str().unwrap(),
            "--json",
        ]);
        let report: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(
            out.status.success(),
            report["status"] == "verified",
            "{report}"
        );
        report
    };
    assert_eq!(verify(&binding)["status"], "verified");
    binding["identity"]["runtime"] = json!("codex");
    for delta in [0, 1] {
        binding["openedAt"] =
            json!((signed + TimeDelta::seconds(delta))
                .to_rfc3339_opts(chrono::SecondsFormat::Secs, true));
        let report = verify(&binding);
        assert!(
            report
                .to_string()
                .contains("before the clause signing second"),
            "{report}"
        );
        assert!(report.get("verifiedBound").is_none());
    }
    binding["openedAt"] = json!((signed - TimeDelta::seconds(1)).to_rfc3339());
    assert_eq!(verify(&binding)["status"], "verified");
    binding["generation"] = json!(2);
    let report = verify(&binding);
    assert!(
        report.to_string().contains("generation differs"),
        "{report}"
    );
    assert!(report.get("verifiedBound").is_none());
}

fn void_grant_command(f: &Fixture, commitment: &str) -> Command {
    f.flow_cmd(&[
        "carry",
        "verify-grant",
        commitment,
        "--void-on-failure",
        "--session",
        SESSION,
        "--root",
        f.root().to_str().unwrap(),
        "--json",
    ])
}

fn assert_unreadable_void_is_effect_free(
    f: &Fixture,
    before: &[u8],
    out: &Output,
    expected_check: &str,
) {
    assert!(!out.status.success());
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let failed = report["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|check| check["passed"] == false)
        .unwrap();
    assert_eq!(failed["check"], expected_check, "{report}");
    assert_eq!(failed["basis"], "unreadable", "{report}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains(&format!(
            "did not void because the verifier could not read `{expected_check}`"
        )),
        "{stderr}"
    );
    assert_eq!(
        std::fs::read(f.root().join(".eprfs/status/flows.jsonl")).unwrap(),
        before,
        "an unreadable audit writes no void or observation"
    );
    assert!(
        !f.root().join(".eprfs/status/feedback.jsonl").exists(),
        "an unreadable audit writes no feedback"
    );
}

fn assert_lawful_end_is_effect_free(
    f: &Fixture,
    before: &[u8],
    out: &Output,
    expected_check: &str,
) {
    assert!(!out.status.success(), "an ended grant does not verify");
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(report.get("verifiedBound").is_none());
    let failed = report["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|check| check["passed"] == false)
        .unwrap();
    assert_eq!(failed["check"], expected_check, "{report}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains(&format!(
            "did not void: the grant ended (`{expected_check}`), which is not a breach"
        )),
        "{stderr}"
    );
    assert_eq!(
        std::fs::read(f.root().join(".eprfs/status/flows.jsonl")).unwrap(),
        before,
        "a lawful end writes no void or observation"
    );
    assert!(
        !f.root().join(".eprfs/status/feedback.jsonl").exists(),
        "a lawful end writes no feedback"
    );
}

#[test]
fn an_expired_grant_fails_without_a_void_or_a_breach_notice() {
    let f = Fixture::new();
    f.stand(MATTHEW);
    f.affirm();
    // A host too loaded to record the grant before its own end gets a later one.
    let (ends, grant) = [2, 12, 48, 192]
        .into_iter()
        .find_map(|seconds| {
            let ends = Utc::now() + TimeDelta::seconds(seconds);
            let out = f.run(
                "record",
                &[
                    "--kind",
                    "grantsCarry",
                    "--party",
                    MATTHEW,
                    "--quote",
                    "short-lived words",
                    "--valid-until",
                    &ends.to_rfc3339(),
                    "--project",
                    "eprfs",
                    "--ref",
                    "self/*",
                ],
            );
            if out.status.success() {
                let grant: Value = serde_json::from_slice(&out.stdout).expect("one JSON object");
                return Some((ends, grant));
            }
            let refusal = String::from_utf8_lossy(&out.stderr);
            let ended = [
                "expired: grantsCarry validUntil is not in the future",
                "too long: grantsCarry validUntil must be at most 24 hours after validFrom",
            ];
            assert!(
                Utc::now() >= ends && ended.iter().any(|text| refusal.contains(text)),
                "{}: {refusal}",
                out.status
            );
            None
        })
        .expect("a grant is recorded before its own end");
    let commitment = grant["commitment"].as_str().unwrap().to_string();
    f.bind_envelope(SESSION, MATTHEW);
    if let Ok(wait) = (ends - Utc::now() + TimeDelta::seconds(1)).to_std() {
        std::thread::sleep(wait);
    }
    let before = std::fs::read(f.root().join(".eprfs/status/flows.jsonl")).unwrap();
    let out = void_grant_command(&f, &commitment)
        .output()
        .expect("epr flow runs");
    assert_lawful_end_is_effect_free(&f, &before, &out, "grant has not expired");
}

#[test]
fn a_revoked_grant_fails_without_a_void_or_a_breach_notice() {
    let f = Fixture::new();
    f.stand(MATTHEW);
    f.affirm();
    let until = grant_until(TimeDelta::hours(1));
    let grant = f.json(
        "record",
        &[
            "--kind",
            "grantsCarry",
            "--party",
            MATTHEW,
            "--quote",
            "words he later takes back",
            "--valid-until",
            &until,
            "--project",
            "eprfs",
            "--ref",
            "self/*",
        ],
    );
    let clause = grant["cid"].as_str().unwrap().to_string();
    let commitment = grant["commitment"].as_str().unwrap().to_string();
    f.json(
        "record",
        &[
            "--kind",
            "revokesClause",
            "--party",
            MATTHEW,
            "--quote",
            "I take that grant back",
            "--revokes",
            &clause,
        ],
    );
    f.bind_envelope(SESSION, MATTHEW);
    let before = std::fs::read(f.root().join(".eprfs/status/flows.jsonl")).unwrap();
    let out = void_grant_command(&f, &commitment)
        .output()
        .expect("epr flow runs");
    assert_lawful_end_is_effect_free(&f, &before, &out, "no revokesClause names the grant clause");
}

// ── record: refusals ────────────────────────────────────────────────────────────────────────────

#[test]
fn record_refuses_a_party_with_no_standing() {
    let f = Fixture::new();
    // Nobody claimed this session and the device is unwitnessed.
    let why = f.refusal(
        "record",
        &[
            "--kind",
            "affirmsStewardOfRecord",
            "--party",
            MATTHEW,
            "--quote",
            "yes",
        ],
    );
    assert!(why.contains("no standing"), "{why}");
    // A claim by a different human does not stand for matthew.
    f.stand(ADAM);
    let why = f.refusal(
        "record",
        &[
            "--kind",
            "affirmsStewardOfRecord",
            "--party",
            MATTHEW,
            "--quote",
            "yes",
        ],
    );
    assert!(why.contains("no standing"), "{why}");
    // An agent is never a party.
    let why = f.refusal(
        "record",
        &[
            "--kind",
            "affirmsStewardOfRecord",
            "--party",
            "agent:x@y",
            "--quote",
            "yes",
        ],
    );
    assert!(why.contains("human"), "{why}");
    assert_eq!(f.stored(), 0, "a refusal writes nothing");
}

#[test]
fn record_refuses_an_affirmation_from_a_fixture_steward() {
    let f = Fixture::new();
    f.stand(ADAM);
    let why = f.refusal(
        "record",
        &[
            "--kind",
            "affirmsStewardOfRecord",
            "--party",
            ADAM,
            "--quote",
            "yes",
        ],
    );
    assert!(why.contains("FIXTURE"), "{why}");
    assert_eq!(f.stored(), 0);
}

#[test]
fn record_refuses_anything_before_an_affirmation() {
    let f = Fixture::new();
    f.stand(MATTHEW);
    let why = f.refusal(
        "record",
        &[
            "--kind",
            "variesRule",
            "--party",
            MATTHEW,
            "--quote",
            "q",
            "--rule",
            RULE,
            "--paths",
            "area/x/*.feature",
        ],
    );
    assert!(why.contains("affirmsStewardOfRecord"), "{why}");
    let why = f.refusal(
        "record",
        &[
            "--kind",
            "declaresPurpose",
            "--party",
            MATTHEW,
            "--quote",
            "q",
            "--purpose",
            "p",
        ],
    );
    assert!(why.contains("affirmsStewardOfRecord"), "{why}");
    assert_eq!(f.stored(), 0);
}

#[test]
fn record_refuses_a_variance_the_rule_does_not_declare() {
    let f = Fixture::new();
    f.stand(MATTHEW);
    f.affirm();
    let base = [
        "--kind",
        "variesRule",
        "--party",
        MATTHEW,
        "--quote",
        "q",
        "--paths",
        "area/x/*.feature",
    ];
    let mut no_variance = base.to_vec();
    no_variance.extend(["--rule", "plain-inject"]);
    let why = f.refusal("record", &no_variance);
    assert!(why.contains("declares no parameters.variance"), "{why}");

    let mut ask = base.to_vec();
    ask.extend(["--rule", "ask-rule"]);
    let why = f.refusal("record", &ask);
    assert!(why.contains("only inject and dispatch"), "{why}");

    let mut missing = base.to_vec();
    missing.extend(["--rule", "no-such-rule"]);
    let why = f.refusal("record", &missing);
    assert!(why.contains("no .epr-meta manifest"), "{why}");
    assert_eq!(f.stored(), 1, "only the affirmation was written");
}

#[test]
fn record_refuses_paths_outside_the_manifest_directory() {
    let f = Fixture::new();
    f.stand(MATTHEW);
    f.affirm();
    for outside in [
        "other/features/*.feature",
        "*.feature",
        "area/../other/*.feature",
        "area",
    ] {
        let why = f.refusal(
            "record",
            &[
                "--kind",
                "variesRule",
                "--party",
                MATTHEW,
                "--quote",
                "q",
                "--rule",
                RULE,
                "--paths",
                outside,
            ],
        );
        assert!(why.contains("falls outside"), "{outside}: {why}");
    }
    assert_eq!(f.stored(), 1);
}

#[test]
fn record_refuses_to_revoke_another_partys_clause_or_a_stranger() {
    let f = Fixture::new();
    f.stand(MATTHEW);
    let affirmed = f.affirm();
    // Plant a clause by another party straight into the stub's store.
    let store = f.tools.path().join("store").join(format!("{SESSION}.json"));
    let mut rows: Vec<Value> =
        serde_json::from_str(&std::fs::read_to_string(&store).unwrap()).unwrap();
    rows.push(json!({"cid": "bafyother", "clause": {
        "kind": "declaresPurpose", "session": SESSION, "party": ADAM, "quote": "q",
        "payload": {"purpose": "p", "writeSet": []}, "validFrom": "2026-10-19T00:00:00.000000+00:00",
        "validUntil": null, "supersedes": null, "agentId": "00", "signature": "00"}}));
    std::fs::write(&store, serde_json::to_string(&rows).unwrap()).unwrap();

    let why = f.refusal(
        "record",
        &[
            "--kind",
            "revokesClause",
            "--party",
            MATTHEW,
            "--quote",
            "q",
            "--revokes",
            "bafyother",
        ],
    );
    assert!(why.contains("belongs to"), "{why}");
    let why = f.refusal(
        "record",
        &[
            "--kind",
            "revokesClause",
            "--party",
            MATTHEW,
            "--quote",
            "q",
            "--revokes",
            "bafynothere",
        ],
    );
    assert!(why.contains("not in this session"), "{why}");
    assert!(!affirmed.is_empty());
}

// ── record: success ─────────────────────────────────────────────────────────────────────────────

#[test]
fn record_succeeds_for_every_kind_and_builds_the_variance_payload_itself() {
    let f = Fixture::new();
    f.stand(MATTHEW);

    let affirmed = f.json(
        "record",
        &[
            "--kind",
            "affirmsStewardOfRecord",
            "--party",
            MATTHEW,
            "--quote",
            "yes, I stand",
        ],
    );
    assert_eq!(affirmed["status"], "recorded");
    assert_eq!(affirmed["clause"]["kind"], "affirmsStewardOfRecord");
    assert_eq!(affirmed["clause"]["payload"], json!({}));
    println!("record affirms: {affirmed}");

    let purpose = f.json(
        "record",
        &[
            "--kind",
            "declaresPurpose",
            "--party",
            MATTHEW,
            "--quote",
            "write the stories",
            "--purpose",
            "author the area stories",
            "--write-set",
            "area/features/**/*.feature",
            "area/notes/*.md",
        ],
    );
    assert_eq!(
        purpose["clause"]["payload"],
        json!({"purpose": "author the area stories", "writeSet": ["area/features/**/*.feature", "area/notes/*.md"]})
    );
    println!("record purpose: {purpose}");

    let varied = f.json(
        "record",
        &[
            "--kind",
            "variesRule",
            "--party",
            MATTHEW,
            "--quote",
            "the stories are the work",
            "--rule",
            RULE,
            "--paths",
            "area/features/**/*.feature",
            "--valid-until",
            "2099-01-01T00:00:00Z",
        ],
    );
    let payload = &varied["clause"]["payload"];
    assert_eq!(payload["rule"], RULE);
    assert_eq!(payload["manifestPath"], MANIFEST);
    assert_eq!(payload["floor"], FLOOR);
    assert_eq!(payload["paths"], json!(["area/features/**/*.feature"]));
    let expected = elohim_epr::cid::compute_raw_cid(MANIFEST_TEXT.as_bytes()).to_string();
    assert_eq!(
        payload["manifestCid"], expected,
        "raw-codec cid of the manifest bytes"
    );
    assert_eq!(varied["clause"]["validUntil"], "2099-01-01T00:00:00Z");
    println!("record varies: {varied}");

    let varied_cid = varied["cid"].as_str().unwrap();
    let revoked = f.json(
        "record",
        &[
            "--kind",
            "revokesClause",
            "--party",
            MATTHEW,
            "--quote",
            "never mind",
            "--revokes",
            varied_cid,
        ],
    );
    assert_eq!(revoked["clause"]["payload"], json!({"revokes": varied_cid}));
    println!("record revokes: {revoked}");
    assert_eq!(f.stored(), 4);
}

#[test]
fn grants_carry_refuses_too_long_past_and_shared_branch_bounds() {
    let f = Fixture::new();
    f.stand(MATTHEW);
    f.affirm();

    for until in [
        grant_until(TimeDelta::hours(25)),
        grant_until(TimeDelta::minutes(-1)),
    ] {
        let why = f.refusal(
            "record",
            &[
                "--kind",
                "grantsCarry",
                "--party",
                MATTHEW,
                "--quote",
                "bounded carrier words",
                "--valid-until",
                &until,
                "--project",
                "eprfs",
                "--ref",
                "self/*",
            ],
        );
        assert!(why.contains("too long"), "{why}");
    }
    let until = grant_until(TimeDelta::hours(1));
    for branch in ["dev", "main", "*", "d*"] {
        let why = f.refusal(
            "record",
            &[
                "--kind",
                "grantsCarry",
                "--party",
                MATTHEW,
                "--quote",
                "bounded carrier words",
                "--valid-until",
                &until,
                "--project",
                "eprfs",
                "--ref",
                branch,
            ],
        );
        assert!(why.contains("shared branch"), "{branch}: {why}");
    }
    assert_eq!(f.stored(), 1, "only the prerequisite affirmation is stored");
}

#[test]
fn grants_carry_refuses_missing_unknown_or_unbound_moorings() {
    let f = Fixture::new();
    f.stand(MATTHEW);
    f.affirm();
    let until = grant_until(TimeDelta::hours(1));
    let args = [
        "--kind",
        "grantsCarry",
        "--party",
        MATTHEW,
        "--quote",
        "bounded carrier words",
        "--valid-until",
        &until,
        "--project",
        "eprfs",
        "--ref",
        "self/*",
    ];
    for (runtime, reason) in [
        ("codex", "this live Codex session"),
        ("terminal", "supported mooring"),
        ("absent", "local session mooring"),
    ] {
        let out = f
            .cmd("record", &args)
            .arg("--direct-steward-response")
            .env("BERTH_STUB_RUNTIME", runtime)
            .output()
            .unwrap();
        assert!(!out.status.success());
        let why = String::from_utf8_lossy(&out.stderr);
        assert!(why.contains(reason), "{why}");
    }
    let out = f
        .cmd("record", &args)
        .env("BERTH_STUB_FAIL", "1")
        .output()
        .unwrap();
    assert!(!out.status.success());
    let why = String::from_utf8_lossy(&out.stderr);
    assert!(why.contains("grantsCarry"), "{why}");
    assert!(why.contains("could not be read"), "{why}");
    assert_eq!(f.stored(), 1);
}

/// The arguments of a good service grant.
fn service_grant<'a>(key: &'a str, until: &'a str) -> Vec<&'a str> {
    vec![
        "--kind",
        "grantsCarry",
        "--party",
        MATTHEW,
        "--quote",
        "run the doorway gate for me until tonight",
        "--valid-until",
        until,
        "--project",
        "service:jenkins:gate-only:doorway",
        "--ref",
        "self/topic",
        "PR-7",
        "--service-key",
        key,
        "--direct-steward-response",
    ]
}

/// [`service_grant`] with the value after `flag` replaced.
fn service_grant_with<'a>(
    key: &'a str,
    until: &'a str,
    flag: &str,
    value: &'a str,
) -> Vec<&'a str> {
    let mut args = service_grant(key, until);
    let at = args.iter().position(|arg| *arg == flag).unwrap();
    args[at + 1] = value;
    args
}

#[test]
fn a_service_grant_is_issued_and_verifies_for_that_key_only() {
    let f = Fixture::new();
    f.stand(MATTHEW);
    f.affirm();
    let service = f.throwaway_key("service").did_key();
    let other = f.throwaway_key("other").did_key();
    let until = grant_until(TimeDelta::hours(1));
    let grant = f.json("record", &service_grant(&service, &until));
    f.bind_envelope(SESSION, MATTHEW);
    let commitment = grant["commitment"].as_str().unwrap();
    assert_eq!(grant["clause"]["payload"]["runner"], service);
    // The steward gives it. The service is named as the runner and as nothing else.
    assert_eq!(grant["clause"]["party"], MATTHEW);
    let records = SidecarFlowStore::open(f.root()).unwrap().records().unwrap();
    assert_eq!(records.len(), 2, "the Commitment and its crossing");
    for (_, record) in &records {
        let (provider, receiver) = match record {
            FlowRecord::Commitment(commitment) => (&commitment.provider.0, &commitment.receiver.0),
            FlowRecord::Event(event) => (&event.provider.0, &event.receiver.0),
            _ => panic!("unexpected record"),
        };
        assert!(!provider.contains(&service) && !receiver.contains(&service));
    }

    let ledger = f.root().join(".eprfs/status/flows.jsonl");
    let before = std::fs::read(&ledger).unwrap();
    let (verified, report) = f.service_reading(commitment, &service);
    assert!(verified, "{report}");
    let bound = &report["verifiedBound"];
    assert_eq!(bound["kind"], "service-grant@1");
    assert_eq!(bound["service"], "service:jenkins");
    assert_eq!(bound["steward"], MATTHEW);
    assert_eq!(bound["runner"], service);
    assert_eq!(bound["projects"], json!(["doorway"]), "only what was named");
    assert_eq!(bound["refs"], json!(["self/topic", "PR-7"]));

    // No other key has it, and this device does not either.
    for key in [&other, &f.did] {
        let (verified, report) = f.service_reading(commitment, key);
        assert!(!verified, "{report}");
        assert!(report.get("verifiedBound").is_none());
    }
    let out = f.flow(&[
        "carry",
        "verify-grant",
        commitment,
        "--root",
        f.root().to_str().unwrap(),
        "--json",
    ]);
    assert!(!out.status.success(), "it is no device grant");
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(report.get("verifiedBound").is_none());
    let failed: Vec<&Value> = report["checks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|check| check["passed"] == false)
        .map(|check| &check["check"])
        .collect();
    assert_eq!(failed, vec!["clause runner is this device"]);
    assert_eq!(std::fs::read(ledger).unwrap(), before);
}

#[test]
fn a_service_grant_needs_the_stewards_direct_response_and_a_short_life() {
    let f = Fixture::new();
    f.stand(MATTHEW);
    f.affirm();
    let service = f.throwaway_key("service").did_key();
    let until = grant_until(TimeDelta::hours(1));

    let mut relayed = service_grant(&service, &until);
    relayed.retain(|arg| *arg != "--direct-steward-response");
    let why = f.refusal("record", &relayed);
    assert!(why.contains("needs --direct-steward-response"), "{why}");

    let why = f.refusal(
        "record",
        &service_grant(&service, &grant_until(TimeDelta::hours(25))),
    );
    assert!(why.contains("too long"), "{why}");

    // A service key gives nothing itself.
    let why = f.refusal(
        "record",
        &service_grant_with(&service, &until, "--party", &service),
    );
    assert!(why.contains("only a human answers a covenant"), "{why}");
    assert_eq!(f.stored(), 1, "only the prerequisite affirmation is stored");
}

#[test]
fn a_service_grant_names_its_gates_and_exact_branches() {
    let f = Fixture::new();
    f.stand(MATTHEW);
    f.affirm();
    let service = f.throwaway_key("service").did_key();
    let until = grant_until(TimeDelta::hours(1));
    for (flag, value) in [
        ("--ref", "dev"),
        ("--ref", "main"),
        ("--ref", "self/*"),
        ("--ref", "refs/heads/self/topic"),
        ("--project", "*"),
        ("--project", "doorway"),
        ("--project", "service:jenkins:gate-only:*"),
        ("--project", "service:jenkins:publish:doorway"),
        // No reader verifies a second provider yet, so none is signed.
        ("--project", "service:github:gate-only:doorway"),
    ] {
        let why = f.refusal("record", &service_grant_with(&service, &until, flag, value));
        assert!(
            why.contains("it may be granted only"),
            "{flag} {value}: {why}"
        );
    }

    // Without the key the same words would name this device.
    let mut keyless = service_grant(&service, &until);
    keyless.retain(|arg| *arg != "--service-key" && *arg != service);
    let why = f.refusal("record", &keyless);
    assert!(why.contains("needs --service-key"), "{why}");
    assert_eq!(f.stored(), 1, "only the prerequisite affirmation is stored");
}

#[test]
fn a_service_key_is_no_device_and_no_signer_of_this_repository() {
    let f = Fixture::new();
    f.stand(MATTHEW);
    f.affirm();
    let until = grant_until(TimeDelta::hours(1));

    let why = f.refusal("record", &service_grant(&f.did, &until));
    assert!(why.contains("this device's own key"), "{why}");

    let sibling = f.throwaway_key("sibling");
    elohim_epr_cli::actor::witness(
        f.root(),
        "human:matthew",
        "agent:fixture@fixture-model",
        "sibling-session",
        "fixture roster",
        false,
        &sibling,
    )
    .unwrap();
    let why = f.refusal("record", &service_grant(&sibling.did_key(), &until));
    assert!(why.contains("it is a device of human:matthew"), "{why}");

    let signer = f.throwaway_key("signer").did_key();
    let hex: String = did_bridge::codec::did_key_to_core32(&signer)
        .unwrap()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let out = f
        .cmd("record", &service_grant(&signer, &until))
        .env("COVENANT_STUB_AGENT_ID", hex)
        .output()
        .unwrap();
    assert!(!out.status.success());
    let why = String::from_utf8_lossy(&out.stderr);
    assert!(why.contains("signs this repository's clauses"), "{why}");

    for bad in ["human:matthew", "service:jenkins", "did:key:zShort"] {
        let why = f.refusal("record", &service_grant(bad, &until));
        assert!(why.contains("is no Ed25519 did:key"), "{bad}: {why}");
    }
    assert_eq!(f.stored(), 1, "only the prerequisite affirmation is stored");
}

#[test]
fn a_service_key_belongs_only_to_a_new_grant() {
    let f = Fixture::new();
    f.stand(MATTHEW);
    let service = f.throwaway_key("service").did_key();
    for args in [
        vec![
            "--kind",
            "affirmsStewardOfRecord",
            "--party",
            MATTHEW,
            "--quote",
            "yes",
            "--service-key",
            &service,
        ],
        vec![
            "--kind",
            "grantsCarry",
            "--commitment-for",
            "any",
            "--service-key",
            &service,
        ],
    ] {
        let why = f.refusal("record", &args);
        assert!(why.contains("--service-key applies only to a new"), "{why}");
    }
}

/// One instant has one spelling: a grant recorded at a whole millisecond (its microseconds end in
/// 000) writes the same `validFrom` string in the clause and in the grant Cite's `valid_from=`
/// and `clause_at=` slots. A stand-in that spelled it with a fixed width failed this one time in a
/// thousand (Jenkins elohim-eprfs/dev #356).
#[test]
fn a_grant_recorded_at_a_whole_millisecond_spells_its_instant_once() {
    let f = Fixture::new();
    f.stand(MATTHEW);
    f.affirm();
    let until = grant_until(TimeDelta::hours(1));
    let mut millis = (Utc::now() - TimeDelta::seconds(1)).timestamp_millis();
    if millis % 1000 == 0 {
        millis += 1;
    }
    let at = chrono::DateTime::<Utc>::from_timestamp_millis(millis).expect("an instant");
    let out = f
        .cmd(
            "record",
            &[
                "--kind",
                "grantsCarry",
                "--party",
                MATTHEW,
                "--quote",
                "whole millisecond words",
                "--valid-until",
                &until,
                "--project",
                "eprfs",
                "--ref",
                "self/*",
            ],
        )
        .env(
            "COVENANT_STUB_NOW",
            at.format("%Y-%m-%dT%H:%M:%S%.6f+00:00").to_string(),
        )
        .output()
        .expect("epr runs");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let recorded: Value = serde_json::from_slice(&out.stdout).expect("one JSON object");
    let valid_from = recorded["clause"]["validFrom"].as_str().unwrap();
    let records = SidecarFlowStore::open(f.root()).unwrap().records().unwrap();
    let slots: Vec<&str> = records
        .iter()
        .filter_map(|(_, record)| match record {
            FlowRecord::Event(event) if event.classified_as.iter().any(|s| s == "reason:grant") => {
                Some(event)
            }
            _ => None,
        })
        .flat_map(|event| event.classified_as.iter())
        .filter_map(|slot| {
            slot.strip_prefix("env:valid_from=")
                .or_else(|| slot.strip_prefix("env:clause_at="))
        })
        .collect();
    assert_eq!(slots, vec![valid_from, valid_from], "record {valid_from}");
}

#[test]
fn grants_carry_writes_the_exact_commitment_and_refuses_same_words() {
    let f = Fixture::new();
    f.stand(MATTHEW);
    f.affirm();
    let until = grant_until(TimeDelta::hours(1));
    let recorded = f.json(
        "record",
        &[
            "--kind",
            "grantsCarry",
            "--party",
            MATTHEW,
            "--quote",
            "  bounded carrier words  ",
            "--valid-until",
            &until,
            "--project",
            "eprfs",
            "--project",
            "orchestrator",
            "--ref",
            "self/*",
        ],
    );
    assert_eq!(recorded["status"], "recorded");
    let clause = recorded["cid"].as_str().unwrap();
    let commitment_cid = recorded["commitment"].as_str().unwrap();
    assert_eq!(recorded["clause"]["payload"]["runner"], f.did);
    assert_eq!(
        recorded["clause"]["payload"]["projects"],
        json!(["eprfs", "orchestrator"])
    );
    assert_eq!(recorded["clause"]["payload"]["refs"], json!(["self/*"]));

    let store = SidecarFlowStore::open(f.root()).unwrap();
    let records = store.records().unwrap();
    let (cid, commitment) = records
        .iter()
        .find_map(|(cid, record)| match record {
            FlowRecord::Commitment(commitment) => Some((cid, commitment)),
            _ => None,
        })
        .expect("grant Commitment");
    assert_eq!(cid.to_string(), commitment_cid);
    assert_eq!(commitment.action, ReaVerb::Use);
    assert_eq!(commitment.provider.0, MATTHEW);
    assert_eq!(commitment.receiver.0, "repo:ethosengine/elohim");
    assert_eq!(commitment.state, CommitmentState::Active);
    assert_eq!(commitment.valid_until.as_deref(), Some(until.as_str()));
    assert_eq!(
        commitment.resource_spec.classified_as,
        vec![
            "carry-grant@1",
            &format!("runner:{}", f.did),
            "project:eprfs",
            "project:orchestrator",
            "ref:self/*",
            &format!("words:{clause}"),
        ]
    );
    let grant_events = records
        .iter()
        .filter_map(|(_, record)| match record {
            FlowRecord::Event(event)
                if event
                    .classified_as
                    .iter()
                    .any(|slot| slot == "reason:grant") =>
            {
                Some(event)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(grant_events.len(), 1, "one crossing grant Cite");
    let event = grant_events[0];
    #[cfg(feature = "peer")]
    assert_grant_crossing(event);
    assert_eq!(event.action, ReaVerb::Cite);
    assert_eq!(event.resource.to_string(), commitment_cid);
    let valid_from = recorded["clause"]["validFrom"].as_str().unwrap();
    assert_eq!(
        event
            .classified_as
            .iter()
            .filter_map(|slot| slot.strip_prefix("env:"))
            .collect::<Vec<_>>(),
        vec![
            format!("grant={commitment_cid}"),
            format!("runner={}", f.did),
            "project=eprfs".to_string(),
            "project=orchestrator".to_string(),
            "ref=self/*".to_string(),
            format!("valid_from={valid_from}"),
            format!("valid_until={until}"),
            format!("words={clause}"),
            format!("clause_session={SESSION}"),
            format!("clause_at={valid_from}"),
        ]
    );
    let wire = serde_json::to_string(event).unwrap();
    assert!(!wire.contains("bounded carrier words"), "{wire}");
    assert!(!wire.contains("env:quote="), "{wire}");

    let current_store = f.tools.path().join("store").join(format!("{SESSION}.json"));
    let mut rows: Vec<Value> =
        serde_json::from_str(&std::fs::read_to_string(&current_store).unwrap()).unwrap();
    let earlier_grant = rows.pop().expect("stored grant row");
    std::fs::write(&current_store, serde_json::to_string(&rows).unwrap()).unwrap();
    std::fs::write(
        f.tools.path().join("store/earlier-session.json"),
        serde_json::to_string(&vec![earlier_grant]).unwrap(),
    )
    .unwrap();

    let why = f.refusal(
        "record",
        &[
            "--kind",
            "grantsCarry",
            "--party",
            MATTHEW,
            "--quote",
            "bounded carrier words",
            "--valid-until",
            &until,
            "--project",
            "eprfs",
            "--ref",
            "self/*",
        ],
    );
    assert!(why.contains("same words"), "{why}");
    assert_eq!(
        f.stored(),
        1,
        "the cross-session duplicate leaves only the current affirmation"
    );
}

#[test]
fn grants_carry_names_a_stored_clause_when_commitment_write_fails() {
    let f = Fixture::new();
    f.stand(MATTHEW);
    f.affirm();
    std::fs::create_dir_all(f.root().join(".eprfs/status/flows.jsonl")).unwrap();
    let until = grant_until(TimeDelta::hours(1));
    let why = f.refusal(
        "record",
        &[
            "--kind",
            "grantsCarry",
            "--party",
            MATTHEW,
            "--quote",
            "commitment failure words",
            "--valid-until",
            &until,
            "--project",
            "eprfs",
            "--ref",
            "self/*",
        ],
    );
    assert!(why.contains("stored grantsCarry clause"), "{why}");
    let store = f.tools.path().join("store").join(format!("{SESSION}.json"));
    let rows: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(store).unwrap()).unwrap();
    let clause = rows.last().unwrap()["cid"].as_str().unwrap();
    assert!(why.contains(clause), "{why}");
    assert_eq!(f.stored(), 2, "the signed clause remains stored");
}

#[test]
fn grants_carry_orphan_is_reported_and_repaired_once() {
    let f = Fixture::new();
    f.stand(MATTHEW);
    f.affirm();
    let until = grant_until(TimeDelta::hours(1));
    let recorded = f.json(
        "record",
        &[
            "--kind",
            "grantsCarry",
            "--party",
            MATTHEW,
            "--quote",
            "orphan repair words",
            "--valid-until",
            &until,
            "--project",
            "eprfs",
            "--ref",
            "self/*",
        ],
    );
    let clause = recorded["cid"].as_str().unwrap();
    std::fs::remove_file(f.root().join(".eprfs/status/flows.jsonl")).unwrap();

    let out = f.flow(&[
        "carry",
        "verify-grant",
        "--clause",
        clause,
        "--root",
        f.root().to_str().unwrap(),
        "--json",
    ]);
    assert!(!out.status.success(), "an orphan is not verified");
    let orphan: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(orphan["status"], "orphan");
    assert_eq!(orphan["clause"], clause);
    assert!(orphan.get("verifiedBound").is_none());
    assert!(
        !f.root().join(".eprfs/status/flows.jsonl").exists(),
        "verify-grant must not recreate or cache the flow store"
    );

    let repaired = f.json(
        "record",
        &["--kind", "grantsCarry", "--commitment-for", clause],
    );
    assert_eq!(repaired["status"], "commitment-recorded");
    assert_eq!(repaired["cid"], clause);
    assert!(repaired["commitment"].as_str().is_some());

    let why = f.refusal(
        "record",
        &["--kind", "grantsCarry", "--commitment-for", clause],
    );
    assert!(why.contains("already has Commitment"), "{why}");

    f.json(
        "record",
        &[
            "--kind",
            "revokesClause",
            "--party",
            MATTHEW,
            "--quote",
            "I take that grant back",
            "--revokes",
            clause,
        ],
    );
    std::fs::remove_file(f.root().join(".eprfs/status/flows.jsonl")).unwrap();
    let why = f.refusal(
        "record",
        &["--kind", "grantsCarry", "--commitment-for", clause],
    );
    assert!(why.contains("is revoked"), "{why}");
}

#[test]
fn grants_carry_rechecks_signed_content_at_record_repair_and_verify() {
    let f = Fixture::new();
    f.stand(MATTHEW);
    f.affirm();
    let until = grant_until(TimeDelta::hours(1));
    for (branch, reason) in [
        ("refs/heads/*", "branch name after refs/heads/"),
        (
            "refs/heads/self/*",
            "Use --ref 'self/*' for refs/heads/self/*",
        ),
        ("de?", "refs may use only '*'"),
    ] {
        let why = f.refusal(
            "record",
            &[
                "--kind",
                "grantsCarry",
                "--party",
                MATTHEW,
                "--quote",
                &format!("content rule {branch}"),
                "--valid-until",
                &until,
                "--project",
                "eprfs",
                "--ref",
                branch,
            ],
        );
        assert!(why.contains(reason), "{branch}: {why}");
    }

    let recorded = f.json(
        "record",
        &[
            "--kind",
            "grantsCarry",
            "--party",
            MATTHEW,
            "--quote",
            "repair must recheck signed content",
            "--valid-until",
            &until,
            "--project",
            "eprfs",
            "--ref",
            "self/*",
        ],
    );
    let clause = recorded["cid"].as_str().unwrap();
    std::fs::remove_file(f.root().join(".eprfs/status/flows.jsonl")).unwrap();
    let store = f.tools.path().join("store").join(format!("{SESSION}.json"));
    let mut rows: Vec<Value> = serde_json::from_slice(&std::fs::read(&store).unwrap()).unwrap();
    rows.last_mut().unwrap()["clause"]["payload"]["unexpected"] = json!(true);
    std::fs::write(&store, serde_json::to_vec(&rows).unwrap()).unwrap();
    let why = f.refusal(
        "record",
        &["--kind", "grantsCarry", "--commitment-for", clause],
    );
    assert!(why.contains("unknown field"), "{why}");

    rows.last_mut().unwrap()["clause"]["payload"]
        .as_object_mut()
        .unwrap()
        .remove("unexpected");
    rows.last_mut().unwrap()["clause"]["payload"]["refs"] = json!(["dev"]);
    std::fs::write(&store, serde_json::to_vec(&rows).unwrap()).unwrap();

    let why = f.refusal(
        "record",
        &["--kind", "grantsCarry", "--commitment-for", clause],
    );
    assert!(why.contains("shared branch"), "{why}");
    let verified = f.flow(&[
        "carry",
        "verify-grant",
        "--clause",
        clause,
        "--root",
        f.root().to_str().unwrap(),
        "--json",
    ]);
    assert!(!verified.status.success());
    let report: Value = serde_json::from_slice(&verified.stdout).unwrap();
    assert_eq!(report["status"], "failed");
    assert_eq!(
        report["checks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|check| check["check"] == "clause refs exclude dev and main")
            .unwrap()["passed"],
        false
    );
}

#[test]
fn grants_carry_can_be_revoked_from_a_later_session() {
    const SESSION_B: &str = "later-covenant-session";
    let f = Fixture::new();
    f.stand(MATTHEW);
    f.affirm();
    let until = grant_until(TimeDelta::hours(1));
    let grant = f.json(
        "record",
        &[
            "--kind",
            "grantsCarry",
            "--party",
            MATTHEW,
            "--quote",
            "grant recorded in session A",
            "--valid-until",
            &until,
            "--project",
            "eprfs",
            "--ref",
            "self/*",
        ],
    );
    let clause = grant["cid"].as_str().unwrap();

    f.stand_session(SESSION_B, MATTHEW);
    f.json_session(
        SESSION_B,
        "record",
        &[
            "--kind",
            "affirmsStewardOfRecord",
            "--party",
            MATTHEW,
            "--quote",
            "yes, I still stand",
        ],
    );
    f.json_session(
        SESSION_B,
        "record",
        &[
            "--kind",
            "revokesClause",
            "--party",
            MATTHEW,
            "--quote",
            "withdraw the earlier grant",
            "--revokes",
            clause,
        ],
    );
    let out = f.flow(&[
        "carry",
        "verify-grant",
        "--clause",
        clause,
        "--root",
        f.root().to_str().unwrap(),
        "--json",
    ]);
    assert!(!out.status.success());
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let revocation = report["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|check| check["check"] == "no revokesClause names the grant clause")
        .unwrap();
    assert_eq!(revocation["passed"], false);
}

#[test]
fn verify_grant_voids_once_and_records_observation_and_steward_feedback() {
    let f = Fixture::new();
    f.stand(MATTHEW);
    f.affirm();
    let until = grant_until(TimeDelta::hours(1));
    let grant = f.json(
        "record",
        &[
            "--kind",
            "grantsCarry",
            "--party",
            MATTHEW,
            "--quote",
            "a mismatched grant is voided",
            "--valid-until",
            &until,
            "--project",
            "eprfs",
            "--ref",
            "self/*",
        ],
    );
    let clause = grant["cid"].as_str().unwrap();
    let commitment = grant["commitment"].as_str().unwrap();
    f.bind_envelope(SESSION, MATTHEW);

    let covenant_store = f.tools.path().join("store").join(format!("{SESSION}.json"));
    let mut clauses: Vec<Value> =
        serde_json::from_slice(&std::fs::read(&covenant_store).unwrap()).unwrap();
    clauses.last_mut().unwrap()["clause"]["payload"]["projects"] = json!(["eprfs", "orchestrator"]);
    std::fs::write(&covenant_store, serde_json::to_vec(&clauses).unwrap()).unwrap();

    let flow_path = f.root().join(".eprfs/status/flows.jsonl");
    let before = std::fs::read(&flow_path).unwrap();
    let read_only = f.flow(&[
        "carry",
        "verify-grant",
        commitment,
        "--root",
        f.root().to_str().unwrap(),
        "--json",
    ]);
    assert!(!read_only.status.success());
    let report: Value = serde_json::from_slice(&read_only.stdout).unwrap();
    assert!(report.get("verifiedBound").is_none());
    assert_eq!(std::fs::read(&flow_path).unwrap(), before);
    assert!(!f.root().join(".eprfs/status/feedback.jsonl").exists());

    let void = || {
        f.flow_cmd(&[
            "carry",
            "verify-grant",
            commitment,
            "--void-on-failure",
            "--session",
            SESSION,
            "--root",
            f.root().to_str().unwrap(),
            "--json",
        ])
        .env("EPR_BIN_RECORD", "bafyreleaserecord")
        .output()
        .unwrap()
    };
    let void_started = Utc::now();
    let out = void();
    let void_finished = Utc::now();
    assert!(
        !out.status.success(),
        "a voided grant remains failed: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let checks = report["checks"].as_array().unwrap();
    assert_eq!(
        checks
            .iter()
            .find(|check| check["passed"] == false)
            .unwrap()["check"],
        "projects match as sets"
    );
    assert_eq!(
        checks.last().unwrap()["check"],
        "no void names the Commitment"
    );
    assert_eq!(checks.last().unwrap()["passed"], false);

    let records = SidecarFlowStore::open(f.root()).unwrap().records().unwrap();
    let voids = records
        .iter()
        .filter_map(|(_, record)| match record {
            FlowRecord::Event(event)
                if event.resource.to_string() == commitment
                    && event
                        .classified_as
                        .iter()
                        .any(|slot| slot == "reason:grant")
                    && event
                        .classified_as
                        .iter()
                        .any(|slot| slot.starts_with("env:void=")) =>
            {
                Some(event)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(voids.len(), 1);
    #[cfg(feature = "peer")]
    assert_grant_crossing(voids[0]);
    assert_eq!(
        voids[0]
            .classified_as
            .iter()
            .filter_map(|slot| slot.strip_prefix("env:"))
            .collect::<Vec<_>>(),
        [
            "void=projects match as sets",
            &format!("voided_by={SESSION}"),
            &format!("runner={}", f.did),
        ]
    );
    // The fixture's device has no roster-bound standing, so the steward slot is the collective's
    // declared steward; either way it is never the git author.
    assert_eq!(
        voids[0].provider.0, "repo:ethosengine/elohim",
        "a void's provider is the steward slot, never the git author"
    );
    assert!(
        !format!("{:?}", voids[0]).contains("author@example.test"),
        "no commit author rides the crossing void: {:?}",
        voids[0]
    );
    assert!(voids[0]
        .classified_as
        .iter()
        .any(|slot| slot.starts_with("steward:")));
    assert!(!voids[0]
        .classified_as
        .iter()
        .any(|slot| slot.starts_with("actor-claim:")));
    assert!(!voids[0].classified_as.iter().any(String::is_empty));
    let void_time = chrono::DateTime::parse_from_rfc3339(&voids[0].occurred_at).unwrap();
    assert!(void_time >= void_started.fixed_offset());
    assert!(void_time <= void_finished.fixed_offset());
    let observations = records
        .iter()
        .filter_map(|(_, record)| match record {
            FlowRecord::Event(event)
                if event.resource.to_string() == commitment
                    && event
                        .classified_as
                        .iter()
                        .any(|slot| slot == "measure:carry-grant-unverified@1") =>
            {
                Some(event)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(observations.len(), 1);
    for slot in [
        "env:check=projects match as sets",
        &format!("env:clause_session={SESSION}"),
        &format!("env:runner={}", f.did),
    ] {
        assert!(observations[0]
            .classified_as
            .iter()
            .any(|actual| actual == slot));
    }
    assert_eq!(
        observations[0].provider.0, "repo:ethosengine/elohim",
        "the observation's provider is the steward slot, never the git author"
    );
    assert!(observations[0]
        .classified_as
        .iter()
        .any(|slot| slot.starts_with("steward:")));
    assert!(!observations[0]
        .classified_as
        .iter()
        .any(|slot| slot.starts_with("actor-claim:")));

    let feedback = std::fs::read_to_string(f.root().join(".eprfs/status/feedback.jsonl")).unwrap();
    let entries = feedback
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["record"]["participant"], MATTHEW);
    assert_eq!(
        entries[0]["record"]["subject"],
        "epr/carry-grant-unverified"
    );
    assert_eq!(
        entries[0]["record"]["source"]["item"],
        format!("carry-grant-unverified:{commitment}")
    );
    assert_eq!(
        entries[0]["record"]["detail"]["emitter"],
        "bafyreleaserecord"
    );
    let mut session_hasher = Sha256::new();
    session_hasher.update(SESSION.as_bytes());
    assert_eq!(
        entries[0]["record"]["source"]["run"],
        format!("session-{:x}", session_hasher.finalize())
    );
    assert_eq!(
        entries[0]["record"]["detail"]["grant"],
        format!("clause:{clause}"),
        "a clause CID is written with its kind prefixed"
    );
    // No value anywhere in the record is a bare CID other than the Commitment (a flow record) and
    // the record's own links: retention would read any other as a reference it cannot find.
    fn bare_cids(value: &Value, out: &mut Vec<String>) {
        match value {
            Value::String(s) if s.parse::<cid::Cid>().is_ok() => out.push(s.clone()),
            Value::Array(a) => a.iter().for_each(|v| bare_cids(v, out)),
            Value::Object(o) => o.values().for_each(|v| bare_cids(v, out)),
            _ => {}
        }
    }
    let mut bare = Vec::new();
    bare_cids(&entries[0]["record"]["detail"], &mut bare);
    assert_eq!(
        bare,
        vec![commitment.to_string()],
        "detail's only bare CID is the Commitment"
    );
    assert_eq!(
        entries[0]["record"]["detail"]["check"],
        "projects match as sets"
    );
    assert_eq!(entries[0]["record"]["detail"]["clauseSession"], SESSION);

    let retry = void();
    assert!(!retry.status.success());
    let retry_report: Value = serde_json::from_slice(&retry.stdout).unwrap();
    assert_eq!(
        retry_report["checks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|check| check["passed"] == false)
            .unwrap()["check"],
        "projects match as sets"
    );
    let records = SidecarFlowStore::open(f.root()).unwrap().records().unwrap();
    assert_eq!(
        records
            .iter()
            .filter(|(_, record)| matches!(
                record,
                FlowRecord::Event(event)
                    if event.resource.to_string() == commitment
                        && event.classified_as.iter().any(|slot| slot.starts_with("env:void="))
            ))
            .count(),
        1,
        "a retry leaves exactly one void"
    );
    assert_eq!(
        records
            .iter()
            .filter(|(_, record)| matches!(
                record,
                FlowRecord::Event(event)
                    if event.resource.to_string() == commitment
                        && event.classified_as.iter().any(|slot| slot == "measure:carry-grant-unverified@1")
            ))
            .count(),
        1,
        "a retry leaves exactly one observation"
    );
    assert_eq!(
        std::fs::read_to_string(f.root().join(".eprfs/status/feedback.jsonl"))
            .unwrap()
            .lines()
            .count(),
        1,
        "feedback capture is retry-stable"
    );

    let mut clauses: Vec<Value> =
        serde_json::from_slice(&std::fs::read(&covenant_store).unwrap()).unwrap();
    clauses.last_mut().unwrap()["clause"]["payload"]["projects"] = json!(["eprfs"]);
    std::fs::write(&covenant_store, serde_json::to_vec(&clauses).unwrap()).unwrap();
    let later = f.flow(&[
        "carry",
        "verify-grant",
        commitment,
        "--root",
        f.root().to_str().unwrap(),
        "--json",
    ]);
    assert!(
        !later.status.success(),
        "a void is final after content is repaired"
    );
    let later_report: Value = serde_json::from_slice(&later.stdout).unwrap();
    let later_failure = later_report["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|check| check["passed"] == false)
        .unwrap();
    assert_eq!(later_failure["check"], "no void names the Commitment");
    assert_eq!(later_failure["basis"], "content");
}

#[test]
fn verify_grant_does_not_void_when_brit_is_missing() {
    let (f, commitment) = grant_verification_fixture("missing brit cannot void");
    let before = std::fs::read(f.root().join(".eprfs/status/flows.jsonl")).unwrap();
    let out = void_grant_command(&f, &commitment)
        .env(
            "BRIT_BUILD_REF_BIN",
            f.tools.path().join("missing-brit-build-ref"),
        )
        .output()
        .unwrap();
    assert_unreadable_void_is_effect_free(&f, &before, &out, "clause exists");
}

#[test]
fn verify_grant_void_refuses_when_the_verifier_has_no_session_store() {
    let (f, commitment) = grant_verification_fixture("a verifier without sessions cannot void");
    let before = std::fs::read(f.root().join(".eprfs/status/flows.jsonl")).unwrap();
    std::fs::remove_dir_all(f.tools.path().join("config/elohim/device/sessions")).unwrap();

    let out = void_grant_command(&f, &commitment).output().unwrap();

    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr)
        .contains("--void-on-failure requires --session to name a live envelope on this device"));
    assert_eq!(
        std::fs::read(f.root().join(".eprfs/status/flows.jsonl")).unwrap(),
        before
    );
    assert!(!f.root().join(".eprfs/status/feedback.jsonl").exists());
}

#[test]
fn verify_grant_void_refuses_a_made_up_verifying_session() {
    let (f, commitment) = grant_verification_fixture("a made-up verifier cannot void");
    let before = std::fs::read(f.root().join(".eprfs/status/flows.jsonl")).unwrap();
    let out = f.flow(&[
        "carry",
        "verify-grant",
        &commitment,
        "--void-on-failure",
        "--session",
        "made-up-session",
        "--root",
        f.root().to_str().unwrap(),
        "--json",
    ]);

    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("session-envelope-absent"));
    assert_eq!(
        std::fs::read(f.root().join(".eprfs/status/flows.jsonl")).unwrap(),
        before
    );
    assert!(!f.root().join(".eprfs/status/feedback.jsonl").exists());
}

#[test]
fn verify_grant_void_refuses_a_live_envelope_whose_session_has_no_actor_claim() {
    let (f, commitment) = grant_verification_fixture("an unclaimed verifier cannot void");
    // A live envelope on this device, but nobody claimed the session.
    f.bind_envelope("unclaimed-verifier", MATTHEW);
    let before = std::fs::read(f.root().join(".eprfs/status/flows.jsonl")).unwrap();
    let out = f.flow(&[
        "carry",
        "verify-grant",
        &commitment,
        "--void-on-failure",
        "--session",
        "unclaimed-verifier",
        "--root",
        f.root().to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("carry an actor claim"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        std::fs::read(f.root().join(".eprfs/status/flows.jsonl")).unwrap(),
        before
    );
    assert!(!f.root().join(".eprfs/status/feedback.jsonl").exists());
}

#[test]
fn verify_grant_void_refuses_a_session_bound_to_a_rotated_device_key() {
    let (f, commitment) = grant_verification_fixture("a rotated key cannot void");
    // The envelope names the device key it was opened under; replace that key.
    let key_file = f.tools.path().join("config/elohim/device/ed25519.seed");
    std::fs::remove_file(&key_file).unwrap();
    let rotated = DeviceKey::load_or_generate(&key_file).unwrap().did_key();
    assert_ne!(rotated, f.did, "the fixture must really rotate the key");
    let before = std::fs::read(f.root().join(".eprfs/status/flows.jsonl")).unwrap();
    let out = void_grant_command(&f, &commitment)
        .output()
        .expect("epr flow runs");
    assert_eq!(out.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("another device key"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        std::fs::read(f.root().join(".eprfs/status/flows.jsonl")).unwrap(),
        before
    );
    assert!(!f.root().join(".eprfs/status/feedback.jsonl").exists());
}

#[test]
fn verify_grant_does_not_void_when_brit_reports_no_agent_key() {
    let (f, commitment) = grant_verification_fixture("a missing Brit key cannot void");
    let before = std::fs::read(f.root().join(".eprfs/status/flows.jsonl")).unwrap();
    let out = void_grant_command(&f, &commitment)
        .env("COVENANT_STUB_NO_AGENT_KEY", "1")
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let failed = report["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|check| check["passed"] == false)
        .unwrap();
    assert_eq!(
        failed["check"],
        "clause is signed by this device's brit key"
    );
    assert_eq!(failed["basis"], "content");
    assert_eq!(failed["voids"], false);
    assert!(String::from_utf8_lossy(&out.stderr)
        .contains("is not a failure internal to the grant's own records"));
    assert_eq!(
        std::fs::read(f.root().join(".eprfs/status/flows.jsonl")).unwrap(),
        before
    );
    assert!(!f.root().join(".eprfs/status/feedback.jsonl").exists());
}

#[test]
fn verify_grant_void_flag_reports_a_non_voiding_first_failure() {
    let (f, _) = grant_verification_fixture("a fails-only result is still reported");
    let records = SidecarFlowStore::open(f.root()).unwrap().records().unwrap();
    let clause = records
        .iter()
        .find_map(|(_, record)| match record {
            FlowRecord::Commitment(commitment) => commitment
                .resource_spec
                .classified_as
                .iter()
                .find_map(|slot| slot.strip_prefix("words:")),
            _ => None,
        })
        .unwrap()
        .to_string();
    let before = std::fs::read(f.root().join(".eprfs/status/flows.jsonl")).unwrap();

    let out = void_grant_command(&f, &clause).output().unwrap();

    assert_eq!(out.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["checks"][0]["check"], "commitment exists");
    assert_eq!(report["checks"][0]["passed"], false);
    assert_eq!(report["checks"][0]["voids"], false);
    assert!(String::from_utf8_lossy(&out.stderr).contains(
        "did not void: `commitment exists` is not a failure internal to the grant's own records"
    ));
    assert_eq!(
        std::fs::read(f.root().join(".eprfs/status/flows.jsonl")).unwrap(),
        before
    );
    assert!(!f.root().join(".eprfs/status/feedback.jsonl").exists());

    let text = f.flow(&[
        "carry",
        "verify-grant",
        &clause,
        "--void-on-failure",
        "--session",
        SESSION,
        "--root",
        f.root().to_str().unwrap(),
    ]);
    assert_eq!(text.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&text.stdout),
        "failed: commitment exists\n"
    );
    assert!(String::from_utf8_lossy(&text.stderr).contains(
        "did not void: `commitment exists` is not a failure internal to the grant's own records"
    ));
    assert_eq!(
        std::fs::read(f.root().join(".eprfs/status/flows.jsonl")).unwrap(),
        before
    );
}

#[test]
fn verify_grant_does_not_void_when_the_signer_read_errors() {
    let (f, commitment) = grant_verification_fixture("signer read failure cannot void");
    let before = std::fs::read(f.root().join(".eprfs/status/flows.jsonl")).unwrap();
    let out = void_grant_command(&f, &commitment)
        .env("COVENANT_STUB_SIGNER_FAIL", "1")
        .output()
        .unwrap();
    assert_unreadable_void_is_effect_free(&f, &before, &out, "clause exists");
}

#[test]
fn verify_grant_does_not_void_an_unverifiable_clause() {
    let (f, commitment) = grant_verification_fixture("unknown clause scheme cannot void");
    let before = std::fs::read(f.root().join(".eprfs/status/flows.jsonl")).unwrap();
    let out = void_grant_command(&f, &commitment)
        .env("COVENANT_STUB_UNVERIFIABLE_SHOW", "1")
        .output()
        .unwrap();
    assert_unreadable_void_is_effect_free(&f, &before, &out, "clause verifies");
}

#[test]
fn verify_grant_void_flag_writes_nothing_when_the_grant_verifies() {
    let f = Fixture::new();
    f.stand(MATTHEW);
    f.affirm();
    let until = grant_until(TimeDelta::hours(1));
    let grant = f.json(
        "record",
        &[
            "--kind",
            "grantsCarry",
            "--party",
            MATTHEW,
            "--quote",
            "a verified grant stays untouched",
            "--valid-until",
            &until,
            "--project",
            "eprfs",
            "--ref",
            "self/*",
        ],
    );
    f.bind_envelope(SESSION, MATTHEW);
    let flow_path = f.root().join(".eprfs/status/flows.jsonl");
    let before = std::fs::read(&flow_path).unwrap();
    let out = f.flow(&[
        "carry",
        "verify-grant",
        grant["commitment"].as_str().unwrap(),
        "--void-on-failure",
        "--session",
        SESSION,
        "--root",
        f.root().to_str().unwrap(),
        "--json",
    ]);
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(std::fs::read(&flow_path).unwrap(), before);
    assert!(!f.root().join(".eprfs/status/feedback.jsonl").exists());
}

#[test]
fn verify_grant_clause_checks_every_naming_commitment() {
    let f = Fixture::new();
    f.stand(MATTHEW);
    f.affirm();
    let until = grant_until(TimeDelta::hours(1));
    let grant = f.json(
        "record",
        &[
            "--kind",
            "grantsCarry",
            "--party",
            MATTHEW,
            "--quote",
            "one bad Commitment cannot mask the good one",
            "--valid-until",
            &until,
            "--project",
            "eprfs",
            "--ref",
            "self/*",
        ],
    );
    let clause = grant["cid"].as_str().unwrap();
    let records = decode_flow_records(
        &std::fs::read_to_string(f.root().join(".eprfs/status/flows.jsonl")).unwrap(),
    )
    .unwrap();
    let valid = records
        .iter()
        .find_map(|(_, record)| match record {
            FlowRecord::Commitment(commitment) => Some(commitment.clone()),
            _ => None,
        })
        .unwrap();
    let mut planted = valid.clone();
    planted.provider.0 = ADAM.into();
    std::fs::remove_file(f.root().join(".eprfs/status/flows.jsonl")).unwrap();
    let mut store = SidecarFlowStore::open(f.root())
        .unwrap()
        .transaction()
        .unwrap();
    store.append(FlowRecord::Commitment(planted)).unwrap();
    store.append(FlowRecord::Commitment(valid)).unwrap();
    drop(store);

    let out = f.flow(&[
        "carry",
        "verify-grant",
        "--clause",
        clause,
        "--root",
        f.root().to_str().unwrap(),
        "--json",
    ]);
    assert!(
        !out.status.success(),
        "the standalone fixture has no session envelope"
    );
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let candidates = report["commitments"].as_array().unwrap();
    assert_eq!(candidates.len(), 2);
    assert_eq!(candidates[0]["status"], "failed");
    let provider = |candidate: &Value| {
        candidate["checks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|check| check["check"] == "provider matches clause party")
            .unwrap()["passed"]
            .as_bool()
            .unwrap()
    };
    assert!(!provider(&candidates[0]));
    assert!(provider(&candidates[1]));

    // A clause audit still finds its verified candidate, but inspection requires its exact CID.
    f.bind_envelope(SESSION, MATTHEW);
    let out = f.flow(&[
        "carry",
        "verify-grant",
        "--clause",
        clause,
        "--root",
        f.root().to_str().unwrap(),
        "--json",
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["status"], "verified");
    assert!(report.get("verifiedBound").is_none());
    assert!(report["commitments"]
        .as_array()
        .unwrap()
        .iter()
        .all(|candidate| candidate.get("verifiedBound").is_none()));
}

#[test]
fn verify_grant_refuses_non_cid_clause_addresses_before_brit() {
    let f = Fixture::new();
    let out = f.flow(&[
        "carry",
        "verify-grant",
        "--clause",
        "not-a-cid",
        "--root",
        f.root().to_str().unwrap(),
    ]);
    assert!(!out.status.success());
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(error.contains("not a content identifier"), "{error}");

    let why = f.refusal(
        "record",
        &[
            "--kind",
            "grantsCarry",
            "--commitment-for",
            "also-not-a-cid",
        ],
    );
    assert!(why.contains("not a content identifier"), "{why}");
}

#[test]
fn verify_grant_refuses_a_non_cid_words_slot_before_brit() {
    let f = Fixture::new();
    f.stand(MATTHEW);
    f.affirm();
    let until = grant_until(TimeDelta::hours(1));
    f.json(
        "record",
        &[
            "--kind",
            "grantsCarry",
            "--party",
            MATTHEW,
            "--quote",
            "words must be an address",
            "--valid-until",
            &until,
            "--project",
            "eprfs",
            "--ref",
            "self/*",
        ],
    );
    let records = SidecarFlowStore::open(f.root()).unwrap().records().unwrap();
    let mut commitment = records
        .into_iter()
        .find_map(|(_, record)| match record {
            FlowRecord::Commitment(commitment) => Some(commitment),
            _ => None,
        })
        .unwrap();
    commitment
        .resource_spec
        .classified_as
        .retain(|slot| !slot.starts_with("words:"));
    commitment
        .resource_spec
        .classified_as
        .push("words:not-a-cid".into());
    std::fs::remove_file(f.root().join(".eprfs/status/flows.jsonl")).unwrap();
    let planted = FlowRecord::Commitment(commitment);
    let cid = planted.cid().unwrap().to_string();
    let mut store = SidecarFlowStore::open(f.root())
        .unwrap()
        .transaction()
        .unwrap();
    store.append(planted).unwrap();
    drop(store);

    let out = f
        .flow_cmd(&[
            "carry",
            "verify-grant",
            &cid,
            "--root",
            f.root().to_str().unwrap(),
            "--json",
        ])
        .env(
            "BRIT_BUILD_REF_BIN",
            f.tools.path().join("brit-must-not-be-called"),
        )
        .output()
        .unwrap();
    assert!(!out.status.success());
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let clause = report["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|check| check["check"] == "clause exists")
        .unwrap();
    assert!(
        clause["detail"]
            .as_str()
            .unwrap()
            .contains("not a content identifier"),
        "{report}"
    );
}

/// Remove `agentId` from every clause the stand-in has stored for SESSION, as a store whose writer
/// never wrote the field would hold them.
fn strip_agent_ids(f: &Fixture) {
    let store = f.tools.path().join("store").join(format!("{SESSION}.json"));
    let mut rows: Vec<Value> = serde_json::from_slice(&std::fs::read(&store).unwrap()).unwrap();
    for row in &mut rows {
        row["clause"].as_object_mut().unwrap().remove("agentId");
    }
    std::fs::write(&store, serde_json::to_vec(&rows).unwrap()).unwrap();
}

#[test]
fn a_clause_without_agent_id_still_shows_and_checks() {
    // Only the grant validator reads the signer; one clause without the field must not make every
    // covenant read on the device fail (show, check, and the hooks that call check on each write).
    let f = Fixture::new();
    f.stand(MATTHEW);
    f.affirm();
    let varied = f.vary(&[]);
    strip_agent_ids(&f);
    let shown = f.json("show", &[]);
    assert!(
        shown.to_string().contains(&varied),
        "show lists the clause: {shown}"
    );
    let checked = f.check("area/features/a.feature");
    assert!(checked.is_object(), "check answers: {checked}");
}

#[test]
fn a_grant_clause_without_agent_id_fails_the_signer_check_at_record_repair_and_verify() {
    // Record: the stand-in stores the clause without the field, so the after-record check refuses
    // and no Commitment is written.
    let f = Fixture::new();
    f.stand(MATTHEW);
    f.affirm();
    let until = grant_until(TimeDelta::hours(1));
    let out = f
        .cmd(
            "record",
            &[
                "--kind",
                "grantsCarry",
                "--party",
                MATTHEW,
                "--quote",
                "a clause with no signer named",
                "--valid-until",
                &until,
                "--project",
                "eprfs",
                "--ref",
                "self/*",
            ],
        )
        .env("COVENANT_STUB_NO_CLAUSE_AGENT", "1")
        .output()
        .expect("epr runs");
    assert!(!out.status.success());
    let why = String::from_utf8_lossy(&out.stderr);
    assert!(
        why.contains("failed its after-record check") && why.contains("carries no agentId"),
        "{why}"
    );

    // Repair and verify: a recorded grant whose stored clause has lost the field. Repair runs before
    // the session envelope is bound (covenant refuses a bound envelope's owner, as in the fixture).
    let f = Fixture::new();
    f.stand(MATTHEW);
    f.affirm();
    let grant = f.json(
        "record",
        &[
            "--kind",
            "grantsCarry",
            "--party",
            MATTHEW,
            "--quote",
            "a stored clause loses its signer",
            "--valid-until",
            &until,
            "--project",
            "eprfs",
            "--ref",
            "self/*",
        ],
    );
    let clause = grant["cid"].as_str().unwrap().to_string();
    let commitment = grant["commitment"].as_str().unwrap().to_string();
    strip_agent_ids(&f);
    let why = f.refusal(
        "record",
        &["--kind", "grantsCarry", "--commitment-for", &clause],
    );
    assert!(why.contains("carries no agentId"), "repair: {why}");
    f.bind_envelope(SESSION, MATTHEW);

    let before = std::fs::read(f.root().join(".eprfs/status/flows.jsonl")).unwrap();
    let out = void_grant_command(&f, &commitment)
        .output()
        .expect("epr flow runs");
    assert_eq!(out.status.code(), Some(1), "fails, and does not void");
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let signer = report["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|check| check["check"] == "clause is signed by this device's brit key")
        .expect("the signer check is reported");
    assert_eq!(signer["passed"], false, "{report}");
    assert_eq!(signer["voids"], false, "{report}");
    assert!(
        signer["detail"]
            .as_str()
            .unwrap()
            .contains("carries no agentId"),
        "{report}"
    );
    assert_eq!(
        std::fs::read(f.root().join(".eprfs/status/flows.jsonl")).unwrap(),
        before,
        "no void is written"
    );

    // Neither side names a signer: the clause carries no agentId AND this repository has no brit
    // agent key. Two absences must never match.
    let out = f
        .flow_cmd(&[
            "carry",
            "verify-grant",
            &commitment,
            "--root",
            f.root().to_str().unwrap(),
            "--json",
        ])
        .env("COVENANT_STUB_NO_AGENT_KEY", "1")
        .output()
        .expect("epr flow runs");
    assert_eq!(out.status.code(), Some(1), "None never matches None");
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let signer = report["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|check| check["check"] == "clause is signed by this device's brit key")
        .expect("the signer check is reported");
    assert_eq!(signer["passed"], false, "{report}");
}

#[test]
fn a_grant_recorded_under_one_signer_fails_verification_under_another() {
    // N1: the signer comparison exercised everywhere (CI has no real brit). The stub signs the
    // clause with COVENANT_STUB_AGENT_ID at put time and answers `signer --json` with it at verify
    // time; give the two different values.
    let f = Fixture::new();
    f.stand(MATTHEW);
    f.affirm();
    let until = grant_until(TimeDelta::hours(1));
    let recorded = f.json(
        "record",
        &[
            "--kind",
            "grantsCarry",
            "--party",
            MATTHEW,
            "--quote",
            "signer words",
            "--valid-until",
            &until,
            "--project",
            "eprfs",
            "--ref",
            "self/*",
        ],
    );
    let commitment = recorded["commitment"].as_str().unwrap().to_string();
    // The carrier audit also needs the recording session's envelope on this device; supply it
    // after recording, as the real-brit test does.
    f.bind_envelope(SESSION, MATTHEW);
    let root = f.root().to_str().unwrap().to_string();
    let same = f
        .flow_cmd(&["carry", "verify-grant", &commitment, "--root", &root])
        .output()
        .expect("epr flow runs");
    assert!(
        same.status.success(),
        "the recording signer verifies: {}",
        String::from_utf8_lossy(&same.stdout)
    );
    let log = f.root().join(".eprfs/status/flows.jsonl");
    let before = std::fs::read(&log).unwrap();
    let json = f.flow(&[
        "carry",
        "verify-grant",
        &commitment,
        "--root",
        &root,
        "--json",
    ]);
    assert!(
        json.status.success(),
        "{}",
        String::from_utf8_lossy(&json.stdout)
    );
    let report: Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(report["commitment"], commitment);
    let start =
        chrono::DateTime::parse_from_rfc3339(recorded["clause"]["validFrom"].as_str().unwrap())
            .unwrap();
    assert_eq!(
        report["verifiedBound"],
        json!({
            "steward": MATTHEW,
            "runner": f.did,
            "projects": ["eprfs"],
            "refs": ["self/*"],
            "validFrom": start.to_rfc3339(),
            "validUntil": until
        })
    );
    assert_eq!(std::fs::read(&log).unwrap(), before);
    assert!(!f.root().join(".eprfs/status/feedback.jsonl").exists());
    let other = f
        .flow_cmd(&[
            "carry",
            "verify-grant",
            &commitment,
            "--root",
            &root,
            "--json",
        ])
        .env("COVENANT_STUB_AGENT_ID", "22".repeat(32))
        .output()
        .expect("epr flow runs");
    assert_eq!(
        other.status.code(),
        Some(1),
        "a different repository signer fails verification"
    );
    let report: Value = serde_json::from_slice(&other.stdout).unwrap();
    assert!(report.get("verifiedBound").is_none());
    let signer = report["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|check| check["check"] == "clause is signed by this device's brit key")
        .expect("the signer check is reported");
    assert_eq!(signer["passed"], false, "{report}");
}

#[test]
fn real_brit_grant_requires_this_repositories_signing_key() {
    // A skip must be seen: libtest captures eprintln!, so write to the stderr handle itself.
    let skip = |why: String| {
        use std::io::Write as _;
        let _ = writeln!(
            std::io::stderr(),
            "SKIP real_brit_grant_requires_this_repositories_signing_key: {why}"
        );
    };
    let Some(brit) = brit_build_ref() else {
        skip("no real brit-build-ref on BRIT_BUILD_REF_BIN or PATH".into());
        return;
    };
    // grantsCarry needs brit 0.3.13's cross-session `covenant list --kind`. A device whose installed
    // brit predates it cannot record a grant at all; say so instead of failing on brit's usage error.
    // A brit that cannot even start is a failure, not a skip.
    let out = std::process::Command::new(&brit)
        .args(["covenant", "list", "--help"])
        .output()
        .unwrap_or_else(|error| {
            panic!(
                "the found brit-build-ref {} does not start: {error}",
                brit.display()
            )
        });
    let help =
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    if !help.contains("--kind") {
        skip(format!(
            "{} predates brit 0.3.13 (no `covenant list --kind`), so this test did not run; \
             set BRIT_BUILD_REF_BIN to a build of the pinned elohim/brit, or let this device follow its brit pin",
            brit.display()
        ));
        return;
    }
    let f = Fixture::new();
    f.stand(MATTHEW);
    f.real_json(
        &brit,
        SESSION,
        "record",
        &[
            "--kind",
            "affirmsStewardOfRecord",
            "--party",
            MATTHEW,
            "--quote",
            "real Brit standing",
        ],
    );
    let until = grant_until(TimeDelta::hours(1));
    let local = f.real_json(
        &brit,
        SESSION,
        "record",
        &[
            "--kind",
            "grantsCarry",
            "--party",
            MATTHEW,
            "--quote",
            "local repository signer",
            "--valid-until",
            &until,
            "--project",
            "eprfs",
            "--ref",
            "self/*",
        ],
    );
    let key = f.root().join(".git/brit/agent-key");
    let local_seed = std::fs::read(&key).unwrap();
    std::fs::write(&key, [93u8; 32]).unwrap();
    let foreign = f.real_json(
        &brit,
        SESSION,
        "record",
        &[
            "--kind",
            "grantsCarry",
            "--party",
            MATTHEW,
            "--quote",
            "foreign repository signer",
            "--valid-until",
            &until,
            "--project",
            "eprfs",
            "--ref",
            "self/*",
        ],
    );
    std::fs::write(&key, local_seed).unwrap();
    // Real Brit takes a service key as the runner, and the service's reader verifies it.
    let service = f.throwaway_key("service").did_key();
    let granted = f.real_json(&brit, SESSION, "record", &service_grant(&service, &until));
    // This test isolates Brit's real signer boundary; a minimal device-local envelope supplies
    // the independent carrier audit facts that are otherwise outside the covenant fixture.
    f.bind_envelope(SESSION, MATTHEW);

    let verify = |clause: &str| {
        f.flow_cmd(&[
            "carry",
            "verify-grant",
            "--clause",
            clause,
            "--root",
            f.root().to_str().unwrap(),
            "--json",
        ])
        .env("BRIT_BUILD_REF_BIN", &brit)
        .output()
        .unwrap()
    };
    let local_out = verify(local["cid"].as_str().unwrap());
    assert!(
        local_out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&local_out.stdout),
        String::from_utf8_lossy(&local_out.stderr)
    );
    let foreign_out = verify(foreign["cid"].as_str().unwrap());
    assert!(!foreign_out.status.success());
    let report: Value = serde_json::from_slice(&foreign_out.stdout).unwrap();
    let signer = report["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|check| check["check"] == "clause is signed by this device's brit key")
        .unwrap();
    assert_eq!(signer["passed"], false);
    assert!(signer["detail"]
        .as_str()
        .unwrap()
        .contains("repositorySigner="));

    let out = f
        .flow_cmd(&[
            "carry",
            "verify-grant",
            granted["commitment"].as_str().unwrap(),
            "--jenkins-runner",
            &service,
            "--root",
            f.root().to_str().unwrap(),
            "--json",
        ])
        .env("BRIT_BUILD_REF_BIN", &brit)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
}

// ── check ───────────────────────────────────────────────────────────────────────────────────────

#[test]
fn check_holds_a_variance_on_its_paths_only() {
    let f = Fixture::new();
    f.stand(MATTHEW);
    f.affirm();
    let clause = f.vary(&[]);

    let held = f.check("area/features/a.feature");
    assert_eq!(held["status"], "held", "{held}");
    assert_eq!(held["variable"], true);
    assert_eq!(held["clause"], clause);
    assert_eq!(held["floor"], FLOOR);
    assert_eq!(held["party"], MATTHEW);
    println!("check held: {held}");

    let off = f.check("area/other/b.feature");
    assert_eq!(off["status"], "not-held");
    assert_eq!(off["variable"], true);
    assert_eq!(off["clause"], Value::Null);
    assert!(
        off["reason"]
            .as_str()
            .unwrap()
            .contains("outside the paths"),
        "{off}"
    );
    println!("check not-held (off path): {off}");

    // An absolute path under the repository reads the same.
    let abs = f.check(f.root().join("area/features/a.feature").to_str().unwrap());
    assert_eq!(abs["status"], "held", "{abs}");
}

#[test]
fn check_refuses_every_spelling_of_a_path_outside_the_clause() {
    // Review finding 2026-10-19: `..`, a symlink and a path outside the repository must never
    // match a granted glob by their spelling.
    let f = Fixture::new();
    f.stand(MATTHEW);
    f.affirm();
    f.vary(&[]);
    write(f.root(), "elsewhere/x.feature", "Feature: x\n");

    let dotted = f.check("area/features/../../elsewhere/x.feature");
    assert_eq!(dotted["status"], "not-held", "{dotted}");
    let dotted_abs = f.check(
        f.root()
            .join("area/features/../../elsewhere/x.feature")
            .to_str()
            .unwrap(),
    );
    assert_eq!(dotted_abs["status"], "not-held", "{dotted_abs}");
    let missing_dotted = f.check("area/features/nope/../../../elsewhere/y.feature");
    assert_eq!(missing_dotted["status"], "not-held", "{missing_dotted}");

    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(
            f.root().join("elsewhere/x.feature"),
            f.root().join("area/features/link.feature"),
        )
        .unwrap();
        let linked = f.check("area/features/link.feature");
        assert_eq!(linked["status"], "not-held", "{linked}");
    }

    let outside = TempDir::new().unwrap();
    let foreign = outside.path().join("area/features/a.feature");
    write(outside.path(), "area/features/a.feature", "Feature: a\n");
    let out = f.check(foreign.to_str().unwrap());
    assert_eq!(out["status"], "not-held", "{out}");
    assert!(
        out["reason"]
            .as_str()
            .unwrap()
            .contains("inside the repository"),
        "{out}"
    );
}

#[test]
fn check_holds_only_where_the_granted_manifest_governs() {
    // Review finding 2026-10-19: a clause attenuates ONE manifest's bytes. A nearer manifest that
    // later declares the same rule id is not what the steward granted, even with A unchanged.
    let f = Fixture::new();
    f.stand(MATTHEW);
    f.affirm();
    f.vary(&[]);
    assert_eq!(f.check("area/features/a.feature")["status"], "held");
    write(f.root(), "area/features/.epr-meta", MANIFEST_TEXT);
    let shadowed = f.check("area/features/a.feature");
    assert_eq!(shadowed["status"], "not-held", "{shadowed}");
    assert!(
        shadowed["reason"]
            .as_str()
            .unwrap()
            .contains("was granted over"),
        "{shadowed}"
    );
}

#[test]
fn check_is_not_held_after_revocation() {
    let f = Fixture::new();
    f.stand(MATTHEW);
    f.affirm();
    let clause = f.vary(&[]);
    assert_eq!(f.check("area/features/a.feature")["status"], "held");
    f.record(&[
        "--kind",
        "revokesClause",
        "--party",
        MATTHEW,
        "--quote",
        "withdrawn",
        "--revokes",
        &clause,
    ]);
    let after = f.check("area/features/a.feature");
    assert_eq!(after["status"], "not-held");
    assert!(
        after["reason"].as_str().unwrap().contains("revoked"),
        "{after}"
    );
    println!("check not-held (revoked): {after}");
}

#[test]
fn check_is_not_held_after_the_rule_is_edited() {
    let f = Fixture::new();
    f.stand(MATTHEW);
    f.affirm();
    f.vary(&[]);
    assert_eq!(f.check("area/features/a.feature")["status"], "held");
    let mut edited = std::fs::read_to_string(f.root().join(MANIFEST)).unwrap();
    edited.push_str("# touched\n");
    std::fs::write(f.root().join(MANIFEST), edited).unwrap();
    let after = f.check("area/features/a.feature");
    assert_eq!(after["status"], "not-held");
    assert!(
        after["reason"]
            .as_str()
            .unwrap()
            .contains("rule edited since the clause"),
        "{after}"
    );
    println!("check not-held (edited): {after}");
}

#[test]
fn check_is_not_held_past_valid_until() {
    let f = Fixture::new();
    f.stand(MATTHEW);
    f.affirm();
    f.vary(&["--valid-until", "2020-01-01T00:00:00Z"]);
    let after = f.check("area/features/a.feature");
    assert_eq!(after["status"], "not-held");
    assert!(
        after["reason"].as_str().unwrap().contains("expired"),
        "{after}"
    );
}

#[test]
fn check_is_not_held_once_the_party_loses_standing_or_the_affirmation_is_revoked() {
    let f = Fixture::new();
    f.stand(MATTHEW);
    let affirmation = f.affirm();
    f.vary(&[]);
    f.record(&[
        "--kind",
        "revokesClause",
        "--party",
        MATTHEW,
        "--quote",
        "no longer",
        "--revokes",
        &affirmation,
    ]);
    let after = f.check("area/features/a.feature");
    assert_eq!(after["status"], "not-held");
    assert!(
        after["reason"].as_str().unwrap().contains("affirmation"),
        "{after}"
    );

    // A fresh session claimed by someone else cannot read the clause as honoured either.
    let g = Fixture::new();
    g.stand(MATTHEW);
    g.affirm();
    g.vary(&[]);
    g.stand(ADAM);
    let after = g.check("area/features/a.feature");
    assert_eq!(after["status"], "not-held", "{after}");
}

#[test]
fn check_reports_variable_false_for_a_rule_without_a_variance() {
    let f = Fixture::new();
    f.stand(MATTHEW);
    f.affirm();
    let plain = f.json(
        "check",
        &["--rule", "plain-inject", "--path", "area/notes/a.md"],
    );
    assert_eq!(plain["status"], "not-held");
    assert_eq!(plain["variable"], false);
    assert_eq!(plain["clause"], Value::Null);
    assert!(plain["reason"]
        .as_str()
        .unwrap()
        .contains("declares no parameters.variance"));
    println!("check variable:false: {plain}");
    let unknown = f.json("check", &["--rule", "no-such-rule", "--path", "area/x"]);
    assert_eq!(unknown["variable"], false);
    // A variable rule with no clause at all is variable:true, not-held.
    let bare = Fixture::new();
    bare.stand(MATTHEW);
    let none = bare.check("area/features/a.feature");
    assert_eq!(
        (none["status"].as_str(), none["variable"].as_bool()),
        (Some("not-held"), Some(true))
    );
}

// ── offer ───────────────────────────────────────────────────────────────────────────────────────

#[test]
fn offer_empties_pending_as_clauses_are_recorded_and_lists_the_variable_rule() {
    let f = Fixture::new();
    f.stand(MATTHEW);

    let offer = f.json("offer", &[]);
    assert_eq!(offer["session"], SESSION);
    assert_eq!(offer["standing"], MATTHEW);
    let kinds: Vec<&str> = offer["pending"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["affirmsStewardOfRecord", "declaresPurpose"]);
    assert!(offer["pending"][0]["question"].as_str().unwrap().len() > 10);
    let variable = offer["variable"].as_array().unwrap();
    assert_eq!(variable.len(), 1, "{offer}");
    assert_eq!(variable[0]["rule"], RULE);
    assert_eq!(variable[0]["manifest"], MANIFEST);
    assert_eq!(variable[0]["scope"], json!({"write": "*.feature"}));
    assert_eq!(variable[0]["floor"], FLOOR);
    assert!(variable[0]["offeredWhen"]
        .as_str()
        .unwrap()
        .contains("authoring"));
    assert_eq!(variable[0]["requires"], "steward-of-record");
    assert_eq!(offer["held"], json!([]));
    println!("offer (fresh): {offer}");

    f.affirm();
    let offer = f.json("offer", &[]);
    assert_eq!(offer["pending"].as_array().unwrap().len(), 1);
    assert_eq!(offer["pending"][0]["kind"], "declaresPurpose");
    assert_eq!(offer["held"].as_array().unwrap().len(), 1);

    f.record(&[
        "--kind",
        "declaresPurpose",
        "--party",
        MATTHEW,
        "--quote",
        "q",
        "--purpose",
        "stories",
    ]);
    let offer = f.json("offer", &[]);
    assert_eq!(offer["pending"], json!([]));
    assert_eq!(
        offer["variable"].as_array().unwrap().len(),
        1,
        "unheld rule still offered"
    );

    f.vary(&[]);
    let offer = f.json("offer", &[]);
    assert_eq!(
        offer["variable"],
        json!([]),
        "a held rule is not offered again"
    );
    assert_eq!(offer["held"].as_array().unwrap().len(), 3);
    println!("offer (all held): {offer}");
}

// ── show ────────────────────────────────────────────────────────────────────────────────────────

#[test]
fn show_carries_honoured_flags() {
    let f = Fixture::new();
    f.stand(MATTHEW);
    f.affirm();
    f.record(&[
        "--kind",
        "declaresPurpose",
        "--party",
        MATTHEW,
        "--quote",
        "q",
        "--purpose",
        "stories",
        "--write-set",
        "area/features/**/*.feature",
    ]);
    let kept = f.vary(&[]);
    let dropped = f.vary(&["--valid-until", "2020-01-01T00:00:00Z"]);

    let shown = f.json("show", &[]);
    assert_eq!(shown["steward"], MATTHEW);
    assert_eq!(
        shown["purpose"],
        json!({"purpose": "stories", "writeSet": ["area/features/**/*.feature"]})
    );
    let variances = shown["variances"].as_array().unwrap();
    assert_eq!(variances.len(), 1, "only honoured clauses: {shown}");
    assert_eq!(variances[0]["clause"], kept);
    assert_eq!(variances[0]["rule"], RULE);
    assert_eq!(variances[0]["paths"], json!(["area/features/**/*.feature"]));
    assert_eq!(variances[0]["floor"], FLOOR);
    assert_eq!(variances[0]["party"], MATTHEW);
    assert_eq!(variances[0]["validUntil"], Value::Null);

    let clauses = shown["clauses"].as_array().unwrap();
    assert_eq!(clauses.len(), 4);
    let expired = clauses.iter().find(|c| c["cid"] == dropped).unwrap();
    assert_eq!(expired["honoured"], false);
    assert!(expired["reason"].as_str().unwrap().contains("expired"));
    assert!(clauses.iter().filter(|c| c["honoured"] == true).count() == 3);
    println!("show: {shown}");
}

// ── the brit binary ─────────────────────────────────────────────────────────────────────────────

#[test]
fn every_command_exits_non_zero_when_brit_is_absent() {
    let f = Fixture::new();
    f.stand(MATTHEW);
    let missing: PathBuf = f.tools.path().join("not-brit");
    // The ambient PATH, less any directory that carries a real `brit-build-ref`.
    let ambient = std::env::var_os("PATH").unwrap_or_default();
    let without_brit = std::env::join_paths(
        std::env::split_paths(&ambient).filter(|dir| !dir.join("brit-build-ref").is_file()),
    )
    .unwrap();
    for (verb, extra) in [
        ("offer", vec![]),
        ("show", vec![]),
        (
            "check",
            vec!["--rule", RULE, "--path", "area/features/a.feature"],
        ),
        (
            "record",
            vec![
                "--kind",
                "affirmsStewardOfRecord",
                "--party",
                MATTHEW,
                "--quote",
                "yes",
            ],
        ),
    ] {
        // An explicit override that names nothing.
        let out = f
            .cmd(verb, &extra)
            .env("BRIT_BUILD_REF_BIN", &missing)
            .output()
            .unwrap();
        assert!(
            !out.status.success(),
            "{verb}: {}",
            String::from_utf8_lossy(&out.stdout)
        );
        let err = String::from_utf8_lossy(&out.stderr);
        assert_eq!(err.trim().lines().count(), 1, "{verb}: one line: {err}");
        assert!(err.contains("brit-build-ref not found"), "{verb}: {err}");
        // No override and no brit on PATH.
        let out = f
            .cmd(verb, &extra)
            .env_remove("BRIT_BUILD_REF_BIN")
            .env("PATH", &without_brit)
            .output()
            .unwrap();
        assert!(!out.status.success(), "{verb}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains("brit-build-ref not found"), "{verb}: {err}");
    }
    assert_eq!(f.stored(), 0);
}
