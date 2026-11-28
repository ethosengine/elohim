//! `epr flow carry admit-verdict`, through the binary: one test per closed reason, each asserting
//! that the answer wrote nothing (every byte under `.eprfs/` and the covenant stand-in's store is
//! the same before and after).
//!
//! Two fixtures. The *local* one is the covenant suite's (a brit contract stand-in and a berth
//! stand-in, the real collective): a grant recorded here is verified by the full local audit, as
//! of the verdict's `observedAt`. The *household* one is the peer suite's (device A, the runner,
//! and device B, the lander, on one roster): B reads A's verdict and A's grant Cite as folded
//! records (`via:<A>`), since the Commitment and its clause never leave A.
#![cfg(feature = "peer")]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use chrono::{DateTime, TimeDelta, Utc};
use cid::Cid;
use elohim_epr_cli::actor::{
    device_authorize, device_bind, device_endpoint, device_enroll, witness,
};
use elohim_epr_cli::device_key::{self, DeviceKey, DEVICE_KEY_ENV};
use elohim_epr_rea::SidecarFlowStore;
use elohim_epr_rea::{atom_cid, AgentRef, FlowEvent, FlowRecord, FlowStore, Magnitude, ReaVerb};
use serde_json::{json, Value};
use tempfile::TempDir;

#[path = "support/artifact_elf.rs"]
#[allow(
    dead_code,
    reason = "this suite uses only the shared ETXTBSY retry, wait_for_stub, from the support module"
)]
mod support;
use support::wait_for_stub;

const SESSION: &str = "covenant-session";
const MATTHEW: &str = "human:matthew";
const PROJECT: &str = "eprfs";
const CLOSURE: &str = "closure-a";
const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";
const CHANGE: &str = "I0123456789abcdef0123456789abcdef01234567";
const MISS_REF: &str = "refs/heads/self/carry-test";
const HANDLE: &str = "matthew";

// The covenant suite's brit contract stand-in (tests/covenant.rs `STUB`), with one arm added so the
// shared ETXTBSY retry can probe it with `--version` before any test execs it.
const BRIT_STUB: &str = r#"#!/usr/bin/env python3
import base64, datetime, hashlib, json, os, sys

args = sys.argv[1:]
if args == ["--version"]:
    print("brit-build-ref stand-in")
    sys.exit(0)
if args and args[0] == "--repo":
    args = args[2:]
agent_id = os.environ.get("COVENANT_STUB_AGENT_ID", "11" * 32)
if args == ["signer", "--json"]:
    print(json.dumps({"agentId": agent_id}))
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
    now = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.%f+00:00")
    clause = {
        "kind": opts["kind"], "session": opts["session"], "party": opts["party"],
        "quote": opts["quote"], "payload": json.loads(opts.get("payload-json", "{}")),
        "validFrom": now, "validUntil": opts.get("valid-until"), "supersedes": None,
        "agentId": agent_id, "signature": "00",
    }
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
import json, sys

if sys.argv[1:] == ["--version"]:
    print("berth stand-in")
    sys.exit(0)
assert sys.argv[1:] == ["status", "--json"], sys.argv
print(json.dumps({"moorings": [{
    "session": "covenant-session", "runtime": "claude-code", "model": "fixture",
    "task": "grant fixture", "writes": [], "seenS": 0,
}], "siblings": [], "devices": [], "unavailable": []}))
"#;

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

fn rfc3339(time: DateTime<Utc>) -> String {
    time.to_rfc3339()
}

// ---------------------------------------------------------------------------------------------
// records
// ---------------------------------------------------------------------------------------------

fn event(resource: Cid, occurred_at: &str, classified_as: Vec<String>) -> FlowEvent {
    FlowEvent {
        action: ReaVerb::Cite,
        provider: AgentRef(MATTHEW.into()),
        receiver: AgentRef("repo:ethosengine/elohim".into()),
        resource,
        quantity: Magnitude::Count {
            value: 1.0,
            unit: "dev-landing".into(),
        },
        process: None,
        in_scope_of: atom_cid(&"repo-scope".to_string()).unwrap(),
        fulfills: Vec::new(),
        satisfies: Vec::new(),
        occurred_at: occurred_at.into(),
        classified_as,
    }
}

/// A `gate-verdict@1` record in the form `emitGateVerdict` writes it, plus the slice-3 producer
/// contract's `env:grant` when a grant is named.
fn verdict(grant: Option<&str>, observed: Option<&str>, via: Option<&str>) -> FlowEvent {
    let mut slots = vec![
        "run:observation".into(),
        ".".into(),
        "reason:verdict".into(),
        "measure:gate-verdict@1".into(),
        "value:1".into(),
        format!("env:project={PROJECT}"),
        format!("env:closure={CLOSURE}"),
        format!("env:commit={COMMIT}"),
        "env:success=true".into(),
        "env:seconds=12".into(),
        "env:attestationId=bafyattestation".into(),
        "env:agentId=agent-key".into(),
    ];
    if let Some(observed) = observed {
        slots.push(format!("env:observedAt={observed}"));
    }
    if let Some(grant) = grant {
        slots.push(format!("env:grant={grant}"));
    }
    if let Some(device) = via {
        slots.push(format!("via:{device}"));
    }
    let seed = format!("verdict {grant:?} {observed:?} {via:?}");
    event(atom_cid(&seed).unwrap(), "2026-11-20T00:00:00Z", slots)
}

/// The lander's own misses event for this commit, posted on `git_ref`.
fn miss(git_ref: &str) -> FlowEvent {
    event(
        atom_cid(&format!("intent {git_ref}")).unwrap(),
        "2026-11-20T00:00:00Z",
        vec![
            "dev-landing:misses".into(),
            CHANGE.into(),
            "reason:misses".into(),
            "measure:dev-landing@1".into(),
            "value:1".into(),
            format!("env:change={CHANGE}"),
            format!("env:commit={COMMIT}"),
            format!("env:ref={git_ref}"),
            format!("env:miss={PROJECT}={CLOSURE}"),
        ],
    )
}

/// The trusted carrier's record of the run the verdict answers (the producer contract
/// `CarrierRecord` documents), on the carry claim, agreeing with `verdict` on every field.
fn carrier(grant: &str, via: Option<&str>) -> FlowEvent {
    carrier_with(grant, "bafyattestation", via)
}

fn carrier_with(grant: &str, attestation: &str, via: Option<&str>) -> FlowEvent {
    carrier_ran(grant, attestation, "exec-root", 0, via)
}

fn carrier_ran(
    grant: &str,
    attestation: &str,
    machinery: &str,
    exit_status: i32,
    via: Option<&str>,
) -> FlowEvent {
    let mut slots = vec![
        "dev-landing:carried".into(),
        "reason:carried".into(),
        "measure:dev-landing@1".into(),
        format!("env:grant={grant}"),
        format!("env:project={PROJECT}"),
        format!("env:closure={CLOSURE}"),
        format!("env:commit={COMMIT}"),
        format!("env:attestationId={attestation}"),
        format!("env:machinery={machinery}"),
        "env:execRootCommit=1123456789abcdef0123456789abcdef01234567".into(),
        format!("env:exitStatus={exit_status}"),
    ];
    if let Some(device) = via {
        slots.push(format!("via:{device}"));
    }
    event(
        atom_cid(&"the carry claim Commitment".to_string()).unwrap(),
        "2026-11-20T00:00:00Z",
        slots,
    )
}

fn words() -> String {
    atom_cid(&"the grant clause".to_string())
        .unwrap()
        .to_string()
}

/// The grant `Cite` slice 1b writes, as it arrives folded from `via`.
fn grant_cite(
    grant: Cid,
    runner: &str,
    projects: &[&str],
    refs: &[&str],
    from: DateTime<Utc>,
    until: DateTime<Utc>,
    via: &str,
) -> FlowEvent {
    let mut slots = vec![
        "dev-landing:grant".into(),
        "reason:grant".into(),
        "measure:dev-landing@1".into(),
        format!("env:grant={grant}"),
        format!("env:runner={runner}"),
    ];
    slots.extend(
        projects
            .iter()
            .map(|project| format!("env:project={project}")),
    );
    slots.extend(refs.iter().map(|branch| format!("env:ref={branch}")));
    slots.extend([
        format!("env:valid_from={}", rfc3339(from)),
        format!("env:valid_until={}", rfc3339(until)),
        format!("env:words={}", words()),
        "env:clause_session=covenant-session".into(),
        format!("env:clause_at={}", rfc3339(from)),
        format!("via:{via}"),
    ]);
    event(grant, &rfc3339(from), slots)
}

/// A grant void (slice 1b's second grant Cite), written at `at`, folded from `via` when named.
fn grant_void(grant: Cid, runner: &str, at: DateTime<Utc>, via: Option<&str>) -> FlowEvent {
    let mut slots = vec![
        "dev-landing:grant".into(),
        "reason:grant".into(),
        "measure:dev-landing@1".into(),
        "env:void=validUntil matches".into(),
        "env:voided_by=verifier-session".into(),
        format!("env:runner={runner}"),
    ];
    if let Some(device) = via {
        slots.push(format!("via:{device}"));
    }
    event(grant, &rfc3339(at), slots)
}

fn append(root: &Path, events: impl IntoIterator<Item = FlowEvent>) {
    let mut store = SidecarFlowStore::open(root).unwrap();
    for event in events {
        store.append(FlowRecord::Event(event)).unwrap();
    }
}

// ---------------------------------------------------------------------------------------------
// the read-only contract
// ---------------------------------------------------------------------------------------------

fn tree(dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries {
        let path = entry.unwrap().path();
        if path.is_dir() {
            out.insert(path.clone(), Vec::new());
            tree(&path, out);
        } else {
            out.insert(path.clone(), std::fs::read(&path).unwrap());
        }
    }
}

/// Every byte the answer could write: the whole `.eprfs/` (the flow log, the feedback store, the
/// actor log and every cache beside them) and the covenant stand-in's clause store.
fn snapshot(dirs: &[&Path]) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    for dir in dirs {
        tree(dir, &mut out);
    }
    out
}

/// Run one admit-verdict, assert it exited 0 and wrote nothing, and return its JSON answer.
fn answer(mut command: Command, watched: &[&Path]) -> Value {
    let before = snapshot(watched);
    let out: Output = command.output().expect("epr runs");
    let after = snapshot(watched);
    assert!(
        out.status.success(),
        "a decided answer exits 0: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(before, after, "admit-verdict wrote nothing");
    serde_json::from_slice(&out.stdout).expect("one JSON answer")
}

fn assert_reason(answer: &Value, admit: bool, reason: &str) {
    assert_eq!(answer["admit"], admit, "{answer:#}");
    assert_eq!(answer["reason"], reason, "{answer:#}");
    if admit {
        assert_eq!(answer["checks"], json!([]), "{answer:#}");
    }
}

fn checks(answer: &Value) -> Vec<String> {
    answer["checks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|check| check.as_str().unwrap().to_string())
        .collect()
}

// ---------------------------------------------------------------------------------------------
// the local fixture: a grant recorded on this device
// ---------------------------------------------------------------------------------------------

struct Local {
    repo: TempDir,
    tools: TempDir,
    did: String,
}

impl Local {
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
            ".eprfs/status/affiliations.jsonl",
            include_str!("../../../../.eprfs/status/affiliations.jsonl"),
        );
        write(root, "README.md", "fixture\n");
        git(root, &["init", "-q"]);
        git(root, &["add", "-A"]);
        git(root, &["commit", "-q", "-m", "fixture"]);
        let tools = TempDir::new().unwrap();
        for (name, text) in [("brit-build-ref", BRIT_STUB), ("berth", BERTH_STUB)] {
            let path = tools.path().join(name);
            std::fs::write(&path, text).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
            wait_for_stub(&path);
        }
        let key_file = tools.path().join("config/elohim/device/ed25519.seed");
        let did = DeviceKey::load_or_generate(&key_file).unwrap().did_key();
        Self { repo, tools, did }
    }

    fn root(&self) -> &Path {
        self.repo.path()
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_epr"));
        command
            .args(args)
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

    fn ok(&self, args: &[&str]) -> Value {
        let out = self.command(args).output().expect("epr runs");
        assert!(
            out.status.success(),
            "epr {args:?}: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap_or(Value::Null)
    }

    fn covenant(&self, verb: &str, extra: &[&str]) -> Value {
        let root = self.root().to_str().unwrap().to_string();
        let mut args = vec!["covenant", verb, "--repo", &root, "--session", SESSION];
        args.extend(extra);
        args.push("--json");
        self.ok(&args)
    }

    /// Stand as the steward, affirm, record a grant valid until `until` for eprfs on `self/*`,
    /// and bind the recording session's envelope. Returns the grant Commitment's CID.
    fn grant(&self, until: DateTime<Utc>) -> String {
        let root = self.root().to_str().unwrap().to_string();
        self.ok(&[
            "actor",
            "claim",
            "--as",
            MATTHEW,
            "--session",
            SESSION,
            "--root",
            &root,
        ]);
        self.covenant(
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
        let grant = self.covenant(
            "record",
            &[
                "--kind",
                "grantsCarry",
                "--party",
                MATTHEW,
                "--quote",
                "carry my self branches",
                "--valid-until",
                &rfc3339(until),
                "--project",
                PROJECT,
                "--ref",
                "self/*",
            ],
        );
        self.bind_envelope();
        grant["commitment"].as_str().unwrap().to_string()
    }

    fn bind_envelope(&self) {
        let sessions = self.tools.path().join("config/elohim/device/sessions");
        std::fs::create_dir_all(&sessions).unwrap();
        let envelope = json!({
            "generation": 1,
            "predecessor": null,
            "identity": {
                "runtime": "claude-code",
                "session": SESSION,
                "ownerPid": null,
                "ownerStartTime": null,
                "source": "runtimeAncestor"
            },
            "ownerPidNamespace": null,
            "ownerBootId": null,
            "device": self.did,
            "steward": MATTHEW,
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
            sessions.join(format!("{SESSION}.json")),
            serde_json::to_vec(&envelope).unwrap(),
        )
        .unwrap();
    }

    fn admit(&self, source: &[&str]) -> Value {
        let root = self.root().to_str().unwrap().to_string();
        let mut args = vec![
            "flow",
            "carry",
            "admit-verdict",
            "--project",
            PROJECT,
            "--closure",
            CLOSURE,
            "--commit",
            COMMIT,
        ];
        args.extend(source);
        args.extend(["--root", &root, "--json"]);
        let store = self.tools.path().join("store");
        answer(self.command(&args), &[&self.root().join(".eprfs"), &store])
    }
}

#[test]
fn own_device_admits_this_devices_own_verdict_and_writes_nothing() {
    let f = Local::new();
    append(
        f.root(),
        [verdict(None, Some("2026-11-28T10:00:00Z"), None)],
    );
    let answer = f.admit(&["--own"]);
    assert_reason(&answer, true, "own-device");
    assert_eq!(answer["grant"], Value::Null);
    assert_eq!(answer["asOf"], "2026-11-28T10:00:00Z");
}

#[test]
fn own_verdict_under_a_local_grant_is_granted_as_of_its_recorded_time() {
    let f = Local::new();
    let commitment = f.grant(Utc::now() + TimeDelta::hours(1));
    let observed = rfc3339(Utc::now());
    append(
        f.root(),
        [
            miss(MISS_REF),
            verdict(Some(&commitment), Some(&observed), None),
            carrier(&commitment, None),
        ],
    );
    let answer = f.admit(&["--own"]);
    assert_reason(&answer, true, "granted");
    assert_eq!(answer["grant"], commitment.as_str());
    assert!(answer["clause"].is_string(), "{answer:#}");
}

#[test]
fn a_verdict_recorded_inside_the_window_is_admitted_after_the_grant_expires() {
    let f = Local::new();
    let commitment = f.grant(Utc::now() + TimeDelta::seconds(3));
    let observed = rfc3339(Utc::now());
    append(
        f.root(),
        [
            miss(MISS_REF),
            verdict(Some(&commitment), Some(&observed), None),
            carrier(&commitment, None),
        ],
    );
    std::thread::sleep(std::time::Duration::from_secs(4));
    // The grant itself has ended now: the plain verifier says so.
    let root = f.root().to_str().unwrap().to_string();
    let now = f
        .command(&[
            "flow",
            "carry",
            "verify-grant",
            &commitment,
            "--root",
            &root,
        ])
        .output()
        .unwrap();
    assert!(
        !now.status.success(),
        "an expired grant does not verify now"
    );
    assert!(
        String::from_utf8_lossy(&now.stdout).contains("grant has not expired"),
        "{}",
        String::from_utf8_lossy(&now.stdout)
    );
    // The verdict was recorded while it held: expiry is a lawful end, not a void.
    let answer = f.admit(&["--own"]);
    assert_reason(&answer, true, "granted");
}

#[test]
fn a_clause_with_no_agent_id_is_refused_as_grant_not_verified() {
    let f = Local::new();
    let commitment = f.grant(Utc::now() + TimeDelta::hours(1));
    let store = f.tools.path().join("store").join(format!("{SESSION}.json"));
    let mut rows: Vec<Value> = serde_json::from_slice(&std::fs::read(&store).unwrap()).unwrap();
    for row in &mut rows {
        row["clause"].as_object_mut().unwrap().remove("agentId");
    }
    std::fs::write(&store, serde_json::to_vec(&rows).unwrap()).unwrap();
    append(
        f.root(),
        [
            miss(MISS_REF),
            verdict(Some(&commitment), Some(&rfc3339(Utc::now())), None),
            carrier(&commitment, None),
        ],
    );
    let answer = f.admit(&["--own"]);
    assert_reason(&answer, false, "grant-not-verified");
    assert!(
        checks(&answer).contains(&"clause is signed by this device's brit key".to_string()),
        "{answer:#}"
    );
}

#[test]
fn a_locally_voided_grant_admits_no_verdict() {
    let f = Local::new();
    let commitment = f.grant(Utc::now() + TimeDelta::hours(1));
    let grant: Cid = commitment.parse().unwrap();
    append(
        f.root(),
        [
            miss(MISS_REF),
            verdict(Some(&commitment), Some(&rfc3339(Utc::now())), None),
            grant_void(grant, &f.did, Utc::now(), None),
        ],
    );
    let answer = f.admit(&["--own"]);
    assert_reason(&answer, false, "voided");
}

#[test]
fn device_answers_not_a_device_on_a_workspace_with_no_roster() {
    let f = Local::new();
    append(
        f.root(),
        [verdict(
            None,
            Some("2026-11-28T10:00:00Z"),
            Some("did:key:zSomewhere"),
        )],
    );
    let answer = f.admit(&["--device", "did:key:zSomewhere"]);
    assert_reason(&answer, false, "not-a-device");
}

#[test]
fn usage_errors_exit_non_zero() {
    let f = Local::new();
    let root = f.root().to_str().unwrap().to_string();
    for tail in [
        vec![
            "--project",
            PROJECT,
            "--closure",
            CLOSURE,
            "--commit",
            COMMIT,
        ],
        vec![
            "--project",
            PROJECT,
            "--closure",
            CLOSURE,
            "--commit",
            COMMIT,
            "--own",
            "--device",
            "did:key:z",
        ],
        vec!["--closure", CLOSURE, "--commit", COMMIT, "--own"],
        vec![
            "--project",
            PROJECT,
            "--closure",
            CLOSURE,
            "--commit",
            COMMIT,
            "--bogus",
        ],
    ] {
        let mut args = vec!["flow", "carry", "admit-verdict"];
        args.extend(tail.iter().copied());
        args.extend(["--root", &root, "--json"]);
        let out = f.command(&args).output().unwrap();
        assert!(!out.status.success(), "{tail:?} is a usage error");
    }
}

// ---------------------------------------------------------------------------------------------
// the household fixture: the lander reads what it folded from the runner
// ---------------------------------------------------------------------------------------------

struct Device {
    key_file: PathBuf,
    key: DeviceKey,
    config: TempDir,
    checkout: TempDir,
}

impl Device {
    fn new(keys: &TempDir, name: &str) -> Device {
        let key_file = keys.path().join(name).join("ed25519.seed");
        let key = DeviceKey::load_or_generate(&key_file).unwrap();
        let checkout = TempDir::new().unwrap();
        write(
            checkout.path(),
            ".epr-meta/repository.yaml",
            "version: 1\nagent: repo:ethosengine/elohim\n",
        );
        write(checkout.path(), "README.md", "fixture\n");
        git(checkout.path(), &["init", "-q"]);
        git(checkout.path(), &["add", "-A"]);
        git(checkout.path(), &["commit", "-q", "-m", "fixture"]);
        Device {
            key_file,
            key,
            config: TempDir::new().unwrap(),
            checkout,
        }
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_epr"));
        command
            .env(device_key::DEVICE_KEY_ENV, &self.key_file)
            .env("XDG_CONFIG_HOME", self.config.path())
            .env("XDG_CACHE_HOME", self.config.path().join("cache"))
            .env("EPR_STORE", self.config.path().join("epr-store"))
            .env("EPR_PAYLOAD_STORE", self.config.path().join("payload"))
            .env_remove("BRIT_BUILD_REF_BIN")
            .env_remove("EPR_PEER_RELAY_URL")
            .env_remove("EPR_PEER_RELAYS")
            .env_remove("CLAUDE_CODE_SESSION_ID")
            .env_remove("CLAUDE_SESSION_ID")
            .env_remove("ELOHIM_SESSION_ID");
        command
    }

    fn did(&self) -> String {
        self.key.did_key()
    }

    fn root(&self) -> &Path {
        self.checkout.path()
    }

    fn node_id(&self) -> String {
        let out = self.command().args(["peer", "id"]).output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    }

    fn admit(&self, device: &str) -> Value {
        let mut command = self.command();
        command
            .args([
                "flow",
                "carry",
                "admit-verdict",
                "--project",
                PROJECT,
                "--closure",
                CLOSURE,
                "--commit",
                COMMIT,
                "--device",
                device,
                "--json",
                "--root",
            ])
            .arg(self.root());
        answer(command, &[&self.root().join(".eprfs")])
    }
}

/// Devices A (the chain root, the runner) and B (bound, the lander), each with an endpoint row,
/// and the roster carried to B's checkout as git would carry it.
fn household() -> (TempDir, Device, Device) {
    let keys = TempDir::new().unwrap();
    let a = Device::new(&keys, "a");
    let b = Device::new(&keys, "b");
    let root = a.root();
    witness(
        root,
        MATTHEW,
        "agent:orchestrator@claude-opus-5-5",
        "s1",
        "operator of this stewarded device; present in this session",
        false,
        &a.key,
    )
    .unwrap();
    let request = device_enroll(root, HANDLE, &b.key).unwrap();
    let authorization =
        device_authorize(root, &serde_json::to_string(&request).unwrap(), &a.key).unwrap();
    device_bind(
        root,
        &serde_json::to_string(&authorization).unwrap(),
        &b.key,
    )
    .unwrap();
    device_endpoint(root, None, &a.node_id(), &a.key).unwrap();
    device_endpoint(root, None, &b.node_id(), &b.key).unwrap();
    let rel = format!(".eprfs/status/participants/{HANDLE}.jsonl");
    std::fs::create_dir_all(b.root().join(".eprfs/status/participants")).unwrap();
    std::fs::copy(root.join(&rel), b.root().join(&rel)).unwrap();
    (keys, a, b)
}

fn grant_cid() -> Cid {
    atom_cid(&"a grant Commitment on device A".to_string()).unwrap()
}

/// B holds its own miss on `self/carry-test`, A's grant Cite (eprfs, `self/*`, valid an hour
/// either side of now) and A's verdict naming that grant, recorded at `observed`.
fn granted_household(observed: DateTime<Utc>) -> (TempDir, Device, Device) {
    let (keys, a, b) = household();
    let now = Utc::now();
    append(
        b.root(),
        [
            miss(MISS_REF),
            grant_cite(
                grant_cid(),
                &a.did(),
                &[PROJECT],
                &["self/*"],
                now - TimeDelta::hours(1),
                now + TimeDelta::hours(1),
                &a.did(),
            ),
            verdict(
                Some(&grant_cid().to_string()),
                Some(&rfc3339(observed)),
                Some(&a.did()),
            ),
            carrier(&grant_cid().to_string(), Some(&a.did())),
        ],
    );
    (keys, a, b)
}

#[test]
fn steward_device_admits_an_admitted_siblings_verdict_naming_no_grant() {
    let (_keys, a, b) = household();
    append(
        b.root(),
        [verdict(None, Some("2026-11-28T10:00:00Z"), Some(&a.did()))],
    );
    let answer = b.admit(&a.did());
    assert_reason(&answer, true, "steward-device");
}

#[test]
fn granted_admits_a_folded_verdict_its_folded_grant_covers() {
    let (_keys, a, b) = granted_household(Utc::now());
    let answer = b.admit(&a.did());
    assert_reason(&answer, true, "granted");
    assert_eq!(answer["grant"], grant_cid().to_string());
    assert_eq!(answer["clause"], words());
}

#[test]
fn no_verdict_when_the_device_recorded_none_for_this_commit() {
    let (_keys, a, b) = household();
    let answer = b.admit(&a.did());
    assert_reason(&answer, false, "no-verdict");
}

#[test]
fn unknown_device_when_the_roster_does_not_admit_the_verdicts_device() {
    let (keys, _a, b) = household();
    let stranger = Device::new(&keys, "stranger").did();
    append(
        b.root(),
        [verdict(None, Some("2026-11-28T10:00:00Z"), Some(&stranger))],
    );
    let answer = b.admit(&stranger);
    assert_reason(&answer, false, "unknown-device");
}

#[test]
fn no_grant_when_the_named_grant_has_no_record_here_or_a_carry_names_none() {
    let (_keys, a, b) = household();
    append(
        b.root(),
        [
            miss(MISS_REF),
            verdict(
                Some(&grant_cid().to_string()),
                Some(&rfc3339(Utc::now())),
                Some(&a.did()),
            ),
        ],
    );
    assert_reason(&b.admit(&a.did()), false, "no-grant");

    let (_keys, a, b) = household();
    let mut carried = verdict(None, Some(&rfc3339(Utc::now())), Some(&a.did()));
    carried
        .classified_as
        .push(format!("env:carry={}", grant_cid()));
    append(b.root(), [carried]);
    let answer = b.admit(&a.did());
    assert_reason(&answer, false, "no-grant");
    assert_eq!(checks(&answer), ["carried verdict names its grant"]);
}

#[test]
fn no_recorded_time_when_a_granted_verdict_carries_no_observed_at() {
    let (_keys, a, b) = household();
    let now = Utc::now();
    append(
        b.root(),
        [
            miss(MISS_REF),
            grant_cite(
                grant_cid(),
                &a.did(),
                &[PROJECT],
                &["self/*"],
                now - TimeDelta::hours(1),
                now + TimeDelta::hours(1),
                &a.did(),
            ),
            verdict(Some(&grant_cid().to_string()), None, Some(&a.did())),
        ],
    );
    let answer = b.admit(&a.did());
    assert_reason(&answer, false, "no-recorded-time");
    assert_eq!(answer["asOf"], Value::Null);
}

#[test]
fn grant_not_verified_when_the_grant_does_not_cover_the_project_or_names_another_runner() {
    let (_keys, a, b) = household();
    let now = Utc::now();
    append(
        b.root(),
        [
            miss(MISS_REF),
            grant_cite(
                grant_cid(),
                "did:key:zAnotherRunner",
                &["orchestrator"],
                &["self/*"],
                now - TimeDelta::hours(1),
                now + TimeDelta::hours(1),
                &a.did(),
            ),
            verdict(
                Some(&grant_cid().to_string()),
                Some(&rfc3339(now)),
                Some(&a.did()),
            ),
            carrier(&grant_cid().to_string(), Some(&a.did())),
        ],
    );
    let answer = b.admit(&a.did());
    assert_reason(&answer, false, "grant-not-verified");
    let failed = checks(&answer);
    assert!(
        failed.contains(&"grant covers the project".to_string()),
        "{answer:#}"
    );
    assert!(
        failed.contains(&"grant runner is the verdict's device".to_string()),
        "{answer:#}"
    );
}

#[test]
fn outside_window_when_the_verdict_was_recorded_before_or_after_the_grant() {
    let after = Utc::now() + TimeDelta::hours(2);
    let (_keys, a, b) = granted_household(after);
    assert_reason(&b.admit(&a.did()), false, "outside-window");
    let before = Utc::now() - TimeDelta::hours(2);
    let (_keys, a, b) = granted_household(before);
    let answer = b.admit(&a.did());
    assert_reason(&answer, false, "outside-window");
    assert_eq!(
        checks(&answer),
        ["verdict was recorded inside the grant's window"]
    );
}

#[test]
fn a_folded_grant_that_has_expired_still_admits_a_verdict_recorded_inside_it() {
    let (_keys, a, b) = household();
    let now = Utc::now();
    append(
        b.root(),
        [
            miss(MISS_REF),
            grant_cite(
                grant_cid(),
                &a.did(),
                &["*"],
                &["self/*"],
                now - TimeDelta::hours(3),
                now - TimeDelta::hours(2),
                &a.did(),
            ),
            verdict(
                Some(&grant_cid().to_string()),
                Some(&rfc3339(now - TimeDelta::minutes(150))),
                Some(&a.did()),
            ),
            carrier(&grant_cid().to_string(), Some(&a.did())),
        ],
    );
    assert_reason(&b.admit(&a.did()), true, "granted");
}

#[test]
fn a_verdict_recorded_after_a_void_is_refused() {
    let (_keys, a, b) = granted_household(Utc::now());
    append(
        b.root(),
        [grant_void(
            grant_cid(),
            &a.did(),
            Utc::now() - TimeDelta::minutes(10),
            Some(&a.did()),
        )],
    );
    assert_reason(&b.admit(&a.did()), false, "voided");
}

#[test]
fn a_verdict_recorded_before_a_void_is_also_refused() {
    let (_keys, a, b) = granted_household(Utc::now() - TimeDelta::minutes(30));
    // The void is B's own record, written after the verdict: any void, from anywhere, refuses.
    append(
        b.root(),
        [grant_void(grant_cid(), &a.did(), Utc::now(), None)],
    );
    assert_reason(&b.admit(&a.did()), false, "voided");
}

#[test]
fn target_refused_when_the_grant_or_the_miss_names_a_shared_branch() {
    let (_keys, a, b) = household();
    let now = Utc::now();
    append(
        b.root(),
        [
            miss(MISS_REF),
            grant_cite(
                grant_cid(),
                &a.did(),
                &[PROJECT],
                &["*"],
                now - TimeDelta::hours(1),
                now + TimeDelta::hours(1),
                &a.did(),
            ),
            verdict(
                Some(&grant_cid().to_string()),
                Some(&rfc3339(now)),
                Some(&a.did()),
            ),
            carrier(&grant_cid().to_string(), Some(&a.did())),
        ],
    );
    let answer = b.admit(&a.did());
    assert_reason(&answer, false, "target-refused");
    assert!(checks(&answer).contains(&"grant refs exclude dev and main".to_string()));

    let (_keys, a, b) = household();
    append(
        b.root(),
        [
            miss("refs/heads/dev"),
            grant_cite(
                grant_cid(),
                &a.did(),
                &[PROJECT],
                &["self/*"],
                now - TimeDelta::hours(1),
                now + TimeDelta::hours(1),
                &a.did(),
            ),
            verdict(
                Some(&grant_cid().to_string()),
                Some(&rfc3339(now)),
                Some(&a.did()),
            ),
            carrier(&grant_cid().to_string(), Some(&a.did())),
        ],
    );
    let answer = b.admit(&a.did());
    assert_reason(&answer, false, "target-refused");
    assert!(checks(&answer).contains(&"the miss's ref is not dev or main".to_string()));
}

#[test]
fn no_target_when_no_miss_names_the_commit() {
    let (_keys, a, b) = household();
    let now = Utc::now();
    append(
        b.root(),
        [
            grant_cite(
                grant_cid(),
                &a.did(),
                &[PROJECT],
                &["self/*"],
                now - TimeDelta::hours(1),
                now + TimeDelta::hours(1),
                &a.did(),
            ),
            verdict(
                Some(&grant_cid().to_string()),
                Some(&rfc3339(now)),
                Some(&a.did()),
            ),
            carrier(&grant_cid().to_string(), Some(&a.did())),
        ],
    );
    assert_reason(&b.admit(&a.did()), false, "no-target");
}

#[test]
fn no_carrier_record_when_only_the_verdict_claims_its_grant() {
    let (_keys, a, b) = household();
    let now = Utc::now();
    append(
        b.root(),
        [
            miss(MISS_REF),
            grant_cite(
                grant_cid(),
                &a.did(),
                &[PROJECT],
                &["self/*"],
                now - TimeDelta::hours(1),
                now + TimeDelta::hours(1),
                &a.did(),
            ),
            verdict(
                Some(&grant_cid().to_string()),
                Some(&rfc3339(now)),
                Some(&a.did()),
            ),
            // B's own carrier record does not vouch for A's verdict.
            carrier(&grant_cid().to_string(), None),
        ],
    );
    let answer = b.admit(&a.did());
    assert_reason(&answer, false, "no-carrier-record");
    assert_eq!(answer["grant"], grant_cid().to_string());
}

#[test]
fn carrier_record_mismatch_when_the_carrier_names_another_attestation() {
    let (_keys, a, b) = household();
    let now = Utc::now();
    append(
        b.root(),
        [
            miss(MISS_REF),
            grant_cite(
                grant_cid(),
                &a.did(),
                &[PROJECT],
                &["self/*"],
                now - TimeDelta::hours(1),
                now + TimeDelta::hours(1),
                &a.did(),
            ),
            verdict(
                Some(&grant_cid().to_string()),
                Some(&rfc3339(now)),
                Some(&a.did()),
            ),
            carrier_with(
                &grant_cid().to_string(),
                "bafyanotherattestation",
                Some(&a.did()),
            ),
        ],
    );
    let answer = b.admit(&a.did());
    assert_reason(&answer, false, "carrier-record-mismatch");
    assert_eq!(
        checks(&answer),
        ["carrier record names the verdict's attestationId"]
    );
}

/// B's own miss, A's covering grant Cite and A's green verdict under it, beside `carrier`.
fn carried_household(carrier: impl Fn(&str) -> FlowEvent) -> (TempDir, Device, Device) {
    let (keys, a, b) = household();
    let now = Utc::now();
    append(
        b.root(),
        [
            miss(MISS_REF),
            grant_cite(
                grant_cid(),
                &a.did(),
                &[PROJECT],
                &["self/*"],
                now - TimeDelta::hours(1),
                now + TimeDelta::hours(1),
                &a.did(),
            ),
            verdict(
                Some(&grant_cid().to_string()),
                Some(&rfc3339(now)),
                Some(&a.did()),
            ),
            carrier(&a.did()),
        ],
    );
    (keys, a, b)
}

#[test]
fn candidate_machinery_when_the_carrier_ran_the_candidates_own_gate_machinery() {
    let (_keys, a, b) = carried_household(|a| {
        carrier_ran(
            &grant_cid().to_string(),
            "bafyattestation",
            "candidate",
            0,
            Some(a),
        )
    });
    assert_reason(&b.admit(&a.did()), false, "candidate-machinery");
}

#[test]
fn carrier_exit_nonzero_refuses_a_verdict_claiming_success() {
    let (_keys, a, b) = carried_household(|a| {
        carrier_ran(
            &grant_cid().to_string(),
            "bafyattestation",
            "exec-root",
            101,
            Some(a),
        )
    });
    let answer = b.admit(&a.did());
    assert_reason(&answer, false, "carrier-exit-nonzero");
    assert_eq!(
        checks(&answer),
        ["the carrier observed a zero exit (it observed 101)"]
    );
}

#[test]
fn a_carrier_record_naming_another_commit_does_not_vouch_for_the_verdict() {
    // The commit is matched from the record, never inferred from the attestation it names.
    let (_keys, a, b) = carried_household(|a| {
        let mut record = carrier(&grant_cid().to_string(), Some(a));
        for slot in &mut record.classified_as {
            if slot.starts_with("env:commit=") {
                *slot = "env:commit=fedcba9876543210fedcba9876543210fedcba98".into();
            }
        }
        record
    });
    assert_reason(&b.admit(&a.did()), false, "no-carrier-record");
}

#[test]
fn an_exec_root_record_without_its_commit_is_not_a_carrier_record() {
    let (_keys, a, b) = carried_household(|a| {
        let mut record = carrier(&grant_cid().to_string(), Some(a));
        record
            .classified_as
            .retain(|slot| !slot.starts_with("env:execRootCommit="));
        record
    });
    assert_reason(&b.admit(&a.did()), false, "no-carrier-record");
}
