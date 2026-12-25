//! `epr flow intend --carry` and `--carry-decision`, through the binary: the claim is written as a
//! native commitment plus one crossing `Cite` on the intent atom, a replay never moves its bound,
//! and a device standing alone always decides to run.
#![cfg(feature = "peer")]

use std::collections::BTreeSet;
use std::path::Path;
use std::process::{Command, Output};

use chrono::{DateTime, TimeDelta, Utc};
use cid::Cid;
use elohim_epr_rea::{
    AgentRef, Commitment, CommitmentState, FlowEvent, FlowRecord, FlowStore, Magnitude, ReaVerb,
    SidecarFlowStore,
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

#[path = "support/carry_local.rs"]
mod carry_local;
use carry_local::{Local, CLOSURE, COMMIT, EXEC_ROOT, MATTHEW, MISS_REF, PROJECT, SESSION};

const CHANGE: &str = "I0123456789abcdef0123456789abcdef01234567";
const TREE: &str = "0123456789abcdef0123456789abcdef01234567";
const BASE: &str = "1123456789abcdef0123456789abcdef01234567";

struct Fixture {
    root: TempDir,
    config: TempDir,
    proc_root: TempDir,
}

impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(root.path().join(".epr-meta")).unwrap();
        std::fs::write(
            root.path().join(".epr-meta/repository.yaml"),
            "version: 1\nagent: repo:test/landing\n",
        )
        .unwrap();
        run_git(root.path(), &["init"]);
        run_git(root.path(), &["config", "user.name", "Carry Test"]);
        run_git(root.path(), &["config", "user.email", "carry@example.test"]);
        std::fs::write(root.path().join("README.md"), "fixture\n").unwrap();
        run_git(
            root.path(),
            &["add", "README.md", ".epr-meta/repository.yaml"],
        );
        run_git(root.path(), &["commit", "-m", "fixture"]);
        std::fs::write(
            root.path().join("measures.yaml"),
            "measures:\n  - id: dev-landing\n    version: 1\n    unit: landings\n",
        )
        .unwrap();
        Self {
            root,
            config: tempfile::tempdir().unwrap(),
            proc_root: tempfile::tempdir().unwrap(),
        }
    }

    fn epr(&self, tail: &[&str]) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_epr"));
        command
            .args(["flow", "intend", "--root"])
            .arg(self.root.path())
            .arg("--json")
            .args(tail)
            .env("XDG_CONFIG_HOME", self.config.path())
            .env("XDG_CACHE_HOME", self.config.path().join("cache-home"))
            .env("EPR_PROC_ROOT", self.proc_root.path())
            .env("EPR_STORE", self.root.path().join(".eprfs"))
            .env(
                "ELOHIM_DEVICE_KEY_FILE",
                self.config.path().join("missing-device-key"),
            )
            .env_remove("EPR_PEER_RELAY_URL")
            .env_remove("EPR_PEER_RELAYS")
            .env_remove("CLAUDE_CODE_SESSION_ID")
            .env_remove("CLAUDE_SESSION_ID")
            .env_remove("ELOHIM_SESSION_ID");
        command.output().unwrap()
    }

    fn measures(&self) -> String {
        self.root.path().join("measures.yaml").display().to_string()
    }

    fn raise(&self) -> serde_json::Value {
        let measures = self.measures();
        success_json(self.epr(&[
            "--measures",
            &measures,
            "--change",
            CHANGE,
            "--tree",
            TREE,
            "--base",
            BASE,
            "--class",
            "low",
            "--closure",
            "eprfs=abcdef",
        ]))
    }

    /// Post this device's own misses event on `intent` for eprfs=abcdef, as the hand-over does,
    /// and return its CID.
    fn post_miss(&self, intent: &str) -> String {
        self.post_miss_for(intent, TREE, "refs/heads/self/carry-test")
    }

    fn post_miss_for(&self, intent: &str, commit: &str, git_ref: &str) -> String {
        let record = FlowRecord::Event(FlowEvent {
            action: ReaVerb::Cite,
            provider: AgentRef("human:test".to_string()),
            receiver: AgentRef("repo:test/landing".to_string()),
            resource: intent.parse().unwrap(),
            quantity: Magnitude::Count {
                value: 1.0,
                unit: "dev-landing".to_string(),
            },
            process: None,
            in_scope_of: intent.parse().unwrap(),
            fulfills: Vec::new(),
            satisfies: Vec::new(),
            occurred_at: "2026-11-23T00:00:00Z".to_string(),
            classified_as: vec![
                "dev-landing:misses".to_string(),
                CHANGE.to_string(),
                "reason:misses".to_string(),
                "measure:dev-landing@1".to_string(),
                "value:1".to_string(),
                format!("env:change={CHANGE}"),
                format!("env:commit={commit}"),
                format!("env:ref={git_ref}"),
                "env:miss=eprfs=abcdef".to_string(),
            ],
        });
        let mut store = SidecarFlowStore::open(self.root.path()).unwrap();
        store.append(record).unwrap().to_string()
    }

    fn carry(&self, intent: &str, miss: &str, valid_for: &str) -> Output {
        let measures = self.measures();
        self.epr(&[
            "--measures",
            &measures,
            "--carry",
            intent,
            "--project",
            "eprfs",
            "--closure",
            "abcdef",
            "--miss",
            miss,
            "--valid-for",
            valid_for,
        ])
    }

    fn release(&self, commitment: &str) -> Output {
        let measures = self.measures();
        self.epr(&["--measures", &measures, "--release-carry", commitment])
    }

    fn records(&self) -> Vec<(cid::Cid, FlowRecord)> {
        SidecarFlowStore::open(self.root.path())
            .unwrap()
            .records()
            .unwrap()
    }
}

fn run_git(root: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_string()
}

fn success_json(output: Output) -> serde_json::Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn a_carry_writes_a_commitment_and_one_crossing_cite_on_the_intent() {
    let fixture = Fixture::new();
    let raised = fixture.raise();
    let intent = raised["intent"].as_str().unwrap().to_string();
    let miss = fixture.post_miss(&intent);
    let before = fixture.records().len();

    let receipt = success_json(fixture.carry(&intent, &miss, "600"));
    assert_eq!(receipt["appended"], true);
    let records = fixture.records();
    assert_eq!(records.len(), before + 2, "one commitment and one event");

    let commitment = records
        .iter()
        .find_map(|(cid, record)| match record {
            FlowRecord::Commitment(c) if cid.to_string() == receipt["commitment"] => Some(c),
            _ => None,
        })
        .expect("the receipt's commitment is in the store");
    assert_eq!(commitment.action, ReaVerb::Produce);
    assert_eq!(commitment.state, CommitmentState::Active);
    assert_eq!(
        commitment
            .satisfies
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        vec![intent.clone()]
    );
    assert!(commitment.valid_until.is_some());

    let event = records
        .iter()
        .find_map(|(cid, record)| match record {
            FlowRecord::Event(e) if cid.to_string() == receipt["event"] => Some(e),
            _ => None,
        })
        .expect("the receipt's event is in the store");
    assert_eq!(event.action, ReaVerb::Cite);
    assert_eq!(event.resource.to_string(), intent);
    let slots = &event.classified_as;
    assert_eq!(slots[0], "dev-landing:carry");
    assert_eq!(slots[1], CHANGE);
    for expected in [
        "reason:carry".to_string(),
        "measure:dev-landing@1".to_string(),
        "value:1".to_string(),
        "env:project=eprfs".to_string(),
        "env:closure=abcdef".to_string(),
        format!("env:miss={miss}"),
        format!("env:commitment={}", receipt["commitment"].as_str().unwrap()),
        format!("env:valid_until={}", receipt["validUntil"]),
    ] {
        assert!(slots.contains(&expected), "missing {expected} in {slots:?}");
    }
    assert!(
        !slots.iter().any(|slot| slot.contains("Commitment")),
        "no serialized commitment rides the event"
    );
}

#[test]
fn a_replay_of_the_same_carry_appends_nothing_and_keeps_its_bound() {
    let fixture = Fixture::new();
    let raised = fixture.raise();
    let intent = raised["intent"].as_str().unwrap().to_string();
    let miss = fixture.post_miss(&intent);
    let first = success_json(fixture.carry(&intent, &miss, "600"));
    let count = fixture.records().len();
    let replay = success_json(fixture.carry(&intent, &miss, "7200"));
    assert_eq!(replay["appended"], false);
    assert_eq!(replay["validUntil"], first["validUntil"]);
    assert_eq!(replay["commitment"], first["commitment"]);
    assert_eq!(fixture.records().len(), count);
}

#[test]
fn a_release_ends_the_carry_at_once_and_a_second_release_is_refused() {
    let fixture = Fixture::new();
    let raised = fixture.raise();
    let intent = raised["intent"].as_str().unwrap().to_string();
    let miss = fixture.post_miss(&intent);
    let carry = success_json(fixture.carry(&intent, &miss, "600"));
    let before = fixture.records().len();

    let released = success_json(fixture.release(carry["commitment"].as_str().unwrap()));
    assert_eq!(released["commitment"], carry["commitment"]);
    assert_eq!(fixture.records().len(), before + 1, "one release event");
    let decision = success_json(fixture.epr(&[
        "--carry-decision",
        &intent,
        "--project",
        "eprfs",
        "--closure",
        "abcdef",
        "--role",
        "lander",
        "--max-wait-s",
        "600",
    ]));
    assert_eq!(decision["decision"], "run-here");

    let second = fixture.release(carry["commitment"].as_str().unwrap());
    assert!(!second.status.success());
    assert!(
        String::from_utf8_lossy(&second.stderr).contains("already released, settled, or lapsed")
    );
    assert_eq!(fixture.records().len(), before + 1);
}

#[test]
fn releasing_a_claim_this_device_did_not_make_is_refused() {
    let fixture = Fixture::new();
    let raised = fixture.raise();
    let intent = raised["intent"].as_str().unwrap().to_string();
    let miss = fixture.post_miss(&intent);
    let commitment = elohim_epr_rea::atom_cid(&"sibling-carry").unwrap();
    let record = FlowRecord::Event(FlowEvent {
        action: ReaVerb::Cite,
        provider: AgentRef("human:test".to_string()),
        receiver: AgentRef("repo:test/landing".to_string()),
        resource: intent.parse().unwrap(),
        quantity: Magnitude::Count {
            value: 1.0,
            unit: "dev-landing".to_string(),
        },
        process: None,
        in_scope_of: intent.parse().unwrap(),
        fulfills: Vec::new(),
        satisfies: Vec::new(),
        occurred_at: "2026-11-23T00:00:00Z".to_string(),
        classified_as: vec![
            "dev-landing:carry".to_string(),
            CHANGE.to_string(),
            "reason:carry".to_string(),
            "measure:dev-landing@1".to_string(),
            "value:1".to_string(),
            "env:at=1900000000.000".to_string(),
            "env:change=change".to_string(),
            "env:closure=abcdef".to_string(),
            format!("env:commitment={commitment}"),
            "env:dseq=1".to_string(),
            format!("env:miss={miss}"),
            "env:project=eprfs".to_string(),
            "env:valid_until=4102444800".to_string(),
            "via:did:key:z6MkSIBLING".to_string(),
        ],
    });
    SidecarFlowStore::open(fixture.root.path())
        .unwrap()
        .append(record)
        .unwrap();
    let before = fixture.records().len();

    let refused = fixture.release(&commitment.to_string());
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("was not made by this device"));
    assert_eq!(fixture.records().len(), before);
}

#[test]
fn a_carry_refuses_a_zero_bound_or_a_malformed_miss_before_any_append() {
    let fixture = Fixture::new();
    let raised = fixture.raise();
    let intent = raised["intent"].as_str().unwrap().to_string();
    let miss = fixture.post_miss(&intent);
    let count = fixture.records().len();
    assert!(!fixture.carry(&intent, &miss, "0").status.success());
    // Past the ceiling a claim is refused: it would hold other carriers off for longer than any gate.
    assert!(!fixture.carry(&intent, &miss, "90000").status.success());
    assert!(!fixture.carry(&intent, "not-a-cid", "60").status.success());
    assert!(!fixture.carry("not-a-cid", &miss, "60").status.success());
    // The raise event is no misses event: no open miss is named by it.
    let raise_event = raised["event"].as_str().unwrap().to_string();
    assert!(!fixture.carry(&intent, &raise_event, "60").status.success());
    assert_eq!(fixture.records().len(), count);
}

#[test]
fn a_carry_refuses_a_landed_miss_before_appending_any_record() {
    let fixture = Fixture::new();
    let raised = fixture.raise();
    let intent = raised["intent"].as_str().unwrap().to_string();
    let commit = run_git(fixture.root.path(), &["rev-parse", "HEAD"]);
    run_git(
        fixture.root.path(),
        &["update-ref", "refs/remotes/origin/dev", &commit],
    );
    let miss = fixture.post_miss_for(&intent, &commit, "refs/heads/dev");
    let count = fixture.records().len();

    let refused = fixture.carry(&intent, &miss, "600");

    assert!(!refused.status.success());
    assert!(
        String::from_utf8_lossy(&refused.stderr).contains(
            "the miss is settled: its commit is on the fetched origin/dev or origin/main"
        ),
        "{}",
        String::from_utf8_lossy(&refused.stderr)
    );
    assert_eq!(fixture.records().len(), count);
}

#[test]
fn a_carry_on_an_unknown_landing_still_appends_as_before() {
    let fixture = Fixture::new();
    let raised = fixture.raise();
    let intent = raised["intent"].as_str().unwrap().to_string();
    let miss = fixture.post_miss(&intent);
    let count = fixture.records().len();

    let receipt = success_json(fixture.carry(&intent, &miss, "600"));

    assert_eq!(receipt["appended"], true);
    assert_eq!(fixture.records().len(), count + 2);
}

#[test]
fn a_device_standing_alone_decides_to_run_in_both_roles() {
    let fixture = Fixture::new();
    let raised = fixture.raise();
    let intent = raised["intent"].as_str().unwrap().to_string();
    let miss = fixture.post_miss(&intent);
    success_json(fixture.carry(&intent, &miss, "600"));
    let ask = |role: &str| {
        success_json(fixture.epr(&[
            "--carry-decision",
            &intent,
            "--project",
            "eprfs",
            "--closure",
            "abcdef",
            "--role",
            role,
            "--max-wait-s",
            "600",
        ]))
    };
    assert_eq!(ask("carrier")["decision"], "run");
    assert_eq!(ask("lander")["decision"], "run-here");
    let bad = fixture.epr(&[
        "--carry-decision",
        &intent,
        "--project",
        "eprfs",
        "--closure",
        "abcdef",
        "--role",
        "steward",
    ]);
    assert!(!bad.status.success());
}

// ---------------------------------------------------------------------------------------------
// The grant-bound watcher's native verbs (C1 cut, packet C1-native)
// ---------------------------------------------------------------------------------------------

fn an_hour() -> DateTime<Utc> {
    Utc::now() + TimeDelta::hours(1)
}

fn env_slot<'a>(slots: &'a [String], key: &str) -> Option<&'a str> {
    let prefix = format!("env:{key}=");
    slots.iter().find_map(|slot| slot.strip_prefix(&prefix))
}

fn prefixed<'a>(slots: &'a [String], prefix: &str) -> Option<&'a str> {
    slots.iter().find_map(|slot| slot.strip_prefix(prefix))
}

fn event_of(f: &Local, cid: &Value) -> FlowEvent {
    let cid = cid.as_str().expect("a record CID");
    f.records()
        .into_iter()
        .find_map(|(id, record)| match record {
            FlowRecord::Event(event) if id.to_string() == cid => Some(event),
            _ => None,
        })
        .expect("the event is in the store")
}

fn commitment_of(f: &Local, cid: &Value) -> Commitment {
    let cid = cid.as_str().expect("a record CID");
    f.records()
        .into_iter()
        .find_map(|(id, record)| match record {
            FlowRecord::Commitment(commitment) if id.to_string() == cid => Some(commitment),
            _ => None,
        })
        .expect("the commitment is in the store")
}

/// The runner arm (ruling R4): no actor claim and no source, the steward of record in the
/// steward slot, and that steward as provider.
fn assert_runner_attributed(slots: &[String], provider: &str) {
    assert!(
        !slots
            .iter()
            .any(|slot| slot.starts_with("actor-claim:") || slot.starts_with("source:")),
        "{slots:?}"
    );
    let steward = prefixed(slots, "steward:").expect("the steward of record answers for the act");
    assert_eq!(provider, steward, "{slots:?}");
}

/// One closed refusal: exit 2, exactly one error line, led by its code, and nothing appended.
fn assert_refused(f: &Local, before: usize, out: (i32, Value, String), code: &str) {
    assert_eq!(out.0, 2, "{code}: {}", out.2);
    let lines: Vec<&str> = out
        .2
        .lines()
        .filter(|line| line.contains("invalid arguments"))
        .collect();
    assert_eq!(lines.len(), 1, "{}", out.2);
    assert!(
        lines[0].contains(&format!("invalid arguments: {code}: ")),
        "{code}: {}",
        out.2
    );
    assert_eq!(
        f.records().len(),
        before,
        "{code}: a refusal appends nothing"
    );
}

fn miss_row<'a>(intents: &'a Value, miss: &str) -> &'a Value {
    intents["misses"]
        .as_array()
        .expect("peer intents lists misses")
        .iter()
        .find(|row| row["event"] == miss)
        .unwrap_or_else(|| panic!("miss {miss} is listed: {intents:#}"))
}

#[test]
fn a_granted_claim_names_grant_runner_and_exec_root_and_leaves_the_actor_empty() {
    let f = Local::new();
    let (_, grant) = f.grant(an_hour());
    let (intent, miss) = f.post_miss(PROJECT, MISS_REF);

    let (code, receipt, stderr) = f.claim(&intent, &miss, PROJECT, &grant);
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(receipt["appended"], true);
    assert_eq!(receipt["grant"], grant.as_str());
    assert!(receipt.get("declined").is_none(), "{receipt:#}");

    let event = event_of(&f, &receipt["event"]);
    let slots = &event.classified_as;
    assert_eq!(slots[0], "dev-landing:carry");
    assert_eq!(env_slot(slots, "grant"), Some(grant.as_str()));
    assert_eq!(env_slot(slots, "runner"), Some(f.did.as_str()));
    assert_eq!(env_slot(slots, "exec_root"), Some(EXEC_ROOT));
    assert_runner_attributed(slots, &event.provider.0);

    let commitment = commitment_of(&f, &receipt["commitment"]);
    assert_eq!(commitment.state, CommitmentState::Active);
    assert_runner_attributed(
        &commitment.resource_spec.classified_as,
        &commitment.provider.0,
    );

    // A replay while the claim holds names the same grant and appends nothing.
    let (code, replay, stderr) = f.claim(&intent, &miss, PROJECT, &grant);
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(replay["appended"], false);
    assert_eq!(replay["commitment"], receipt["commitment"]);
    assert_eq!(replay["grant"], grant.as_str());

    // --exec-root is required beside --grant, must name a commit, and means nothing without it.
    let (other_intent, other_miss) = f.post_miss(PROJECT, "refs/heads/self/other");
    let (intent_text, miss_text, root) = (
        other_intent.to_string(),
        other_miss.to_string(),
        f.root_text(),
    );
    let base = [
        "flow",
        "intend",
        "--carry",
        &intent_text,
        "--project",
        PROJECT,
        "--closure",
        CLOSURE,
        "--miss",
        &miss_text,
        "--valid-for",
        "600",
        "--json",
        "--root",
        &root,
    ];
    let before = f.records().len();
    for extra in [
        vec!["--grant", grant.as_str()],
        vec!["--grant", grant.as_str(), "--exec-root", "ABC"],
        vec!["--exec-root", EXEC_ROOT],
    ] {
        let mut args = base.to_vec();
        args.extend(extra);
        let (code, _, stderr) = f.run(&args);
        assert_eq!(code, 2, "{args:?}: {stderr}");
        assert!(stderr.contains("exec-root"), "{stderr}");
    }
    assert_eq!(f.records().len(), before);
}

#[test]
fn a_granted_claim_ignores_an_inherited_session_env_and_runtime_ancestor() {
    let f = Local::new();
    let (_, grant) = f.grant(an_hour());
    let root = f.root_text();
    let claim_args = |intent: &str, miss: &str, granted: bool| {
        let mut args: Vec<String> = [
            "flow",
            "intend",
            "--carry",
            intent,
            "--project",
            PROJECT,
            "--closure",
            CLOSURE,
            "--miss",
            miss,
            "--valid-for",
            "600",
            "--json",
            "--root",
            &root,
        ]
        .map(str::to_string)
        .to_vec();
        if granted {
            args.extend(["--grant", &grant, "--exec-root", EXEC_ROOT].map(str::to_string));
        }
        args
    };
    let inherited = |args: &[String]| {
        let out = f
            .command(&[])
            .args(args)
            .env("CLAUDE_CODE_SESSION_ID", SESSION)
            .env("ELOHIM_SESSION_ID", SESSION)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice::<Value>(&out.stdout).unwrap()
    };

    // The same inherited session attributes an ungranted claim to its claimed actor ...
    let (intent, miss) = f.post_miss(PROJECT, "refs/heads/self/ungranted");
    let ungranted = inherited(&claim_args(&intent.to_string(), &miss.to_string(), false));
    let slots = event_of(&f, &ungranted["event"]).classified_as;
    assert!(
        slots.iter().any(|slot| slot.starts_with("actor-claim:")),
        "the contrast: a session-attributed claim carries its actor claim: {slots:?}"
    );

    // ... and is ignored by a granted one, which is the runner's act.
    let (intent, miss) = f.post_miss(PROJECT, MISS_REF);
    let args = claim_args(&intent.to_string(), &miss.to_string(), true);
    let granted = inherited(&args);
    let event = event_of(&f, &granted["event"]);
    assert_runner_attributed(&event.classified_as, &event.provider.0);
    assert_eq!(
        env_slot(&event.classified_as, "runner"),
        Some(f.did.as_str())
    );

    // Naming a session or an actor beside --grant is refused before anything is written.
    let before = f.records().len();
    for extra in [["--session", SESSION], ["--as", MATTHEW]] {
        let mut refused = args.clone();
        refused.extend(extra.map(str::to_string));
        let refs: Vec<&str> = refused.iter().map(String::as_str).collect();
        let (code, _, stderr) = f.run(&refs);
        assert_eq!(code, 2, "{stderr}");
        assert!(stderr.contains("refused beside --grant"), "{stderr}");
    }
    assert_eq!(f.records().len(), before);
}

#[test]
fn a_granted_claim_refuses_expired_revoked_voided_or_foreign_runner_grants() {
    // Expired: the grant ends while its miss is still open.
    let f = Local::new();
    let (_, grant) = f.grant(Utc::now() + TimeDelta::seconds(3));
    let (intent, miss) = f.post_miss(PROJECT, MISS_REF);
    std::thread::sleep(std::time::Duration::from_secs(4));
    let before = f.records().len();
    assert_refused(
        &f,
        before,
        f.claim(&intent, &miss, PROJECT, &grant),
        "expired",
    );

    // Revoked: the steward revoked the grant clause.
    let f = Local::new();
    let (clause, grant) = f.grant_unbound(an_hour());
    f.revoke(&clause);
    f.bind_envelope();
    let (intent, miss) = f.post_miss(PROJECT, MISS_REF);
    let before = f.records().len();
    assert_refused(
        &f,
        before,
        f.claim(&intent, &miss, PROJECT, &grant),
        "revoked",
    );

    // Taken back on another device: no clause here is revoked, and only its `grant-end` has folded.
    let f = Local::new();
    let (_, grant) = f.grant(an_hour());
    let now = Utc::now().timestamp();
    f.append(carry_local::event(
        grant.parse().unwrap(),
        vec![
            "dev-landing:grant-end".into(),
            String::new(),
            "reason:grant-end".into(),
            "measure:dev-landing@1".into(),
            format!("env:at={now}"),
            "via:did:key:third".into(),
        ],
    ));
    let (intent, miss) = f.post_miss(PROJECT, MISS_REF);
    let before = f.records().len();
    assert_refused(
        &f,
        before,
        f.claim(&intent, &miss, PROJECT, &grant),
        "revoked",
    );

    // Voided: a verifier recorded a void on the grant Commitment.
    let f = Local::new();
    let (_, grant) = f.grant(an_hour());
    f.append(carry_local::event(
        grant.parse().unwrap(),
        vec![
            "dev-landing:grant".into(),
            "reason:grant".into(),
            "measure:dev-landing@1".into(),
            "env:void=validUntil matches".into(),
            "env:voided_by=verifier-session".into(),
            format!("env:runner={}", f.did),
        ],
    ));
    let (intent, miss) = f.post_miss(PROJECT, MISS_REF);
    let before = f.records().len();
    assert_refused(
        &f,
        before,
        f.claim(&intent, &miss, PROJECT, &grant),
        "grant-unverified",
    );

    // Foreign runner: the grant names this device, and another device key presents it.
    let f = Local::new();
    let (_, grant) = f.grant(an_hour());
    let (intent, miss) = f.post_miss(PROJECT, MISS_REF);
    let other = f.tools.path().join("other-device.seed");
    elohim_epr_cli::device_key::DeviceKey::load_or_generate(&other).unwrap();
    let (intent, miss, root) = (intent.to_string(), miss.to_string(), f.root_text());
    let before = f.records().len();
    let out = f
        .command(&[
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
            "--valid-for",
            "600",
            "--grant",
            &grant,
            "--exec-root",
            EXEC_ROOT,
            "--json",
            "--root",
            &root,
        ])
        .env(elohim_epr_cli::device_key::DEVICE_KEY_ENV, &other)
        .output()
        .unwrap();
    assert_refused(
        &f,
        before,
        (
            out.status.code().unwrap_or(-1),
            Value::Null,
            String::from_utf8_lossy(&out.stderr).into_owned(),
        ),
        "runner-mismatch",
    );
}

#[test]
fn a_granted_claim_refuses_a_project_or_branch_outside_the_grant() {
    let f = Local::new();
    let (_, grant) = f.grant(an_hour());
    let (intent, miss) = f.post_miss("other", MISS_REF);
    let before = f.records().len();
    assert_refused(
        &f,
        before,
        f.claim(&intent, &miss, "other", &grant),
        "project-outside-grant",
    );
    for branch in ["refs/heads/feature/x", "refs/heads/main", "refs/heads/dev"] {
        let (intent, miss) = f.post_miss(PROJECT, branch);
        let before = f.records().len();
        assert_refused(
            &f,
            before,
            f.claim(&intent, &miss, PROJECT, &grant),
            "ref-outside-grant",
        );
    }
}

#[test]
fn a_declined_claim_lapses_at_its_own_time_and_is_never_live() {
    let f = Local::new();
    let (_, grant) = f.grant(an_hour());
    f.serve();
    let (intent, miss) = f.post_miss(PROJECT, MISS_REF);
    let from = u64::try_from(Utc::now().timestamp()).unwrap();
    let receipt = f.decline(&intent, &miss, &grant, "unanswered");
    let to = u64::try_from(Utc::now().timestamp()).unwrap();
    assert_eq!(receipt["appended"], true);
    assert_eq!(receipt["declined"], "unanswered");
    assert_eq!(receipt["grant"], grant.as_str());
    let valid_until = receipt["validUntil"].as_u64().unwrap();
    assert!((from..=to).contains(&valid_until), "{receipt:#}");

    let event = event_of(&f, &receipt["event"]);
    let slots = &event.classified_as;
    assert_eq!(slots[0], "dev-landing:carry");
    assert_eq!(env_slot(slots, "declined"), Some("unanswered"));
    assert_eq!(
        env_slot(slots, "valid_until"),
        Some(valid_until.to_string().as_str())
    );
    assert_eq!(env_slot(slots, "runner"), Some(f.did.as_str()));
    assert_eq!(env_slot(slots, "exec_root"), None);
    assert_runner_attributed(slots, &event.provider.0);
    let commitment = commitment_of(&f, &receipt["commitment"]);
    assert_eq!(commitment.state, CommitmentState::Revoked);
    assert_eq!(
        commitment.resource_spec.classified_as[0],
        "dev-landing:carry-declined"
    );
    assert_eq!(commitment.valid_from, commitment.valid_until);

    // No reader counts it as holding the miss.
    let intents = f.intents();
    assert_eq!(
        miss_row(&intents, &miss.to_string())["carriedBy"],
        json!([])
    );

    // A decline holds nothing: a granted claim on the same miss is a fresh claim, not a replay.
    let (code, claim, stderr) = f.claim(&intent, &miss, PROJECT, &grant);
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(claim["appended"], true);
    assert_ne!(claim["commitment"], receipt["commitment"]);

    // A decline names no bound and no execution root, and an unknown reason is refused.
    let (intent_text, miss_text, root) = (intent.to_string(), miss.to_string(), f.root_text());
    let before = f.records().len();
    for extra in [
        vec!["--declined", "unanswered", "--valid-for", "60"],
        vec!["--declined", "unanswered", "--exec-root", EXEC_ROOT],
        vec!["--declined", "bored"],
    ] {
        let mut args = vec![
            "flow",
            "intend",
            "--carry",
            &intent_text,
            "--project",
            PROJECT,
            "--closure",
            CLOSURE,
            "--miss",
            &miss_text,
            "--grant",
            &grant,
            "--json",
            "--root",
            &root,
        ];
        args.extend(extra);
        let (code, _, stderr) = f.run(&args);
        assert_eq!(code, 2, "{args:?}: {stderr}");
    }
    assert_eq!(f.records().len(), before);
}

/// A `gate-verdict@1` this device recorded for eprfs at the fixture commit, naming no grant.
fn ordinary_verdict(f: &Local) {
    f.append(carry_local::event(
        elohim_epr_rea::atom_cid(&"an ordinary verdict".to_string()).unwrap(),
        vec![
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
            "env:observedAt=2026-11-28T10:00:00Z".into(),
        ],
    ));
}

fn admit_own(f: &Local) -> Value {
    let root = f.root_text();
    let (code, answer, stderr) = f.run(&[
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
    ]);
    assert!(code == 0 || code == 1, "{stderr}");
    answer
}

#[test]
fn a_declined_claim_does_not_count_as_a_carry_for_admission() {
    let f = Local::new();
    let (_, grant) = f.grant(an_hour());
    let (intent, miss) = f.post_miss(PROJECT, MISS_REF);
    f.decline(&intent, &miss, &grant, "unanswered");
    ordinary_verdict(&f);
    // Ruling R1: the device declined, then ran the gate for itself.
    let answer = admit_own(&f);
    assert_eq!(answer["admit"], true, "{answer:#}");
    assert_eq!(answer["reason"], "own-device", "{answer:#}");

    // The contrast: an undeclined claim of the same commit makes the verdict a carried one,
    // which must name its grant. (A verdict settles its miss, so this runs on a second device.)
    let f = Local::new();
    let (_, grant) = f.grant(an_hour());
    let (intent, miss) = f.post_miss(PROJECT, MISS_REF);
    let (code, _, stderr) = f.claim(&intent, &miss, PROJECT, &grant);
    assert_eq!(code, 0, "{stderr}");
    ordinary_verdict(&f);
    let answer = admit_own(&f);
    assert_eq!(answer["admit"], false, "{answer:#}");
    assert_eq!(answer["reason"], "carried-without-grant", "{answer:#}");
}

#[test]
fn a_capacity_decline_may_name_what_was_missing_in_a_closed_form() {
    let f = Local::new();
    let (_, grant) = f.grant(an_hour());
    f.serve();
    let (intent, miss) = f.post_miss(PROJECT, MISS_REF);
    let decline = |reason: Option<&str>, missing: &str| {
        let mut extra = vec!["--grant", grant.as_str()];
        extra.extend(
            reason
                .map(|reason| ["--declined", reason])
                .into_iter()
                .flatten(),
        );
        extra.extend(["--missing", missing]);
        carry_args(&f, &intent, &miss, "600", &extra)
            .into_iter()
            .filter(|arg| reason.is_none() || (arg != "--valid-for" && arg != "600"))
            .collect::<Vec<_>>()
    };
    let before = f.records().len();
    let longest = format!("household-peer-{}", "a".repeat(33));
    for (reason, missing) in [
        (Some("capacity"), "household"),
        (Some("capacity"), "household-peer-"),
        (Some("capacity"), "household-peer-James"),
        (Some("capacity"), "household-peer-james now"),
        (Some("capacity"), "household-peer-../james"),
        (Some("capacity"), longest.as_str()),
        (Some("capacity"), "mesh"),
        (Some("capacity"), "mesh-held-by-me"),
        (Some("stopped"), "mesh-wanted"),
        (Some("unanswered"), "household-fixture"),
        (None, "household-fixture"),
    ] {
        assert_refused(
            &f,
            before,
            run_args(&f, &decline(reason, missing)),
            "missing-token",
        );
    }
    let (code, receipt, stderr) = run_args(&f, &decline(Some("capacity"), "household-peer-james"));
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(receipt["declined"], "capacity");
    assert_eq!(receipt["missing"], "household-peer-james");
    let event = event_of(&f, &receipt["event"]);
    assert_eq!(
        env_slot(&event.classified_as, "missing"),
        Some("household-peer-james")
    );
    // The first answer stands, and a replay says what that one named.
    let (code, again, stderr) = run_args(&f, &decline(Some("capacity"), "household-fixture"));
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(again["appended"], false);
    assert_eq!(again["missing"], "household-peer-james");
    for word in [
        "household-changed",
        "household-unreadable",
        "mesh-held",
        "mesh-wanted",
    ] {
        let (intent, miss) = f.post_miss(PROJECT, &format!("refs/heads/self/{word}"));
        let mut args = carry_args(
            &f,
            &intent,
            &miss,
            "600",
            &[
                "--grant",
                &grant,
                "--declined",
                "capacity",
                "--missing",
                word,
            ],
        );
        args.retain(|arg| arg != "--valid-for" && arg != "600");
        let (code, receipt, stderr) = run_args(&f, &args);
        assert_eq!(code, 0, "{stderr}");
        assert_eq!(receipt["missing"], word);
    }
    // A decline that names nothing missing is written as before.
    let (intent, miss) = f.post_miss(PROJECT, "refs/heads/self/other");
    let plain = f.decline(&intent, &miss, &grant, "capacity");
    assert_eq!(plain.get("missing"), None);
    let event = event_of(&f, &plain["event"]);
    assert_eq!(env_slot(&event.classified_as, "missing"), None);
}

#[test]
fn a_decline_releases_this_devices_live_claim_in_the_same_batch() {
    let f = Local::new();
    let (_, grant) = f.grant(an_hour());
    f.serve();
    let (intent, miss) = f.post_miss(PROJECT, MISS_REF);
    let (code, claim, stderr) = f.claim(&intent, &miss, PROJECT, &grant);
    assert_eq!(code, 0, "{stderr}");
    let intents = f.intents();
    let carried = miss_row(&intents, &miss.to_string())["carriedBy"]
        .as_array()
        .unwrap();
    assert_eq!(carried.len(), 1);
    // The carry-watch settles two devices' claims on one miss by it.
    assert_eq!(carried[0]["commitment"], claim["commitment"]);
    let before = f.records().len();

    let declined = f.decline(&intent, &miss, &grant, "capacity");
    let records = f.records();
    let batch: Vec<&FlowRecord> = records[before..].iter().map(|(_, record)| record).collect();
    assert_eq!(
        batch.len(),
        3,
        "release, declined Commitment, declined event"
    );
    let FlowRecord::Event(release) = batch[0] else {
        panic!("the release comes first: {:?}", batch[0]);
    };
    assert_eq!(env_slot(&release.classified_as, "release"), Some("1"));
    assert_eq!(
        env_slot(&release.classified_as, "commitment"),
        claim["commitment"].as_str()
    );
    assert_eq!(
        env_slot(&release.classified_as, "grant"),
        Some(grant.as_str())
    );
    assert!(matches!(batch[1], FlowRecord::Commitment(_)));
    let FlowRecord::Event(decline) = batch[2] else {
        panic!("the decline comes last: {:?}", batch[2]);
    };
    assert_eq!(
        records[before + 2].0.to_string(),
        declined["event"].as_str().unwrap()
    );
    let dseq = |event: &FlowEvent| -> u64 {
        env_slot(&event.classified_as, "dseq")
            .unwrap()
            .parse()
            .unwrap()
    };
    assert_eq!(dseq(decline), dseq(release) + 1);
    assert_eq!(
        miss_row(&f.intents(), &miss.to_string())["carriedBy"],
        json!([])
    );

    // The released claim cannot be released again.
    let (commitment, root) = (claim["commitment"].as_str().unwrap(), f.root_text());
    let (code, _, _) = f.run(&[
        "flow",
        "intend",
        "--release-carry",
        commitment,
        "--grant",
        &grant,
        "--json",
        "--root",
        &root,
    ]);
    assert_eq!(code, 2);
}

#[test]
fn a_second_decline_for_one_miss_and_grant_appends_nothing() {
    let f = Local::new();
    let (clause, grant) = f.grant(an_hour());
    let (intent, miss) = f.post_miss(PROJECT, MISS_REF);
    let first = f.decline(&intent, &miss, &grant, "unanswered");
    let before = f.records().len();
    let second = f.decline(&intent, &miss, &grant, "stopped");
    assert_eq!(second["appended"], false);
    assert_eq!(second["commitment"], first["commitment"]);
    assert_eq!(second["event"], first["event"]);
    assert_eq!(second["declined"], "unanswered", "the first decline stands");
    assert_eq!(f.records().len(), before);

    // A decline applies no grant check, so any content identifier names its grant, and a
    // different grant is a different decline.
    let other = f.decline(&intent, &miss, &clause, "grant");
    assert_eq!(other["appended"], true);
    assert_eq!(other["grant"], clause.as_str());
    let root = f.root_text();
    let (intent_text, miss_text) = (intent.to_string(), miss.to_string());
    let (code, _, stderr) = f.run(&[
        "flow",
        "intend",
        "--carry",
        &intent_text,
        "--project",
        PROJECT,
        "--closure",
        CLOSURE,
        "--miss",
        &miss_text,
        "--grant",
        "not-a-cid",
        "--declined",
        "grant",
        "--json",
        "--root",
        &root,
    ]);
    assert_eq!(code, 2, "{stderr}");
}

#[test]
fn peer_intents_lists_this_devices_declines_per_miss() {
    let f = Local::new();
    let (_, grant) = f.grant(an_hour());
    f.serve();
    let (intent, miss) = f.post_miss(PROJECT, MISS_REF);
    let (_, quiet) = f.post_miss(PROJECT, "refs/heads/self/quiet");
    let declined = f.decline(&intent, &miss, &grant, "unanswered");

    // A sibling's decline of the same miss is its own business.
    let mut sibling = event_of(&f, &declined["event"]);
    for slot in &mut sibling.classified_as {
        if slot.starts_with("env:grant=") {
            *slot = format!(
                "env:grant={}",
                elohim_epr_rea::atom_cid(&"theirs".to_string()).unwrap()
            );
        }
    }
    sibling
        .classified_as
        .push("via:did:key:z6MkSiblingDeviceThatDeclined".into());
    f.append(sibling);

    let intents = f.intents();
    let row = miss_row(&intents, &miss.to_string());
    let listed = row["declined"].as_array().unwrap();
    assert_eq!(listed.len(), 1, "{row:#}");
    assert_eq!(listed[0]["grant"], grant.as_str());
    assert_eq!(listed[0]["reason"], "unanswered");
    let at = DateTime::parse_from_rfc3339(listed[0]["at"].as_str().unwrap()).unwrap();
    assert_eq!(
        u64::try_from(at.timestamp()).unwrap(),
        declined["validUntil"].as_u64().unwrap()
    );
    assert_eq!(
        miss_row(&intents, &quiet.to_string())["declined"],
        json!([])
    );
}

/// One misses event posts every project of its intent, so a decline is one gate's: declining
/// project B after project A of the same event under the same grant records B, each reads back
/// on its own miss, a second decline of A appends nothing, and another grant is its own decline.
#[test]
fn declines_of_two_projects_in_one_miss_event_are_each_recorded() {
    const OTHER: &str = "elohim-storage";
    const OTHER_CLOSURE: &str = "fedcba";
    let f = Local::new();
    let (clause, grant) = f.grant(an_hour());
    f.serve();
    let intent = elohim_epr_rea::atom_cid(&"intent of two gates".to_string()).unwrap();
    let change = format!("I{}", "ab".repeat(20));
    let miss = f.append(carry_local::event(
        intent,
        vec![
            "dev-landing:misses".into(),
            change.clone(),
            "reason:misses".into(),
            "measure:dev-landing@1".into(),
            "value:1".into(),
            format!("env:change={change}"),
            format!("env:commit={COMMIT}"),
            format!("env:ref={MISS_REF}"),
            format!("env:miss={PROJECT}={CLOSURE},{OTHER}={OTHER_CLOSURE}"),
        ],
    ));
    let (intent_text, miss_text, root) = (intent.to_string(), miss.to_string(), f.root_text());
    let decline = |project: &str, closure: &str, grant: &str, reason: &str| {
        f.ok(&[
            "flow",
            "intend",
            "--carry",
            &intent_text,
            "--project",
            project,
            "--closure",
            closure,
            "--miss",
            &miss_text,
            "--grant",
            grant,
            "--declined",
            reason,
            "--json",
            "--root",
            &root,
        ])
    };
    let a = decline(PROJECT, CLOSURE, &grant, "unanswered");
    assert_eq!(a["appended"], true, "{a:#}");
    let b = decline(OTHER, OTHER_CLOSURE, &grant, "stopped");
    assert_eq!(
        b["appended"], true,
        "B is its own decline, not A's receipt: {b:#}"
    );
    assert_eq!(b["project"], OTHER, "{b:#}");
    assert_eq!(b["closure"], OTHER_CLOSURE, "{b:#}");
    assert_ne!(b["event"], a["event"], "{b:#}");

    let intents = f.intents();
    let row = |project: &str| {
        intents["misses"]
            .as_array()
            .expect("peer intents lists misses")
            .iter()
            .find(|row| row["event"] == miss_text.as_str() && row["project"] == project)
            .unwrap_or_else(|| panic!("{project} on {miss_text} is listed: {intents:#}"))
            .clone()
    };
    for (project, reason) in [(PROJECT, "unanswered"), (OTHER, "stopped")] {
        let listed = row(project)["declined"].clone();
        assert_eq!(
            listed,
            json!([{"grant": grant, "reason": reason, "at": listed[0]["at"]}]),
            "{project}"
        );
    }

    // A second decline of A under the same grant is still the first.
    let before = f.records().len();
    let again = decline(PROJECT, CLOSURE, &grant, "stopped");
    assert_eq!(again["appended"], false);
    assert_eq!(again["event"], a["event"]);
    assert_eq!(again["declined"], "unanswered");
    assert_eq!(f.records().len(), before);
    // Another grant is its own decline of A.
    let other = decline(PROJECT, CLOSURE, &clause, "grant");
    assert_eq!(other["appended"], true);
    assert_eq!(other["grant"], clause.as_str());
}

#[test]
fn answerer_accepts_a_live_claimed_session_and_names_each_refusal() {
    let f = Local::new();
    f.grant(an_hour());
    let root = f.root_text();
    let answer = |f: &Local, session: &str| {
        let (code, value, stderr) = f.run(&[
            "flow",
            "carry",
            "answerer",
            "--session",
            session,
            "--json",
            "--root",
            &root,
        ]);
        assert_eq!(value["session"], session, "{stderr}");
        (code, value)
    };
    let (code, value) = answer(&f, SESSION);
    assert_eq!(code, 0, "{value:#}");
    assert_eq!(
        value,
        json!({"session": SESSION, "eligible": true, "reason": null})
    );

    f.envelope(
        "foreign-session",
        "did:key:z6MkAnotherDeviceEntirely",
        false,
    );
    f.envelope("closed-session", &f.did, true);
    f.envelope("unclaimed-session", &f.did, false);
    for (session, reason) in [
        ("not a session!", "session-invalid"),
        ("absent-session", "envelope-absent"),
        ("foreign-session", "other-device"),
        ("closed-session", "not-live"),
        ("unclaimed-session", "no-actor-claim"),
    ] {
        let (code, value) = answer(&f, session);
        assert_eq!(code, 1, "{session}: {value:#}");
        assert_eq!(value["eligible"], false, "{session}");
        assert_eq!(value["reason"], reason, "{session}: {value:#}");
    }

    // A checkout where no session ever claimed an actor has no actor sidecar.
    let bare = Local::new();
    bare.bind_envelope();
    let bare_root = bare.root_text();
    let (code, value, stderr) = bare.run(&[
        "flow",
        "carry",
        "answerer",
        "--session",
        SESSION,
        "--json",
        "--root",
        &bare_root,
    ]);
    assert_eq!(code, 1, "{stderr}");
    assert_eq!(value["reason"], "actor-sidecar-absent");

    let (code, _, _) = f.run(&["flow", "carry", "answerer", "--json", "--root", &root]);
    assert_eq!(code, 2, "a usage error");
}

#[test]
fn carry_observe_is_runner_attributed_once_per_subject_and_feeds_the_headline() {
    let f = Local::new();
    let (_, grant) = f.grant(an_hour());
    let (_, miss) = f.post_miss(PROJECT, MISS_REF);
    let (miss, root) = (miss.to_string(), f.root_text());
    let observe = |measure: &str, subject: &str| {
        f.run(&[
            "flow",
            "carry",
            "observe",
            "--measure",
            measure,
            "--grant",
            &grant,
            "--subject",
            subject,
            "--json",
            "--root",
            &root,
        ])
    };

    let (code, first, stderr) = observe("carry-unanswered@1", &miss);
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(first["written"], true);
    assert_eq!(first["runner"], f.did.as_str());
    let before = f.records().len();
    let (code, again, stderr) = observe("carry-unanswered@1", &miss);
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(again["written"], false);
    assert_eq!(again["record"], first["record"]);
    assert_eq!(f.records().len(), before);

    let event = event_of(&f, &first["record"]);
    let slots = &event.classified_as;
    assert!(
        slots
            .iter()
            .any(|slot| slot == "measure:carry-unanswered@1"),
        "{slots:?}"
    );
    assert_eq!(slots[1], miss);
    assert_eq!(env_slot(slots, "grant"), Some(grant.as_str()));
    assert_eq!(env_slot(slots, "runner"), Some(f.did.as_str()));
    assert_runner_attributed(slots, &event.provider.0);

    let (code, expired, stderr) = observe("carry-grant-expired@1", &grant);
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(expired["written"], true);
    let (code, _, _) = observe("dev-landing@1", &miss);
    assert_eq!(
        code, 2,
        "only the two carrier exception measures are written"
    );

    let out = f
        .command(&["flow", "report", "--headline", "--root", &root])
        .output()
        .unwrap();
    let headline = String::from_utf8_lossy(&out.stdout);
    for name in ["carry-unanswered", "carry-grant-expired"] {
        let line = headline
            .lines()
            .find(|line| line.contains(name))
            .unwrap_or_else(|| panic!("{name} on the headline: {headline}"));
        assert!(line.contains('1'), "{name}: {line}");
    }
}

/// What the test's caller sets `PYTHONNOUSERSITE` to: a value no interpreter wrapper uses, so a
/// leak of the caller's variable is told apart from a wrapper exporting its own.
const CALLERS_NOUSERSITE: &str = "set-by-the-caller-of-carry-watch";

#[test]
fn carry_watch_execs_the_pass_with_no_session_or_git_variables() {
    let f = Local::new();
    let (_, grant) = f.grant(an_hour());
    let elsewhere = TempDir::new().unwrap();
    let watch = |f: &Local| {
        f.command(&["flow", "carry", "watch", "--grant", &grant, "--every", "60"])
            .current_dir(elsewhere.path())
            .env("ELOHIM_SESSION_ID", "s")
            .env("ELOHIM_SESSION_OWNER_PID", "1")
            .env("CLAUDE_CODE_SESSION_ID", "s")
            .env("CLAUDE_SESSION_ID", "s")
            .env("CODEX_SESSION_ID", "s")
            .env("CODEX_THREAD_ID", "t")
            .env("ELOHIM_SHIFT_BERTH_SESSION", "s")
            .env("EPR_BIN", "/nowhere/epr")
            .env("BRIT_PIN_BIN", "/nowhere/brit")
            .env("GIT_DIR", "/nowhere/.git")
            .env("GIT_INDEX_FILE", "/nowhere/index")
            .env("PYTHONPATH", "/nowhere/python")
            .env("PYTHONNOUSERSITE", CALLERS_NOUSERSITE)
            .env("NODE_OPTIONS", "--require /nowhere/hook.js")
            .env("JUST_UNSTABLE", "1")
            .env("CARRY_WATCH_UNDECLARED", "1")
            .env("HOME", "/home/watcher")
            .env("PATH", std::env::var("PATH").unwrap())
            .env("CARGO_HOME", "/cargo")
            .env("RUSTUP_HOME", "/rustup")
            .env("CARGO_TARGET_POOL_ROOT", "/pool")
            .output()
            .unwrap()
    };
    let out = watch(&f);
    assert_eq!(out.status.code(), Some(2), "no served checkout yet");
    assert!(String::from_utf8_lossy(&out.stderr).contains("served flow store"));

    f.serve();
    let out = watch(&f);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let ran: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        ran["argv"],
        json!(["carry-watch", "--grant", grant, "--every", "60"])
    );
    assert_eq!(
        ran["cwd"],
        f.root().canonicalize().unwrap().to_string_lossy().as_ref()
    );
    // Ruling R10: a keep list. Only the declared names reach the pass, plus the bytecode switch
    // the exec sets. Two names the interpreter may add itself, after the exec: `LC_CTYPE`
    // (PEP 538 locale coercion) and `PYTHONNOUSERSITE`, which a wrapped `python3` exports before
    // it runs the real one (the eprfs pipeline's interpreter does; elohim-eprfs/dev #295 failed
    // on it). The caller's own value of that name must still be dropped, which the value check
    // below pins: the wrapper's value may arrive, the caller's may not.
    let env = ran["env"].as_object().unwrap();
    assert_ne!(
        env.get("PYTHONNOUSERSITE").and_then(Value::as_str),
        Some(CALLERS_NOUSERSITE),
        "the caller's PYTHONNOUSERSITE reached the watcher pass"
    );
    for name in env.keys() {
        if name == "PYTHONNOUSERSITE" {
            continue;
        }
        assert!(
            [
                "HOME",
                "PATH",
                "CARGO_HOME",
                "RUSTUP_HOME",
                "CARGO_TARGET_POOL_ROOT",
                "PYTHONDONTWRITEBYTECODE",
                "LC_CTYPE",
            ]
            .contains(&name.as_str())
                || name.starts_with("XDG_"),
            "{name} reached the watcher pass"
        );
    }
    assert_eq!(env["PYTHONDONTWRITEBYTECODE"], "1");
    for dropped in [
        "PYTHONPATH",
        "NODE_OPTIONS",
        "JUST_UNSTABLE",
        "GIT_DIR",
        "GIT_INDEX_FILE",
        "BRIT_PIN_BIN",
        "ELOHIM_SHIFT_BERTH_SESSION",
        "CARRY_WATCH_UNDECLARED",
        "ELOHIM_SESSION_ID",
        "ELOHIM_SESSION_OWNER_PID",
        "CLAUDE_CODE_SESSION_ID",
        "CLAUDE_SESSION_ID",
        "CODEX_SESSION_ID",
        "CODEX_THREAD_ID",
        "EPR_BIN",
    ] {
        assert!(
            !env.contains_key(dropped),
            "{dropped} reached the watcher pass"
        );
    }
    for (kept, value) in [
        ("HOME", "/home/watcher"),
        ("CARGO_HOME", "/cargo"),
        ("RUSTUP_HOME", "/rustup"),
        ("CARGO_TARGET_POOL_ROOT", "/pool"),
    ] {
        assert_eq!(env[kept], value, "{kept}");
    }
    assert!(env.contains_key("PATH"));
    assert_eq!(
        env["XDG_CONFIG_HOME"],
        f.tools.path().join("config").to_string_lossy().as_ref()
    );
}

#[test]
fn the_watchers_argv_fixture_parses_under_every_new_flag() {
    let cases: Value =
        serde_json::from_str(include_str!("fixtures/carry-watch-argv.json")).unwrap();
    let f = Local::new();
    let (_, grant) = f.grant(an_hour());
    f.serve();
    let (intent, miss) = f.post_miss(PROJECT, MISS_REF);
    let (second_intent, second_miss) = f.post_miss(PROJECT, "refs/heads/self/second");
    let (third_intent, third_miss) = f.post_miss(PROJECT, "refs/heads/self/third");
    let (intent, miss, root) = (intent.to_string(), miss.to_string(), f.root_text());
    let mut claim = String::new();
    let mut contracts = BTreeSet::new();
    for case in cases.as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        contracts.insert(case["contract"].as_str().unwrap().to_string());
        if case["contract"] == "launch" {
            // Not an epr argv: the watcher's launch argv, held to run_watch's by the code-root test.
            continue;
        }
        // One carrier record per claim: each further run records on a granted claim of its own.
        let own_claim = match name {
            "carrier-record-granted-stopped" => Some((&second_intent, &second_miss)),
            "carrier-record-unacknowledged" => Some((&third_intent, &third_miss)),
            _ => None,
        };
        if let Some((intent, miss)) = own_claim {
            let (code, made, stderr) = f.claim(intent, miss, PROJECT, &grant);
            assert_eq!(code, 0, "{stderr}");
            claim = made["commitment"].as_str().unwrap().to_string();
        }
        let argv: Vec<String> = case["argv"]
            .as_array()
            .unwrap()
            .iter()
            .map(|arg| {
                arg.as_str()
                    .unwrap()
                    .replace("@INTENT@", &intent)
                    .replace("@MISS@", &miss)
                    .replace("@GRANT@", &grant)
                    .replace("@CLAIM@", &claim)
                    .replace("@ROOT@", &root)
                    .replace("@SESSION@", SESSION)
            })
            .collect();
        let out = f.command(&[]).args(&argv).output().unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        let answer: Value = serde_json::from_slice(&out.stdout)
            .unwrap_or_else(|_| panic!("{name}: one JSON answer: {stderr}"));
        if name == "carry-show" {
            // A local posting did not cross from a sibling: a decided refusal, never a usage error.
            assert_eq!(out.status.code(), Some(1), "{name}: {stderr}");
            assert!(answer["reasonCode"].is_string(), "{name}: {answer:#}");
            continue;
        }
        assert!(out.status.success(), "{name}: {stderr}");
        match name {
            "granted-claim" => {
                assert_eq!(answer["appended"], true);
                claim = answer["commitment"].as_str().unwrap().to_string();
            }
            "carrier-record-granted" | "carrier-record-granted-stopped" => {
                assert_eq!(answer["written"], true, "{name}: {answer:#}");
            }
            "carrier-record-unacknowledged" => {
                assert_eq!(answer["written"], true, "{name}: {answer:#}");
                // The word is in the log, on this record and on no other.
                let log =
                    std::fs::read_to_string(f.root().join(".eprfs/status/flows.jsonl")).unwrap();
                let said: Vec<&str> = log
                    .lines()
                    .filter(|line| line.contains("env:acknowledged="))
                    .collect();
                assert_eq!(said.len(), 1, "{said:?}");
                assert!(said[0].contains("env:acknowledged=none"), "{said:?}");
                assert!(
                    said[0].contains(answer["event"].as_str().unwrap()),
                    "{said:?}"
                );
            }
            "declined-claim" => assert_eq!(answer["appended"], true),
            "declined-claim-stopped" => assert_eq!(answer["appended"], false),
            "answerer" => assert_eq!(answer["eligible"], true),
            "observe-unanswered" | "observe-grant-expired" => {
                assert_eq!(answer["written"], true);
            }
            "peer-intents" => assert!(answer["misses"].is_array()),
            "carry-watch" => assert_eq!(answer["argv"][0], "carry-watch"),
            _ => {}
        }
    }
    let expected: BTreeSet<String> = [
        "N1", "N2", "N3", "N4", "N5", "N6", "N7", "N9", "launch", "record",
    ]
    .map(str::to_string)
    .into();
    assert_eq!(contracts, expected);
}

#[test]
fn a_record_whose_grant_differs_from_its_claims_grant_is_refused() {
    let f = Local::new();
    let (clause, grant) = f.grant(an_hour());
    let (intent, miss) = f.post_miss(PROJECT, MISS_REF);
    let (code, claim, stderr) = f.claim(&intent, &miss, PROJECT, &grant);
    assert_eq!(code, 0, "{stderr}");
    let (claim, root) = (
        claim["commitment"].as_str().unwrap().to_string(),
        f.root_text(),
    );
    let record = |named: Option<&str>| {
        let mut args = vec![
            "flow",
            "carry",
            "record",
            &claim,
            "--project",
            PROJECT,
            "--closure",
            CLOSURE,
            "--commit",
            COMMIT,
            "--machinery",
            "exec-root",
            "--exec-root-commit",
            EXEC_ROOT,
            "--exit-status",
            "0",
            "--exited-at",
            "2026-01-02T03:05:00Z",
            "--inputs-hash",
            "abcdef",
            "--built-at",
            "2026-01-02T03:04:00Z",
            "--agent-id",
            "agent-key",
            "--json",
            "--root",
            &root,
        ];
        if let Some(named) = named {
            args.extend(["--grant", named]);
        }
        f.run(&args)
    };

    // Another grant, or none at all, cannot stand for the grant the claim was made under.
    let before = f.records().len();
    for named in [Some(clause.as_str()), None] {
        let (code, _, stderr) = record(named);
        assert_eq!(code, 2, "{named:?}: {stderr}");
        assert!(
            stderr.contains("differs from carry claim grant"),
            "{named:?}: {stderr}"
        );
    }
    assert_eq!(f.records().len(), before, "a refusal appends nothing");

    let (code, written, stderr) = record(Some(&grant));
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(written["written"], true);
}

/// `flow intend --carry` on `intent`/`miss`, valid for `valid_for`, with `extra` flags.
fn carry_args(f: &Local, intent: &Cid, miss: &Cid, valid_for: &str, extra: &[&str]) -> Vec<String> {
    let mut args: Vec<String> = [
        "flow",
        "intend",
        "--carry",
        &intent.to_string(),
        "--project",
        PROJECT,
        "--closure",
        CLOSURE,
        "--miss",
        &miss.to_string(),
        "--valid-for",
        valid_for,
        "--json",
        "--root",
        &f.root_text(),
    ]
    .map(str::to_string)
    .to_vec();
    args.extend(extra.iter().map(|flag| (*flag).to_string()));
    args
}

fn run_args(f: &Local, args: &[String]) -> (i32, Value, String) {
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    f.run(&refs)
}

/// An ordinary claim attributed to the inherited session, as a session-held carry is.
fn session_claim(f: &Local, args: &[String]) -> Value {
    let out = f
        .command(&[])
        .args(args)
        .env("CLAUDE_CODE_SESSION_ID", SESSION)
        .env("ELOHIM_SESSION_ID", SESSION)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn a_replay_under_other_terms_is_refused_and_appends_nothing() {
    let f = Local::new();
    let (_, grant) = f.grant(an_hour());
    let granted = ["--grant", grant.as_str(), "--exec-root", EXEC_ROOT];

    // A session's ordinary claim is not replayed as a granted one ...
    let (intent, miss) = f.post_miss(PROJECT, "refs/heads/self/session-first");
    let held = session_claim(&f, &carry_args(&f, &intent, &miss, "600", &[]));
    let before = f.records().len();
    let out = run_args(&f, &carry_args(&f, &intent, &miss, "600", &granted));
    assert!(
        out.2.contains(held["commitment"].as_str().unwrap()),
        "{}",
        out.2
    );
    assert_refused(&f, before, out, "grant-mismatch");

    // ... nor a granted claim as an ordinary one, or under another execution root.
    let (intent, miss) = f.post_miss(PROJECT, MISS_REF);
    let (code, first, stderr) = f.claim(&intent, &miss, PROJECT, &grant);
    assert_eq!(code, 0, "{stderr}");
    let before = f.records().len();
    let ordinary = carry_args(&f, &intent, &miss, "600", &[]);
    assert_refused(&f, before, run_args(&f, &ordinary), "grant-mismatch");
    let other_root = "2123456789abcdef0123456789abcdef01234567";
    let moved = carry_args(
        &f,
        &intent,
        &miss,
        "600",
        &["--grant", &grant, "--exec-root", other_root],
    );
    assert_refused(&f, before, run_args(&f, &moved), "grant-mismatch");

    // The same terms are a replay: the first claim, nothing appended.
    let (code, again, stderr) = f.claim(&intent, &miss, PROJECT, &grant);
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(again["appended"], false);
    assert_eq!(again["commitment"], first["commitment"]);
    assert_eq!(f.records().len(), before);
}

#[test]
fn a_granted_claim_that_would_outlive_its_grant_is_refused() {
    let f = Local::new();
    let (_, grant) = f.grant(Utc::now() + TimeDelta::seconds(300));
    let (intent, miss) = f.post_miss(PROJECT, MISS_REF);
    let before = f.records().len();
    // `claim` asks for 600 s; the grant ends in under 300.
    let out = f.claim(&intent, &miss, PROJECT, &grant);
    assert!(out.2.contains("would outlive the grant"), "{}", out.2);
    assert_refused(&f, before, out, "expired");

    let inside = carry_args(
        &f,
        &intent,
        &miss,
        "60",
        &["--grant", &grant, "--exec-root", EXEC_ROOT],
    );
    let (code, claim, stderr) = run_args(&f, &inside);
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(claim["appended"], true);
}

#[test]
fn a_granted_claim_needs_the_grants_steward_on_this_devices_pinned_roster() {
    // The granting session's human claim alone: this device stands on no roster.
    let f = Local::new();
    let (_, grant) = f.grant_unbound(an_hour());
    f.bind_envelope();
    let (intent, miss) = f.post_miss(PROJECT, MISS_REF);
    let before = f.records().len();
    let out = f.claim(&intent, &miss, PROJECT, &grant);
    assert!(out.2.contains("roster"), "{}", out.2);
    assert_refused(&f, before, out, "signer");

    // This device stands for another human than the grant's steward.
    let f = Local::new();
    let (_, grant) = f.grant_unbound(an_hour());
    f.bind_envelope();
    f.stand("human:alice");
    let (intent, miss) = f.post_miss(PROJECT, MISS_REF);
    let before = f.records().len();
    let out = f.claim(&intent, &miss, PROJECT, &grant);
    assert!(out.2.contains("human:alice"), "{}", out.2);
    assert_refused(&f, before, out, "signer");
}

#[test]
fn a_granted_claim_is_released_only_with_its_own_grant_and_by_its_runner() {
    let f = Local::new();
    let (clause, grant) = f.grant(an_hour());
    let (intent, miss) = f.post_miss(PROJECT, MISS_REF);
    let (code, claim, stderr) = f.claim(&intent, &miss, PROJECT, &grant);
    assert_eq!(code, 0, "{stderr}");
    let (commitment, root) = (claim["commitment"].as_str().unwrap(), f.root_text());
    let release = |grant: Option<&str>| {
        let mut args = vec![
            "flow",
            "intend",
            "--release-carry",
            commitment,
            "--json",
            "--root",
            &root,
        ];
        if let Some(grant) = grant {
            args.extend(["--grant", grant]);
        }
        f.run(&args)
    };

    let before = f.records().len();
    assert_refused(&f, before, release(None), "grant-mismatch");
    assert_refused(&f, before, release(Some(&clause)), "grant-mismatch");

    let (code, released, stderr) = release(Some(&grant));
    assert_eq!(code, 0, "{stderr}");
    let event = event_of(&f, &released["event"]);
    assert_runner_attributed(&event.classified_as, &event.provider.0);
    assert_eq!(env_slot(&event.classified_as, "release"), Some("1"));
    assert_eq!(
        env_slot(&event.classified_as, "grant"),
        Some(grant.as_str())
    );
    assert_eq!(
        env_slot(&event.classified_as, "runner"),
        Some(f.did.as_str())
    );
}

#[test]
fn a_decline_under_another_grant_does_not_release_a_live_claim() {
    let f = Local::new();
    let (clause, grant) = f.grant(an_hour());
    f.serve();
    let (intent, miss) = f.post_miss(PROJECT, MISS_REF);
    let (code, _, stderr) = f.claim(&intent, &miss, PROJECT, &grant);
    assert_eq!(code, 0, "{stderr}");
    let before = f.records().len();
    // A decline checks no grant, so any CID stands in for another grant G'.
    let decline = carry_args(
        &f,
        &intent,
        &miss,
        "600",
        &["--grant", &clause, "--declined", "capacity"],
    )
    .into_iter()
    .filter(|arg| arg != "--valid-for" && arg != "600")
    .collect::<Vec<_>>();
    assert_refused(&f, before, run_args(&f, &decline), "grant-mismatch");
    assert_eq!(
        miss_row(&f.intents(), &miss.to_string())["carriedBy"]
            .as_array()
            .unwrap()
            .len(),
        1,
        "the claim under G still holds the miss"
    );
}

#[test]
fn carry_observe_refuses_a_grant_that_is_absent_or_not_a_carry_grant_and_keeps_an_expired_one() {
    let f = Local::new();
    let (clause, grant) = f.grant(Utc::now() + TimeDelta::seconds(3));
    let (_, miss) = f.post_miss(PROJECT, MISS_REF);
    let (miss, root) = (miss.to_string(), f.root_text());
    let observe = |measure: &str, grant: &str| {
        f.run(&[
            "flow",
            "carry",
            "observe",
            "--measure",
            measure,
            "--grant",
            grant,
            "--subject",
            &miss,
            "--json",
            "--root",
            &root,
        ])
    };
    let absent = "bafyreigh2akiscaildcqabsyg3dfr6chu3fgpregiymsck7e7aqa4s52zy";
    let before = f.records().len();
    for (named, failed) in [
        (absent, "commitment exists"),
        (clause.as_str(), "commitment exists"),
        (miss.as_str(), "commitment exists"),
    ] {
        let out = observe("carry-unanswered@1", named);
        assert!(out.2.contains(failed), "{named}: {}", out.2);
        assert_refused(&f, before, out, "grant-unverified");
    }

    // An expired grant is exactly what carry-grant-expired@1 reports.
    std::thread::sleep(std::time::Duration::from_secs(4));
    let (code, observed, stderr) = observe("carry-grant-expired@1", &grant);
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(observed["written"], true);
}

#[test]
fn answerer_exits_2_when_a_session_record_cannot_be_read() {
    let f = Local::new();
    f.grant(an_hour());
    let root = f.root_text();
    let answer = || {
        f.run(&[
            "flow",
            "carry",
            "answerer",
            "--session",
            SESSION,
            "--json",
            "--root",
            &root,
        ])
    };
    let (code, value, stderr) = answer();
    assert_eq!(code, 0, "{value:#} {stderr}");

    // The actor sidecar exists but cannot be read as claims.
    let actors = f.root().join(".eprfs/status/actors.jsonl");
    let kept = std::fs::read(&actors).unwrap();
    std::fs::write(&actors, b"{ not json\n").unwrap();
    let (code, value, stderr) = answer();
    assert_eq!(code, 2, "{value:#} {stderr}");
    assert!(stderr.contains("could not be read"), "{stderr}");
    std::fs::write(&actors, kept).unwrap();

    // The session's envelope exists but is not an envelope.
    let envelope = f
        .tools
        .path()
        .join(format!("config/elohim/device/sessions/{SESSION}.json"));
    std::fs::write(&envelope, b"{ not json").unwrap();
    let (code, value, stderr) = answer();
    assert_eq!(code, 2, "{value:#} {stderr}");
    assert!(stderr.contains("could not be read"), "{stderr}");
}

#[test]
fn carry_watch_refuses_a_relative_root_or_a_script_that_leaves_the_checkout() {
    let f = Local::new();
    let (_, grant) = f.grant(an_hour());
    let watch = || {
        f.command(&["flow", "carry", "watch", "--grant", &grant])
            .output()
            .unwrap()
    };
    let refused = |out: std::process::Output, needle: &str| {
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(2), "{needle}: {stderr}");
        assert!(stderr.contains(needle), "{needle}: {stderr}");
        assert!(out.stdout.is_empty(), "the pass never ran: {needle}");
    };

    // The served root resolves and the start line names the absolute interpreter.
    f.serve();
    let out = watch();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    let start = stderr
        .lines()
        .find(|line| line.starts_with("carry watch: exec /"))
        .unwrap_or_else(|| panic!("a start line: {stderr}"));
    let python = start["carry watch: exec ".len()..]
        .split(' ')
        .next()
        .unwrap();
    assert!(python.ends_with("/python3"), "{start}");

    // A relative served root.
    eprfs_peer::HeadTable {
        store: Some(eprfs_peer::StorePlace {
            root: "relative/checkout".into(),
            log: "relative/checkout/.eprfs/status/flows.jsonl".into(),
        }),
        ..eprfs_peer::HeadTable::default()
    }
    .save(&f.tools.path().join("config/epr/peer"))
    .unwrap();
    refused(watch(), "is not an absolute path");
    f.serve();

    // The script is a symlink, even to a regular file.
    let script = f.root().join("genesis/agentic/bin/held-tool-watch");
    let outside = TempDir::new().unwrap();
    let elsewhere = outside.path().join("held-tool-watch");
    std::fs::copy(&script, &elsewhere).unwrap();
    std::fs::remove_file(&script).unwrap();
    std::os::unix::fs::symlink(&elsewhere, &script).unwrap();
    refused(watch(), "is a symlink");

    // A directory on its path leaves the checkout.
    let bin = f.root().join("genesis/agentic/bin");
    std::fs::remove_dir_all(&bin).unwrap();
    std::os::unix::fs::symlink(outside.path(), &bin).unwrap();
    refused(watch(), "outside the served checkout");
}

/// This device's crossing claim event `claim` (a receipt), restated on `intent`/`miss` with each
/// `(env key, value)` in `changes` replacing that key's slot: a claim a pre-fix writer, or another
/// device's runner, could have left in this fold.
fn forged_claim(f: &Local, claim: &Value, intent: Cid, miss: Cid, changes: &[(&str, String)]) {
    let mut forged = event_of(f, &claim["event"]);
    forged.resource = intent;
    let mut changes = changes.to_vec();
    changes.push(("miss", miss.to_string()));
    for slot in &mut forged.classified_as {
        for (key, value) in &changes {
            if slot.starts_with(&format!("env:{key}=")) {
                *slot = format!("env:{key}={value}");
            }
        }
    }
    f.append(forged);
}

#[test]
fn a_replay_that_would_outlive_its_grant_is_refused_and_keeps_its_deadline_otherwise() {
    let f = Local::new();
    let grant_until = Utc::now() + TimeDelta::seconds(300);
    let (_, grant) = f.grant(grant_until);
    let granted = ["--grant", grant.as_str(), "--exec-root", EXEC_ROOT];
    let (intent, miss) = f.post_miss(PROJECT, MISS_REF);
    let (code, first, stderr) = run_args(&f, &carry_args(&f, &intent, &miss, "60", &granted));
    assert_eq!(code, 0, "{stderr}");
    let before = f.records().len();

    // The same terms asking past the grant's end are refused, though a claim already holds.
    let overlong = carry_args(&f, &intent, &miss, "600", &granted);
    let out = run_args(&f, &overlong);
    assert!(out.2.contains("would outlive the grant"), "{}", out.2);
    assert_refused(&f, before, out, "expired");

    // Within the grant's time the replay is the first claim, its deadline not extended.
    std::thread::sleep(std::time::Duration::from_secs(1));
    let (code, again, stderr) = run_args(&f, &carry_args(&f, &intent, &miss, "120", &granted));
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(again["appended"], false);
    assert_eq!(again["commitment"], first["commitment"]);
    assert_eq!(again["validUntil"], first["validUntil"]);
    assert_eq!(f.records().len(), before);

    // A held claim that itself outlives the grant (a pre-fix claim) is not replayed.
    let (intent, miss) = f.post_miss(PROJECT, "refs/heads/self/overlong");
    let past_grant = (grant_until.timestamp() + 3_600).to_string();
    forged_claim(&f, &first, intent, miss, &[("valid_until", past_grant)]);
    let before = f.records().len();
    let out = run_args(&f, &carry_args(&f, &intent, &miss, "60", &granted));
    assert_refused(&f, before, out, "expired");
}

#[test]
fn a_replay_that_changes_only_the_grant_or_only_the_runner_is_refused() {
    let f = Local::new();
    let (_, grant) = f.grant_unbound(an_hour());
    let root = f.root_text();
    let other = f.ok(&[
        "covenant",
        "record",
        "--repo",
        &root,
        "--session",
        SESSION,
        "--kind",
        "grantsCarry",
        "--party",
        MATTHEW,
        "--quote",
        "carry my self branches, again",
        "--valid-until",
        &an_hour().to_rfc3339(),
        "--project",
        PROJECT,
        "--ref",
        "self/*",
        "--json",
    ])["commitment"]
        .as_str()
        .unwrap()
        .to_string();
    f.bind_envelope();
    f.stand(MATTHEW);
    assert_ne!(grant, other);

    // Only the grant differs: both verify for this device, so the replay branch decides.
    let (intent, miss) = f.post_miss(PROJECT, MISS_REF);
    let (code, claim, stderr) = f.claim(&intent, &miss, PROJECT, &grant);
    assert_eq!(code, 0, "{stderr}");
    let before = f.records().len();
    let out = f.claim(&intent, &miss, PROJECT, &other);
    assert!(out.2.contains(&format!("under grant {grant}")), "{}", out.2);
    assert_refused(&f, before, out, "grant-mismatch");

    // Only the runner differs: the held claim names another device under this same grant.
    let (intent, miss) = f.post_miss(PROJECT, "refs/heads/self/other-runner");
    let stranger = "did:key:z6MkAnotherDeviceEntirely";
    forged_claim(
        &f,
        &claim,
        intent,
        miss,
        &[("runner", stranger.to_string())],
    );
    let before = f.records().len();
    let out = f.claim(&intent, &miss, PROJECT, &grant);
    assert!(out.2.contains(stranger), "{}", out.2);
    assert_refused(&f, before, out, "grant-mismatch");
}

#[test]
fn carry_observe_refuses_another_kind_of_commitment_and_another_runners_grant() {
    let f = Local::new();
    let (_, grant) = f.grant(an_hour());
    let (intent, miss) = f.post_miss(PROJECT, MISS_REF);
    let (code, claim, stderr) = f.claim(&intent, &miss, PROJECT, &grant);
    assert_eq!(code, 0, "{stderr}");
    let (miss, root) = (miss.to_string(), f.root_text());
    let observe = |grant: &str, key: &Path| {
        let out = f
            .command(&[
                "flow",
                "carry",
                "observe",
                "--measure",
                "carry-unanswered@1",
                "--grant",
                grant,
                "--subject",
                &miss,
                "--json",
                "--root",
                &root,
            ])
            .env(elohim_epr_cli::device_key::DEVICE_KEY_ENV, key)
            .output()
            .unwrap();
        (
            out.status.code().unwrap_or(-1),
            Value::Null,
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };
    let before = f.records().len();

    // The carry claim is a Commitment, but not a carry grant.
    let out = observe(claim["commitment"].as_str().unwrap(), &f.key_file);
    assert!(
        out.2.contains("`commitment is carry-grant@1` failed"),
        "{}",
        out.2
    );
    assert_refused(&f, before, out, "grant-unverified");

    // A carry grant whose runner is another device than the one observing.
    let other = f.tools.path().join("other-device.seed");
    elohim_epr_cli::device_key::DeviceKey::load_or_generate(&other).unwrap();
    let out = observe(&grant, &other);
    assert!(
        out.2.contains("`clause runner is this device` failed"),
        "{}",
        out.2
    );
    assert_refused(&f, before, out, "grant-unverified");
}

#[test]
fn a_granted_claim_refuses_an_unpinned_roster_root_as_signer() {
    let f = Local::new();
    let (_, grant) = f.grant(an_hour());
    let pin = f.key_file.parent().unwrap().join("rosters/matthew.root");
    assert!(pin.is_file(), "stand pins the root: {}", pin.display());
    std::fs::remove_file(&pin).unwrap();
    let (intent, miss) = f.post_miss(PROJECT, MISS_REF);
    let before = f.records().len();
    let out = f.claim(&intent, &miss, PROJECT, &grant);
    assert!(out.2.contains("unpinned"), "{}", out.2);
    assert_refused(&f, before, out, "signer");
}

#[test]
fn carry_watch_refuses_a_script_that_is_a_directory_or_a_fifo() {
    let f = Local::new();
    let (_, grant) = f.grant(an_hour());
    f.serve();
    let script = f.root().join("genesis/agentic/bin/held-tool-watch");
    let refused = || {
        let out = f
            .command(&["flow", "carry", "watch", "--grant", &grant])
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        assert_eq!(out.status.code(), Some(2), "{stderr}");
        assert!(stderr.contains("is not a regular file"), "{stderr}");
        assert!(out.stdout.is_empty(), "the pass never ran");
    };

    std::fs::remove_file(&script).unwrap();
    std::fs::create_dir(&script).unwrap();
    refused();

    std::fs::remove_dir(&script).unwrap();
    let made = Command::new("mkfifo").arg(&script).status().unwrap();
    assert!(made.success());
    refused();
}

/// A code root's watcher pass stand-in: what the served checkout's stand-in prints, plus the script
/// path it was started as, so a test sees which checkout's pass ran.
const CODE_ROOT_STUB: &str = r#"#!/usr/bin/env python3
import json, os, sys
print(json.dumps({"script": sys.argv[0], "argv": sys.argv[1:], "cwd": os.getcwd(), "env": dict(os.environ)}))
"#;

#[test]
fn carry_watch_with_a_code_root_execs_that_roots_pass_against_the_served_store() {
    let f = Local::new();
    let (_, grant) = f.grant(an_hour());
    f.serve();
    let store = f.root().canonicalize().unwrap();
    let served_script = store.join("genesis/agentic/bin/held-tool-watch");
    let start_line = |out: &Output| {
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        stderr
            .lines()
            .find(|line| line.starts_with("carry watch: exec /"))
            .unwrap_or_else(|| panic!("a start line: {stderr}"))
            .to_string()
    };

    // Without --code-root: the served checkout's pass, the same argv and start line as before.
    let out = f
        .command(&["flow", "carry", "watch", "--grant", &grant])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let ran: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(ran["argv"], json!(["carry-watch", "--grant", grant]));
    assert_eq!(ran["cwd"], store.to_string_lossy().as_ref());
    let line = start_line(&out);
    let python = line["carry watch: exec ".len()..]
        .split(' ')
        .next()
        .unwrap()
        .to_string();
    assert_eq!(
        line,
        format!(
            "carry watch: exec {python} {} carry-watch --grant {grant} in {}",
            served_script.display(),
            store.display()
        )
    );

    // With --code-root R: R's own pass, run in R, told the served store S.
    let code = TempDir::new().unwrap();
    carry_local::write(
        code.path(),
        "genesis/agentic/bin/held-tool-watch",
        CODE_ROOT_STUB,
    );
    let code_root = code.path().to_string_lossy().into_owned();
    let canonical_code = code.path().canonicalize().unwrap();
    let out = f
        .command(&[
            "flow",
            "carry",
            "watch",
            "--grant",
            &grant,
            "--code-root",
            &code_root,
            "--every",
            "60",
        ])
        .env("GIT_DIR", "/nowhere/.git")
        .env("PYTHONPATH", "/nowhere/python")
        .env("CARRY_WATCH_UNDECLARED", "1")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let ran: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        ran["argv"],
        json!([
            "carry-watch",
            "--grant",
            grant,
            "--store-root",
            store.to_string_lossy(),
            "--every",
            "60"
        ])
    );
    // The same argv, after the python and script path, is the fixture row the watcher's own builder
    // (`_carry_watch_launch_argv`) regenerates, with and without --every.
    let launch = |name: &str| -> Value {
        let cases: Value =
            serde_json::from_str(include_str!("fixtures/carry-watch-argv.json")).unwrap();
        let row = cases
            .as_array()
            .unwrap()
            .iter()
            .find(|case| case["name"] == name)
            .unwrap_or_else(|| panic!("fixture row {name}"));
        assert_eq!(row["contract"], "launch", "{name}");
        row["argv"]
            .as_array()
            .unwrap()
            .iter()
            .map(|arg| {
                Value::from(
                    arg.as_str()
                        .unwrap()
                        .replace("@GRANT@", &grant)
                        .replace("@STORE@", &store.to_string_lossy()),
                )
            })
            .collect()
    };
    assert_eq!(ran["argv"], launch("launch-supervised"));
    let default_every = f
        .command(&[
            "flow",
            "carry",
            "watch",
            "--grant",
            &grant,
            "--code-root",
            &code_root,
        ])
        .output()
        .unwrap();
    assert!(
        default_every.status.success(),
        "{}",
        String::from_utf8_lossy(&default_every.stderr)
    );
    let default_every: Value = serde_json::from_slice(&default_every.stdout).unwrap();
    assert_eq!(
        default_every["argv"],
        launch("launch-supervised-default-every")
    );
    assert_eq!(ran["cwd"], canonical_code.to_string_lossy().as_ref());
    assert_eq!(
        ran["script"],
        canonical_code
            .join("genesis/agentic/bin/held-tool-watch")
            .to_string_lossy()
            .as_ref()
    );
    // The kept environment is unchanged by the flag.
    let env = ran["env"].as_object().unwrap();
    assert_eq!(env["PYTHONDONTWRITEBYTECODE"], "1");
    for dropped in ["GIT_DIR", "PYTHONPATH", "CARRY_WATCH_UNDECLARED"] {
        assert!(
            !env.contains_key(dropped),
            "{dropped} reached the watcher pass"
        );
    }
    let line = start_line(&out);
    assert!(
        line.contains(&format!("--store-root {}", store.display())),
        "{line}"
    );
    assert!(
        line.contains(&format!("in code root {code_root}")),
        "{line}"
    );
}

#[test]
fn carry_watch_refuses_a_code_root_that_is_relative_missing_or_without_the_pass() {
    let f = Local::new();
    let (_, grant) = f.grant(an_hour());
    f.serve();
    let watch = |root: &str| {
        f.command(&[
            "flow",
            "carry",
            "watch",
            "--grant",
            &grant,
            "--code-root",
            root,
        ])
        .output()
        .unwrap()
    };
    let refused = |out: Output, needle: &str| {
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(2), "{needle}: {stderr}");
        assert!(stderr.contains(needle), "{needle}: {stderr}");
        assert!(out.stdout.is_empty(), "no pass ran: {needle}");
    };

    refused(
        watch("relative/checkout"),
        "--code-root `relative/checkout` is not an absolute path",
    );

    let scratch = TempDir::new().unwrap();
    let missing = scratch.path().join("missing");
    refused(
        watch(&missing.to_string_lossy()),
        "is not an existing directory",
    );
    let file = scratch.path().join("file");
    std::fs::write(&file, b"not a checkout").unwrap();
    refused(
        watch(&file.to_string_lossy()),
        "is not an existing directory",
    );

    // An existing directory without the pass: the same check the served checkout gets.
    let empty = TempDir::new().unwrap();
    let empty_root = empty.path().to_string_lossy().into_owned();
    refused(
        watch(&empty_root),
        &format!("the code root {empty_root} has no genesis/agentic/bin/held-tool-watch"),
    );

    // The pass is a symlink, even to the served checkout's regular file.
    let bin = empty.path().join("genesis/agentic/bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::os::unix::fs::symlink(
        f.root().join("genesis/agentic/bin/held-tool-watch"),
        bin.join("held-tool-watch"),
    )
    .unwrap();
    refused(watch(&empty_root), "is a symlink");
}

/// The directory of the first `python3` on an absolute entry of the caller's PATH. The caller's
/// PATH is read only to find an interpreter; the PATH the launcher is handed is this one directory,
/// set by the test, so no assertion depends on what the caller's PATH holds.
fn interpreter_dir() -> std::path::PathBuf {
    let callers = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&callers)
        .filter(|dir| dir.is_absolute())
        .find(|dir| dir.join("python3").is_file())
        .expect("a python3 on an absolute entry of the caller's PATH")
}

#[test]
fn carry_watch_without_a_code_root_hands_the_pass_what_it_did_before_the_flag() {
    let f = Local::new();
    let (_, grant) = f.grant(an_hour());
    f.serve();
    let store = f.root().canonicalize().unwrap();
    let served_script = store.join("genesis/agentic/bin/held-tool-watch");
    let python = interpreter_dir().join("python3");
    let path = interpreter_dir().to_string_lossy().into_owned();
    let config = f.tools.path().join("config").to_string_lossy().into_owned();
    let cache = f
        .tools
        .path()
        .join("cache-home")
        .to_string_lossy()
        .into_owned();
    // The whole environment the caller hands the launcher, chosen here: the kept names with values
    // of the test's own, and names the keep list drops (the caller's PYTHONNOUSERSITE among them).
    let kept: [(&str, &str); 7] = [
        ("HOME", "/home/watcher"),
        ("PATH", &path),
        ("CARGO_HOME", "/cargo"),
        ("RUSTUP_HOME", "/rustup"),
        ("CARGO_TARGET_POOL_ROOT", "/pool"),
        ("XDG_CONFIG_HOME", &config),
        ("XDG_CACHE_HOME", &cache),
    ];
    let dropped = [
        ("PYTHONNOUSERSITE", CALLERS_NOUSERSITE),
        ("PYTHONPATH", "/nowhere/python"),
        ("GIT_DIR", "/nowhere/.git"),
        ("EPR_BIN", "/nowhere/epr"),
        ("ELOHIM_SESSION_ID", "s"),
        ("CARRY_WATCH_UNDECLARED", "1"),
    ];
    // The caller stands in neither checkout, so the pass's working directory is the launcher's.
    let elsewhere = TempDir::new().unwrap();
    let watch = |extra: &[&str]| {
        let mut args = vec!["flow", "carry", "watch", "--grant", &grant];
        args.extend_from_slice(extra);
        args.extend_from_slice(&["--every", "60"]);
        let mut command = f.command(&args);
        command.env_clear().current_dir(elsewhere.path());
        for (name, value) in kept.iter().chain(dropped.iter()) {
            command.env(name, value);
        }
        let out = command.output().unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(out.status.success(), "{extra:?}: {stderr}");
        let ran: Value = serde_json::from_slice(&out.stdout)
            .unwrap_or_else(|_| panic!("{extra:?}: one JSON record: {stderr}"));
        let start = stderr
            .lines()
            .find(|line| line.starts_with("carry watch: exec /"))
            .unwrap_or_else(|| panic!("{extra:?}: a start line: {stderr}"))
            .to_string();
        (ran, start)
    };

    // No flag: the served checkout's pass, the pre-C3 argv, run in the served checkout.
    let (plain, plain_start) = watch(&[]);
    assert_eq!(
        plain["argv"],
        json!(["carry-watch", "--grant", grant, "--every", "60"])
    );
    assert_eq!(plain["cwd"], store.to_string_lossy().as_ref());
    assert_eq!(
        plain_start,
        format!(
            "carry watch: exec {} {} carry-watch --grant {grant} in {}",
            python.display(),
            served_script.display(),
            store.display()
        )
    );
    // Exactly the kept names with the caller's values, plus the bytecode switch the exec sets.
    // The interpreter may add `LC_CTYPE` (PEP 538) and, when wrapped, its own `PYTHONNOUSERSITE`
    // after the exec; the caller's value of that name must not arrive.
    let mut env = plain["env"].as_object().unwrap().clone();
    assert_ne!(
        env.get("PYTHONNOUSERSITE").and_then(Value::as_str),
        Some(CALLERS_NOUSERSITE),
        "the caller's PYTHONNOUSERSITE reached the watcher pass"
    );
    env.remove("LC_CTYPE");
    env.remove("PYTHONNOUSERSITE");
    let mut expected: serde_json::Map<String, Value> = kept
        .iter()
        .map(|(name, value)| ((*name).to_string(), Value::from(*value)))
        .collect();
    expected.insert("PYTHONDONTWRITEBYTECODE".into(), Value::from("1"));
    assert_eq!(env, expected, "the no-flag pass's environment");

    // With --code-root R holding the same pass: only the script, the working directory and the
    // store argument differ; the environment is the no-flag run's, name for name.
    let code = TempDir::new().unwrap();
    let code_script = code.path().join("genesis/agentic/bin/held-tool-watch");
    std::fs::create_dir_all(code_script.parent().unwrap()).unwrap();
    std::fs::copy(&served_script, &code_script).unwrap();
    let code_root = code.path().to_string_lossy().into_owned();
    let canonical_code = code.path().canonicalize().unwrap();
    let (flagged, flagged_start) = watch(&["--code-root", &code_root]);
    assert_eq!(
        flagged["env"], plain["env"],
        "the code-root run's environment differs from the no-flag run's"
    );
    assert_eq!(
        flagged["argv"],
        json!([
            "carry-watch",
            "--grant",
            grant,
            "--store-root",
            store.to_string_lossy(),
            "--every",
            "60"
        ])
    );
    assert_eq!(flagged["cwd"], canonical_code.to_string_lossy().as_ref());
    assert_eq!(
        flagged_start,
        format!(
            "carry watch: exec {} {} carry-watch --grant {grant} --store-root {} in code root {code_root}",
            python.display(),
            canonical_code
                .join("genesis/agentic/bin/held-tool-watch")
                .display(),
            store.display()
        )
    );
}

#[test]
fn carry_watch_follows_a_symlinked_code_root_ancestor_and_still_contains_the_pass() {
    let f = Local::new();
    let (_, grant) = f.grant(an_hour());
    f.serve();
    let store = f.root().canonicalize().unwrap();
    // R reaches the real checkout through a symlinked ancestor: <links>/via -> <real>.
    let real = TempDir::new().unwrap();
    let checkout = real.path().join("checkout");
    carry_local::write(
        &checkout,
        "genesis/agentic/bin/held-tool-watch",
        CODE_ROOT_STUB,
    );
    let links = TempDir::new().unwrap();
    std::os::unix::fs::symlink(real.path(), links.path().join("via")).unwrap();
    let code_root = links.path().join("via/checkout");
    let code_root_text = code_root.to_string_lossy().into_owned();
    let canonical_code = checkout.canonicalize().unwrap();
    let canonical_script = canonical_code.join("genesis/agentic/bin/held-tool-watch");
    let watch = || {
        f.command(&[
            "flow",
            "carry",
            "watch",
            "--grant",
            &grant,
            "--code-root",
            &code_root_text,
        ])
        .output()
        .unwrap()
    };

    // Today's behaviour: accepted. The launcher keeps R as given (the start line names it so) and
    // hands the interpreter the canonical script; the pass runs in R, which the kernel resolves.
    let out = watch();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(out.status.success(), "{stderr}");
    let ran: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(ran["script"], canonical_script.to_string_lossy().as_ref());
    assert_eq!(ran["cwd"], canonical_code.to_string_lossy().as_ref());
    assert_eq!(
        ran["argv"],
        json!([
            "carry-watch",
            "--grant",
            grant,
            "--store-root",
            store.to_string_lossy()
        ])
    );
    let start = stderr
        .lines()
        .find(|line| line.starts_with("carry watch: exec /"))
        .unwrap_or_else(|| panic!("a start line: {stderr}"));
    let python = start["carry watch: exec ".len()..]
        .split(' ')
        .next()
        .unwrap();
    assert_eq!(
        start,
        format!(
            "carry watch: exec {python} {} carry-watch --grant {grant} --store-root {} in code root {code_root_text}",
            canonical_script.display(),
            store.display()
        )
    );

    // Containment is judged on the canonical root: a directory inside R that leaves the real
    // checkout is refused, though R itself was reached through a symlink.
    let outside = TempDir::new().unwrap();
    carry_local::write(
        outside.path(),
        "agentic/bin/held-tool-watch",
        CODE_ROOT_STUB,
    );
    std::fs::remove_dir_all(checkout.join("genesis/agentic")).unwrap();
    std::os::unix::fs::symlink(
        outside.path().join("agentic"),
        checkout.join("genesis/agentic"),
    )
    .unwrap();
    let out = watch();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "{stderr}");
    assert!(
        stderr.contains(&format!(
            "resolves to {}, outside the code root {}",
            outside
                .path()
                .canonicalize()
                .unwrap()
                .join("agentic/bin/held-tool-watch")
                .display(),
            canonical_code.display()
        )),
        "{stderr}"
    );
    assert!(out.stdout.is_empty(), "the pass never ran");
}

/// The watcher pass stand-in for the supervision stories (C3 defect: ark's identity rung killed
/// every supervised watcher, because the verb exec'd Python). It reads what to do from `mode` in
/// its working directory, the code root (the kept environment carries nothing a test could set),
/// prints and flushes its ready line with its own pid, then acts on the mode.
#[cfg(target_os = "linux")]
const SUPERVISED_STUB: &str = r#"#!/usr/bin/env python3
import os, signal, sys, time
mode = open("mode").read().strip()
def note(name):
    def on(signum, _frame):
        open(name, "w").write(signal.Signals(signum).name)
    return on
if mode == "trap-term":
    def on_term(signum, _frame):
        open("got", "w").write(signal.Signals(signum).name)
        sys.exit(128 + signum)
    signal.signal(signal.SIGTERM, on_term)
if mode in ("shrug-term", "term-then-int"):
    signal.signal(signal.SIGTERM, note("got"))
if mode == "term-then-int":
    signal.signal(signal.SIGINT, note("int"))
print(f"ready under grant {sys.argv[3]} pid {os.getpid()}", flush=True)
if mode.startswith("exit "):
    sys.exit(int(mode.split()[1]))
if mode == "die-by-term":
    os.kill(os.getpid(), signal.SIGTERM)
if mode in ("shrug-term", "term-then-int"):
    while not os.path.exists("go"):
        time.sleep(0.05)
    sys.exit(143 if mode == "term-then-int" else 0)
while True:
    time.sleep(1)
"#;

/// One supervised `carry watch` under test: the verb, its stdout, the pid the watcher named in its
/// ready line, and the code root its stand-in runs in.
#[cfg(target_os = "linux")]
struct Watching {
    verb: std::process::Child,
    watcher: u32,
    code: TempDir,
}

#[cfg(target_os = "linux")]
impl Watching {
    /// Start `epr flow carry watch` on a code root whose stand-in acts on `mode`, and read the
    /// ready line through the verb's stdout pipe while the watcher still runs (a sleeping mode
    /// never exits by itself), as ark's stdout reader does.
    fn start(f: &Local, grant: &str, mode: &str) -> (Watching, String) {
        use std::io::BufRead;
        let code = TempDir::new().unwrap();
        carry_local::write(
            code.path(),
            "genesis/agentic/bin/held-tool-watch",
            SUPERVISED_STUB,
        );
        std::fs::write(code.path().join("mode"), mode).unwrap();
        let code_root = code.path().to_string_lossy().into_owned();
        let mut verb = f
            .command(&[
                "flow",
                "carry",
                "watch",
                "--grant",
                grant,
                "--code-root",
                &code_root,
            ])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        // The guard exists before anything below can fail, so a failure kills the verb.
        let stdout = verb.stdout.take().unwrap();
        let mut watching = Watching {
            verb,
            watcher: 0,
            code,
        };
        // The read is bounded: a verb that never passes the line on fails here, not by hanging.
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut line = String::new();
            let read = std::io::BufReader::new(stdout).read_line(&mut line);
            let _ = sender.send(read.map(|_| line));
        });
        let line = receiver
            .recv_timeout(std::time::Duration::from_secs(120))
            .expect("the ready line within 120 s")
            .unwrap();
        watching.watcher = line
            .trim_end()
            .rsplit(' ')
            .next()
            .and_then(|pid| pid.parse().ok())
            .unwrap_or_else(|| panic!("a ready line naming the watcher's pid: {line:?}"));
        (watching, line)
    }

    /// The verb's end, waited for at most 120 s (the guard kills it on a timeout).
    fn end(&mut self) -> std::process::ExitStatus {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
        loop {
            if let Some(status) = self.verb.try_wait().unwrap() {
                return status;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "the verb did not end within 120 s"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    /// Wait until the watcher's stand-in has written `name` in its code root.
    fn wrote(&self, name: &str) -> String {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
        loop {
            if let Ok(text) = std::fs::read_to_string(self.code.path().join(name)) {
                if !text.is_empty() {
                    return text;
                }
            }
            assert!(
                std::time::Instant::now() < deadline,
                "the watcher did not write {name} within 120 s"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    fn signal(&self, signal: &str) {
        let sent = Command::new("kill")
            .args([&format!("-{signal}"), &self.verb.id().to_string()])
            .status()
            .unwrap();
        assert!(sent.success(), "kill -{signal} {}", self.verb.id());
    }
}

#[cfg(target_os = "linux")]
impl Drop for Watching {
    fn drop(&mut self) {
        // The verb only: its parent-death signal ends the watcher, and a pid the watcher had may
        // be another process's by now.
        let _ = self.verb.kill();
        let _ = self.verb.wait();
    }
}

/// Whether `pid` runs and is not a zombie.
#[cfg(target_os = "linux")]
fn running(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat"))
        .ok()
        .and_then(|stat| stat.get(stat.rfind(')')? + 2..)?.chars().next())
        .is_some_and(|state| state != 'Z')
}

/// Wait until `pid` no longer runs; false after thirty seconds.
#[cfg(target_os = "linux")]
fn gone(pid: u32) -> bool {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while running(pid) {
        if std::time::Instant::now() > deadline {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    true
}

/// The verb stays the process its supervisor launched: its executable is still epr while the
/// watcher runs as its child, and the watcher's flushed ready line reaches the verb's parent
/// through the inherited stdout before the watcher exits. A SIGTERM to the verb reaches the
/// watcher, and the watcher's death by that signal is the verb's own death by it.
#[cfg(target_os = "linux")]
#[test]
fn carry_watch_stays_the_epr_process_and_hands_its_stop_to_the_watcher() {
    use std::os::unix::process::ExitStatusExt;
    let f = Local::new();
    let (_, grant) = f.grant(an_hour());
    f.serve();
    let (mut watching, line) = Watching::start(&f, &grant, "sleep");
    assert!(
        line.starts_with(&format!("ready under grant {grant} ")),
        "{line}"
    );
    let verb = watching.verb.id();
    assert_ne!(
        watching.watcher, verb,
        "the watcher is a child, not the verb replaced"
    );
    assert!(running(watching.watcher), "read before the watcher exits");
    let exe = std::fs::read_link(format!("/proc/{verb}/exe")).unwrap();
    assert_eq!(
        exe,
        Path::new(env!("CARGO_BIN_EXE_epr")).canonicalize().unwrap(),
        "ark's identity rung reads the epr bytes it launched"
    );
    let stat = std::fs::read_to_string(format!("/proc/{}/stat", watching.watcher)).unwrap();
    let parent = stat[stat.rfind(')').unwrap() + 2..]
        .split_whitespace()
        .nth(1)
        .unwrap()
        .to_owned();
    assert_eq!(parent, verb.to_string(), "the watcher's parent is the verb");

    watching.signal("TERM");
    let status = watching.end();
    assert_eq!(status.signal(), Some(libc::SIGTERM), "{status:?}");
    assert!(gone(watching.watcher), "the watcher received the SIGTERM");
}

/// The exact signal reaches the watcher, and an exit code the watcher chooses on it is the verb's.
/// Characterisation: this already held when the verb exec'd the watcher (it passes on the base);
/// it pins the behaviour the supervised shape must keep.
#[cfg(target_os = "linux")]
#[test]
fn carry_watch_passes_the_signal_itself_and_keeps_the_watchers_exit_code() {
    use std::os::unix::process::ExitStatusExt;
    let f = Local::new();
    let (_, grant) = f.grant(an_hour());
    f.serve();
    let (mut watching, _) = Watching::start(&f, &grant, "trap-term");
    watching.signal("TERM");
    let status = watching.end();
    assert_eq!(status.code(), Some(143), "{status:?}");
    assert_eq!(
        std::fs::read_to_string(watching.code.path().join("got")).unwrap(),
        "SIGTERM"
    );
    let (mut watching, _) = Watching::start(&f, &grant, "sleep");
    watching.signal("INT");
    let status = watching.end();
    assert!(gone(watching.watcher), "a SIGINT stop reached the watcher");
    // Python ends an unhandled KeyboardInterrupt by re-raising SIGINT; the verb ends the same way.
    assert_eq!(status.signal(), Some(libc::SIGINT), "{status:?}");
}

/// The verb ends as the watcher ended: 0 stays 0 (ark's transient restart leaves it stopped), a
/// non-zero code stays that code (ark restarts it), and a death by a signal is the verb's death by
/// the same signal, as ark saw it when the watcher was the process it watched. Characterisation:
/// this already held when the verb exec'd the watcher (it passes on the base); it pins the exit
/// mapping the supervised shape must keep.
#[cfg(target_os = "linux")]
#[test]
fn carry_watch_ends_with_the_watchers_exit_code_or_signal() {
    use std::os::unix::process::ExitStatusExt;
    let f = Local::new();
    let (_, grant) = f.grant(an_hour());
    f.serve();
    for (mode, code) in [("exit 0", 0), ("exit 1", 1), ("exit 4", 4)] {
        let (mut watching, _) = Watching::start(&f, &grant, mode);
        let status = watching.end();
        assert_eq!(status.code(), Some(code), "{mode}: {status:?}");
    }
    let (mut watching, _) = Watching::start(&f, &grant, "die-by-term");
    let status = watching.end();
    assert_eq!(status.code(), None, "{status:?}");
    assert_eq!(status.signal(), Some(libc::SIGTERM), "{status:?}");
    assert!(!status.core_dumped(), "{status:?}");
}

/// SIGKILL of the verb (ark's end of grace, or a readiness rung out of patience) cannot be passed
/// on; the watcher's parent-death signal ends it, so no watcher is left running.
#[cfg(target_os = "linux")]
#[test]
fn carry_watch_killed_leaves_no_watcher_running() {
    use std::os::unix::process::ExitStatusExt;
    let f = Local::new();
    let (_, grant) = f.grant(an_hour());
    f.serve();
    let (mut watching, _) = Watching::start(&f, &grant, "sleep");
    assert_ne!(watching.watcher, watching.verb.id());
    watching.signal("KILL");
    let status = watching.end();
    assert_eq!(status.signal(), Some(libc::SIGKILL), "{status:?}");
    assert!(gone(watching.watcher), "no watcher outlives a killed verb");
}

/// Recheck of review finding 2: a stop the watcher does not acknowledge (here it notes SIGTERM and
/// later exits 0, neither dying by it nor exiting 128 + 15) is not swallowed: the verb ends by
/// SIGTERM, not by the watcher's 0. The verb at 1063893eba returned 0.
#[cfg(target_os = "linux")]
#[test]
fn carry_watch_ends_by_a_stop_the_watcher_did_not_acknowledge() {
    use std::os::unix::process::ExitStatusExt;
    let f = Local::new();
    let (_, grant) = f.grant(an_hour());
    f.serve();
    let (mut watching, _) = Watching::start(&f, &grant, "shrug-term");
    watching.signal("TERM");
    assert_eq!(
        watching.wrote("got"),
        "SIGTERM",
        "the stop reached the watcher"
    );
    std::fs::write(watching.code.path().join("go"), "").unwrap();
    let status = watching.end();
    assert_eq!(status.code(), None, "{status:?}");
    assert_eq!(status.signal(), Some(libc::SIGTERM), "{status:?}");
}

/// Second recheck of review finding 2: the watcher answers TERM (exits 128 + 15) but only notes
/// the INT that reached it afterwards. The 143 answers TERM alone, so the verb ends by INT. The
/// verb at a6ec2572 returned 143, swallowing INT.
#[cfg(target_os = "linux")]
#[test]
fn carry_watch_ends_by_a_second_stop_the_watchers_end_does_not_answer() {
    use std::os::unix::process::ExitStatusExt;
    let f = Local::new();
    let (_, grant) = f.grant(an_hour());
    f.serve();
    let (mut watching, _) = Watching::start(&f, &grant, "term-then-int");
    watching.signal("TERM");
    assert_eq!(watching.wrote("got"), "SIGTERM", "TERM reached the watcher");
    watching.signal("INT");
    assert_eq!(watching.wrote("int"), "SIGINT", "INT reached the watcher");
    std::fs::write(watching.code.path().join("go"), "").unwrap();
    let status = watching.end();
    assert_eq!(status.code(), None, "{status:?}");
    assert_eq!(status.signal(), Some(libc::SIGINT), "{status:?}");
}
