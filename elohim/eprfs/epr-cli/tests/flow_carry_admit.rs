//! `epr flow carry admit-verdict`, through the binary: one test per closed reason, each asserting
//! that the answer wrote nothing (every byte under `.eprfs/` and the covenant stand-in's store is
//! the same before and after).
//!
//! Two fixtures. The *local* one is the covenant suite's (a brit contract stand-in and a berth
//! stand-in, the real collective): a grant recorded here is verified by the full local audit, as
//! of the verdict's `observedAt`. The *household* one is the peer suite's (device A, the runner,
//! and device B, the lander, on one roster): B reads A's verdict and A's grant Cite as folded
//! records (`via:<A>`), since the Commitment and its clause never leave A.
//!
//! The last section drives `epr flow carry admit-update` over the household fixture (and, for a real
//! covenant revocation, the local one), under the same contract: the answer writes nothing.
#![cfg(feature = "peer")]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use chrono::{DateTime, SecondsFormat, TimeDelta, Utc};
use cid::Cid;
use elohim_epr_cli::actor::{
    device_authorize, device_bind, device_contest, device_endpoint, device_enroll, witness,
};
use elohim_epr_cli::device_key::{self, DeviceKey, DEVICE_KEY_ENV};
use elohim_epr_cli::flow::station_crossing;
use elohim_epr_rea::SidecarFlowStore;
use elohim_epr_rea::{
    atom_cid, AgentRef, Commitment, CommitmentState, FlowEvent, FlowRecord, FlowStore, Magnitude,
    ReaVerb, ResourceSpec,
};
use serde_json::{json, Value};
use tempfile::TempDir;

#[path = "support/artifact_elf.rs"]
#[allow(
    dead_code,
    reason = "this suite uses only the shared ETXTBSY retry, wait_for_stub, from the support module"
)]
mod support;
use support::wait_for_stub;
#[path = "support/build_note.rs"]
mod build_note;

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
if os.environ.get("CARRY_TEST_REQUIRE_LOCAL_BRIT"):
    assert os.environ.get("GIT_NO_LAZY_FETCH") == "1", args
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

/// Always nine digits after the second. `to_rfc3339` leaves out the last ones when they are zeros, about
/// once in a thousand times, and a log written again would then have another length than before.
fn rfc3339(time: DateTime<Utc>) -> String {
    time.to_rfc3339_opts(SecondsFormat::Nanos, false)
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
        slots.push(format!("env:observedAt={}", as_emitted(observed)));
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

/// `observedAt` as `emitGateVerdict` writes it: brit's `builtAt` through `toISOString()` with the
/// milliseconds stripped, so whole seconds and a `Z`. Text that is not RFC3339 is kept as given.
fn as_emitted(observed: &str) -> String {
    DateTime::parse_from_rfc3339(observed).map_or_else(
        |_| observed.to_string(),
        |time| {
            time.with_timezone(&Utc)
                .format("%Y-%m-%dT%H:%M:%SZ")
                .to_string()
        },
    )
}

/// `verdict` as a carried run publishes it: naming its carry claim `claim` (`env:carry`), as the
/// watcher passes `--carry` to the publisher.
fn naming(mut v: FlowEvent, claim: &Cid) -> FlowEvent {
    v.classified_as.push(format!("env:carry={claim}"));
    v
}

/// The carry claim every [`Carried`] record is on.
fn carried_claim() -> Cid {
    atom_cid(&"the carry claim Commitment".to_string()).unwrap()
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

/// One carrier record (the producer contract `CarrierRecord` documents), on the carry claim. By
/// default it agrees with `verdict`: exec-root machinery, exit 0, the verdict's `agentId`, and a
/// `builtAt` equal to its exit time (or, through [`scene`], to the verdict's `observedAt`).
#[derive(Clone)]
struct Carried {
    grant: Option<String>,
    agent_id: String,
    inputs_hash: String,
    built_at: Option<String>,
    machinery: String,
    exec_root: String,
    exit: String,
    exited_at: String,
    via: Option<String>,
    /// `env:stopped=<word>` when the carrier itself stopped the run.
    stopped: Option<String>,
    /// Whether the record states the attestation's fields (inputsHash, builtAt, agentId).
    attested: bool,
}

impl Carried {
    fn new(grant: Option<&str>, exited_at: DateTime<Utc>, via: Option<&str>) -> Self {
        Self {
            grant: grant.map(str::to_string),
            agent_id: "agent-key".into(),
            inputs_hash: CLOSURE.into(),
            built_at: None,
            machinery: "exec-root".into(),
            exec_root: "1123456789abcdef0123456789abcdef01234567".into(),
            exit: "0".into(),
            exited_at: rfc3339(exited_at),
            via: via.map(str::to_string),
            stopped: None,
            attested: true,
        }
    }

    /// The carrier stopped this run, with exit `exit`; it read no attestation.
    fn stopped(mut self, word: &str, exit: &str) -> Self {
        self.stopped = Some(word.into());
        self.exit = exit.into();
        self.attested = false;
        self
    }

    /// The attestation body's `builtAt` this record states.
    fn built(mut self, at: DateTime<Utc>) -> Self {
        self.built_at = Some(rfc3339(at));
        self
    }

    fn event(&self) -> FlowEvent {
        let mut slots = vec![
            "dev-landing:carried".into(),
            "reason:carried".into(),
            "measure:dev-landing@1".into(),
        ];
        if let Some(grant) = &self.grant {
            slots.push(format!("env:grant={grant}"));
        }
        slots.extend([
            format!("env:project={PROJECT}"),
            format!("env:closure={CLOSURE}"),
            format!("env:commit={COMMIT}"),
        ]);
        if self.attested {
            slots.extend([
                format!("env:inputsHash={}", self.inputs_hash),
                format!("env:agentId={}", self.agent_id),
                format!(
                    "env:builtAt={}",
                    self.built_at.as_deref().unwrap_or(&self.exited_at)
                ),
            ]);
        } else if let Some(built) = &self.built_at {
            slots.push(format!("env:builtAt={built}"));
        }
        if let Some(word) = &self.stopped {
            slots.push(format!("env:stopped={word}"));
        }
        slots.extend([
            format!("env:machinery={}", self.machinery),
            format!("env:execRootCommit={}", self.exec_root),
            format!("env:exitStatus={}", self.exit),
            format!("env:exitedAt={}", self.exited_at),
        ]);
        if let Some(device) = &self.via {
            slots.push(format!("via:{device}"));
        }
        event(carried_claim(), "2026-11-20T00:00:00Z", slots)
    }
}

/// A carry claim (`epr flow intend --carry`'s crossing Cite) on the miss event `miss`.
fn carry_claim(miss: Cid, via: &str) -> FlowEvent {
    carry_claim_from(miss, Some(via))
}

/// A carry claim from `via`, or this device's own when `None`.
fn carry_claim_from(miss: Cid, via: Option<&str>) -> FlowEvent {
    let mut claim = event(
        atom_cid(&"the landing intent".to_string()).unwrap(),
        "2026-11-20T00:00:00Z",
        vec![
            "dev-landing:carry".into(),
            "reason:carry".into(),
            "measure:dev-landing@1".into(),
            format!("env:project={PROJECT}"),
            format!("env:closure={CLOSURE}"),
            format!("env:miss={miss}"),
            format!(
                "env:commitment={}",
                atom_cid(&"the carry claim Commitment".to_string()).unwrap()
            ),
            "env:valid_until=1".into(),
        ],
    );
    if let Some(via) = via {
        claim.classified_as.push(format!("via:{via}"));
    }
    claim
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

fn append_one(root: &Path, event: FlowEvent) -> Cid {
    SidecarFlowStore::open(root)
        .unwrap()
        .append(FlowRecord::Event(event))
        .unwrap()
}

fn append_carry_claim(root: &Path) -> Cid {
    append_carry_claim_named(root, "the landing intent")
}

fn append_carry_claim_named(root: &Path, intent: &str) -> Cid {
    let miss = append_one(root, miss(MISS_REF));
    append_carry_claim_for_miss(root, intent, miss)
}

fn append_carry_claim_for_miss(root: &Path, intent: &str, miss: Cid) -> Cid {
    SidecarFlowStore::open(root)
        .unwrap()
        .append(FlowRecord::Commitment(Commitment {
            action: ReaVerb::Produce,
            provider: AgentRef(MATTHEW.into()),
            receiver: AgentRef("repo:ethosengine/elohim".into()),
            resource_spec: ResourceSpec {
                quantity: None,
                classified_as: vec![
                    "dev-landing:carry".into(),
                    CHANGE.into(),
                    format!("project:{PROJECT}"),
                    format!("closure:{PROJECT}={CLOSURE}"),
                    format!("miss:{miss}"),
                ],
            },
            in_scope_of: atom_cid(&"repo-scope".to_string()).unwrap(),
            valid_from: Some("2026-11-29T10:00:00Z".into()),
            valid_until: Some("2026-11-29T12:00:00Z".into()),
            state: CommitmentState::Active,
            satisfies: vec![atom_cid(&intent.to_string()).unwrap()],
            bound: None,
        }))
        .unwrap()
}

/// A grant Cite that carries only the grant's revocation time, as a crossing revocation would.
fn grant_revocation(grant: Cid, at: DateTime<Utc>, via: &str) -> FlowEvent {
    event(
        grant,
        &rfc3339(at),
        vec![
            "dev-landing:grant".into(),
            "reason:grant".into(),
            "measure:dev-landing@1".into(),
            format!("env:revoked_at={}", rfc3339(at)),
            format!("via:{via}"),
        ],
    )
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

/// Run one admit-verdict or admit-update, assert it wrote nothing and exited 0 when it admits and 1 when it
/// refuses, and return its JSON answer.
fn answer(mut command: Command, watched: &[&Path]) -> Value {
    let before = snapshot(watched);
    let out: Output = command.output().expect("epr runs");
    let after = snapshot(watched);
    assert_eq!(before, after, "the command wrote nothing");
    let answer: Value = serde_json::from_slice(&out.stdout).unwrap_or_else(|_| {
        panic!(
            "one JSON answer: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    });
    let expected = if answer["admit"] == true { 0 } else { 1 };
    assert_eq!(
        out.status.code(),
        Some(expected),
        "exit 0 only on admit, 1 on a decided refusal: {answer:#}"
    );
    answer
}

fn assert_reason(answer: &Value, admit: bool, reason: &str) {
    assert_eq!(answer["admit"], admit, "{answer:#}");
    assert_eq!(answer["reason"], reason, "{answer:#}");
    if reason == "exec-root-unverified" {
        assert_eq!(answer["execRoot"]["project"], PROJECT);
        assert_eq!(answer["execRoot"]["closure"], CLOSURE);
        assert_eq!(answer["execRoot"]["commit"], COMMIT);
        assert_eq!(
            answer["execRoot"]["execRootCommit"],
            "1123456789abcdef0123456789abcdef01234567"
        );
    } else {
        assert!(answer.get("execRoot").is_none(), "{answer:#}");
    }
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
    key_file: PathBuf,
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
        Self {
            repo,
            tools,
            key_file,
            did,
        }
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
            .env(DEVICE_KEY_ENV, &self.key_file)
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
        self.grant_with_clause(until).1
    }

    /// [`Self::grant`], returning the grantsCarry clause's CID beside the Commitment's.
    fn grant_with_clause(&self, until: DateTime<Utc>) -> (String, String) {
        let recorded = self.grant_unbound(until);
        self.bind_envelope();
        recorded
    }

    /// Record the grant but leave the session's envelope unbound, so further clauses (a
    /// revocation) can still be recorded in that session; call [`Self::bind_envelope`] after.
    fn grant_unbound(&self, until: DateTime<Utc>) -> (String, String) {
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
        (
            grant["cid"].as_str().unwrap().to_string(),
            grant["commitment"].as_str().unwrap().to_string(),
        )
    }

    /// Stand on a roster this device roots, with `sibling` bound to it and both reachable.
    fn enroll(&self, sibling: &Device) {
        let own = DeviceKey::load(&self.key_file).unwrap();
        witness(
            self.root(),
            MATTHEW,
            "agent:orchestrator@claude-opus-5-5",
            "s1",
            "operator of this stewarded device; present in this session",
            false,
            &own,
        )
        .unwrap();
        bind_device(self.root(), &own, sibling);
        let own_id = self.command(&["peer", "id"]).output().unwrap();
        assert!(
            own_id.status.success(),
            "{}",
            String::from_utf8_lossy(&own_id.stderr)
        );
        device_endpoint(
            self.root(),
            None,
            String::from_utf8_lossy(&own_id.stdout).trim(),
            &own,
        )
        .unwrap();
        let root = self.root().to_str().unwrap();
        self.ok(&["actor", "current", "--device", "--root", root, "--json"]);
    }

    /// Take the grant clause back, by its own party in its own session.
    fn revoke(&self, clause: &str) -> Value {
        self.covenant(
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
        )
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
        // A device that has opened a session holds the store's lock file; the test that a fixture
        // without it gains exactly that file is below.
        std::fs::write(sessions.join(".lock"), b"").unwrap();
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
        let cache = self.tools.path().join("cache-home");
        let config = self.tools.path().join("config");
        answer(
            self.command(&args),
            &[&self.root().join(".eprfs"), &store, &cache, &config],
        )
    }

    /// The same question, answered as text.
    fn admit_text(&self, source: &[&str]) -> String {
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
        args.extend(["--root", &root]);
        let output = self.command(&args).output().expect("epr runs");
        String::from_utf8(output.stdout).expect("utf-8")
    }
}

fn write_carrier_record(
    fixture: &Local,
    carry: &Cid,
    grant: &str,
    built_at: Option<&str>,
    exit_status: i32,
    stopped: Option<&str>,
    exited_at: &str,
) -> Value {
    let extra: Vec<&str> = stopped
        .map(|word| vec!["--stopped", word])
        .unwrap_or_default();
    write_carrier_record_with(
        fixture,
        carry,
        grant,
        built_at,
        exit_status,
        &extra,
        exited_at,
    )
}

fn write_carrier_record_with(
    fixture: &Local,
    carry: &Cid,
    grant: &str,
    built_at: Option<&str>,
    exit_status: i32,
    extra: &[&str],
    exited_at: &str,
) -> Value {
    let root = fixture.root().to_string_lossy().into_owned();
    let mut args = vec![
        "flow".to_string(),
        "carry".into(),
        "record".into(),
        carry.to_string(),
        "--project".into(),
        PROJECT.into(),
        "--closure".into(),
        CLOSURE.into(),
        "--commit".into(),
        COMMIT.into(),
        "--exit-status".into(),
        exit_status.to_string(),
        "--exited-at".into(),
        exited_at.into(),
        "--grant".into(),
        grant.into(),
    ];
    if let Some(built_at) = built_at {
        args.extend([
            "--inputs-hash".into(),
            CLOSURE.into(),
            "--built-at".into(),
            built_at.into(),
            "--agent-id".into(),
            "agent-key".into(),
        ]);
    }
    if !extra.contains(&"--machinery") {
        args.extend([
            "--machinery".into(),
            "exec-root".into(),
            "--exec-root-commit".into(),
            "1123456789abcdef0123456789abcdef01234567".into(),
        ]);
    }
    args.extend(extra.iter().map(|arg| (*arg).to_string()));
    args.extend(["--json".into(), "--root".into(), root]);
    let output = fixture.command(&[]).args(&args).output().unwrap();
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let answer: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(answer["written"], true, "{answer:#}");
    answer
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
        answer(command, &[&self.root().join(".eprfs"), self.config.path()])
    }
}

/// Enroll `device` on the roster at `root`, authorized by `authority`, with an endpoint row.
fn bind_device(root: &Path, authority: &DeviceKey, device: &Device) {
    let request = device_enroll(root, HANDLE, &device.key).unwrap();
    let authorization =
        device_authorize(root, &serde_json::to_string(&request).unwrap(), authority).unwrap();
    device_bind(
        root,
        &serde_json::to_string(&authorization).unwrap(),
        &device.key,
    )
    .unwrap();
    device_endpoint(root, None, &device.node_id(), &device.key).unwrap();
}

/// Carry the roster at `from` to `to`'s checkout, as git would carry it.
fn carry_roster(from: &Path, to: &Device) {
    let rel = format!(".eprfs/status/participants/{HANDLE}.jsonl");
    std::fs::create_dir_all(to.root().join(".eprfs/status/participants")).unwrap();
    std::fs::copy(from.join(&rel), to.root().join(&rel)).unwrap();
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
    device_endpoint(root, None, &a.node_id(), &a.key).unwrap();
    bind_device(root, &a.key, &b);
    carry_roster(root, &b);
    (keys, a, b)
}

fn grant_cid() -> Cid {
    atom_cid(&"a grant Commitment on device A".to_string()).unwrap()
}

fn grant_text() -> String {
    grant_cid().to_string()
}

/// B's own miss on `self/carry-test`, then A's grant Cite (eprfs, `self/*`, `from..until`), A's
/// verdict naming the grant (recorded at `observed`), and the given carrier records, all as B's
/// fold holds them.
fn scene(
    a: &Device,
    b: &Device,
    window: (DateTime<Utc>, DateTime<Utc>),
    observed: DateTime<Utc>,
    carried: &[Carried],
) {
    let mut events = vec![
        miss(MISS_REF),
        grant_cite(
            grant_cid(),
            &a.did(),
            &[PROJECT],
            &["self/*"],
            window.0,
            window.1,
            &a.did(),
        ),
        naming(
            verdict(
                Some(&grant_text()),
                Some(&rfc3339(observed)),
                Some(&a.did()),
            ),
            &carried_claim(),
        ),
    ];
    events.extend(carried.iter().map(|record| {
        let mut record = record.clone();
        if record.attested {
            record.built_at.get_or_insert_with(|| rfc3339(observed));
        }
        record.event()
    }));
    append(b.root(), events);
}

/// A window an hour either side of now, and a carrier record agreeing with a verdict at `at`.
fn around_now() -> (DateTime<Utc>, DateTime<Utc>) {
    let now = Utc::now();
    (now - TimeDelta::hours(1), now + TimeDelta::hours(1))
}

fn agreeing(a: &Device, exited_at: DateTime<Utc>) -> Carried {
    Carried::new(Some(&grant_text()), exited_at, Some(&a.did()))
}

// --- local: this device's own verdicts ------------------------------------------------------

#[test]
fn carry_record_cli_writes_replays_refuses_collisions_and_feeds_admission() {
    let f = Local::new();
    let now = Utc::now();
    let grant = f.grant(now + TimeDelta::hours(1));
    let carry = append_carry_claim(f.root());
    let built_at = rfc3339(now - TimeDelta::minutes(2));
    let exited_at = rfc3339(now - TimeDelta::minutes(1));
    append(f.root(), [verdict(Some(&grant), Some(&built_at), None)]);
    let root = f.root().to_string_lossy().into_owned();
    let base = vec![
        "flow".to_string(),
        "carry".into(),
        "record".into(),
        carry.to_string(),
        "--project".into(),
        PROJECT.into(),
        "--closure".into(),
        CLOSURE.into(),
        "--inputs-hash".into(),
        CLOSURE.into(),
        "--commit".into(),
        COMMIT.into(),
        "--built-at".into(),
        built_at.clone(),
        "--agent-id".into(),
        "agent-key".into(),
        "--machinery".into(),
        "candidate".into(),
        "--exit-status".into(),
        "0".into(),
        "--exited-at".into(),
        exited_at.clone(),
        "--grant".into(),
        grant.clone(),
        "--json".into(),
        "--root".into(),
        root,
    ];
    let run = |args: &[String]| {
        let mut command = f.command(&[]);
        command.args(args).output().unwrap()
    };

    let mut missing_attestation = base.clone();
    for flag in ["--agent-id", "--built-at", "--inputs-hash"] {
        let index = missing_attestation
            .iter()
            .position(|arg| arg == flag)
            .unwrap();
        missing_attestation.drain(index..=index + 1);
    }
    let refused = run(&missing_attestation);
    assert_eq!(refused.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("needs --inputs-hash"));

    let mut unknown_stop = base.clone();
    unknown_stop.extend(["--stopped".into(), "tired".into()]);
    let refused = run(&unknown_stop);
    assert_eq!(refused.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&refused.stderr)
        .contains("--stopped needs yield|switch-off|deadline|supervision"));

    let missing_key = f
        .command(&[])
        .args(&base)
        .env(DEVICE_KEY_ENV, f.tools.path().join("missing-device-key"))
        .output()
        .unwrap();
    assert_eq!(missing_key.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&missing_key.stderr).contains("cannot read device key"));

    let first = run(&base);
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let first: Value = serde_json::from_slice(&first.stdout).unwrap();
    assert_eq!(first["written"], true);
    assert!(first["event"].as_str().is_some());

    let replay = run(&base);
    assert!(replay.status.success());
    let replay: Value = serde_json::from_slice(&replay.stdout).unwrap();
    assert_eq!(replay["written"], false);
    assert_eq!(replay["event"], first["event"]);

    let mut conflicting = base.clone();
    let agent = conflicting
        .iter()
        .position(|arg| arg == "--agent-id")
        .unwrap()
        + 1;
    conflicting[agent] = "different-agent".into();
    let collision = run(&conflicting);
    assert_eq!(collision.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&collision.stderr).contains("different env"));

    for (flag, value, difference) in [
        ("--project", "another-project", "project"),
        ("--closure", "another-closure", "closure"),
        (
            "--commit",
            "1123456789abcdef0123456789abcdef01234567",
            "commit",
        ),
    ] {
        let mut mismatched = base.clone();
        let index = mismatched.iter().position(|arg| arg == flag).unwrap() + 1;
        mismatched[index] = value.into();
        let refused = run(&mismatched);
        assert_eq!(refused.status.code(), Some(2));
        assert!(
            String::from_utf8_lossy(&refused.stderr)
                .contains(&format!("carrier record {difference}")),
            "{}",
            String::from_utf8_lossy(&refused.stderr)
        );
    }

    let mut different_run = base.clone();
    let exit = different_run
        .iter()
        .position(|arg| arg == "--exited-at")
        .unwrap()
        + 1;
    different_run[exit] = rfc3339(now - TimeDelta::seconds(30));
    let refused = run(&different_run);
    assert_eq!(refused.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("different env"));

    let mut future_exit = base.clone();
    future_exit[exit] = rfc3339(Utc::now() + TimeDelta::seconds(60));
    let refused = run(&future_exit);
    assert_eq!(refused.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("more than 30 seconds in the future"));

    let mut built_after_exit = base.clone();
    let built = built_after_exit
        .iter()
        .position(|arg| arg == "--built-at")
        .unwrap()
        + 1;
    built_after_exit[built] = rfc3339(now);
    let refused = run(&built_after_exit);
    assert_eq!(refused.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("builtAt is later than exitedAt"));

    let mut non_claim = base.clone();
    non_claim[3] = grant.clone();
    let refused = run(&non_claim);
    assert_eq!(refused.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("not a carry-claim Commitment"));

    let answer = f.admit(&["--own"]);
    assert_reason(&answer, false, "candidate-machinery");
}

#[test]
fn held_tool_watch_carrier_argv_cases_are_accepted_by_the_real_verb() {
    let cases: Value =
        serde_json::from_str(include_str!("fixtures/carrier-record-argv.json")).unwrap();
    for case in cases.as_array().unwrap() {
        let f = Local::new();
        let carry = append_carry_claim(f.root()).to_string();
        let root = f.root().to_string_lossy().into_owned();
        let argv: Vec<String> = case["argv"]
            .as_array()
            .unwrap()
            .iter()
            .map(|arg| {
                arg.as_str()
                    .unwrap()
                    .replace("@CLAIM@", &carry)
                    .replace("@ROOT@", &root)
            })
            .collect();
        let output = f.command(&[]).args(&argv).output().unwrap();
        assert!(
            output.status.success(),
            "{}: {}",
            case["name"],
            String::from_utf8_lossy(&output.stderr)
        );
        let answer: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(answer["written"], true, "{}: {answer:#}", case["name"]);
    }
}

#[test]
fn carrier_record_verb_pairs_stopped_and_clean_runs_before_admission() {
    {
        let f = Local::new();
        let grant = f.grant(Utc::now() + TimeDelta::hours(1));
        let miss = append_one(f.root(), miss(MISS_REF));
        let stopped_claim = append_carry_claim_for_miss(f.root(), "stopped landing intent", miss);
        let clean_claim = append_carry_claim_for_miss(f.root(), "clean landing intent", miss);
        let observed = Utc::now();
        let at = rfc3339(observed);
        append(
            f.root(),
            [naming(verdict(Some(&grant), Some(&at), None), &clean_claim)],
        );

        write_carrier_record(&f, &stopped_claim, &grant, None, -15, Some("yield"), &at);
        write_carrier_record(&f, &clean_claim, &grant, Some(&at), 0, None, &at);

        let answer = f.admit(&["--own"]);
        assert_reason(&answer, false, "exec-root-unverified");
    }

    {
        let f = Local::new();
        let grant = f.grant(Utc::now() + TimeDelta::hours(1));
        let stopped_claim = append_carry_claim_named(f.root(), "zero-exit stopped intent");
        let observed = Utc::now();
        let at = rfc3339(observed);
        append(
            f.root(),
            [naming(
                verdict(Some(&grant), Some(&at), None),
                &stopped_claim,
            )],
        );

        write_carrier_record(
            &f,
            &stopped_claim,
            &grant,
            None,
            0,
            Some("supervision"),
            &at,
        );

        let answer = f.admit(&["--own"]);
        assert_reason(&answer, false, "carrier-stopped");
    }
}

#[test]
// Slice (c): a run the carrier ended without publishing is never read as green, even at a zero exit
// and even when the carrier read an attestation of the same second; admission names the reason.
fn a_carrier_record_that_says_not_published_refuses_its_verdict_for_each_reason() {
    for (word, built) in [
        ("no-stage", false),
        ("end-check", true),
        ("end-check", false),
        ("publish-failed", true),
    ] {
        let f = Local::new();
        let grant = f.grant(Utc::now() + TimeDelta::hours(1));
        let claim = append_carry_claim_named(f.root(), "unpublished landing intent");
        let at = rfc3339(Utc::now());
        append(f.root(), [verdict(Some(&grant), Some(&at), None)]);
        let built_at = built.then_some(at.as_str());
        write_carrier_record_with(
            &f,
            &claim,
            &grant,
            built_at,
            0,
            &["--not-published", word],
            &at,
        );

        let answer = f.admit(&["--own"]);
        assert_eq!(answer["admit"], false, "{word}: {answer:#}");
        assert_eq!(
            answer["reason"], "carrier-not-published",
            "{word}: {answer:#}"
        );
        assert!(
            answer["checks"][0]
                .as_str()
                .unwrap_or_default()
                .ends_with(&format!("{word})")),
            "{word}: {answer:#}"
        );
    }
}

#[test]
// Codex blocker on slice (c): a failed end check leaves the record on the candidate's machinery. That
// record refuses its own run as carrier-not-published, not candidate-machinery, and a later published
// run under the same grant, commit and closure still pairs with its own clean record.
fn an_end_check_record_on_candidate_machinery_refuses_only_its_own_run() {
    let f = Local::new();
    let grant = f.grant(Utc::now() + TimeDelta::hours(1));
    let miss_cid = append_one(f.root(), miss(MISS_REF));
    let first = append_carry_claim_for_miss(f.root(), "withheld landing intent", miss_cid);
    let earlier = rfc3339(Utc::now() - TimeDelta::seconds(30));
    write_carrier_record_with(
        &f,
        &first,
        &grant,
        Some(&earlier),
        0,
        &["--machinery", "candidate", "--not-published", "end-check"],
        &earlier,
    );
    append(f.root(), [verdict(Some(&grant), Some(&earlier), None)]);
    let answer = f.admit(&["--own"]);
    assert_eq!(answer["reason"], "carrier-not-published", "{answer:#}");

    let f = Local::new();
    let grant = f.grant(Utc::now() + TimeDelta::hours(1));
    let miss_cid = append_one(f.root(), miss(MISS_REF));
    let first = append_carry_claim_for_miss(f.root(), "withheld landing intent", miss_cid);
    let second = append_carry_claim_for_miss(f.root(), "published landing intent", miss_cid);
    write_carrier_record_with(
        &f,
        &first,
        &grant,
        Some(&earlier),
        0,
        &["--machinery", "candidate", "--not-published", "end-check"],
        &earlier,
    );
    let later = rfc3339(Utc::now());
    write_carrier_record(&f, &second, &grant, Some(&later), 0, None, &later);
    append(
        f.root(),
        [naming(verdict(Some(&grant), Some(&later), None), &second)],
    );
    assert_reason(&f.admit(&["--own"]), false, "exec-root-unverified");
}

#[test]
// Records written before the slot existed carry none, and stand exactly as they did.
fn a_carrier_record_without_not_published_still_admits_as_before() {
    let f = Local::new();
    let grant = f.grant(Utc::now() + TimeDelta::hours(1));
    let claim = append_carry_claim_named(f.root(), "published landing intent");
    let at = rfc3339(Utc::now());
    append(
        f.root(),
        [naming(verdict(Some(&grant), Some(&at), None), &claim)],
    );
    write_carrier_record(&f, &claim, &grant, Some(&at), 0, None, &at);
    assert_reason(&f.admit(&["--own"]), false, "exec-root-unverified");
}

#[test]
// Codex, rev 2 recheck: an unpublished record that names this verdict's own run refuses before an
// agreeing clean record is accepted, by the attestation second and by the verdict's carry claim.
fn an_unpublished_record_for_the_same_run_refuses_even_beside_an_agreeing_clean_record() {
    let unpublished = ["--machinery", "candidate", "--not-published", "end-check"];

    // The same second, the verdict naming no claim.
    let f = Local::new();
    let grant = f.grant(Utc::now() + TimeDelta::hours(1));
    let miss_cid = append_one(f.root(), miss(MISS_REF));
    let first = append_carry_claim_for_miss(f.root(), "labelled unpublished", miss_cid);
    let second = append_carry_claim_for_miss(f.root(), "agreeing clean", miss_cid);
    let at = rfc3339(Utc::now());
    write_carrier_record_with(&f, &first, &grant, Some(&at), 0, &unpublished, &at);
    write_carrier_record(&f, &second, &grant, Some(&at), 0, None, &at);
    append(f.root(), [verdict(Some(&grant), Some(&at), None)]);
    assert_reason(&f.admit(&["--own"]), false, "carrier-not-published");

    // The verdict's carry claim, at another second than the unpublished record's. (The recorder
    // refuses a second record on one claim, so the clean record is on another.)
    let f = Local::new();
    let grant = f.grant(Utc::now() + TimeDelta::hours(1));
    let miss_cid = append_one(f.root(), miss(MISS_REF));
    let claim = append_carry_claim_for_miss(f.root(), "named unpublished", miss_cid);
    let other = append_carry_claim_for_miss(f.root(), "clean beside it", miss_cid);
    let earlier = rfc3339(Utc::now() - TimeDelta::seconds(30));
    let at = rfc3339(Utc::now());
    write_carrier_record_with(
        &f,
        &claim,
        &grant,
        Some(&earlier),
        0,
        &unpublished,
        &earlier,
    );
    write_carrier_record(&f, &other, &grant, Some(&at), 0, None, &at);
    let mut carried = verdict(Some(&grant), Some(&at), None);
    carried.classified_as.push(format!("env:carry={claim}"));
    append(f.root(), [carried]);
    assert_reason(&f.admit(&["--own"]), false, "carrier-not-published");
}

#[test]
// A verdict that names no carry claim pairs with no record: at another second than a clean
// exec-root record under the same grant, it does not borrow that record's agreement.
fn a_verdict_naming_no_carry_claim_at_another_second_is_not_admitted() {
    let f = Local::new();
    let grant = f.grant(Utc::now() + TimeDelta::hours(1));
    let miss_cid = append_one(f.root(), miss(MISS_REF));
    let claim = append_carry_claim_for_miss(f.root(), "clean landing intent", miss_cid);
    let earlier = rfc3339(Utc::now() - TimeDelta::seconds(30));
    let at = rfc3339(Utc::now());
    write_carrier_record(&f, &claim, &grant, Some(&earlier), 0, None, &earlier);
    append(f.root(), [verdict(Some(&grant), Some(&at), None)]);
    let answer = f.admit(&["--own"]);
    assert_reason(&answer, false, "carrier-record-mismatch");
    assert_eq!(
        checks(&answer),
        [
            "carrier record's builtAt is the verdict's observedAt",
            UNCLAIMED
        ]
    );

    // The same second as the clean record (Codex residual): the missing claim alone refuses.
    let f = Local::new();
    let grant = f.grant(Utc::now() + TimeDelta::hours(1));
    let miss_cid = append_one(f.root(), miss(MISS_REF));
    let claim = append_carry_claim_for_miss(f.root(), "clean landing intent", miss_cid);
    let at = rfc3339(Utc::now());
    write_carrier_record(&f, &claim, &grant, Some(&at), 0, None, &at);
    append(f.root(), [verdict(Some(&grant), Some(&at), None)]);
    let answer = f.admit(&["--own"]);
    assert_reason(&answer, false, "carrier-record-mismatch");
    assert_eq!(checks(&answer), [UNCLAIMED]);
}

#[test]
// Codex on B: the wrong-claim case on its own. A verdict at the record's very second that names
// a different carry claim is refused by the claim check alone, with no unclaimed verdict beside
// it to make the refusal pass for another reason.
fn a_verdict_naming_another_carry_claim_is_refused_by_the_claim_check_alone() {
    let f = Local::new();
    let grant = f.grant(Utc::now() + TimeDelta::hours(1));
    let miss_cid = append_one(f.root(), miss(MISS_REF));
    let claim = append_carry_claim_for_miss(f.root(), "clean landing intent", miss_cid);
    let other = atom_cid(&"another carry claim".to_string()).unwrap();
    let at = rfc3339(Utc::now());
    write_carrier_record(&f, &claim, &grant, Some(&at), 0, None, &at);
    append(
        f.root(),
        [naming(verdict(Some(&grant), Some(&at), None), &other)],
    );
    let answer = f.admit(&["--own"]);
    assert_reason(&answer, false, "carrier-record-mismatch");
    assert_eq!(
        checks(&answer),
        ["carrier record is on the verdict's carry claim"]
    );
}

#[test]
// Codex residual: an ordinary rerun on this device (no grant, no claim) of the same project,
// closure and commit as a carried run meets that run's carrier record. Pinned: what it gets.
fn an_ordinary_rerun_beside_a_carried_run_of_the_same_closure_is_answered() {
    let f = Local::new();
    let grant = f.grant(Utc::now() + TimeDelta::hours(1));
    let miss_cid = append_one(f.root(), miss(MISS_REF));
    let claim = append_carry_claim_for_miss(f.root(), "carried landing intent", miss_cid);
    let earlier = rfc3339(Utc::now() - TimeDelta::seconds(30));
    write_carrier_record(&f, &claim, &grant, Some(&earlier), 0, None, &earlier);
    let at = rfc3339(Utc::now());
    append(f.root(), [verdict(None, Some(&at), None)]);
    // Observed and pinned (2026-12-06): it is judged under the carried run's grant, the one grant
    // the carrier records name, and refused as a mismatch on both the second and the claim. So a
    // device's own plain rerun is not admitted as its own once a carried run of that closure exists.
    let answer = f.admit(&["--own"]);
    assert_reason(&answer, false, "carrier-record-mismatch");
    assert_eq!(answer["grant"], grant.as_str());
    assert_eq!(
        checks(&answer),
        [
            "carrier record's builtAt is the verdict's observedAt",
            UNCLAIMED
        ]
    );
}

/// The check an unclaimed verdict beside a carrier record fails (ruled 2026-12-06: kept refused).
const UNCLAIMED: &str =
    "the verdict names its carry claim (it names none, and a carrier record for \
                         this closure exists, so it is not admitted as an ordinary run either)";

#[test]
fn carry_record_refuses_an_unknown_not_published_word() {
    let f = Local::new();
    let grant = f.grant(Utc::now() + TimeDelta::hours(1));
    let claim = append_carry_claim_named(f.root(), "malformed landing intent");
    let at = rfc3339(Utc::now());
    let root = f.root().to_string_lossy().into_owned();
    let output = f
        .command(&[])
        .args([
            "flow",
            "carry",
            "record",
            &claim.to_string(),
            "--project",
            PROJECT,
            "--closure",
            CLOSURE,
            "--commit",
            COMMIT,
            "--machinery",
            "candidate",
            "--exit-status",
            "0",
            "--exited-at",
            &at,
            "--not-published",
            "skipped",
            "--grant",
            &grant,
            "--json",
            "--root",
            &root,
        ])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr)
        .contains("--not-published needs no-stage|end-check|publish-failed"));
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
fn a_local_grant_checked_at_exit_supplies_the_execution_root_for_the_lander() {
    let f = Local::new();
    let commitment = f.grant(Utc::now() + TimeDelta::hours(1));
    let now = Utc::now();
    append(
        f.root(),
        [
            miss(MISS_REF),
            naming(
                verdict(Some(&commitment), Some(&rfc3339(now)), None),
                &carried_claim(),
            ),
            Carried::new(Some(&commitment), now + TimeDelta::seconds(2), None)
                .built(now)
                .event(),
        ],
    );
    let answer = f.admit(&["--own"]);
    assert_reason(&answer, false, "exec-root-unverified");
    assert_eq!(answer["grant"], commitment.as_str());
    assert!(answer["clause"].is_string(), "{answer:#}");
    // No check failed: the text says so and names the execution root the lander verifies.
    assert_eq!(answer["checks"], serde_json::json!([]), "{answer:#}");
    assert_eq!(
        f.admit_text(&["--own"]).trim(),
        "refused: exec-root-unverified (every grant check passed; the lander verifies execution \
         root 1123456789abcdef0123456789abcdef01234567)"
    );
    assert_eq!(
        answer["asOf"],
        rfc3339(now + TimeDelta::seconds(2))
            .parse::<DateTime<Utc>>()
            .unwrap()
            .to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true)
    );
}

#[test]
fn a_run_that_exited_inside_the_window_is_admitted_after_the_local_grant_expires() {
    let f = Local::new();
    // Wide enough that a loaded host cannot expire the grant before it is recorded.
    let until = Utc::now() + TimeDelta::seconds(15);
    let commitment = f.grant(until);
    let exited = Utc::now();
    append(
        f.root(),
        [
            miss(MISS_REF),
            naming(
                verdict(Some(&commitment), Some(&rfc3339(exited)), None),
                &carried_claim(),
            ),
            Carried::new(Some(&commitment), exited, None).event(),
        ],
    );
    if let Ok(wait) = (until - Utc::now() + TimeDelta::seconds(1)).to_std() {
        std::thread::sleep(wait);
    }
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
        String::from_utf8_lossy(&now.stdout).contains("grant has not expired"),
        "the grant has ended now: {}",
        String::from_utf8_lossy(&now.stdout)
    );
    assert_reason(&f.admit(&["--own"]), false, "exec-root-unverified");
}

/// The device that holds the Commitment hears of an end only from another device; no clause here is
/// revoked. Its own run keeps its answer when it had exited before, and not when it exited at the end.
#[test]
fn an_end_from_another_device_refuses_this_devices_own_later_run() {
    let ms =
        |time: DateTime<Utc>| DateTime::from_timestamp_millis(time.timestamp_millis()).unwrap();
    for (after, reason) in [(1, "exec-root-unverified"), (0, "grant-revoked")] {
        let f = Local::new();
        let commitment = f.grant(Utc::now() + TimeDelta::hours(1));
        let exited = ms(Utc::now());
        let ended = exited + TimeDelta::milliseconds(after);
        std::thread::sleep(std::time::Duration::from_millis(5));
        let mut end = Carried::new(Some(&commitment), exited, Some("did:key:third")).event();
        end.resource = commitment.parse().unwrap();
        end.classified_as = vec![
            "dev-landing:grant-end".into(),
            String::new(),
            "reason:grant-end".into(),
            "measure:dev-landing@1".into(),
            format!(
                "env:at={}.{:03}",
                ended.timestamp(),
                ended.timestamp_subsec_millis()
            ),
            "via:did:key:third".into(),
        ];
        append(
            f.root(),
            [
                miss(MISS_REF),
                naming(
                    verdict(Some(&commitment), Some(&rfc3339(exited)), None),
                    &carried_claim(),
                ),
                Carried::new(Some(&commitment), exited, None).event(),
                end,
            ],
        );
        assert_reason(&f.admit(&["--own"]), false, reason);
    }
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
    let now = Utc::now();
    append(
        f.root(),
        [
            miss(MISS_REF),
            naming(
                verdict(Some(&commitment), Some(&rfc3339(now)), None),
                &carried_claim(),
            ),
            Carried::new(Some(&commitment), now, None).event(),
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
fn a_checkout_without_an_actor_log_answers_without_creating_one() {
    let f = Local::new();
    let commitment = f.grant(Utc::now() + TimeDelta::hours(1));
    let actors = f.root().join(".eprfs/status/actors.jsonl");
    assert!(actors.is_file(), "the fixture's claim wrote the actor log");
    std::fs::remove_file(&actors).unwrap();
    let now = Utc::now();
    append(
        f.root(),
        [
            miss(MISS_REF),
            naming(
                verdict(Some(&commitment), Some(&rfc3339(now)), None),
                &carried_claim(),
            ),
            Carried::new(Some(&commitment), now, None).event(),
        ],
    );
    let answer = f.admit(&["--own"]);
    assert_eq!(answer["admit"], false, "{answer:#}");
    assert!(!actors.exists(), "admit-verdict created no actor log");
}

#[test]
fn a_locally_voided_grant_admits_no_verdict() {
    let f = Local::new();
    let commitment = f.grant(Utc::now() + TimeDelta::hours(1));
    let grant: Cid = commitment.parse().unwrap();
    let now = Utc::now();
    append(
        f.root(),
        [
            miss(MISS_REF),
            naming(
                verdict(Some(&commitment), Some(&rfc3339(now)), None),
                &carried_claim(),
            ),
            Carried::new(Some(&commitment), now, None).event(),
            grant_void(grant, &f.did, now, None),
        ],
    );
    assert_reason(&f.admit(&["--own"]), false, "voided");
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
    assert_reason(
        &f.admit(&["--device", "did:key:zSomewhere"]),
        false,
        "not-a-device",
    );
}

#[test]
fn usage_errors_exit_2() {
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
        assert_eq!(out.status.code(), Some(2), "{tail:?} is a usage error");
    }
}

#[test]
fn an_unreadable_flow_log_exits_2() {
    let f = Local::new();
    write(f.root(), ".eprfs/status/flows.jsonl", "not a flow record\n");
    let root = f.root().to_str().unwrap().to_string();
    let out = f
        .command(&[
            "flow",
            "carry",
            "admit-verdict",
            "--project",
            PROJECT,
            "--closure",
            CLOSURE,
            "--commit",
            COMMIT,
            "--own",
            "--root",
            &root,
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
}

// --- household: the lander reads what it folded from the runner -----------------------------

#[test]
fn steward_device_admits_an_admitted_siblings_uncarried_verdict() {
    let (_keys, a, b) = household();
    append(
        b.root(),
        [verdict(None, Some("2026-11-28T10:00:00Z"), Some(&a.did()))],
    );
    assert_reason(&b.admit(&a.did()), true, "steward-device");
}

#[test]
fn a_folded_grant_and_record_supply_the_execution_root_for_the_lander() {
    let (_keys, a, b) = household();
    let now = Utc::now();
    scene(&a, &b, around_now(), now, &[agreeing(&a, now)]);
    let answer = b.admit(&a.did());
    assert_reason(&answer, false, "exec-root-unverified");
    assert_eq!(answer["grant"], grant_text());
    assert_eq!(answer["clause"], words());
}

#[test]
fn no_verdict_when_the_device_recorded_none_for_this_commit() {
    let (_keys, a, b) = household();
    assert_reason(&b.admit(&a.did()), false, "no-verdict");
}

#[test]
fn unknown_device_when_the_roster_does_not_admit_the_verdicts_device() {
    let (keys, _a, b) = household();
    let stranger = Device::new(&keys, "stranger").did();
    append(
        b.root(),
        [verdict(None, Some("2026-11-28T10:00:00Z"), Some(&stranger))],
    );
    assert_reason(&b.admit(&stranger), false, "unknown-device");
}

#[test]
fn no_grant_when_the_named_grant_has_no_record_here_or_a_verdict_claims_a_carry_alone() {
    let (_keys, a, b) = household();
    let now = Utc::now();
    append(
        b.root(),
        [
            miss(MISS_REF),
            naming(
                verdict(Some(&grant_text()), Some(&rfc3339(now)), Some(&a.did())),
                &carried_claim(),
            ),
            agreeing(&a, now).event(),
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
fn no_recorded_time_when_a_carried_verdict_carries_no_observed_at() {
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
                around_now().0,
                around_now().1,
                &a.did(),
            ),
            naming(
                verdict(Some(&grant_text()), None, Some(&a.did())),
                &carried_claim(),
            ),
            agreeing(&a, now).event(),
        ],
    );
    assert_reason(&b.admit(&a.did()), false, "no-recorded-time");
}

#[test]
fn grant_not_verified_when_the_grant_does_not_cover_the_project_or_names_another_runner() {
    let (_keys, a, b) = household();
    let now = Utc::now();
    let (from, until) = around_now();
    append(
        b.root(),
        [
            miss(MISS_REF),
            grant_cite(
                grant_cid(),
                "did:key:zAnotherRunner",
                &["orchestrator"],
                &["self/*"],
                from,
                until,
                &a.did(),
            ),
            naming(
                verdict(Some(&grant_text()), Some(&rfc3339(now)), Some(&a.did())),
                &carried_claim(),
            ),
            agreeing(&a, now).event(),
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
fn outside_window_is_judged_by_the_carriers_exit_not_the_verdicts_own_time() {
    // A back-dated observedAt inside the window does not help: the carrier saw the run exit after
    // the grant expired.
    let (_keys, a, b) = household();
    let now = Utc::now();
    let window = (now - TimeDelta::hours(3), now - TimeDelta::hours(2));
    scene(
        &a,
        &b,
        window,
        now - TimeDelta::minutes(150),
        &[agreeing(&a, now - TimeDelta::hours(1))],
    );
    let answer = b.admit(&a.did());
    assert_reason(&answer, false, "outside-window");
    assert_eq!(
        checks(&answer),
        ["the carrier saw the run exit inside the grant's window"]
    );
}

#[test]
fn a_run_that_exited_inside_an_expired_folded_grant_is_still_admitted() {
    let (_keys, a, b) = household();
    let now = Utc::now();
    let window = (now - TimeDelta::hours(3), now - TimeDelta::hours(2));
    let exited = now - TimeDelta::minutes(150);
    scene(
        &a,
        &b,
        window,
        exited - TimeDelta::seconds(5),
        &[agreeing(&a, exited)],
    );
    assert_reason(&b.admit(&a.did()), false, "exec-root-unverified");
}

#[test]
fn a_verdict_may_not_be_recorded_after_the_carrier_saw_the_run_exit() {
    let (_keys, a, b) = household();
    let exited = Utc::now();
    scene(
        &a,
        &b,
        around_now(),
        exited + TimeDelta::seconds(1),
        &[agreeing(&a, exited)],
    );
    assert_reason(&b.admit(&a.did()), false, "verdict-after-carrier-exit");

    // Equal times are allowed (a whole second, so observedAt as emitted is that same instant).
    let (_keys, a, b) = household();
    let exited = DateTime::from_timestamp(exited.timestamp(), 0).unwrap();
    scene(&a, &b, around_now(), exited, &[agreeing(&a, exited)]);
    assert_reason(&b.admit(&a.did()), false, "exec-root-unverified");
}

#[test]
fn a_verdict_recorded_after_a_void_is_refused() {
    let (_keys, a, b) = household();
    let now = Utc::now();
    scene(&a, &b, around_now(), now, &[agreeing(&a, now)]);
    append(
        b.root(),
        [grant_void(
            grant_cid(),
            &a.did(),
            now - TimeDelta::minutes(10),
            Some(&a.did()),
        )],
    );
    assert_reason(&b.admit(&a.did()), false, "voided");
}

#[test]
fn a_verdict_recorded_before_a_void_is_also_refused() {
    let (_keys, a, b) = household();
    let then = Utc::now() - TimeDelta::minutes(30);
    scene(&a, &b, around_now(), then, &[agreeing(&a, then)]);
    // The void is B's own record, written after the verdict: any void, from anywhere, refuses.
    append(
        b.root(),
        [grant_void(grant_cid(), &a.did(), Utc::now(), None)],
    );
    assert_reason(&b.admit(&a.did()), false, "voided");
}

#[test]
fn grant_revoked_on_a_sibling_when_the_run_exited_at_or_after_the_crossed_revocation() {
    // A back-dated observedAt before the revocation does not help either.
    let (_keys, a, b) = household();
    let now = Utc::now();
    let revoked = now - TimeDelta::minutes(30);
    scene(
        &a,
        &b,
        around_now(),
        now - TimeDelta::minutes(60),
        &[agreeing(&a, now - TimeDelta::minutes(10))],
    );
    append(b.root(), [grant_revocation(grant_cid(), revoked, &a.did())]);
    assert_reason(&b.admit(&a.did()), false, "grant-revoked");

    // A run that exited before the revocation stays admissible: a revocation is a lawful end.
    let (_keys, a, b) = household();
    scene(
        &a,
        &b,
        around_now(),
        now - TimeDelta::minutes(50),
        &[agreeing(&a, now - TimeDelta::minutes(45))],
    );
    append(b.root(), [grant_revocation(grant_cid(), revoked, &a.did())]);
    assert_reason(&b.admit(&a.did()), false, "exec-root-unverified");
}

#[test]
fn target_refused_when_the_grant_or_the_miss_names_a_shared_branch() {
    let (_keys, a, b) = household();
    let now = Utc::now();
    let (from, until) = around_now();
    append(
        b.root(),
        [
            miss(MISS_REF),
            grant_cite(
                grant_cid(),
                &a.did(),
                &[PROJECT],
                &["*"],
                from,
                until,
                &a.did(),
            ),
            naming(
                verdict(Some(&grant_text()), Some(&rfc3339(now)), Some(&a.did())),
                &carried_claim(),
            ),
            agreeing(&a, now).event(),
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
                from,
                until,
                &a.did(),
            ),
            naming(
                verdict(Some(&grant_text()), Some(&rfc3339(now)), Some(&a.did())),
                &carried_claim(),
            ),
            agreeing(&a, now).event(),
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
    let (from, until) = around_now();
    append(
        b.root(),
        [
            grant_cite(
                grant_cid(),
                &a.did(),
                &[PROJECT],
                &["self/*"],
                from,
                until,
                &a.did(),
            ),
            naming(
                verdict(Some(&grant_text()), Some(&rfc3339(now)), Some(&a.did())),
                &carried_claim(),
            ),
            agreeing(&a, now).event(),
        ],
    );
    assert_reason(&b.admit(&a.did()), false, "no-target");
}

#[test]
fn no_carrier_record_when_only_the_verdict_claims_its_grant() {
    let (_keys, a, b) = household();
    let now = Utc::now();
    // B's own carrier record does not vouch for A's verdict.
    scene(
        &a,
        &b,
        around_now(),
        now,
        &[Carried::new(Some(&grant_text()), now, None)],
    );
    let answer = b.admit(&a.did());
    assert_reason(&answer, false, "no-carrier-record");
    assert_eq!(answer["grant"], grant_text());
}

#[test]
fn carrier_record_mismatch_on_another_signer_or_a_record_naming_no_grant() {
    let (_keys, a, b) = household();
    let now = Utc::now();
    let mut other = agreeing(&a, now);
    other.agent_id = "another-agent-key".into();
    scene(&a, &b, around_now(), now, &[other]);
    let answer = b.admit(&a.did());
    assert_reason(&answer, false, "carrier-record-mismatch");
    assert_eq!(
        checks(&answer),
        ["carrier record names the verdict's agentId"]
    );

    // An ungranted carrier's record (no grant slot) beside a verdict that names a grant.
    let (_keys, a, b) = household();
    scene(
        &a,
        &b,
        around_now(),
        now,
        &[Carried::new(None, now, Some(&a.did()))],
    );
    let answer = b.admit(&a.did());
    assert_reason(&answer, false, "carrier-record-mismatch");
    assert_eq!(
        checks(&answer),
        ["carrier record names the verdict's grant"]
    );
}

#[test]
fn any_candidate_machinery_record_refuses_in_either_order() {
    let now = Utc::now();
    for candidate_first in [true, false] {
        let (_keys, a, b) = household();
        let good = agreeing(&a, now);
        let mut candidate = agreeing(&a, now);
        candidate.machinery = "candidate".into();
        let records = if candidate_first {
            [candidate, good]
        } else {
            [good, candidate]
        };
        scene(&a, &b, around_now(), now, &records);
        assert_reason(&b.admit(&a.did()), false, "candidate-machinery");
    }
}

#[test]
fn any_nonzero_exit_record_refuses_a_verdict_claiming_success_in_either_order() {
    let now = Utc::now();
    for nonzero_first in [true, false] {
        let (_keys, a, b) = household();
        let good = agreeing(&a, now);
        let mut failed = agreeing(&a, now);
        failed.exit = "101".into();
        let records = if nonzero_first {
            [failed, good]
        } else {
            [good, failed]
        };
        scene(&a, &b, around_now(), now, &records);
        let answer = b.admit(&a.did());
        assert_reason(&answer, false, "carrier-exit-nonzero");
        assert_eq!(
            checks(&answer),
            ["the carrier observed a zero exit (it observed 101)"]
        );
    }
}

#[test]
fn a_malformed_carrier_record_refuses_in_either_order() {
    let now = Utc::now();
    for malformed_first in [true, false] {
        let (_keys, a, b) = household();
        let good = agreeing(&a, now).event();
        let mut malformed = agreeing(&a, now).event();
        malformed.classified_as.push("env:exitStatus=0".into());
        let records = if malformed_first {
            vec![malformed, good]
        } else {
            vec![good, malformed]
        };
        scene(&a, &b, around_now(), now, &[]);
        append(b.root(), records);
        let answer = b.admit(&a.did());
        assert_reason(&answer, false, "carrier-record-malformed");
        assert_eq!(checks(&answer), ["carrier record names one exitStatus"]);
    }
}

#[test]
fn an_exec_root_record_without_its_commit_is_malformed() {
    let (_keys, a, b) = household();
    let now = Utc::now();
    scene(&a, &b, around_now(), now, &[]);
    let mut record = agreeing(&a, now).event();
    record
        .classified_as
        .retain(|slot| !slot.starts_with("env:execRootCommit="));
    append(b.root(), [record]);
    assert_reason(&b.admit(&a.did()), false, "carrier-record-malformed");
}

#[test]
fn a_carrier_record_for_another_commit_does_not_vouch_for_the_verdict() {
    // The commit is matched from the record, never inferred from the attestation it names.
    let (_keys, a, b) = household();
    let now = Utc::now();
    scene(&a, &b, around_now(), now, &[]);
    let mut record = agreeing(&a, now).event();
    for slot in &mut record.classified_as {
        if slot.starts_with("env:commit=") {
            *slot = "env:commit=fedcba9876543210fedcba9876543210fedcba98".into();
        }
    }
    append(b.root(), [record]);
    assert_reason(&b.admit(&a.did()), false, "no-carrier-record");
}

#[test]
fn a_verdict_omitting_its_grant_is_judged_under_its_carrier_records_grant() {
    let (_keys, a, b) = household();
    let now = Utc::now();
    let (from, until) = around_now();
    append(
        b.root(),
        [
            miss(MISS_REF),
            grant_cite(
                grant_cid(),
                &a.did(),
                &[PROJECT],
                &["self/*"],
                from,
                until,
                &a.did(),
            ),
            // No env:grant: the recorder omitted it. (A verdict naming no carry claim pairs with
            // no record, so the claim is named.)
            naming(
                verdict(None, Some(&rfc3339(now)), Some(&a.did())),
                &carried_claim(),
            ),
            agreeing(&a, now).event(),
        ],
    );
    let answer = b.admit(&a.did());
    assert_reason(&answer, false, "exec-root-unverified");
    assert_eq!(answer["grant"], grant_text());

    // Under a grant that does not cover it, the same omission is refused, not waved through.
    let (_keys, a, b) = household();
    append(
        b.root(),
        [
            miss(MISS_REF),
            grant_cite(
                grant_cid(),
                &a.did(),
                &[PROJECT],
                &["self/*"],
                now - TimeDelta::hours(3),
                now - TimeDelta::hours(2),
                &a.did(),
            ),
            naming(
                verdict(None, Some(&rfc3339(now)), Some(&a.did())),
                &carried_claim(),
            ),
            agreeing(&a, now).event(),
        ],
    );
    assert_reason(&b.admit(&a.did()), false, "outside-window");
}

#[test]
fn carried_without_grant_when_trusted_records_say_carried_and_none_names_a_grant() {
    // A carrier record with no grant slot (today's ungranted carrier).
    let (_keys, a, b) = household();
    let now = Utc::now();
    append(
        b.root(),
        [
            miss(MISS_REF),
            verdict(None, Some(&rfc3339(now)), Some(&a.did())),
            Carried::new(None, now, Some(&a.did())).event(),
        ],
    );
    assert_reason(&b.admit(&a.did()), false, "carried-without-grant");

    // Only a carry claim from A on a miss naming this commit, and no carrier record.
    let (_keys, a, b) = household();
    let miss_cid = append_one(b.root(), miss(MISS_REF));
    append(
        b.root(),
        [
            carry_claim(miss_cid, &a.did()),
            verdict(None, Some(&rfc3339(now)), Some(&a.did())),
        ],
    );
    assert_reason(&b.admit(&a.did()), false, "carried-without-grant");
}

#[test]
fn the_local_reading_creates_only_the_session_store_lock_when_a_device_has_none() {
    let f = Local::new();
    let commitment = f.grant(Utc::now() + TimeDelta::hours(1));
    let now = Utc::now();
    append(
        f.root(),
        [
            miss(MISS_REF),
            naming(
                verdict(Some(&commitment), Some(&rfc3339(now)), None),
                &carried_claim(),
            ),
            Carried::new(Some(&commitment), now, None).event(),
        ],
    );
    let lock = f.tools.path().join("config/elohim/device/sessions/.lock");
    std::fs::remove_file(&lock).unwrap();
    let watched = [
        f.root().join(".eprfs"),
        f.tools.path().join("store"),
        f.tools.path().join("cache-home"),
        f.tools.path().join("config"),
    ];
    let dirs: Vec<&Path> = watched.iter().map(PathBuf::as_path).collect();
    let before = snapshot(&dirs);
    let root = f.root().to_str().unwrap().to_string();
    let out = f
        .command(&[
            "flow",
            "carry",
            "admit-verdict",
            "--project",
            PROJECT,
            "--closure",
            CLOSURE,
            "--commit",
            COMMIT,
            "--own",
            "--root",
            &root,
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert_reason(
        &serde_json::from_slice(&out.stdout).unwrap(),
        false,
        "exec-root-unverified",
    );
    let after = snapshot(&dirs);
    let created: Vec<&PathBuf> = after
        .keys()
        .filter(|path| !before.contains_key(*path))
        .collect();
    assert_eq!(created, [&lock], "only the empty lock file is created");
    assert_eq!(after[&lock], b"");
    assert!(
        before
            .iter()
            .all(|(path, bytes)| after.get(path) == Some(bytes)),
        "nothing that existed changed"
    );
}

#[test]
fn matching_records_cannot_choose_between_different_execution_roots() {
    let (_keys, a, b) = household();
    let now = Utc::now();
    let mut second = agreeing(&a, now);
    second.exec_root = "f".repeat(40);
    scene(&a, &b, around_now(), now, &[agreeing(&a, now), second]);
    let answer = b.admit(&a.did());
    assert_reason(&answer, false, "carrier-record-mismatch");
    assert_eq!(checks(&answer), ["carrier records agree on execRootCommit"]);
}

#[test]
fn agreeing_carrier_records_with_different_exit_times_are_a_mismatch() {
    let (_keys, a, b) = household();
    let now = Utc::now();
    scene(
        &a,
        &b,
        around_now(),
        now,
        &[agreeing(&a, now), agreeing(&a, now + TimeDelta::seconds(1))],
    );
    let answer = b.admit(&a.did());
    assert_reason(&answer, false, "carrier-record-mismatch");
    assert_eq!(checks(&answer), ["carrier records agree on exitedAt"]);
}

// --- one carried run of a measurement (`--carry`) -------------------------------------------

const MEASURE: &str = "measure-build-forecast";

/// `event` about [`MEASURE`] in place of the gate `PROJECT`.
fn measured(mut event: FlowEvent) -> FlowEvent {
    for slot in &mut event.classified_as {
        for name in ["project", "miss"] {
            if let Some(rest) = slot.strip_prefix(&format!("env:{name}={PROJECT}")) {
                *slot = format!("env:{name}={MEASURE}{rest}");
            }
        }
    }
    event
}

/// One carried run of the measurement from `a`: its verdict and its carrier record, both naming
/// the claim it returns.
fn measured_run(b: &Device, name: &str, at: DateTime<Utc>, record: &Carried) -> String {
    let claim = atom_cid(&format!("claim {name}")).unwrap();
    let green = naming(
        verdict(
            record.grant.as_deref(),
            Some(&rfc3339(at)),
            record.via.as_deref(),
        ),
        &claim,
    );
    let green = if record.exit == "0" {
        green
    } else {
        red(green)
    };
    let mut stated = record.clone().built(at).event();
    stated.resource = claim;
    append(b.root(), [measured(green), measured(stated)]);
    claim.to_string()
}

fn measure_grant(a: &Device, grant: Cid) -> FlowEvent {
    let (from, until) = around_now();
    let did = a.did();
    grant_cite(grant, &did, &[MEASURE], &["self/*"], from, until, &did)
}

impl Device {
    /// `admit-verdict` about the measurement, for one claim or for every run.
    fn admit_measure(&self, device: &str, carry: Option<&str>) -> Value {
        let mut command = self.command();
        command
            .args(["flow", "carry", "admit-verdict", "--project", MEASURE])
            .args(["--closure", CLOSURE, "--commit", COMMIT])
            .args(["--device", device, "--json"]);
        if let Some(carry) = carry {
            command.args(["--carry", carry]);
        }
        command.arg("--root").arg(self.root());
        answer(command, &[&self.root().join(".eprfs"), self.config.path()])
    }
}

#[test]
fn a_measurements_second_run_is_judged_apart_from_a_red_a_grant_or_an_execution_root_before_it() {
    let now = Utc::now();
    let earlier = now - TimeDelta::minutes(10);
    let old_grant = atom_cid(&"an older grant".to_string()).unwrap();
    let new_root = "f".repeat(40);
    for case in ["red", "old grant", "moved root"] {
        let (_keys, a, b) = household();
        append(
            b.root(),
            [
                measured(miss(MISS_REF)),
                measure_grant(&a, grant_cid()),
                measure_grant(&a, old_grant),
            ],
        );
        let mut first = agreeing(&a, earlier);
        let mut second = agreeing(&a, now);
        match case {
            "red" => first.exit = "1".into(),
            "old grant" => first.grant = Some(old_grant.to_string()),
            _ => second.exec_root.clone_from(&new_root),
        }
        let old = measured_run(&b, "first", earlier, &first);
        let own = measured_run(&b, "second", now, &second);

        // Asked about every run, the older one decides.
        let every = b.admit_measure(&a.did(), None);
        match case {
            "red" => assert_reason(&every, false, "carrier-exit-nonzero"),
            "old grant" => assert_eq!(every["grant"], old_grant.to_string(), "{every:#}"),
            _ => assert_reason(&every, false, "carrier-record-mismatch"),
        }
        // Asked about its own claim, the second stands on its own record and grant.
        let answer = b.admit_measure(&a.did(), Some(&own));
        assert_eq!(
            answer["reason"], "exec-root-unverified",
            "{case}: {answer:#}"
        );
        assert_eq!(answer["grant"], grant_text(), "{case}: {answer:#}");
        assert_eq!(
            answer["execRoot"]["execRootCommit"], second.exec_root,
            "{case}"
        );
        if case == "red" {
            let answer = b.admit_measure(&a.did(), Some(&old));
            assert_reason(&answer, false, "carrier-exit-nonzero");
        }
        let nobody = atom_cid(&"no such claim".to_string()).unwrap().to_string();
        assert_reason(
            &b.admit_measure(&a.did(), Some(&nobody)),
            false,
            "no-verdict",
        );
        // A void still refuses the run asked about.
        append(
            b.root(),
            [grant_void(grant_cid(), &a.did(), now, Some(&a.did()))],
        );
        assert_reason(&b.admit_measure(&a.did(), Some(&own)), false, "voided");
    }
}

#[test]
fn one_run_of_a_gate_cannot_be_asked_about_apart_from_the_others() {
    let f = Local::new();
    let claim = carried_claim().to_string();
    let root = f.root().to_str().unwrap().to_string();
    let args = [
        "flow",
        "carry",
        "admit-verdict",
        "--project",
        PROJECT,
        "--closure",
        CLOSURE,
        "--commit",
        COMMIT,
        "--own",
        "--carry",
        &claim,
        "--json",
        "--root",
        &root,
    ];
    let out = f.command(&args).output().unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "{stderr}");
    assert!(stderr.contains("must stand"), "{stderr}");
}

#[test]
fn a_local_revocation_is_judged_as_of_the_carriers_exit() {
    // Revoked before the run exited: refused.
    let f = Local::new();
    let (clause, commitment) = f.grant_unbound(Utc::now() + TimeDelta::hours(1));
    f.covenant(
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
    f.bind_envelope();
    let exited = Utc::now() + TimeDelta::seconds(1);
    append(
        f.root(),
        [
            miss(MISS_REF),
            naming(
                verdict(Some(&commitment), Some(&rfc3339(exited)), None),
                &carried_claim(),
            ),
            Carried::new(Some(&commitment), exited, None).event(),
        ],
    );
    let answer = f.admit(&["--own"]);
    assert_reason(&answer, false, "grant-revoked");
    assert_eq!(
        checks(&answer),
        ["the carrier saw the run exit before the grant was revoked"]
    );

    // Revoked after the run exited: a lawful end, still admitted.
    let f = Local::new();
    let (clause, commitment) = f.grant_unbound(Utc::now() + TimeDelta::hours(1));
    let exited = Utc::now();
    append(
        f.root(),
        [
            miss(MISS_REF),
            naming(
                verdict(Some(&commitment), Some(&rfc3339(exited)), None),
                &carried_claim(),
            ),
            Carried::new(Some(&commitment), exited, None).event(),
        ],
    );
    f.covenant(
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
    f.bind_envelope();
    assert_reason(&f.admit(&["--own"]), false, "exec-root-unverified");
}

#[test]
fn an_own_carry_claim_without_its_carrier_record_is_never_own_device() {
    // The race on the carrying device: its claim is written, its carrier record not yet.
    let f = Local::new();
    let commitment = f.grant(Utc::now() + TimeDelta::hours(1));
    let now = Utc::now();
    let miss_cid = append_one(f.root(), miss(MISS_REF));
    append(
        f.root(),
        [
            carry_claim_from(miss_cid, None),
            naming(
                verdict(Some(&commitment), Some(&rfc3339(now)), None),
                &carried_claim(),
            ),
        ],
    );
    assert_reason(&f.admit(&["--own"]), false, "no-carrier-record");

    let f = Local::new();
    let miss_cid = append_one(f.root(), miss(MISS_REF));
    append(
        f.root(),
        [
            carry_claim_from(miss_cid, None),
            verdict(None, Some(&rfc3339(now)), None),
        ],
    );
    assert_reason(&f.admit(&["--own"]), false, "carried-without-grant");
}

#[test]
fn carrier_record_mismatch_when_its_built_at_is_not_the_verdicts_observed_at() {
    let (_keys, a, b) = household();
    let now = Utc::now();
    let other = agreeing(&a, now).built(now - TimeDelta::seconds(5));
    scene(&a, &b, around_now(), now, &[other]);
    let answer = b.admit(&a.did());
    assert_reason(&answer, false, "carrier-record-mismatch");
    assert_eq!(
        checks(&answer),
        ["carrier record's builtAt is the verdict's observedAt"]
    );
}

#[test]
fn built_at_and_observed_at_are_compared_as_instants_at_the_verdicts_precision() {
    // emitGateVerdict writes observedAt as an ISO string with the milliseconds dropped; brit's
    // builtAt keeps them and may spell the offset +00:00.
    let (_keys, a, b) = household();
    let now = Utc::now();
    let whole = DateTime::from_timestamp(now.timestamp(), 0).unwrap();
    let observed = whole.to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let built = (whole + TimeDelta::microseconds(123_456))
        .to_rfc3339_opts(chrono::SecondsFormat::Micros, false);
    assert_ne!(observed, built, "two spellings");
    let mut record = agreeing(&a, whole + TimeDelta::seconds(1));
    record.built_at = Some(built);
    let mut events = vec![
        miss(MISS_REF),
        grant_cite(
            grant_cid(),
            &a.did(),
            &[PROJECT],
            &["self/*"],
            around_now().0,
            around_now().1,
            &a.did(),
        ),
        naming(
            verdict(Some(&grant_text()), Some(&observed), Some(&a.did())),
            &carried_claim(),
        ),
    ];
    events.push(record.event());
    append(b.root(), events);
    assert_reason(&b.admit(&a.did()), false, "exec-root-unverified");
}

#[test]
fn a_verdict_with_no_agent_id_is_not_compared_on_its_signer() {
    // A gate-verdict@1 carries no agentId today (brit `build put` prints a bare CID).
    let (_keys, a, b) = household();
    let now = Utc::now();
    let mut record = agreeing(&a, now);
    record.agent_id = "the signer the carrier read".into();
    record.built_at = Some(rfc3339(now));
    let mut unsigned = naming(
        verdict(Some(&grant_text()), Some(&rfc3339(now)), Some(&a.did())),
        &carried_claim(),
    );
    unsigned
        .classified_as
        .retain(|slot| !slot.starts_with("env:agentId="));
    append(
        b.root(),
        [
            miss(MISS_REF),
            grant_cite(
                grant_cid(),
                &a.did(),
                &[PROJECT],
                &["self/*"],
                around_now().0,
                around_now().1,
                &a.did(),
            ),
            unsigned,
            record.event(),
        ],
    );
    assert_reason(&b.admit(&a.did()), false, "exec-root-unverified");
}

#[test]
fn an_attestation_read_for_another_closure_is_a_mismatch() {
    // Latest put wins at a commit: the attestation the carrier read is another run's.
    let (_keys, a, b) = household();
    let now = Utc::now();
    let mut record = agreeing(&a, now);
    record.inputs_hash = "closure-of-another-run".into();
    scene(&a, &b, around_now(), now, &[record]);
    let answer = b.admit(&a.did());
    assert_reason(&answer, false, "carrier-record-mismatch");
    assert_eq!(
        checks(&answer),
        ["the attestation the carrier read is for this closure (its inputsHash)"]
    );
}

// --- the carrier's own stop --------------------------------------------------------------------

#[test]
fn a_record_the_carrier_stopped_never_admits_its_own_verdict() {
    for word in ["yield", "switch-off", "deadline", "supervision"] {
        let (_keys, a, b) = household();
        let now = Utc::now();
        // The stopped run read an attestation whose builtAt is this verdict's second.
        let mut record = agreeing(&a, now).stopped(word, "143");
        record.built_at = Some(rfc3339(now));
        scene(&a, &b, around_now(), now, &[record]);
        let answer = b.admit(&a.did());
        assert_reason(&answer, false, "carrier-stopped");
        assert_eq!(
            checks(&answer),
            [format!(
                "the carrier did not stop the run (it stopped: {word})"
            )]
        );
    }
}

#[test]
fn a_stopped_record_with_no_attestation_fields_is_well_formed_and_refuses() {
    let (_keys, a, b) = household();
    let now = Utc::now();
    scene(
        &a,
        &b,
        around_now(),
        now,
        &[agreeing(&a, now).stopped("deadline", "143")],
    );
    assert_reason(&b.admit(&a.did()), false, "carrier-stopped");
}

#[test]
fn a_stopped_run_does_not_refuse_a_later_runs_verdict_and_the_order_does_not_matter() {
    let now = Utc::now();
    for stopped_first in [true, false] {
        let (_keys, a, b) = household();
        let stopped = agreeing(&a, now - TimeDelta::minutes(5)).stopped("yield", "143");
        let clean = agreeing(&a, now).built(now);
        let records = if stopped_first {
            [stopped, clean]
        } else {
            [clean, stopped]
        };
        // The verdict is the clean run's: its observedAt is that run's builtAt second. The stopped
        // run's exitedAt (T1) differs from the clean run's (T2): a stopped record is not an
        // agreeing record, so that is no exitedAt mismatch.
        scene(&a, &b, around_now(), now, &records);
        assert_reason(&b.admit(&a.did()), false, "exec-root-unverified");
    }
}

#[test]
fn an_unstopped_nonzero_exit_still_refuses_every_verdict_and_needs_no_attestation_fields() {
    let (_keys, a, b) = household();
    let now = Utc::now();
    let mut failed = agreeing(&a, now - TimeDelta::minutes(5));
    failed.exit = "101".into();
    failed.attested = false;
    scene(&a, &b, around_now(), now, &[failed, agreeing(&a, now)]);
    let answer = b.admit(&a.did());
    assert_reason(&answer, false, "carrier-exit-nonzero");
}

#[test]
fn a_stop_word_outside_the_closed_set_is_malformed() {
    let (_keys, a, b) = household();
    let now = Utc::now();
    scene(
        &a,
        &b,
        around_now(),
        now,
        &[agreeing(&a, now).stopped("tired", "143")],
    );
    let answer = b.admit(&a.did());
    assert_reason(&answer, false, "carrier-record-malformed");
    assert_eq!(
        checks(&answer),
        ["carrier record's stopped is yield, switch-off, deadline or supervision"]
    );
}

#[test]
fn a_clean_exit_missing_an_attestation_field_is_malformed() {
    for missing in ["inputsHash", "builtAt", "agentId"] {
        let (_keys, a, b) = household();
        let now = Utc::now();
        scene(&a, &b, around_now(), now, &[]);
        let mut record = agreeing(&a, now).event();
        let prefix = format!("env:{missing}=");
        record
            .classified_as
            .retain(|slot| !slot.starts_with(&prefix));
        append(b.root(), [record]);
        let answer = b.admit(&a.did());
        assert_reason(&answer, false, "carrier-record-malformed");
        assert_eq!(
            checks(&answer),
            [format!("carrier record names its {missing}")]
        );
    }
}

#[test]
fn a_stopped_record_that_exited_0_is_well_formed_and_still_refuses() {
    // A process can exit 0 as it is being stopped.
    let (_keys, a, b) = household();
    let now = Utc::now();
    scene(
        &a,
        &b,
        around_now(),
        now,
        &[agreeing(&a, now).stopped("switch-off", "0")],
    );
    let answer = b.admit(&a.did());
    assert_reason(&answer, false, "carrier-stopped");
    assert_eq!(
        checks(&answer),
        ["the carrier did not stop the run (it stopped: switch-off)"]
    );
}

#[test]
fn a_stopped_record_that_read_the_clean_runs_attestation_does_not_steal_its_verdict() {
    // Latest put wins: a stopped run that never reached its own put reads the clean run's.
    let now = Utc::now();
    for stopped_first in [true, false] {
        let (_keys, a, b) = household();
        let mut stopped = agreeing(&a, now + TimeDelta::minutes(5)).stopped("yield", "143");
        stopped.built_at = Some(rfc3339(now));
        let clean = agreeing(&a, now).built(now);
        let records = if stopped_first {
            [stopped, clean]
        } else {
            [clean, stopped]
        };
        scene(&a, &b, around_now(), now, &records);
        assert_reason(&b.admit(&a.did()), false, "exec-root-unverified");
    }

    // The same stopped record alone still refuses.
    let (_keys, a, b) = household();
    let mut stopped = agreeing(&a, now + TimeDelta::minutes(5)).stopped("yield", "143");
    stopped.built_at = Some(rfc3339(now));
    scene(&a, &b, around_now(), now, &[stopped]);
    assert_reason(&b.admit(&a.did()), false, "carrier-stopped");
}

/// This device holds the signed grant locally. The sibling's posting appears with the via
/// stamped by the receiver, as the normal peer-intents reader presents it to an answering agent.
/// Every refusal names one code from a closed set (C1 cut, N7); a proposal names none. The full
/// map of reason to code is held in the inspection test below; this one holds the codes a device
/// with no sibling reaches.
#[test]
fn carry_show_reason_codes_are_a_closed_set() {
    const CODES: [&str; 7] = [
        "grant",
        "signer",
        "declined-by-grant",
        "settled",
        "stale",
        "already-carried",
        "unreadable",
    ];
    const CLOSURE: &str = "abc123";
    let f = Local::new();
    let (clause, grant) = f.grant_with_clause(Utc::now() + TimeDelta::hours(1));
    let root = f.root().to_str().unwrap().to_string();
    let mut row = miss(MISS_REF);
    for slot in &mut row.classified_as {
        if slot.starts_with("env:miss=") {
            *slot = format!("env:miss={PROJECT}={CLOSURE}");
        }
    }
    row.classified_as
        .push(format!("env:wait_until={}", Utc::now().timestamp() + 3600));
    let id = append_one(f.root(), row).to_string();
    let show = |grant_id: &str| {
        let out = f
            .command(&[
                "flow",
                "carry",
                "show",
                "--miss",
                &id,
                "--project",
                PROJECT,
                "--closure",
                CLOSURE,
                "--commit",
                COMMIT,
                "--grant",
                grant_id,
                "--root",
                &root,
                "--json",
            ])
            .output()
            .unwrap();
        assert_eq!(
            out.status.code(),
            Some(1),
            "a decided refusal: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let view: Value = serde_json::from_slice(&out.stdout).unwrap();
        let code = view["reasonCode"].as_str().unwrap().to_string();
        assert!(CODES.contains(&code.as_str()), "{view:#}");
        assert!(view["reason"].is_string(), "{view:#}");
        format!("{code}: {}", view["reason"].as_str().unwrap())
    };
    assert!(
        show(&grant).starts_with("unreadable: "),
        "no served flow store yet"
    );
    witness(
        f.root(),
        MATTHEW,
        "agent:orchestrator@claude-opus-5-5",
        "s1",
        "operator of this stewarded device; present in this session",
        false,
        &DeviceKey::load(&f.key_file).unwrap(),
    )
    .unwrap();
    let own_id = f.command(&["peer", "id"]).output().unwrap();
    assert!(own_id.status.success());
    device_endpoint(
        f.root(),
        None,
        String::from_utf8_lossy(&own_id.stdout).trim(),
        &DeviceKey::load(&f.key_file).unwrap(),
    )
    .unwrap();
    f.ok(&["actor", "current", "--device", "--root", &root, "--json"]);
    let table = eprfs_peer::HeadTable {
        store: Some(eprfs_peer::StorePlace {
            root: f.root().canonicalize().unwrap(),
            log: f.root().join(".eprfs/status/flows.jsonl"),
        }),
        ..eprfs_peer::HeadTable::default()
    };
    table.save(&f.tools.path().join("config/epr/peer")).unwrap();
    let not_a_grant = show(&clause);
    assert!(not_a_grant.starts_with("grant: "), "{not_a_grant}");
    let local = show(&grant);
    assert!(
        local.starts_with("signer: ") && local.contains("did not cross"),
        "{local}"
    );
}

#[test]
fn carry_show_inspects_one_folded_project_and_refuses_stale_or_ambiguous_proposals() {
    const CLOSURE: &str = "abc123";
    let f = Local::new();
    let sibling = Device::new(&f.tools, "sibling");
    f.enroll(&sibling);
    let root = f.root().to_str().unwrap();
    let (clause, grant) = f.grant_with_clause(Utc::now() + TimeDelta::hours(1));
    let lock = f.tools.path().join("config/elohim/device/sessions/.lock");
    std::fs::remove_file(&lock).unwrap();

    let post = |branch: &str, signer: Option<&str>, wait_until: i64, extra: Option<&str>| {
        let mut row = miss(branch);
        let list = row
            .classified_as
            .iter_mut()
            .find(|slot| slot.starts_with("env:miss="))
            .unwrap();
        *list = format!("env:miss=other=def456,{PROJECT}={CLOSURE}");
        row.classified_as
            .push(format!("env:wait_until={wait_until}"));
        if let Some(did) = signer {
            row.classified_as.push(format!("via:{did}"));
        }
        if let Some(slot) = extra {
            row.classified_as.push(slot.into());
        }
        append_one(f.root(), row).to_string()
    };
    let show = |id: &str,
                project: &str,
                closure: &str,
                commit: &str,
                grant_id: &str,
                expected_status: i32| {
        let dirs = [f.root(), f.tools.path()];
        let before = snapshot(&dirs);
        let out = f
            .command(&[
                "flow",
                "carry",
                "show",
                "--miss",
                id,
                "--project",
                project,
                "--closure",
                closure,
                "--commit",
                commit,
                "--grant",
                grant_id,
                "--root",
                root,
                "--json",
            ])
            .env("CARRY_TEST_REQUIRE_LOCAL_BRIT", "1")
            .env_remove("GIT_NO_LAZY_FETCH")
            .output()
            .unwrap();
        assert_eq!(snapshot(&dirs), before, "inspection changed fixture files");
        assert_eq!(
            out.status.code(),
            Some(expected_status),
            "{} {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice::<Value>(&out.stdout).unwrap()
    };
    let deadline = Utc::now().timestamp() + 3600;
    let did = sibling.did();
    let id = post(MISS_REF, Some(&did), deadline, None);
    let unserved = show(&id, PROJECT, CLOSURE, COMMIT, &grant, 1);
    assert!(unserved["reason"]
        .as_str()
        .unwrap()
        .contains("no recorded served flow store"));
    assert_eq!(unserved["reasonCode"], "unreadable");
    let table = eprfs_peer::HeadTable {
        store: Some(eprfs_peer::StorePlace {
            root: f.root().canonicalize().unwrap(),
            log: f.root().join(".eprfs/status/flows.jsonl"),
        }),
        ..eprfs_peer::HeadTable::default()
    };
    table.save(&f.tools.path().join("config/epr/peer")).unwrap();
    for (project, key, extra) in [
        (PROJECT, "closure-a", vec![]),
        ("bad/name", CLOSURE, vec![]),
        (PROJECT, CLOSURE, vec!["--project", PROJECT]),
    ] {
        let mut args = vec![
            "flow",
            "carry",
            "show",
            "--miss",
            &id,
            "--grant",
            &grant,
            "--commit",
            COMMIT,
            "--project",
            project,
            "--closure",
            key,
            "--root",
            root,
            "--json",
        ];
        args.extend(extra);
        let out = f.command(&args).output().unwrap();
        assert_eq!(
            out.status.code(),
            Some(2),
            "invalid or ambiguous selectors must refuse"
        );
    }
    let view = show(&id, PROJECT, CLOSURE, COMMIT, &grant, 0);
    assert_eq!(view["status"], "proposed");
    assert_eq!(view["reasonCode"], Value::Null);
    assert_eq!(view["proposal"]["event"], id);
    assert_eq!(view["proposal"]["project"], PROJECT);
    assert_eq!(view["proposal"]["announcer"], did);
    assert_eq!(view["proposal"]["waitUntil"], deadline);
    assert_eq!(view["grant"]["commitment"], grant);
    assert_eq!(view["grant"]["clause"], clause);
    assert_eq!(view["grant"]["verifiedBound"]["projects"], json!([PROJECT]));
    assert_eq!(view["grant"]["verifiedBound"]["refs"], json!(["self/*"]));
    assert_eq!(view["localIntegrationLanding"], "unknown");
    assert_eq!(view["refReachability"], "unchecked-before-fetch");
    assert!(!lock.exists());

    for (project, closure, commit, grant_id, reason, code) in [
        (
            "other",
            "def456",
            COMMIT,
            grant.as_str(),
            "does not cover this project",
            "declined-by-grant",
        ),
        (
            PROJECT,
            "def456",
            COMMIT,
            &grant,
            "no open folded miss",
            "settled",
        ),
        (
            PROJECT,
            CLOSURE,
            "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
            &grant,
            "no open folded miss",
            "settled",
        ),
        (
            PROJECT,
            CLOSURE,
            COMMIT,
            clause.as_str(),
            "no current verified bound",
            "grant",
        ),
    ] {
        let refusal = show(&id, project, closure, commit, grant_id, 1);
        assert!(
            refusal["reason"].as_str().unwrap().contains(reason),
            "{refusal}"
        );
        assert_eq!(refusal["reasonCode"], code, "{refusal}");
    }
    // The same lander can repost a project/closure on its original intent, with a new ref,
    // commit and deadline. The display coalesces that row. The exact inspector never mixes it.
    let new_commit = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    let mut repost = miss(MISS_REF);
    for slot in &mut repost.classified_as {
        if slot.starts_with("env:commit=") {
            *slot = format!("env:commit={new_commit}");
        } else if slot.starts_with("env:ref=") {
            *slot = "env:ref=refs/heads/self/repost".into();
        } else if slot.starts_with("env:miss=") {
            *slot = format!("env:miss=other=def456,{PROJECT}={CLOSURE}");
        }
    }
    repost.classified_as.push(format!("via:{did}"));
    repost
        .classified_as
        .push(format!("env:wait_until={}", deadline + 1));
    let current = append_one(f.root(), repost).to_string();
    let stale = show(&id, PROJECT, CLOSURE, COMMIT, &grant, 1);
    assert!(stale["reason"].as_str().unwrap().contains(&current));
    assert_eq!(stale["reasonCode"], "stale");
    let latest = show(&current, PROJECT, CLOSURE, new_commit, &grant, 0);
    assert_eq!(latest["proposal"]["event"], current);
    assert_eq!(latest["proposal"]["gitRef"], "refs/heads/self/repost");
    assert_eq!(latest["proposal"]["waitUntil"], deadline + 1);

    for (branch, signer, wait, extra, reason, code) in [
        (
            "refs/heads/main",
            Some(did.as_str()),
            deadline,
            None,
            "outside the verified grant",
            "declined-by-grant",
        ),
        (
            "refs/heads/self/past",
            Some(&did),
            1,
            None,
            "has passed",
            "settled",
        ),
        (
            "refs/heads/self/ambiguous",
            Some(&did),
            deadline,
            Some("env:ref=refs/heads/self/splice"),
            "ambiguous",
            "unreadable",
        ),
        (
            "refs/heads/self/local",
            None,
            deadline,
            None,
            "did not cross",
            "signer",
        ),
        (
            "refs/heads/self/stranger",
            Some("did:key:unknown"),
            deadline,
            None,
            // A posting the fold holds but did not admit stops the pass (review N-B8).
            "did not cross",
            "signer",
        ),
    ] {
        let id = post(branch, signer, wait, extra);
        let refusal = show(&id, PROJECT, CLOSURE, COMMIT, &grant, 1);
        assert!(
            refusal["reason"].as_str().unwrap().contains(reason),
            "{refusal}"
        );
        assert_eq!(refusal["reasonCode"], code, "{refusal}");
    }
    // A miss a carry already holds is skipped, never declined.
    let held = post("refs/heads/self/held", Some(&did), deadline, None);
    let held_cid: Cid = held.parse().unwrap();
    let mut claim = carry_claim(held_cid, &did);
    for slot in &mut claim.classified_as {
        if slot.starts_with("env:closure=") {
            *slot = format!("env:closure={CLOSURE}");
        } else if slot.starts_with("env:valid_until=") {
            *slot = format!("env:valid_until={deadline}");
        }
    }
    claim.resource = atom_cid(&"intent refs/heads/self/held".to_string()).unwrap();
    append_one(f.root(), claim);
    let carried = show(&held, PROJECT, CLOSURE, COMMIT, &grant, 1);
    assert_eq!(carried["reasonCode"], "already-carried", "{carried}");
    let id = post("refs/heads/self/before-verdict", Some(&did), deadline, None);
    let mut done = verdict(None, None, None);
    let closure = done
        .classified_as
        .iter_mut()
        .find(|slot| slot.starts_with("env:closure="))
        .unwrap();
    *closure = format!("env:closure={CLOSURE}");
    append(f.root(), [done]);
    assert!(show(&id, PROJECT, CLOSURE, COMMIT, &grant, 1)["reason"]
        .as_str()
        .unwrap()
        .contains("no open folded miss"));
}

// --- admit-update: may a sibling's signed tip move one ref, now ------------------------------

/// A real folded typed gate `Produce`, embedded by name as `tests/peer.rs` embeds it.
const REAL_TYPED: &str = include_str!("fixtures/produce-fbac5e8a8.folded.json");
const REAL_CLOSURE: &str = "44abca5ba58ab67a8c17453ffd8da44650807bdd895c10d98be8af9d185bd84a";
const REAL_COMMIT: &str = "fbac5e8a8a0f47e61abee09f35d0693c9621cc80";
const OTHER_COMMIT: &str = "89abcdef0123456789abcdef0123456789abcdef";
const OBSERVED: &str = "2026-11-28T10:00:00Z";

/// One admit-update question.
#[derive(Clone, Copy)]
struct Ask<'a> {
    device: &'a str,
    grant: &'a str,
    project: &'a str,
    closure: &'a str,
    commit: &'a str,
    target: &'a str,
}

impl<'a> Ask<'a> {
    /// The question that [`live_grant`] and [`green`] answer yes to.
    fn of(device: &'a str, grant: &'a str) -> Self {
        Self {
            device,
            grant,
            project: PROJECT,
            closure: CLOSURE,
            commit: COMMIT,
            target: MISS_REF,
        }
    }

    fn args(&self) -> [&'a str; 12] {
        [
            "--device",
            self.device,
            "--grant",
            self.grant,
            "--project",
            self.project,
            "--closure",
            self.closure,
            "--commit",
            self.commit,
            "--ref",
            self.target,
        ]
    }
}

impl Local {
    fn admit_update(&self, ask: &Ask<'_>) -> Value {
        let root = self.root().to_str().unwrap();
        let mut args = vec!["flow", "carry", "admit-update"];
        args.extend(ask.args());
        args.extend(["--json", "--root", root]);
        answer(
            self.command(&args),
            &[&self.root().join(".eprfs"), self.tools.path()],
        )
    }
}

/// A head table whose view of `signer` is complete: its latest announced head is the one folded, at
/// `folded_at`, and nothing of its was refused.
fn whole_view(signer: &str, folded_at: DateTime<Utc>) -> eprfs_peer::HeadTable {
    let mut table = eprfs_peer::HeadTable::default();
    table.devices.insert(
        signer.into(),
        eprfs_peer::DeviceHead {
            seq: 7,
            root: eprfs_core::BlobCid::compute(b"the signer's channel root"),
            at: 1,
            highest_at: None,
            folded: BTreeMap::new(),
            folded_at: u64::try_from(folded_at.timestamp_millis()).unwrap(),
            events_folded: 1,
            nack: eprfs_peer::NackLeaf::default(),
            // Holds against any log: no event of the signer's lies before its first byte.
            coverage: Some(eprfs_peer::FoldCoverage {
                events: 0,
                log_offset: 0,
            }),
        },
    );
    table.channel.advertised.insert(signer.into(), 7);
    table
}

/// `table` as a daemon that serves the checkout at `root` would keep it, beside a policy there that
/// says when a device is silent.
fn serving(root: &Path, mut table: eprfs_peer::HeadTable) -> eprfs_peer::HeadTable {
    let root = root.canonicalize().unwrap();
    let policy = root.join("genesis/agentic/pool-policy.json");
    std::fs::create_dir_all(policy.parent().unwrap()).unwrap();
    std::fs::write(&policy, r#"{"berth":{"channel":{"freshness_s":90}}}"#).unwrap();
    table.store = Some(eprfs_peer::StorePlace {
        log: root.join(".eprfs/status/flows.jsonl"),
        root,
    });
    // That daemon keeps the list of devices that have not confirmed what is folded here.
    table.channel.unsettled.get_or_insert_default();
    table
}

impl Device {
    /// Hold `table` as the head table of a daemon that serves this checkout.
    fn views(&self, table: &eprfs_peer::HeadTable) {
        serving(self.root(), table.clone())
            .save(&self.config.path().join("epr/peer"))
            .unwrap();
    }

    /// Have folded everything `signer` announced, just now.
    fn hears(&self, signer: &str) {
        self.views(&whole_view(signer, Utc::now()));
    }

    /// Have folded whole, just now, all that the log holds from each of `devices`.
    fn hears_whole(&self, devices: &[&str]) {
        let log = SidecarFlowStore::open(self.root()).unwrap();
        let mut table = eprfs_peer::HeadTable::default();
        for device in devices {
            let mut one = whole_view(device, Utc::now());
            one.devices.get_mut(*device).unwrap().coverage = Some(eprfs_peer::FoldCoverage {
                events: log
                    .events()
                    .unwrap()
                    .iter()
                    .filter(|(_, event)| eprfs_peer::via_device(event) == Some(*device))
                    .count() as u64,
                log_offset: log.end_offset().unwrap(),
            });
            table.devices.append(&mut one.devices);
            table.channel.advertised.append(&mut one.channel.advertised);
        }
        self.views(&table);
    }

    fn update_command(&self, tail: &[&str]) -> Command {
        let mut command = self.command();
        command
            .args(["flow", "carry", "admit-update"])
            .args(tail)
            .args(["--json", "--root"])
            .arg(self.root());
        command
    }

    fn admit_update(&self, ask: &Ask<'_>) -> Value {
        answer(
            self.update_command(&ask.args()),
            &[&self.root().join(".eprfs"), self.config.path()],
        )
    }

    /// Replace this device's whole flow log with `events`.
    fn holds(&self, events: Vec<FlowEvent>) {
        let log = self.root().join(".eprfs/status/flows.jsonl");
        if log.exists() {
            std::fs::remove_file(&log).unwrap();
        }
        append(self.root(), events);
    }
}

/// `event` with its first `env:<name>=` slot restated as `value`.
fn restated(mut event: FlowEvent, name: &str, value: &str) -> FlowEvent {
    let prefix = format!("env:{name}=");
    let slot = event
        .classified_as
        .iter_mut()
        .find(|slot| slot.starts_with(&prefix))
        .unwrap();
    *slot = format!("{prefix}{value}");
    event
}

/// `event` with its slot `from` replaced by `to`.
fn reslotted(mut event: FlowEvent, from: &str, to: &str) -> FlowEvent {
    let slot = event
        .classified_as
        .iter_mut()
        .find(|slot| slot.as_str() == from)
        .unwrap();
    *slot = to.into();
    event
}

/// `event` without its `env:<name>=` slots.
fn unstated(mut event: FlowEvent, name: &str) -> FlowEvent {
    let prefix = format!("env:{name}=");
    event
        .classified_as
        .retain(|slot| !slot.starts_with(&prefix));
    event
}

/// `event` as its own device holds it: with no folding device.
fn unfolded(mut event: FlowEvent) -> FlowEvent {
    event.classified_as.retain(|slot| !slot.starts_with("via:"));
    event
}

/// `event` with one more slot after every slot it has.
fn with_slot(mut event: FlowEvent, slot: String) -> FlowEvent {
    event.classified_as.push(slot);
    event
}

fn red(event: FlowEvent) -> FlowEvent {
    restated(event, "success", "false")
}

/// A grant for `PROJECT` on `self/*`, an hour either side of now, stated by and folded from
/// `signer`.
fn live_grant(signer: &str) -> FlowEvent {
    let (from, until) = around_now();
    grant_cite(
        grant_cid(),
        signer,
        &[PROJECT],
        &["self/*"],
        from,
        until,
        signer,
    )
}

fn green(signer: &str) -> FlowEvent {
    verdict(None, Some(OBSERVED), Some(signer))
}

/// The typed `Produce`, re-folded as if from `signer`.
fn typed_green(signer: &str) -> FlowEvent {
    let value: Value = serde_json::from_str(REAL_TYPED).unwrap();
    let FlowRecord::Event(mut event) = serde_json::from_value(value["record"].clone()).unwrap()
    else {
        panic!("the typed fixture is not an event");
    };
    let last = event.classified_as.last_mut().unwrap();
    assert!(last.starts_with("via:"), "{last}");
    *last = format!("via:{signer}");
    event
}

#[test]
fn admit_update_answers_each_closed_reason_and_writes_nothing() {
    let (keys, a, b) = household();
    let (signer, receiver) = (a.did(), b.did());
    let stranger = Device::new(&keys, "stranger").did();
    let grant = grant_text();
    let ask = Ask::of(&signer, &grant);
    let now = Utc::now();
    let hours = |count: i64| now + TimeDelta::hours(count);
    let window = |from: i64, until: i64| {
        grant_cite(
            grant_cid(),
            &signer,
            &[PROJECT],
            &["self/*"],
            hours(from),
            hours(until),
            &signer,
        )
    };
    let covering = |project: &str, branch: &str, runner: &str, via: &str| {
        grant_cite(
            grant_cid(),
            runner,
            &[project],
            &[branch],
            hours(-1),
            hours(1),
            via,
        )
    };
    let live = || live_grant(&signer);
    let green = || green(&signer);
    let to = |target: &'static str| Ask { target, ..ask };
    b.hears(&signer);

    let cases: Vec<(&str, Vec<FlowEvent>, Ask<'_>, &str)> = vec![
        ("live", vec![live(), green()], ask, "admitted"),
        (
            "a red from a device the roster does not admit is no veto",
            vec![live(), green(), red(verdict(None, None, Some(&stranger)))],
            ask,
            "admitted",
        ),
        (
            "a revocation still ahead",
            vec![
                live(),
                grant_revocation(grant_cid(), hours(1), &signer),
                green(),
            ],
            ask,
            "admitted",
        ),
        (
            "a signer on no roster",
            vec![live(), green()],
            Ask {
                device: &stranger,
                ..ask
            },
            "signer-not-admitted",
        ),
        (
            "dev",
            vec![live(), green()],
            to("refs/heads/dev"),
            "target-refused",
        ),
        (
            "main",
            vec![live(), green()],
            to("refs/heads/main"),
            "target-refused",
        ),
        (
            "dev in another case",
            vec![live(), green()],
            to("refs/heads/Dev"),
            "target-refused",
        ),
        (
            "main in another case",
            vec![live(), green()],
            to("refs/heads/MAIN"),
            "target-refused",
        ),
        (
            "a bare branch name",
            vec![live(), green()],
            to("self/carry-test"),
            "target-refused",
        ),
        (
            "a tag",
            vec![live(), green()],
            to("refs/tags/self/carry-test"),
            "target-refused",
        ),
        (
            "no branch name",
            vec![live(), green()],
            to("refs/heads/"),
            "target-refused",
        ),
        (
            "a path that climbs",
            vec![live(), green()],
            to("refs/heads/self/../dev"),
            "target-refused",
        ),
        (
            "a pattern for a name",
            vec![live(), green()],
            to("refs/heads/self/*"),
            "target-refused",
        ),
        (
            "a grant on every branch",
            vec![covering(PROJECT, "*", &signer, &signer), green()],
            ask,
            "target-refused",
        ),
        ("no Cite", vec![green()], ask, "grant-absent"),
        (
            "a Cite another device stated",
            vec![covering(PROJECT, "self/*", &signer, &stranger), green()],
            ask,
            "grant-absent",
        ),
        (
            "voided by its runner",
            vec![
                live(),
                grant_void(grant_cid(), &signer, now, Some(&signer)),
                green(),
            ],
            ask,
            "grant-voided",
        ),
        (
            "voided here",
            vec![live(), grant_void(grant_cid(), &signer, now, None), green()],
            ask,
            "grant-voided",
        ),
        (
            "another project",
            vec![
                covering("orchestrator", "self/*", &signer, &signer),
                green(),
            ],
            ask,
            "grant-not-verified",
        ),
        (
            "another runner",
            vec![covering(PROJECT, "self/*", &receiver, &signer), green()],
            ask,
            "grant-not-verified",
        ),
        (
            "two Cites that disagree",
            vec![live(), window(-2, 2), green()],
            ask,
            "grant-not-verified",
        ),
        (
            "revoked",
            vec![
                live(),
                grant_revocation(grant_cid(), now - TimeDelta::minutes(1), &signer),
                green(),
            ],
            ask,
            "grant-revoked",
        ),
        (
            "expired",
            vec![window(-3, -2), green()],
            ask,
            "grant-outside-window",
        ),
        (
            "not yet valid",
            vec![window(1, 2), green()],
            ask,
            "grant-outside-window",
        ),
        (
            "a branch outside the grant",
            vec![live(), green()],
            to("refs/heads/other/carry-test"),
            "grant-ref-outside",
        ),
        ("no verdict", vec![live()], ask, "candidate-untested"),
        (
            "green for another commit",
            vec![live(), restated(green(), "commit", OTHER_COMMIT)],
            ask,
            "candidate-untested",
        ),
        (
            "green for another closure",
            vec![live(), restated(green(), "closure", "closure-b")],
            ask,
            "candidate-untested",
        ),
        (
            "green from another device",
            vec![live(), verdict(None, Some(OBSERVED), Some(&stranger))],
            ask,
            "candidate-untested",
        ),
        (
            "green from the receiver alone",
            vec![live(), verdict(None, Some(OBSERVED), None)],
            ask,
            "candidate-untested",
        ),
        (
            "green that names two folding devices",
            vec![live(), with_slot(green(), format!("via:{stranger}"))],
            ask,
            "candidate-untested",
        ),
        (
            "a green for another reason",
            vec![live(), reslotted(green(), "reason:verdict", "reason:rerun")],
            ask,
            "candidate-untested",
        ),
        (
            "a green that states two reasons",
            vec![live(), with_slot(green(), "reason:rerun".into())],
            ask,
            "candidate-untested",
        ),
        (
            "a green under another measure",
            vec![
                live(),
                reslotted(green(), "measure:gate-verdict@1", "measure:gate-use@1"),
            ],
            ask,
            "candidate-untested",
        ),
        (
            "a green under two measures",
            vec![live(), with_slot(green(), "measure:gate-use@1".into())],
            ask,
            "candidate-untested",
        ),
        (
            "a green that carries an unreadable build note",
            vec![live(), with_slot(green(), "env:buildNote=!".into())],
            ask,
            "admitted",
        ),
        (
            "red beside green",
            vec![live(), red(green()), green()],
            ask,
            "candidate-red",
        ),
        (
            "red under another closure",
            vec![
                live(),
                green(),
                red(restated(green(), "closure", "closure-b")),
            ],
            ask,
            "candidate-red",
        ),
        (
            "red for the same closure on another commit",
            vec![
                live(),
                green(),
                red(restated(green(), "commit", OTHER_COMMIT)),
            ],
            ask,
            "candidate-red",
        ),
        (
            "red for the same closure that names no commit",
            vec![live(), green(), red(unstated(green(), "commit"))],
            ask,
            "candidate-red",
        ),
        (
            "red for another project on the same commit",
            vec![
                live(),
                green(),
                red(restated(green(), "project", "orchestrator")),
            ],
            ask,
            "candidate-red",
        ),
        (
            "a red that shares only the project is no veto",
            vec![
                live(),
                green(),
                red(restated(
                    restated(green(), "commit", OTHER_COMMIT),
                    "closure",
                    "closure-b",
                )),
            ],
            ask,
            "admitted",
        ),
        (
            "a red that shares only the closure is no veto",
            vec![
                live(),
                green(),
                red(restated(
                    restated(green(), "commit", OTHER_COMMIT),
                    "project",
                    "orchestrator",
                )),
            ],
            ask,
            "admitted",
        ),
        (
            "red recorded here",
            vec![live(), green(), red(verdict(None, Some(OBSERVED), None))],
            ask,
            "candidate-red",
        ),
        (
            "red folded back under the receiver's own did",
            vec![live(), green(), red(verdict(None, None, Some(&receiver)))],
            ask,
            "candidate-red",
        ),
        (
            "a verdict that states its success twice",
            vec![
                live(),
                green(),
                with_slot(green(), "env:success=false".into()),
            ],
            ask,
            "candidate-red",
        ),
    ];
    for (name, events, ask, reason) in cases {
        println!("case: {name}");
        b.holds(events);
        let answer = b.admit_update(&ask);
        assert_eq!(answer["reason"], reason, "{name}: {answer:#}");
        assert_eq!(answer["admit"], reason == "admitted", "{name}: {answer:#}");
        assert_eq!(
            checks(&answer).is_empty(),
            reason == "admitted",
            "{name}: a refusal names its failed check: {answer:#}"
        );
        assert_eq!(answer["receiver"], receiver, "{name}");
        assert_eq!(answer["signer"], ask.device, "{name}");
        assert_eq!(answer["grant"], grant, "{name}");
        assert_eq!(answer["project"], ask.project, "{name}");
        assert_eq!(answer["closure"], ask.closure, "{name}");
        assert_eq!(answer["commit"], ask.commit, "{name}");
        assert_eq!(answer["ref"], ask.target, "{name}");
        let as_of = DateTime::parse_from_rfc3339(answer["asOf"].as_str().unwrap()).unwrap();
        assert!(as_of >= now, "{name}: judged now, not at a recorded time");
        let basis = if reason == "admitted" {
            json!("channel")
        } else {
            Value::Null
        };
        assert_eq!(answer["basis"], basis, "{name}");
    }

    // A device on no roster can admit nobody, whatever its log holds.
    let alone = Device::new(&keys, "alone");
    alone.holds(vec![live(), green()]);
    let answer = alone.admit_update(&ask);
    assert_eq!(answer["reason"], "not-a-device", "{answer:#}");
    assert_eq!(answer["admit"], false);
    assert_eq!(answer["receiver"], Value::Null);
}

/// `row` with a build note that speaks for this gate, closure, commit and time, signed by `key`.
fn build_noted(row: FlowEvent, success: bool, key: &DeviceKey) -> FlowEvent {
    build_noted_as(row, PROJECT, CLOSURE, success, key)
}

/// [`build_noted`] for a note that speaks for the gate `project` at `closure`.
fn build_noted_as(
    row: FlowEvent,
    project: &str,
    closure: &str,
    success: bool,
    key: &DeviceKey,
) -> FlowEvent {
    let mut stored: Value =
        serde_json::from_str(include_str!("fixtures/build-note-v3.json")).unwrap();
    let body = &mut stored["body"];
    body["stepName"] = json!(format!("gate:{project}"));
    body["inputsHash"] = json!(closure);
    body["commit"] = json!(COMMIT);
    body["builtAt"] = json!(OBSERVED);
    body["success"] = json!(success);
    let note = build_note::resigned(stored, key);
    // A row names no signer: `build put` prints a bare CID.
    let mut row = unstated(restated(row, "attestationId", &note.cid), "agentId");
    let folded = row.classified_as.pop().unwrap();
    row.classified_as
        .push(format!("env:buildNote={}", note.slot));
    row.classified_as.push(folded);
    row
}

/// The signed build note is evidence `epr peer verdicts` prints. The reader is asked first, so each
/// note here is one it verifies, or a red it finds signed under a green row; both admissions then
/// answer exactly as they do for the same row without its note.
#[test]
fn a_verified_build_note_changes_no_admission() {
    let (keys, a, b) = household();
    let (signer, grant) = (a.did(), grant_text());
    let ask = Ask::of(&signer, &grant);
    let brit = Device::new(&keys, "brit").key;
    let green = || green(&signer);
    b.hears(&signer);
    let cite = live_grant(&signer);
    for (name, row, refused, reason) in [
        (
            "a green and its green note",
            build_noted(green(), true, &brit),
            None,
            "admitted",
        ),
        (
            "a red and its red note",
            build_noted(red(green()), false, &brit),
            None,
            "candidate-red",
        ),
        (
            "a green and a red note",
            build_noted(green(), false, &brit),
            Some("signed-red: "),
            "admitted",
        ),
    ] {
        b.holds(vec![cite.clone(), row.clone()]);
        let mut command = b.command();
        command.args(["peer", "verdicts", "--project", PROJECT]);
        command.args(["--closure", CLOSURE, "--json", "--root"]);
        let out = command.arg(b.root()).output().unwrap();
        let rows: Vec<Value> = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(rows.len(), 1, "{name}");
        match refused {
            None => assert!(rows[0]["signedBuild"].is_object(), "{name}: {rows:#?}"),
            Some(cause) => {
                let why = rows[0]["signedBuildRefused"].as_str().unwrap();
                assert!(why.starts_with(cause), "{name}: {why}");
            }
        }

        // `asOf` is the time of asking; every other byte is the answer.
        let answers = || {
            let mut update = b.admit_update(&ask);
            assert!(update["asOf"].take().is_string(), "{name}");
            assert_eq!(update["reason"], reason, "{name}: {update:#}");
            (update.to_string(), b.admit(&signer).to_string())
        };
        let with = answers();
        b.holds(vec![cite.clone(), unstated(row, "buildNote")]);
        assert_eq!(answers(), with, "{name}");
    }
}

/// A measure's red is no veto, and a gate's red renamed to a measure still is one while its own
/// signed build note is on the row.
#[test]
fn a_gate_red_renamed_to_a_measure_is_held_to_its_build_note() {
    const MEASURE: &str = "measure-build-forecast";
    let (keys, a, b) = household();
    let (signer, grant) = (a.did(), grant_text());
    let brit = Device::new(&keys, "brit").key;
    b.hears(&signer);
    let renamed = restated(red(green(&signer)), "project", MEASURE);
    let renamed = restated(renamed, "closure", "closure-m");
    for (step, reason) in [(MEASURE, "admitted"), (PROJECT, "candidate-red")] {
        let row = build_noted_as(renamed.clone(), step, "closure-m", false, &brit);
        b.holds(vec![live_grant(&signer), green(&signer), row]);
        let answer = b.admit_update(&Ask::of(&signer, &grant));
        assert_eq!(answer["reason"], reason, "{step}: {answer:#}");
    }
}

/// The roster is read when the question is asked: the same records stop admitting once the
/// receiver's roster holds a signed contest of the signer. B signs and A receives here, because
/// A is the chain root and stands after contesting B.
#[test]
fn admit_update_refuses_a_signer_contested_after_its_records_were_folded() {
    let (_keys, a, b) = household();
    let (signer, grant) = (b.did(), grant_text());
    let ask = Ask::of(&signer, &grant);
    a.hears(&signer);
    a.holds(vec![live_grant(&signer), green(&signer)]);
    let answer = a.admit_update(&ask);
    assert_eq!(answer["reason"], "admitted", "{answer:#}");
    device_contest(
        a.root(),
        Some(HANDLE),
        &signer,
        "a retired workspace",
        &a.key,
    )
    .unwrap();
    let answer = a.admit_update(&ask);
    assert_eq!(answer["reason"], "signer-not-admitted", "{answer:#}");
    assert_eq!(answer["admit"], false);
}

/// Why admit-verdict could not be reused: it judges the grant as of the carrier's exit, so a
/// grant that has since expired passes every one of its checks. A ref update is judged now.
#[test]
fn an_expired_grant_passes_admit_verdict_and_fails_admit_update() {
    let (_keys, a, b) = household();
    let now = Utc::now();
    let exited = now - TimeDelta::minutes(150);
    scene(
        &a,
        &b,
        (now - TimeDelta::hours(3), now - TimeDelta::hours(2)),
        exited - TimeDelta::seconds(5),
        &[agreeing(&a, exited)],
    );
    let old = b.admit(&a.did());
    assert_reason(&old, false, "exec-root-unverified");
    assert!(checks(&old).is_empty(), "no grant check failed: {old:#}");

    b.hears(&a.did());
    let answer = b.admit_update(&Ask::of(&a.did(), &grant_text()));
    assert_eq!(answer["reason"], "grant-outside-window", "{answer:#}");
    assert_eq!(
        checks(&answer),
        ["the time of this update is inside the grant's window"]
    );
}

#[test]
fn a_typed_verdict_for_another_commit_is_refused() {
    let (_keys, a, b) = household();
    let (signer, grant) = (a.did(), grant_text());
    let (from, until) = around_now();
    let cite = || {
        grant_cite(
            grant_cid(),
            &signer,
            &["orchestrator"],
            &["self/*"],
            from,
            until,
            &signer,
        )
    };
    let ask = Ask {
        project: "orchestrator",
        closure: REAL_CLOSURE,
        commit: REAL_COMMIT,
        ..Ask::of(&signer, &grant)
    };
    b.hears(&signer);
    b.holds(vec![cite(), typed_green(&signer)]);
    let answer = b.admit_update(&ask);
    assert_eq!(answer["reason"], "admitted", "{answer:#}");
    assert_eq!(answer["basis"], "computed");

    // The slot names the asked commit; the signed result still names the one that was run.
    b.holds(vec![
        cite(),
        restated(typed_green(&signer), "commit", OTHER_COMMIT),
    ]);
    let answer = b.admit_update(&Ask {
        commit: OTHER_COMMIT,
        ..ask
    });
    assert_eq!(answer["reason"], "candidate-verdict-refused", "{answer:#}");
    assert_eq!(answer["basis"], Value::Null);

    // A derivation that does not hold is not read as an untyped green, nor outvoted by one.
    let forged = restated(typed_green(&signer), "derivationMethod", &grant);
    let mut untyped = green(&signer);
    for (name, value) in [
        ("project", "orchestrator"),
        ("closure", REAL_CLOSURE),
        ("commit", REAL_COMMIT),
    ] {
        untyped = restated(untyped, name, value);
    }
    b.holds(vec![cite(), untyped, forged]);
    let answer = b.admit_update(&ask);
    assert_eq!(answer["reason"], "candidate-verdict-refused", "{answer:#}");
    assert!(
        checks(&answer)
            .iter()
            .any(|check| check.contains("method-mismatch")),
        "{answer:#}"
    );
}

/// A real `revokesClause`, with no `env:revoked_at` written by hand. The device that issued the
/// grant holds its Commitment, reads the clause and refuses. The `grant-end` recorded with the clause
/// folds, so a second device refuses too: it takes no update under the grant, and no verdict of a run
/// that exited after it. The verdict of a run that had exited before still passes every grant check.
#[test]
fn a_covenant_revocation_refuses_where_it_was_recorded_and_on_a_sibling() {
    for revoked in [false, true] {
        let issuer = Local::new();
        let sibling = Device::new(&issuer.tools, "sibling");
        issuer.enroll(&sibling);
        carry_roster(issuer.root(), &sibling);
        let (clause, grant) = issuer.grant_unbound(Utc::now() + TimeDelta::hours(1));
        serving(issuer.root(), eprfs_peer::HeadTable::default())
            .save(&issuer.tools.path().join("config/epr/peer"))
            .unwrap();
        let before = Utc::now();
        std::thread::sleep(std::time::Duration::from_millis(5));
        if revoked {
            let answer = issuer.revoke(&clause);
            let [end] = answer["grantEnds"].as_array().unwrap().as_slice() else {
                panic!("one grant, one end: {answer:#}");
            };
            assert_eq!(end["grant"], grant.as_str(), "{answer:#}");
            assert!(end["cid"].is_string(), "{answer:#}");
            assert_eq!(end["sent"], false, "no daemon runs here: {answer:#}");
        }
        issuer.bind_envelope();
        let signer = issuer.did.as_str();
        let ask = Ask::of(signer, &grant);

        // Asked of itself the issuer is no sibling, so it never admits; what the revocation changes
        // is the reason, which is read from the clause.
        let here = issuer.admit_update(&ask);
        let reason = if revoked {
            "grant-revoked"
        } else {
            "signer-not-admitted"
        };
        assert_eq!(here["reason"], reason, "{here:#}");

        // Every grant record the issuer wrote, as the sibling folds it.
        let commitment: Cid = grant.parse().unwrap();
        let folded: Vec<FlowEvent> = SidecarFlowStore::open(issuer.root())
            .unwrap()
            .events()
            .unwrap()
            .into_iter()
            .map(|(_, event)| event)
            .filter(|event| event.resource == commitment)
            .map(|event| with_slot(event, format!("via:{signer}")))
            .collect();
        assert_eq!(
            folded.len(),
            1 + usize::from(revoked),
            "the grant, and its end"
        );
        let (update, verdict_after) = if revoked {
            ("grant-revoked", "grant-revoked")
        } else {
            ("admitted", "exec-root-unverified")
        };
        for (exited, judged) in [
            (Utc::now(), verdict_after),
            (before, "exec-root-unverified"),
        ] {
            let run = [
                miss(MISS_REF),
                naming(
                    verdict(Some(&grant), Some(&rfc3339(exited)), Some(signer)),
                    &carried_claim(),
                ),
                Carried::new(Some(&grant), exited, Some(signer)).event(),
            ];
            sibling.hears(signer);
            sibling.holds(folded.iter().cloned().chain(run).collect());
            let there = sibling.admit_update(&ask);
            assert_eq!(there["reason"], update, "revoked={revoked}: {there:#}");
            assert_reason(&sibling.admit(signer), false, judged);
        }
    }
}

/// `env:revoked_at` counts from this device's own log and from any admitted device, not from the
/// signer alone. A time that does not parse refuses.
#[test]
fn a_revocation_recorded_here_or_by_a_third_admitted_device_refuses() {
    let (keys, a, b) = household();
    let third = Device::new(&keys, "third");
    bind_device(a.root(), &a.key, &third);
    carry_roster(a.root(), &b);
    let stranger = Device::new(&keys, "stranger").did();
    let (signer, grant) = (a.did(), grant_text());
    let ask = Ask::of(&signer, &grant);
    b.hears(&signer);
    let past = Utc::now() - TimeDelta::minutes(1);
    let by = |device: &str| grant_revocation(grant_cid(), past, device);
    for (name, revocation, reason) in [
        ("recorded here", unfolded(by(&signer)), "grant-revoked"),
        ("by a third device", by(&third.did()), "grant-revoked"),
        (
            "at no readable time, by a third device",
            restated(by(&third.did()), "revoked_at", "soon"),
            "grant-not-verified",
        ),
        (
            "by a device the roster does not admit",
            by(&stranger),
            "admitted",
        ),
    ] {
        b.holds(vec![live_grant(&signer), revocation, green(&signer)]);
        b.hears_whole(&[&signer, &third.did()]);
        let answer = b.admit_update(&ask);
        assert_eq!(answer["reason"], reason, "{name}: {answer:#}");
    }
}

/// One way a receiver's view of the named signer falls short.
type Spoil = fn(&mut eprfs_peer::HeadTable, &str);

/// What the receiver refused, or has not folded yet, may be a void, a revocation or a red, and may
/// be a stop on peer landing, which is asked about first.
#[test]
fn an_incomplete_view_of_the_signer_refuses() {
    let (_keys, a, b) = household();
    let (signer, grant) = (a.did(), grant_text());
    let ask = Ask::of(&signer, &grant);
    b.holds(vec![live_grant(&signer), green(&signer)]);

    // No table at all: nothing says which log is served, or that any head was folded whole.
    let answer = b.admit_update(&ask);
    assert_reason(&answer, false, "halt-view-unknown");
    assert!(answer.get("halts").is_none(), "{answer:#}");

    let cases: [(&str, Spoil, &str); 7] = [
        ("whole", |_, _| {}, "admitted"),
        (
            "another device's record refused",
            |table, _| {
                let nacks = table.nacks.entry("did:key:other".into()).or_default();
                nacks.refused.insert("bafyrefused".into());
            },
            "admitted",
        ),
        (
            "a record quarantined",
            |table, signer| {
                let nacks = table.nacks.entry(signer.into()).or_default();
                nacks.quarantined.insert("bafyquarantined".into());
            },
            "halt-view-unknown",
        ),
        (
            "a record refused",
            |table, signer| {
                let nacks = table.nacks.entry(signer.into()).or_default();
                nacks.refused.insert("bafyrefused".into());
            },
            "halt-view-unknown",
        ),
        (
            "a refused record known to be no lease",
            |table, signer| {
                let nacks = table.nacks.entry(signer.into()).or_default();
                nacks.refused.insert("bafyunrelated".into());
                nacks.unrelated.insert("bafyunrelated".into());
            },
            // No stop, but it may be something else that this question asks of the signer.
            "signer-view-incomplete",
        ),
        (
            "a head on another root than the folded one",
            |table, signer| {
                table.channel.advertised.insert(signer.into(), 8);
                table.channel.unsettled = Some([signer.to_string()].into());
            },
            "halt-view-unknown",
        ),
        (
            "no head folded from the signer",
            |table, _| table.devices.clear(),
            "halt-view-unknown",
        ),
    ];
    for (name, spoil, reason) in cases {
        let mut table = whole_view(&signer, Utc::now());
        spoil(&mut table, &signer);
        b.views(&table);
        let answer = b.admit_update(&ask);
        assert_eq!(answer["reason"], reason, "{name}: {answer:#}");
    }
}

/// One `dev-landing@1` record as `epr flow halt` or `unhalt` writes it, folded from `via`.
fn stop(kind: &str, on: Cid, dseq: u32, via: Option<&str>) -> FlowEvent {
    let mut slots = vec![
        format!("dev-landing:{kind}"),
        String::new(),
        format!("reason:{kind}"),
        "measure:dev-landing@1".into(),
        format!("env:dseq={dseq}"),
        "env:why=a red ref moved".into(),
    ];
    slots.extend(via.map(|via| format!("via:{via}")));
    event(on, OBSERVED, slots)
}

fn scope_cid() -> Cid {
    atom_cid(&"the repository scope".to_string()).unwrap()
}

/// Any device's stop refuses, whoever signed the tip, until every stop is lifted by the CID its own
/// device gave it.
#[test]
fn a_stop_from_any_device_refuses_a_tip_that_otherwise_admits() {
    let (keys, a, b) = household();
    let third = Device::new(&keys, "third");
    bind_device(a.root(), &a.key, &third);
    carry_roster(a.root(), &b);
    // A retired device's records read the same way: no reading of a stop asks the roster.
    let stranger = Device::new(&keys, "stranger").did();
    let (signer, grant) = (a.did(), grant_text());
    let ask = Ask::of(&signer, &grant);
    b.hears(&signer);
    let whole = || vec![live_grant(&signer), green(&signer)];
    let ask_with = |stops: Vec<FlowEvent>| {
        let mut events = whole();
        events.extend(stops);
        b.holds(events);
        b.admit_update(&ask)
    };

    // A device in the head table that the roster does not admit is named, and blocks nothing.
    let mut table = whole_view(&signer, Utc::now());
    table.channel.advertised.insert(stranger.clone(), 3);
    b.views(&table);
    let clear = ask_with(vec![]);
    assert_reason(&clear, true, "admitted");
    assert_eq!(clear["notAdmitted"], json!([stranger]), "{clear:#}");
    assert_eq!(clear["halts"], "clear", "{clear:#}");
    // The third device was never heard. It is named and blocks nothing.
    assert!(
        clear["notHeard"]
            .as_array()
            .unwrap()
            .contains(&json!({"device": third.did(), "since": null})),
        "{clear:#}"
    );

    // A signer that is silent now does not open a landing, however whole its last fold was.
    b.views(&whole_view(&signer, Utc::now() - TimeDelta::hours(1)));
    let silent = ask_with(vec![]);
    assert_reason(&silent, false, "signer-view-incomplete");
    assert!(checks(&silent)[0].contains("silent"), "{silent:#}");
    b.views(&whole_view(&signer, Utc::now()));

    let third = third.did();
    let written = |dseq| {
        FlowRecord::Event(stop("halt", scope_cid(), dseq, None))
            .cid()
            .unwrap()
    };
    for via in [None, Some(&signer), Some(&third), Some(&stranger)] {
        let via = via.map(String::as_str);
        let halted = ask_with(vec![stop("halt", scope_cid(), 1, via)]);
        assert_reason(&halted, false, "landing-halted");
        assert!(halted.get("halts").is_none(), "{halted:#}");
        assert!(checks(&halted)[0].contains(&written(1).to_string()));

        let both = [1, 2].map(|dseq| stop("halt", scope_cid(), dseq, via));
        let lift = |dseq| stop("unhalt", written(dseq), dseq, Some(&third));
        let one = ask_with([&both[..], &[lift(1)]].concat());
        assert_reason(&one, false, "landing-halted");
        // Folded before the halt it names, an unhalt lifts it all the same.
        let lifted = || [&[lift(1), lift(2)], &both[..]].concat();
        assert_reason(&ask_with(lifted()), false, "landing-halted");
        b.hears_whole(&[&signer, &third]);
        assert_reason(&ask_with(lifted()), true, "admitted");
        b.views(&table);
    }
}

/// Whatever names the measure and the kind halts. The other checks read a log without its station
/// envelopes; a stop that looks like one is still read.
#[test]
fn a_stop_that_looks_like_a_station_envelope_still_refuses() {
    let (_keys, a, b) = household();
    let (signer, grant) = (a.did(), grant_text());
    b.hears(&signer);
    let tagged = |tag: &str| {
        let mut halt = stop("halt", scope_cid(), 1, None);
        halt.classified_as[0] = tag.into();
        halt
    };
    let measured = |measure: &str| {
        with_slot(
            stop("halt", scope_cid(), 1, None),
            format!("measure:{measure}"),
        )
    };
    for halt in [
        tagged(station_crossing::TAG),
        tagged(station_crossing::INCARNATION_TAG),
        measured(station_crossing::MEASURE),
        measured("feedback-claim@1"),
    ] {
        assert!(station_crossing::is_crossing_envelope(&halt));
        b.holds(vec![live_grant(&signer), green(&signer), halt]);
        let answer = b.admit_update(&Ask::of(&signer, &grant));
        assert_reason(&answer, false, "landing-halted");
    }
}

/// The roster comes first, then the stop, then what cannot be read, then every other check.
#[test]
fn a_known_stop_is_reported_before_an_unknown_view_and_both_before_the_rest() {
    let (keys, a, b) = household();
    let third = Device::new(&keys, "third");
    bind_device(a.root(), &a.key, &third);
    carry_roster(a.root(), &b);
    let (signer, grant) = (a.did(), grant_text());
    let ask = Ask {
        target: "refs/heads/dev",
        ..Ask::of(&signer, &grant)
    };
    b.hears(&signer);
    b.holds(vec![live_grant(&signer), green(&signer)]);
    let other = b.admit_update(&ask);
    assert_eq!(other["admit"], false);
    assert!(other.get("halts").is_none(), "{other:#}");

    // A head of the third device was heard and never folded: any device's gap counts.
    let mut table = whole_view(&signer, Utc::now());
    table.channel.advertised.insert(third.did(), 1);
    table.channel.unsettled = Some([third.did()].into());
    b.views(&table);
    let unknown = b.admit_update(&ask);
    assert_reason(&unknown, false, "halt-view-unknown");
    assert!(checks(&unknown)[0].contains(&third.did()), "{unknown:#}");
    assert!(unknown.get("halts").is_none(), "{unknown:#}");

    append(b.root(), [stop("halt", scope_cid(), 1, None)]);
    assert_reason(&b.admit_update(&ask), false, "landing-halted");

    let keys = TempDir::new().unwrap();
    let unbound = Device::new(&keys, "unbound");
    append(unbound.root(), [stop("halt", scope_cid(), 1, None)]);
    let answer = unbound.admit_update(&ask);
    assert_reason(&answer, false, "not-a-device");
    assert!(answer.get("halts").is_none(), "{answer:#}");
}

/// This device's own stops are not sent back to it, so a log that lost them cannot say "clear".
#[test]
fn a_log_that_lost_this_devices_own_records_refuses() {
    let (_keys, a, b) = household();
    let (signer, grant) = (a.did(), grant_text());
    let ask = Ask::of(&signer, &grant);
    let own = append_one(b.root(), stop("landed", scope_cid(), 1, None));
    append(b.root(), [live_grant(&signer), green(&signer)]);
    let mut table = whole_view(&signer, Utc::now());
    table.own_log.push(eprfs_peer::OwnAnnounce {
        seq: 1,
        root: eprfs_core::BlobCid::compute(b"this device's channel root"),
        at: 1,
        events: 1,
        last: Some(own.to_string()),
        digest: None,
    });
    b.views(&table);
    assert_reason(&b.admit_update(&ask), true, "admitted");

    // Lost, and grown again past the place it was.
    b.holds(vec![live_grant(&signer), green(&signer)]);
    let lost = b.admit_update(&ask);
    assert_reason(&lost, false, "halt-view-unknown");
    assert!(checks(&lost)[0].contains("this device"), "{lost:#}");

    // A daemon announced from the log that replaced it. Putting the first log back no longer ends
    // the doubt by itself; removing `own_log` as well does, whichever log is kept.
    let green_cid = FlowRecord::Event(green(&signer)).cid().unwrap();
    table.own_log.push(eprfs_peer::OwnAnnounce {
        seq: 2,
        root: eprfs_core::BlobCid::compute(b"this device's next channel root"),
        at: 2,
        events: 2,
        last: Some(green_cid.to_string()),
        digest: None,
    });
    b.views(&table);
    let old = || {
        vec![
            stop("landed", scope_cid(), 1, None),
            live_grant(&signer),
            green(&signer),
        ]
    };
    b.holds(old());
    assert_reason(&b.admit_update(&ask), false, "halt-view-unknown");
    let path = b.config.path().join("epr/peer/heads.json");
    let mut raw: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    raw.as_object_mut().unwrap().remove("own_log").unwrap();
    std::fs::write(&path, raw.to_string()).unwrap();
    for log in [old(), vec![live_grant(&signer), green(&signer)]] {
        b.holds(log);
        let clear = b.admit_update(&ask);
        assert_reason(&clear, true, "admitted");
        assert_eq!(clear["halts"], "clear", "{clear:#}");
    }
}

/// A stop, or a doubt, that arrives while the question is answered still counts. The answer reads the
/// head table twice, and the log after each. `meanwhile` acts just before the table is read for the
/// `nth` time, and says what table is read then.
fn arrives_during_the_question(
    nth: usize,
    meanwhile: impl FnOnce(&Device, &str, eprfs_peer::HeadTable) -> eprfs_peer::HeadTable,
) -> Value {
    use std::io::Write;
    use std::os::unix::ffi::OsStrExt;

    let (_keys, a, b) = household();
    let (signer, grant) = (a.did(), grant_text());
    b.hears(&signer);
    b.holds(vec![live_grant(&signer), green(&signer)]);
    let dir = b.config.path().join("epr/peer");
    let table = dir.join("heads.json");
    let whole = eprfs_peer::HeadTable::load(&dir).unwrap();
    let bytes = |table: &eprfs_peer::HeadTable| serde_json::to_vec(table).unwrap();
    // Each read of the table up to the nth waits on a pipe of its own, put in place before the one
    // before it is let go. Every later read finds a plain file.
    let pipe = |n: usize| {
        let path = dir.join(format!("pipe-{n}"));
        let raw = std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();
        // SAFETY: `raw` is a NUL-terminated string that outlives the call.
        assert_eq!(unsafe { libc::mkfifo(raw.as_ptr(), 0o600) }, 0);
        path
    };
    std::fs::rename(pipe(1), &table).unwrap();
    let child = b
        .update_command(&Ask::of(&signer, &grant).args())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut meanwhile = Some(meanwhile);
    for n in 1..=nth {
        // Opens once the command opens the table to read it.
        let mut open = std::fs::OpenOptions::new()
            .write(true)
            .open(&table)
            .unwrap();
        let mut read = whole.clone();
        if n == nth {
            read = meanwhile.take().unwrap()(&b, &signer, read);
            let plain = dir.join("plain.json");
            std::fs::write(&plain, bytes(&read)).unwrap();
            std::fs::rename(&plain, &table).unwrap();
        } else {
            std::fs::rename(pipe(n + 1), &table).unwrap();
        }
        open.write_all(&bytes(&read)).unwrap();
    }
    let out = child.wait_with_output().unwrap();
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn a_stop_that_arrives_while_the_question_is_answered_refuses() {
    for nth in [1, 2] {
        let halted = arrives_during_the_question(nth, |b, signer, table| {
            append(b.root(), [stop("halt", scope_cid(), 1, Some(signer))]);
            table
        });
        assert_reason(&halted, false, "landing-halted");
        let quiet = arrives_during_the_question(nth, |_, _, table| table);
        assert_reason(&quiet, true, "admitted");
    }
    // A record of the signer's was refused between the two reads: it could be a stop.
    let unknown = arrives_during_the_question(2, |_, signer, mut table| {
        let nacks = table.nacks.entry(signer.into()).or_default();
        nacks.refused.insert("bafyrefused".into());
        table
    });
    assert_reason(&unknown, false, "halt-view-unknown");
}

/// A device's records were folded in part: its unhalt is here and the stop it pulled beside it is
/// not. The table still tells of its last whole fold. `epr flow fold`, cut short, leaves the same.
#[test]
fn an_unhalt_from_a_part_finished_fold_lifts_nothing_yet() {
    let (keys, a, b) = household();
    let third = Device::new(&keys, "third");
    bind_device(a.root(), &a.key, &third);
    carry_roster(a.root(), &b);
    let (signer, third, grant) = (a.did(), third.did(), grant_text());
    let ask = Ask::of(&signer, &grant);
    let first = stop("halt", scope_cid(), 1, Some(&third));
    let written = FlowRecord::Event(stop("halt", scope_cid(), 1, None))
        .cid()
        .unwrap();
    b.holds(vec![live_grant(&signer), green(&signer), first]);
    b.hears_whole(&[&signer, &third]);
    assert_reason(&b.admit_update(&ask), false, "landing-halted");

    append(b.root(), [stop("unhalt", written, 2, Some(&third))]);
    let part = b.admit_update(&ask);
    assert_reason(&part, false, "landing-halted");
    assert!(
        checks(&part)[0].contains(&format!("an unhalt from {third} names it")),
        "{part:#}"
    );

    b.hears_whole(&[&signer, &third]);
    assert_reason(&b.admit_update(&ask), true, "admitted");
}

/// Which device is silent cannot be told without a policy, nor any stop without the log.
#[test]
fn a_missing_log_or_an_unreadable_policy_leaves_the_stop_unknown() {
    let (_keys, a, b) = household();
    let (signer, grant) = (a.did(), grant_text());
    let ask = Ask::of(&signer, &grant);
    b.hears(&signer);
    b.holds(vec![live_grant(&signer), green(&signer)]);
    assert_reason(&b.admit_update(&ask), true, "admitted");

    let policy = b.root().join("genesis/agentic/pool-policy.json");
    let good = std::fs::read(&policy).unwrap();
    std::fs::write(&policy, "{").unwrap();
    let unread = b.admit_update(&ask);
    assert_reason(&unread, false, "halt-view-unknown");
    assert!(checks(&unread)[0].contains("policy"), "{unread:#}");
    std::fs::write(&policy, good).unwrap();

    std::fs::remove_file(b.root().join(".eprfs/status/flows.jsonl")).unwrap();
    let gone = b.admit_update(&ask);
    assert_reason(&gone, false, "halt-view-unknown");
    assert!(checks(&gone)[0].contains("is gone"), "{gone:#}");
}

/// The only clock is this device's. A window judged by one that has gone back behind the last fold
/// could reopen a grant that has expired. A signer unheard for a month is silent.
#[test]
fn a_clock_behind_the_last_fold_from_the_signer_refuses() {
    let (_keys, a, b) = household();
    let (signer, grant) = (a.did(), grant_text());
    let ask = Ask::of(&signer, &grant);
    b.holds(vec![live_grant(&signer), green(&signer)]);
    let now = Utc::now();
    for (folded_at, reason) in [
        (now, "admitted"),
        (now - TimeDelta::days(30), "signer-view-incomplete"),
        (now + TimeDelta::hours(1), "clock-behind-fold"),
    ] {
        b.views(&whole_view(&signer, folded_at));
        let answer = b.admit_update(&ask);
        assert_eq!(answer["reason"], reason, "{answer:#}");
    }
}

/// The receiver is no sibling of its own: neither its own records, nor the same records folded back
/// under its did beside a head-table entry for itself, admit it.
#[test]
fn a_signer_equal_to_the_receiver_is_refused() {
    let (_keys, _a, b) = household();
    let (me, grant) = (b.did(), grant_text());
    let ask = Ask::of(&me, &grant);
    let refuses = |events: Vec<FlowEvent>| {
        b.holds(events);
        let answer = b.admit_update(&ask);
        assert_eq!(answer["reason"], "signer-not-admitted", "{answer:#}");
        assert_eq!(
            checks(&answer),
            ["the signer is another device than the receiver"]
        );
    };
    b.views(&eprfs_peer::HeadTable::default());
    refuses(vec![unfolded(live_grant(&me)), unfolded(green(&me))]);
    b.hears(&me);
    refuses(vec![live_grant(&me), green(&me)]);
}

/// Pinned limit: the signer's own `Cite` is enough. No Commitment stands behind this grant on either
/// device, and nothing in the answer says so.
#[test]
fn a_grant_the_signer_states_for_itself_with_no_commitment_still_admits() {
    let (_keys, a, b) = household();
    let (signer, grant) = (a.did(), grant_text());
    b.hears(&signer);
    b.holds(vec![live_grant(&signer), green(&signer)]);
    for device in [&a, &b] {
        let records = SidecarFlowStore::open(device.root())
            .unwrap()
            .records()
            .unwrap();
        assert!(!records
            .iter()
            .any(|(_, record)| matches!(record, FlowRecord::Commitment(_))));
    }
    let answer = b.admit_update(&Ask::of(&signer, &grant));
    assert_eq!(answer["reason"], "admitted", "{answer:#}");
    assert_eq!(answer["basis"], "channel");
}

/// The signer's own carrier can contradict the signer's green; `admit-verdict` reads the same record.
#[test]
fn a_green_the_signers_own_carrier_record_disputes_is_refused() {
    let (_keys, a, b) = household();
    let (signer, receiver, grant) = (a.did(), b.did(), grant_text());
    let ask = Ask::of(&signer, &grant);
    b.hears(&signer);
    let built = DateTime::parse_from_rfc3339(OBSERVED)
        .unwrap()
        .with_timezone(&Utc);
    let exited = built + TimeDelta::seconds(5);
    let clean = agreeing(&a, exited).built(built);
    let carried = || {
        naming(
            verdict(Some(&grant), Some(OBSERVED), Some(&signer)),
            &carried_claim(),
        )
    };
    let failed = Carried {
        exit: "1".into(),
        ..clean.clone()
    };
    let on_candidate = Carried {
        machinery: "candidate".into(),
        ..clean.clone()
    };
    let malformed = Carried {
        exit: "failed".into(),
        ..clean.clone()
    };
    let elsewhere = Carried {
        via: Some(receiver),
        ..failed.clone()
    };
    let exiting = |at: DateTime<Utc>| Carried {
        exited_at: rfc3339(at),
        ..clean.clone()
    };
    let cases = [
        ("agrees", carried(), clean.clone(), "admitted"),
        (
            "recorded in the moment the run exited",
            carried(),
            exiting(built),
            "admitted",
        ),
        (
            "recorded after the run exited",
            carried(),
            exiting(built - TimeDelta::minutes(1)),
            "candidate-disputed",
        ),
        (
            "recorded at no stated time",
            unstated(carried(), "observedAt"),
            clean.clone(),
            "candidate-disputed",
        ),
        (
            "recorded at no readable time",
            restated(carried(), "observedAt", "soon"),
            clean.clone(),
            "candidate-disputed",
        ),
        (
            "recorded at two times",
            with_slot(carried(), format!("env:observedAt={OBSERVED}")),
            clean.clone(),
            "candidate-disputed",
        ),
        (
            "non-zero exit",
            carried(),
            failed.clone(),
            "candidate-disputed",
        ),
        (
            "non-zero exit beside a green that names no carry",
            green(&signer),
            failed,
            "candidate-disputed",
        ),
        (
            "stopped",
            carried(),
            agreeing(&a, exited).stopped("yield", "143"),
            "candidate-disputed",
        ),
        (
            "the candidate's machinery",
            carried(),
            on_candidate,
            "candidate-disputed",
        ),
        ("malformed", carried(), malformed, "candidate-disputed"),
        (
            "a failure another device's carrier recorded",
            carried(),
            elsewhere,
            "admitted",
        ),
    ];
    for (name, green, record, reason) in cases {
        b.holds(vec![live_grant(&signer), green, record.event()]);
        let answer = b.admit_update(&ask);
        assert_eq!(answer["reason"], reason, "{name}: {answer:#}");
    }
}

/// One disputed green refuses, whatever stands beside it and in either order.
#[test]
fn a_disputed_green_is_not_outvoted_and_a_green_names_one_grant() {
    let (_keys, a, b) = household();
    let (signer, grant) = (a.did(), grant_text());
    let ask = Ask::of(&signer, &grant);
    b.hears(&signer);
    let built = DateTime::parse_from_rfc3339(OBSERVED)
        .unwrap()
        .with_timezone(&Utc);
    let record = agreeing(&a, built + TimeDelta::seconds(5)).built(built);
    let carried = naming(
        verdict(Some(&grant), Some(OBSERVED), Some(&signer)),
        &carried_claim(),
    );
    let late = restated(carried.clone(), "observedAt", "2026-11-28T11:00:00Z");
    let two_grants = with_slot(carried.clone(), format!("env:grant={}", carried_claim()));
    let unpublished = with_slot(record.event(), "env:notPublished=end-check".into());
    for (name, events, reason, cause) in [
        (
            "one clean green",
            vec![carried.clone(), record.event()],
            "admitted",
            "",
        ),
        (
            "a disputed green after a clean one",
            vec![carried.clone(), late.clone(), record.event()],
            "candidate-disputed",
            "",
        ),
        (
            "a disputed green before a clean one",
            vec![late, carried.clone(), record.event()],
            "candidate-disputed",
            "",
        ),
        (
            "a green naming two grants",
            vec![two_grants, record.event()],
            "candidate-disputed",
            "name one grant",
        ),
        (
            "a run the carrier did not publish",
            vec![carried, unpublished],
            "candidate-disputed",
            "did not publish",
        ),
    ] {
        let mut held = vec![live_grant(&signer)];
        held.extend(events);
        b.holds(held);
        let answer = b.admit_update(&ask);
        assert_eq!(answer["reason"], reason, "{name}: {answer:#}");
        let stated = checks(&answer).join("; ");
        assert!(stated.contains(cause), "{name}: {answer:#}");
    }
}

#[test]
fn a_grant_cite_whose_words_are_missing_malformed_or_two_is_not_verified() {
    let (_keys, a, b) = household();
    let (signer, grant) = (a.did(), grant_text());
    b.hears(&signer);
    let malformed = restated(live_grant(&signer), "words", "not-a-cid");
    let two = with_slot(live_grant(&signer), format!("env:words={grant}"));
    for (name, cite) in [
        ("missing", unstated(live_grant(&signer), "words")),
        ("malformed", malformed),
        ("two", two),
    ] {
        b.holds(vec![cite, green(&signer)]);
        let answer = b.admit_update(&Ask::of(&signer, &grant));
        assert_eq!(answer["reason"], "grant-not-verified", "{name}: {answer:#}");
        assert!(
            checks(&answer).join("; ").contains("words clause is named"),
            "{name}: {answer:#}"
        );
    }
}

/// Pinned limit: a carried green is held to its carrier's record, never to the grant it was carried
/// under. `admit-verdict` refuses this one because that grant is voided.
#[test]
fn a_green_carried_under_another_voided_grant_still_admits() {
    let (_keys, a, b) = household();
    let (signer, grant) = (a.did(), grant_text());
    let other = atom_cid(&"another grant Commitment on device A".to_string()).unwrap();
    let named = other.to_string();
    let built = DateTime::parse_from_rfc3339(OBSERVED)
        .unwrap()
        .with_timezone(&Utc);
    let record = Carried::new(
        Some(&named),
        built + TimeDelta::seconds(5),
        Some(signer.as_str()),
    )
    .built(built);
    b.hears(&signer);
    b.holds(vec![
        live_grant(&signer),
        naming(
            verdict(Some(&named), Some(OBSERVED), Some(&signer)),
            &carried_claim(),
        ),
        record.event(),
        grant_void(other, &signer, Utc::now(), Some(&signer)),
    ]);
    assert_reason(&b.admit(&signer), false, "voided");
    let answer = b.admit_update(&Ask::of(&signer, &grant));
    assert_eq!(answer["reason"], "admitted", "{answer:#}");
}

/// Pinned limit: the receiver holds the Commitment, which grants its own device `eprfs` on `self/*`
/// for an hour. The signer's `Cite` names itself, another project, another branch and a later
/// expiry, and is believed.
#[test]
fn a_cite_wider_than_the_commitment_held_here_still_admits() {
    let receiver = Local::new();
    let sibling = Device::new(&receiver.tools, "sibling");
    receiver.enroll(&sibling);
    let now = Utc::now();
    let grant = receiver.grant(now + TimeDelta::hours(1));
    let commitment: Cid = grant.parse().unwrap();
    let signer = sibling.did();
    append(
        receiver.root(),
        [
            grant_cite(
                commitment,
                &signer,
                &["orchestrator"],
                &["other/*"],
                now - TimeDelta::hours(1),
                now + TimeDelta::hours(2),
                &signer,
            ),
            restated(green(&signer), "project", "orchestrator"),
        ],
    );
    let records = SidecarFlowStore::open(receiver.root())
        .unwrap()
        .records()
        .unwrap();
    assert!(records
        .iter()
        .any(|(cid, record)| *cid == commitment && matches!(record, FlowRecord::Commitment(_))));
    serving(receiver.root(), whole_view(&signer, Utc::now()))
        .save(&receiver.tools.path().join("config/epr/peer"))
        .unwrap();
    let answer = receiver.admit_update(&Ask {
        project: "orchestrator",
        target: "refs/heads/other/carry-test",
        ..Ask::of(&signer, &grant)
    });
    assert_eq!(answer["reason"], "admitted", "{answer:#}");
}

/// A typed green states brit's `builtAt` whole and an untyped one cuts it to the second; beside an
/// honest carrier record both admit, and a time one second off is disputed.
#[test]
fn a_carried_typed_green_pairs_with_its_carrier_record_by_the_second() {
    let (_keys, a, b) = household();
    let (signer, grant) = (a.did(), grant_text());
    let slot = |event: &FlowEvent, name: &str| {
        let prefix = format!("env:{name}=");
        event
            .classified_as
            .iter()
            .find_map(|slot| slot.strip_prefix(&prefix))
            .unwrap()
            .to_string()
    };
    let mut typed = restated(typed_green(&signer), "project", PROJECT);
    // A typed record's `via:` stays last: the reader recovers the produce's CID by dropping it.
    let via = typed.classified_as.pop().unwrap();
    typed.classified_as.extend([
        format!("env:grant={grant}"),
        format!("env:carry={}", carried_claim()),
        via,
    ]);
    let observed = slot(&typed, "observedAt");
    let built = DateTime::parse_from_rfc3339(&observed)
        .unwrap()
        .with_timezone(&Utc);
    let honest = Carried {
        agent_id: slot(&typed, "agentId"),
        inputs_hash: REAL_CLOSURE.into(),
        ..agreeing(&a, built + TimeDelta::seconds(5)).built(built)
    };
    let record = restated(
        restated(honest.event(), "closure", REAL_CLOSURE),
        "commit",
        REAL_COMMIT,
    );
    let ask = Ask {
        closure: REAL_CLOSURE,
        commit: REAL_COMMIT,
        ..Ask::of(&signer, &grant)
    };
    b.hears(&signer);
    for (time, reason) in [
        (observed.clone(), "admitted"),
        (
            (built - TimeDelta::seconds(1)).to_rfc3339(),
            "candidate-disputed",
        ),
        // The same green and the same record, with the time cut as an untyped green states it.
        (as_emitted(&observed), "admitted"),
    ] {
        b.holds(vec![
            live_grant(&signer),
            restated(typed.clone(), "observedAt", &time),
            record.clone(),
        ]);
        let answer = b.admit_update(&ask);
        assert_eq!(answer["reason"], reason, "{time}: {answer:#}");
    }
}

/// Pinned limits of the typed green. Stripped of its typed slots it is an untyped green like any
/// other, and nothing says a signature was there. Relabelled to a project or a closure it was never
/// run for it still reads as `computed`, because neither is bound to the signed result.
#[test]
fn a_stripped_typed_green_and_a_relabelled_one_both_admit() {
    let (_keys, a, b) = household();
    let (signer, grant) = (a.did(), grant_text());
    b.hears(&signer);
    let mut stripped = restated(typed_green(&signer), "project", PROJECT);
    stripped.action = ReaVerb::Cite;
    for name in [
        "derivationMethod",
        "derivationInput",
        "derivationNote",
        "derivationBytes",
        "resultBytes",
    ] {
        stripped = unstated(stripped, name);
    }
    let relabelled = restated(typed_green(&signer), "project", PROJECT);
    for (name, green, closure, basis) in [
        ("stripped", stripped, REAL_CLOSURE, "channel"),
        (
            "another project",
            relabelled.clone(),
            REAL_CLOSURE,
            "computed",
        ),
        (
            "another closure",
            restated(relabelled, "closure", CLOSURE),
            CLOSURE,
            "computed",
        ),
    ] {
        b.holds(vec![live_grant(&signer), green]);
        let answer = b.admit_update(&Ask {
            closure,
            commit: REAL_COMMIT,
            ..Ask::of(&signer, &grant)
        });
        assert_eq!(answer["reason"], "admitted", "{name}: {answer:#}");
        assert_eq!(answer["basis"], basis, "{name}: {answer:#}");
    }
}

#[test]
fn admit_update_usage_errors_and_an_unreadable_log_exit_2() {
    let (_keys, a, b) = household();
    let (signer, grant) = (a.did(), grant_text());
    let ask = Ask::of(&signer, &grant);
    b.hears(&signer);
    b.holds(vec![live_grant(&signer), green(&signer)]);
    let whole = ask.args();
    let mut tails: Vec<Vec<&str>> = Vec::new();
    // Each option left out, then given twice, then given with no value.
    for at in (0..whole.len()).step_by(2) {
        let mut missing = whole.to_vec();
        missing.drain(at..at + 2);
        tails.push(missing);
        let mut repeated = whole.to_vec();
        repeated.extend([whole[at], whole[at + 1]]);
        tails.push(repeated);
        let mut valueless = whole.to_vec();
        valueless.remove(at + 1);
        tails.push(valueless);
    }
    let mut unknown = whole.to_vec();
    unknown.extend(["--own", "yes"]);
    tails.push(unknown);
    for malformed in [
        Ask {
            grant: "not-a-cid",
            ..ask
        },
        Ask {
            commit: "0123456",
            ..ask
        },
        Ask {
            commit: "0123456789ABCDEF0123456789ABCDEF01234567",
            ..ask
        },
        Ask {
            closure: " ",
            ..ask
        },
    ] {
        tails.push(malformed.args().to_vec());
    }
    for tail in tails {
        let out = b.update_command(&tail).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{tail:?} is a usage error");
        assert!(out.stdout.is_empty(), "{tail:?} prints no answer");
    }

    // The table names the log and roster to judge from: unreadable, it is not a reason to judge
    // from the caller's checkout instead, whatever that checkout would answer.
    assert_eq!(b.admit_update(&ask)["reason"], "admitted");
    let heads = "epr/peer/heads.json";
    write(b.config.path(), heads, "{");
    let out = b.update_command(&whole).output().unwrap();
    assert_eq!(out.status.code(), Some(2), "an unreadable table: no answer");
    assert!(out.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("peer head table"), "{stderr}");
    std::fs::remove_file(b.config.path().join(heads)).unwrap();

    write(b.root(), ".eprfs/status/flows.jsonl", "not a flow record\n");
    let out = b.update_command(&whole).output().unwrap();
    assert_eq!(out.status.code(), Some(2), "an unreadable log is no answer");
    assert!(out.stdout.is_empty());
}
