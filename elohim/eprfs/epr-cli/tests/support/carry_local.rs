//! A device that holds a carry grant it was given here: the covenant suite's brit contract
//! stand-in and berth stand-in, the real collective, a recorded `grantsCarry` clause and its
//! native Commitment, the recording session's bound envelope, and the measures the carry verbs
//! write. The same fixture `flow_carry_admit.rs` calls `Local`, for the claim-side suites of the
//! grant-bound watcher (C1 cut, packet C1-native).

use std::path::{Path, PathBuf};
use std::process::Command;

use chrono::{DateTime, Utc};
use cid::Cid;
use elohim_epr_cli::actor::witness;
use elohim_epr_cli::device_key::{DeviceKey, DEVICE_KEY_ENV};
use elohim_epr_rea::{
    atom_cid, AgentRef, FlowEvent, FlowRecord, FlowStore, Magnitude, ReaVerb, SidecarFlowStore,
};
use serde_json::{json, Value};
use tempfile::TempDir;

use super::wait_for_stub;

pub const SESSION: &str = "covenant-session";
pub const MATTHEW: &str = "human:matthew";
pub const PROJECT: &str = "eprfs";
pub const CLOSURE: &str = "abcdef";
pub const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";
pub const MISS_REF: &str = "refs/heads/self/carry-test";
pub const EXEC_ROOT: &str = "1123456789abcdef0123456789abcdef01234567";

// The covenant suite's brit contract stand-in (tests/covenant.rs `STUB`), with the `--version`
// arm the shared ETXTBSY retry probes before any test execs it.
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

/// The landing measure, the three carrier exception measures and their headline lenses, as the
/// repository registry declares them.
/// The watcher pass's stand-in: prints its argv, working directory and environment as one JSON
/// object, so a test sees exactly what `epr flow carry watch` exec'd.
const WATCH_STUB: &str = r#"#!/usr/bin/env python3
import json, os, sys
print(json.dumps({"argv": sys.argv[1:], "cwd": os.getcwd(), "env": dict(os.environ)}))
"#;

/// The smallest pool policy `epr peer intents` reads.
const POLICY: &str =
    r#"{"berth": {"channel": {"crosses": {"dev-berth-events@1": ["claim", "release"]}}}}"#;

const MEASURES: &str = "measures-version: 1
measures:
  - id: dev-landing
    version: 1
    family: landing
    unit: landings
    procedure: fixture landing events
    status: active
    default-authority: observation
  - id: carry-unanswered
    version: 1
    family: carry
    unit: carries
    procedure: fixture carry declined unanswered
    status: active
    default-authority: observation
  - id: carry-grant-expired
    version: 1
    family: carry
    unit: grants
    procedure: fixture grant expired with a covered miss waiting
    status: active
    default-authority: observation
  - id: carry-grant-unverified
    version: 1
    family: carry
    unit: grants
    procedure: fixture grant audit failure
    env-sensitivity: [check, clause_session]
    status: active
    default-authority: observation
lenses:
  - id: carry-unanswered-trigger
    version: 1
    binding: binding-local
    class: measure
    consumes: [carry-unanswered@1]
    context: session-headline
    headline: carry-unanswered
    compare: at-or-above
    hard: 1
    status: active
  - id: carry-grant-expired-trigger
    version: 1
    binding: binding-local
    class: measure
    consumes: [carry-grant-expired@1]
    context: session-headline
    headline: carry-grant-expired
    compare: at-or-above
    hard: 1
    status: active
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

pub fn write(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

pub struct Local {
    pub repo: TempDir,
    pub tools: TempDir,
    pub key_file: PathBuf,
    pub did: String,
}

/// What recording says of a grant that ended before it was recorded; nothing else is tried again.
const GRANT_ENDED: [&str; 2] = [
    "expired: grantsCarry validUntil is not in the future",
    "too long: grantsCarry validUntil must be at most 24 hours after validFrom",
];

impl Local {
    pub fn new() -> Self {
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
            include_str!("../../../../../.epr-meta/collective.json"),
        );
        write(
            root,
            ".eprfs/status/affiliations.jsonl",
            include_str!("../../../../../.eprfs/status/affiliations.jsonl"),
        );
        write(root, "README.md", "fixture\n");
        git(root, &["init", "-q"]);
        git(root, &["add", "-A"]);
        git(root, &["commit", "-q", "-m", "fixture"]);
        write(root, ".claude/epr-meta/measures.yaml", MEASURES);
        write(root, "genesis/agentic/pool-policy.json", POLICY);
        write(root, "genesis/agentic/bin/held-tool-watch", WATCH_STUB);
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

    pub fn root(&self) -> &Path {
        self.repo.path()
    }

    pub fn root_text(&self) -> String {
        self.root().to_string_lossy().into_owned()
    }

    pub fn command(&self, args: &[&str]) -> Command {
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
            .env("EPR_PROC_ROOT", self.tools.path().join("proc"))
            .current_dir(self.root())
            .env_remove("EPR_PEER_RELAY_URL")
            .env_remove("EPR_PEER_RELAYS")
            .env_remove("CLAUDE_CODE_SESSION_ID")
            .env_remove("CLAUDE_SESSION_ID")
            .env_remove("ELOHIM_SESSION_ID");
        command
    }

    /// Run `epr` with `args` and return its exit code, its stdout as JSON (`Null` when it is
    /// not JSON) and its stderr.
    pub fn run(&self, args: &[&str]) -> (i32, Value, String) {
        let out = self.command(args).output().expect("epr runs");
        (
            out.status.code().unwrap_or(-1),
            serde_json::from_slice(&out.stdout).unwrap_or(Value::Null),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    }

    pub fn ok(&self, args: &[&str]) -> Value {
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
        let root = self.root_text();
        let mut args = vec!["covenant", verb, "--repo", &root, "--session", SESSION];
        args.extend(extra);
        args.push("--json");
        self.ok(&args)
    }

    /// [`Self::grant`] for `project`, ending soon enough to wait for. The end is set just before the
    /// grant is recorded, and a host too loaded to record it in time gets a later one, so the outcome
    /// does not depend on the host's speed. Returns (end, clause CID, grant Commitment CID).
    pub fn grant_soon_over(&self, project: &str) -> (DateTime<Utc>, String, String) {
        self.affirm();
        for seconds in [3, 12, 48, 192] {
            let until = Utc::now() + chrono::TimeDelta::seconds(seconds);
            match self.record_grant(project, until) {
                Ok((clause, grant)) => {
                    self.bind_envelope();
                    self.stand(MATTHEW);
                    return (until, clause, grant);
                }
                Err(refusal) => assert!(
                    Utc::now() >= until && GRANT_ENDED.iter().any(|text| refusal.contains(text)),
                    "{refusal}"
                ),
            }
        }
        panic!("no grant was recorded before its own end");
    }

    /// Wait until a grant valid until `until` has ended.
    pub fn wait_past(until: DateTime<Utc>) {
        if let Ok(wait) = (until - Utc::now() + chrono::TimeDelta::seconds(1)).to_std() {
            std::thread::sleep(wait);
        }
    }

    /// Stand as the steward, affirm, record a grant valid until `until` for eprfs on `self/*`,
    /// and bind the recording session's envelope. Returns (clause CID, grant Commitment CID).
    pub fn grant(&self, until: DateTime<Utc>) -> (String, String) {
        let recorded = self.grant_unbound(until);
        self.bind_envelope();
        self.stand(MATTHEW);
        recorded
    }

    /// Stand this device on `human`'s roster and pin that roster's root, so its pinned-roster
    /// steward is `human` (review N-B2): a witness row, then `actor current --device`.
    pub fn stand(&self, human: &str) {
        witness(
            self.root(),
            human,
            "agent:orchestrator@claude-opus-5-5",
            "s1",
            "operator of this stewarded device; present in this session",
            false,
            &DeviceKey::load(&self.key_file).unwrap(),
        )
        .unwrap();
        let root = self.root_text();
        self.ok(&["actor", "current", "--device", "--root", &root, "--json"]);
    }

    /// Record the grant but leave the session's envelope unbound, so further clauses (a
    /// revocation) can still be recorded in that session; call [`Self::bind_envelope`] after.
    pub fn grant_unbound(&self, until: DateTime<Utc>) -> (String, String) {
        self.grant_unbound_for(PROJECT, until)
    }

    /// [`Self::grant_unbound`] for the gate project `project`.
    pub fn grant_unbound_for(&self, project: &str, until: DateTime<Utc>) -> (String, String) {
        self.affirm();
        self.record_grant(project, until).unwrap()
    }

    fn affirm(&self) {
        let root = self.root_text();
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
    }

    fn record_grant(
        &self,
        project: &str,
        until: DateTime<Utc>,
    ) -> Result<(String, String), String> {
        let (code, grant, stderr) = self.run(&[
            "covenant",
            "record",
            "--repo",
            &self.root_text(),
            "--session",
            SESSION,
            "--kind",
            "grantsCarry",
            "--party",
            MATTHEW,
            "--quote",
            "carry my self branches",
            "--valid-until",
            &until.to_rfc3339(),
            "--project",
            project,
            "--ref",
            "self/*",
            "--json",
        ]);
        if code != 0 {
            return Err(format!("grant until {until}: exit {code}: {grant}{stderr}"));
        }
        Ok((
            grant["cid"].as_str().unwrap().to_string(),
            grant["commitment"].as_str().unwrap().to_string(),
        ))
    }

    /// Record a revocation of `clause` in the still-unbound recording session.
    pub fn revoke(&self, clause: &str) {
        self.covenant(
            "record",
            &[
                "--kind",
                "revokesClause",
                "--party",
                MATTHEW,
                "--quote",
                "no longer",
                "--revokes",
                clause,
            ],
        );
    }

    pub fn bind_envelope(&self) {
        let did = self.did.clone();
        self.envelope(SESSION, &did, false);
    }

    /// Write session `session`'s envelope, bound to `device`, closed when `closed`.
    pub fn envelope(&self, session: &str, device: &str, closed: bool) {
        let sessions = self.tools.path().join("config/elohim/device/sessions");
        std::fs::create_dir_all(&sessions).unwrap();
        let now = Utc::now().to_rfc3339();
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
            "device": device,
            "steward": MATTHEW,
            "model": "fixture",
            "repository": self.root(),
            "berthStore": null,
            "openedAt": now,
            "closedAt": if closed { Value::String(now.clone()) } else { Value::Null },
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
        std::fs::write(sessions.join(".lock"), b"").unwrap();
    }

    /// Record this checkout as the store this device's peer serves, as `epr peer serve` does.
    pub fn serve(&self) {
        let table = eprfs_peer::HeadTable {
            store: Some(eprfs_peer::StorePlace {
                root: self.root().canonicalize().unwrap(),
                log: self.root().join(".eprfs/status/flows.jsonl"),
            }),
            ..eprfs_peer::HeadTable::default()
        };
        table
            .save(&self.tools.path().join("config/epr/peer"))
            .unwrap();
    }

    /// `epr flow intend --carry` under `grant`, for the miss `post_miss` returned.
    pub fn claim(
        &self,
        intent: &Cid,
        miss: &Cid,
        project: &str,
        grant: &str,
    ) -> (i32, Value, String) {
        let (intent, miss, root) = (intent.to_string(), miss.to_string(), self.root_text());
        self.run(&[
            "flow",
            "intend",
            "--carry",
            &intent,
            "--project",
            project,
            "--closure",
            CLOSURE,
            "--miss",
            &miss,
            "--valid-for",
            "600",
            "--grant",
            grant,
            "--exec-root",
            EXEC_ROOT,
            "--json",
            "--root",
            &root,
        ])
    }

    /// `epr flow intend --carry … --declined reason` under `grant`.
    pub fn decline(&self, intent: &Cid, miss: &Cid, grant: &str, reason: &str) -> Value {
        let (intent, miss, root) = (intent.to_string(), miss.to_string(), self.root_text());
        self.ok(&[
            "flow",
            "intend",
            "--carry",
            &intent,
            "--project",
            PROJECT,
            "--closure",
            CLOSURE,
            "--miss",
            &miss,
            "--grant",
            grant,
            "--declined",
            reason,
            "--json",
            "--root",
            &root,
        ])
    }

    /// `epr peer intents --json`, read from the served checkout.
    pub fn intents(&self) -> Value {
        self.ok(&["peer", "intents", "--json"])
    }

    pub fn records(&self) -> Vec<(Cid, FlowRecord)> {
        SidecarFlowStore::open(self.root())
            .unwrap()
            .records()
            .unwrap()
    }

    pub fn append(&self, event: FlowEvent) -> Cid {
        SidecarFlowStore::open(self.root())
            .unwrap()
            .append(FlowRecord::Event(event))
            .unwrap()
    }

    /// This device's own misses event for `project=closure` on `git_ref`, on a fresh intent of
    /// its own change (two intents of one change are one ask re-raised, and the newer settles the
    /// older). Returns (intent, misses event).
    pub fn post_miss(&self, project: &str, git_ref: &str) -> (Cid, Cid) {
        let intent = atom_cid(&format!("intent {project} {git_ref}")).unwrap();
        let change = change_for(&intent);
        let miss = self.append(event(
            intent,
            vec![
                "dev-landing:misses".into(),
                change.clone(),
                "reason:misses".into(),
                "measure:dev-landing@1".into(),
                "value:1".into(),
                format!("env:change={change}"),
                format!("env:commit={COMMIT}"),
                format!("env:ref={git_ref}"),
                format!("env:miss={project}={CLOSURE}"),
            ],
        ));
        (intent, miss)
    }
}

/// A Gerrit-shaped change id (`I` and 40 hex digits) that is distinct per intent.
fn change_for(intent: &Cid) -> String {
    let digits: String = intent
        .to_bytes()
        .iter()
        .rev()
        .take(20)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("I{digits}")
}

pub fn event(resource: Cid, classified_as: Vec<String>) -> FlowEvent {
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
        occurred_at: "2026-11-20T00:00:00Z".into(),
        classified_as,
    }
}
