//! Station mappings: an old positional record joined, after the fact, to the station that
//! continues it, under one covenant clause (station-identity design
//! `genesis/docs/superpowers/specs/2026-12-08-station-seated-in-habit-scope-design.md` §7.2–§7.3,
//! §11 "Mapping").
//!
//! Every case runs the built `epr` binary. The covenant is the contract stub of `tests/covenant.rs`
//! (clauses stored as JSON files, selected on the child process by `BRIT_BUILD_REF_BIN`), and the
//! collective and its stewards are the repository's real ones, so `human:matthew` stands. The
//! device key is generated into the fixture's own temporary config directory; no real device key
//! signs anything here.
#![cfg(unix)]

#[path = "support/exec_settle.rs"]
mod exec_settle;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use chrono::{TimeDelta, Utc};
use cid::Cid;
use elohim_epr_cli::device_key::{DeviceKey, DEVICE_KEY_ENV};
use elohim_epr_cli::flow::{self, gaps, mapping};
use elohim_epr_rea::{
    AgentRef, FlowEvent, FlowRecord, FlowStore, Magnitude, ReaVerb, SidecarFlowStore,
};
use serde_json::{json, Value};
use tempfile::TempDir;

const MATTHEW: &str = "human:matthew";
/// The mapper: a session whose registered claim is the steward's own.
const MAPPER: &str = "map-session";
/// An implementer seat, for claims made before the line was named.
const IMPLEMENTER: &str = "impl-session";
/// A reviewer seat with its own registered claim.
const REVIEWER: &str = "review-session";
const PLAN: &str = "genesis/docs/superpowers/plans/unnamed.md";
const LEDGER: &str = ".eprfs/status/flows.jsonl";
const HABIT: &str = "push-gate-pays-once";

/// The `covenant put|list|show` contract stub, as `tests/covenant.rs` writes it.
const STUB: &str = r#"#!/usr/bin/env python3
import base64, datetime, hashlib, json, os, sys

args = sys.argv[1:]
if args and args[0] == "--repo":
    args = args[2:]
if args == ["signer", "--json"]:
    print(json.dumps({"agentId": "11" * 32}))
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
    return os.path.join(store, session.replace("/", "__") + ".json")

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
        "agentId": "11" * 32, "signature": "00",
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
            rows.extend(r for r in json.load(open(os.path.join(store, name))) if r["clause"]["kind"] == opts["kind"])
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

fn git(root: &Path, args: &[&str]) -> String {
    let out = elohim_epr_cli::process::build_command("git", args, root, &[])
        .env("GIT_AUTHOR_NAME", "Fixture")
        .env("GIT_COMMITTER_NAME", "Fixture")
        .env("GIT_AUTHOR_EMAIL", "fixture@example.test")
        .env("GIT_COMMITTER_EMAIL", "fixture@example.test")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().into()
}

fn write(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn habit(id: &str) -> String {
    format!("---\nepr-habit-version: 1\nid: {id}\nstatus: red\nactive: false\ninvariant: Stations keep their records\nretire-when: The design retires\nchecks: [echo fixture]\n---\n")
}

const RECIPES: &str = "version: 1\nrecipes:\n  - id: fixture\n    version: 1\n    description: Station fixture\n    stages:\n      - {name: plan, artifactKind: 'doc:plan', paths: ['genesis/docs/superpowers/plans/*.md']}\n    edges: []\n";

/// The plan before its lines were named: two positional items.
const BEFORE: &str = "---\nkind: work\n---\n\n# N\n\n- [ ] plain work\n- [ ] other plain work\n";
/// The plan after: both lines named, each a station of `push-gate-pays-once`.
const AFTER: &str = "---\nkind: work\n---\n\n# N\n\n- [ ] **N1** — plain work (serves push-gate-pays-once)\n- [ ] **N2** — other plain work (serves push-gate-pays-once)\n";

struct Fixture {
    repo: TempDir,
    tools: TempDir,
}

impl Fixture {
    /// A repository whose plan had two positional items, the first claimed by an implementer,
    /// and whose lines were then named: the old records sit on an earlier body.
    fn new() -> Self {
        let fx = Self::bare();
        fx.edit(PLAN, BEFORE);
        fx.ok(&[
            "flow",
            "claim",
            "--on",
            &fx.ids(BEFORE)[0],
            "--session",
            IMPLEMENTER,
            "--json",
        ]);
        fx.edit(PLAN, AFTER);
        fx
    }

    fn bare() -> Self {
        let repo = TempDir::new().unwrap();
        let root = repo.path().to_path_buf();
        write(
            &root,
            ".epr-meta/repository.yaml",
            "version: 1\nagent: repo:ethosengine/elohim\n",
        );
        write(
            &root,
            ".epr-meta/collective.json",
            include_str!("../../../../.epr-meta/collective.json"),
        );
        write(
            &root,
            ".eprfs/status/affiliations.jsonl",
            include_str!("../../../../.eprfs/status/affiliations.jsonl"),
        );
        write(&root, &format!(".epr-meta/{HABIT}.habit.md"), &habit(HABIT));
        write(&root, ".claude/epr-meta/recipes.yaml", RECIPES);
        write(&root, ".gitignore", ".eprfs/\n");
        git(&root, &["init", "-q"]);
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-qm", "fixture"]);

        let tools = TempDir::new().unwrap();
        let stub = tools.path().join("brit-build-ref");
        std::fs::write(&stub, STUB).unwrap();
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        exec_settle::settle_exec(&stub, &["--exec-probe"]);
        // A key generated for this fixture alone, in its own temporary config directory.
        let key = tools.path().join("config/elohim/device/ed25519.seed");
        DeviceKey::load_or_generate(&key).unwrap();
        let fx = Self { repo, tools };
        fx.ok(&["flow", "project", "--any-commit", "--json"]);
        fx.ok(&[
            "actor",
            "claim",
            "--as",
            MATTHEW,
            "--session",
            MAPPER,
            "--json",
        ]);
        fx.ok(&[
            "actor",
            "claim",
            "--as",
            "agent:implementer@claude-opus-5-5",
            "--session",
            IMPLEMENTER,
            "--json",
        ]);
        fx
    }

    fn root(&self) -> &Path {
        self.repo.path()
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_epr"));
        for (name, _) in std::env::vars().filter(|(name, _)| {
            name.starts_with("ELOHIM_") || name.starts_with("EPR_") || name.starts_with("GIT_")
        }) {
            command.env_remove(name);
        }
        command
            .args(args)
            .current_dir(self.root())
            .env("EPR_UNDER_TEST", "1")
            .env(
                "BRIT_BUILD_REF_BIN",
                self.tools.path().join("brit-build-ref"),
            )
            .env("COVENANT_STUB_STORE", self.tools.path().join("store"))
            .env_remove(DEVICE_KEY_ENV)
            .env("BERTH_BIN", self.tools.path().join("no-berth"))
            .env("XDG_CONFIG_HOME", self.tools.path().join("config"))
            .env("XDG_CACHE_HOME", self.tools.path().join("cache-home"))
            .env("EPR_STORE", self.root().join(".eprfs"))
            .env_remove("CLAUDE_CODE_SESSION_ID")
            .env_remove("CLAUDE_SESSION_ID");
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }

    fn ok(&self, args: &[&str]) -> Value {
        let out = self.run(args);
        assert!(
            out.status.success(),
            "{args:?}: {} {}",
            String::from_utf8_lossy(&out.stderr),
            String::from_utf8_lossy(&out.stdout)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }

    fn refused(&self, args: &[&str]) -> String {
        let before = self.records().len();
        let out = self.run(args);
        assert!(
            !out.status.success(),
            "{args:?} should refuse: {}",
            String::from_utf8_lossy(&out.stdout)
        );
        assert_eq!(self.records().len(), before, "a refusal appends nothing");
        String::from_utf8_lossy(&out.stderr).to_string()
    }

    fn edit(&self, path: &str, text: &str) {
        write(self.root(), path, text);
        git(self.root(), &["add", "-A"]);
        git(self.root(), &["commit", "-qm", &format!("edit {path}")]);
        self.ok(&["flow", "project", "--any-commit", "--json"]);
    }

    fn ids(&self, text: &str) -> Vec<String> {
        gaps::decompose(&gaps::slug_for(Path::new(PLAN)), text, Vec::new())
            .items
            .into_iter()
            .map(|item| item.id)
            .collect()
    }

    fn records(&self) -> Vec<(Cid, FlowRecord)> {
        SidecarFlowStore::open(self.root())
            .unwrap()
            .records()
            .unwrap()
    }

    /// The positional intent minted for `id` on `body`.
    fn old_intent(&self, body: &str, id: &str) -> Cid {
        let scope = flow::body_cid(body);
        self.records()
            .into_iter()
            .find_map(|(cid, record)| match record {
                FlowRecord::Intent(i)
                    if i.in_scope_of == scope
                        && i.resource_spec.classified_as.get(1).map(String::as_str) == Some(id) =>
                {
                    Some(cid)
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("no positional intent {id}"))
    }

    fn covenant(&self, session: &str, args: &[&str]) -> String {
        let mut all = vec!["covenant", "record", "--repo"];
        let root = self.root().to_str().unwrap().to_string();
        all.push(&root);
        all.extend(["--session", session]);
        all.extend(args);
        all.push("--json");
        self.ok(&all)["cid"].as_str().unwrap().to_string()
    }

    fn affirm(&self, session: &str) -> String {
        self.covenant(
            session,
            &[
                "--kind",
                "affirmsStewardOfRecord",
                "--party",
                MATTHEW,
                "--quote",
                "yes, I stand",
            ],
        )
    }

    /// A declaresPurpose clause in `session` with this write-set.
    fn purpose(&self, session: &str, write_set: &[&str]) -> String {
        let mut args = vec![
            "--kind",
            "declaresPurpose",
            "--party",
            MATTHEW,
            "--quote",
            "map the old records",
            "--purpose",
            "Map the old positional records to their named stations",
        ];
        for entry in write_set {
            args.extend(["--write-set", entry]);
        }
        self.covenant(session, &args)
    }

    /// The steward's grant for this fixture: affirmed, the plan and the ledger.
    fn grant(&self) -> String {
        self.affirm(MAPPER);
        self.purpose(MAPPER, &[PLAN, LEDGER])
    }

    fn map(&self, on: &str, station: &str, clause: &str) -> Output {
        self.run(&[
            "flow",
            "note",
            "--on",
            on,
            "--kind",
            "ruling",
            "--station",
            station,
            "--covenant",
            clause,
            "--session",
            MAPPER,
            "--reason",
            "the line was N1 before it was named",
            "--json",
        ])
    }

    fn mapped(&self, on: &str, station: &str, clause: &str) -> Value {
        let out = self.map(on, station, clause);
        assert!(
            out.status.success(),
            "mapping {on} → {station}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice::<Value>(&out.stdout).unwrap()[0].clone()
    }

    fn context(&self, target: &str) -> Value {
        self.ok(&["flow", "context", target, "--json"])
    }

    /// The mappings shown under station `address` in the plan's reconciliation.
    fn station_mappings(&self, address: &str) -> Vec<Value> {
        let context = self.context(PLAN);
        context["reconciliation"]["assertions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["gap_id"] == address)
            .unwrap_or_else(|| panic!("station {address} is read"))
            .get("mappings")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    }

    fn store_file(&self, session: &str) -> PathBuf {
        self.tools
            .path()
            .join("store")
            .join(format!("{}.json", session.replace('/', "__")))
    }

    /// Rewrite one stored clause's fields, as the passage of time or a stub scenario would.
    fn set_clause(&self, session: &str, cid: &str, field: &str, value: Value) {
        let path = self.store_file(session);
        let mut rows: Vec<Value> =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        for row in &mut rows {
            if row["cid"] == cid {
                row["clause"][field] = value.clone();
            }
        }
        std::fs::write(&path, serde_json::to_string(&rows).unwrap()).unwrap();
    }

    /// The mapping note `record_cid`, as recorded.
    fn note(&self, record_cid: &str) -> FlowEvent {
        self.records()
            .into_iter()
            .find_map(|(cid, record)| match record {
                FlowRecord::Event(e) if cid.to_string() == record_cid => Some(e),
                _ => None,
            })
            .unwrap()
    }

    /// Remove one record's line from the ledger, as an append that never landed would leave it.
    fn drop_note(&self, record_cid: &str) {
        let path = self.root().join(LEDGER);
        let text = std::fs::read_to_string(&path).unwrap();
        let needle = format!("\"cid\":\"{record_cid}\"");
        assert!(text.contains(&needle), "{record_cid} is in the ledger");
        let kept: String = text
            .lines()
            .filter(|line| !line.contains(&needle))
            .map(|line| format!("{line}\n"))
            .collect();
        std::fs::write(&path, kept).unwrap();
    }

    /// The CID of the actor claim `session` registered.
    fn claim_pin(&self, session: &str) -> String {
        let text = std::fs::read_to_string(self.root().join(".eprfs/status/actors.jsonl")).unwrap();
        elohim_epr_rea::decode_actor_records(&text)
            .unwrap()
            .into_iter()
            .find_map(|(cid, record)| match record {
                elohim_epr_rea::ActorRecord::Claim(claim) if claim.session == session => {
                    Some(cid.to_string())
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("{session} registered a claim"))
    }

    fn append(&self, event: FlowEvent) -> Cid {
        SidecarFlowStore::open(self.root())
            .unwrap()
            .append(FlowRecord::Event(event))
            .unwrap()
    }
}

/// A copy of `event` with each `prefix` slot set to `value` (appended outside the verb).
fn variant(event: &FlowEvent, changes: &[(&str, &str)]) -> FlowEvent {
    let mut event = event.clone();
    for (prefix, value) in changes {
        match event
            .classified_as
            .iter_mut()
            .find(|s| s.starts_with(prefix))
        {
            Some(slot) => *slot = format!("{prefix}{value}"),
            None => event.classified_as.push(format!("{prefix}{value}")),
        }
    }
    event
}

fn n1() -> String {
    format!("{HABIT}/N1")
}

fn n2() -> String {
    format!("{HABIT}/N2")
}

// ── Admission ──────────────────────────────────────────────────────────────────────────────────

#[test]
fn a_mapping_records_its_station_clause_and_admission_and_lists_old_records_as_reconstructed() {
    let fx = Fixture::new();
    let clause = fx.grant();
    let id = fx.ids(BEFORE)[0].clone();
    let old = fx.old_intent(BEFORE, &id);
    let outcome = fx.mapped(&old.to_string(), &n1(), &clause);
    assert_eq!(outcome["appended"], true);
    assert_eq!(outcome["legacy_id"], id.as_str());
    assert_eq!(outcome["found_in"], json!(["main"]));
    assert_eq!(outcome["plan"], PLAN);

    // The note: a ruling on the old intent, with every slot §7.2 names.
    let note = fx.note(outcome["record_cid"].as_str().unwrap());
    assert_eq!(note.resource, old);
    assert_eq!(note.action, ReaVerb::Cite);
    assert_eq!(note.provider.0, MATTHEW);
    let slots = &note.classified_as;
    assert_eq!(slots[0], "run:ruling");
    assert!(slots
        .iter()
        .any(|s| s.starts_with("reason:") && s.contains(mapping::RECONSTRUCTED)));
    assert!(slots.contains(&format!("station:{}", n1())));
    let (station_intent, _) = flow::stations::intent_for(HABIT, "N1").unwrap();
    assert!(slots.contains(&format!("station-intent:{station_intent}")));
    assert!(slots.contains(&format!("legacy-id:{id}")));
    assert!(slots.contains(&format!("covenant:{clause}")));
    assert!(slots.iter().any(|s| s.starts_with("admitted-at:")));
    assert!(slots.iter().any(|s| s.starts_with("actor-claim:")));

    // The reading: followed, the old intent and its claim reconstructed under N1.
    let mappings = fx.station_mappings(&n1());
    assert_eq!(mappings.len(), 1, "{mappings:?}");
    let m = &mappings[0];
    assert_eq!(m["followed"], true, "{m}");
    assert_eq!(m["reading"], "reconstructed");
    let kinds: Vec<&str> = m["records"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            assert_eq!(r["reading"], "reconstructed");
            r["kind"].as_str().unwrap()
        })
        .collect();
    assert!(
        kinds.contains(&"intent") && kinds.contains(&"commitment"),
        "{kinds:?}"
    );

    // The same mapping again is a no-op.
    let again = fx.mapped(&old.to_string(), &n1(), &clause);
    assert_eq!(again["appended"], false);
    assert_eq!(again["record_cid"], outcome["record_cid"]);
}

#[test]
fn a_mapping_raises_no_records_standing() {
    let fx = Fixture::new();
    let clause = fx.grant();
    let old = fx.old_intent(BEFORE, &fx.ids(BEFORE)[0]);
    let before = fx.context(PLAN);
    fx.mapped(&old.to_string(), &n1(), &clause);
    let after = fx.context(PLAN);
    let state = |c: &Value| {
        c["reconciliation"]["assertions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["gap_id"] == n1())
            .map(|a| {
                (
                    a["authored_state"].clone(),
                    a["acceptance"].clone(),
                    a["commitments"].clone(),
                )
            })
            .unwrap()
    };
    assert_eq!(
        state(&before),
        state(&after),
        "a mapping never changes a station's state"
    );
    assert_eq!(state(&after).0, "open");
    // And the reconstructed records no longer read as unverified label matches.
    let label_matches = |c: &Value| {
        c["reconciliation"]["historical_candidates"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|h| h["record"] == old.to_string())
            .count()
    };
    assert_eq!(label_matches(&after), 0);
}

#[test]
fn a_mapping_is_refused_with_no_verified_clause() {
    let fx = Fixture::new();
    fx.affirm(MAPPER);
    let old = fx.old_intent(BEFORE, &fx.ids(BEFORE)[0]).to_string();
    let unknown = "bafkreigh2akiscaildcqabsyg3dfr6chu3fgpregiymsck7e7aqa4s52zy";
    let error = fx.refused(&[
        "flow",
        "note",
        "--on",
        &old,
        "--kind",
        "ruling",
        "--station",
        &n1(),
        "--covenant",
        unknown,
        "--session",
        MAPPER,
        "--reason",
        "r",
    ]);
    assert!(error.contains("not verified"), "{error}");
    let error = fx.refused(&[
        "flow",
        "note",
        "--on",
        &old,
        "--kind",
        "ruling",
        "--station",
        &n1(),
        "--session",
        MAPPER,
        "--reason",
        "r",
    ]);
    assert!(error.contains("--covenant"), "{error}");
}

#[test]
fn a_mapping_is_refused_with_a_clause_from_another_session() {
    let fx = Fixture::new();
    fx.ok(&[
        "actor",
        "claim",
        "--as",
        MATTHEW,
        "--session",
        "other-session",
        "--json",
    ]);
    fx.affirm("other-session");
    let clause = fx.purpose("other-session", &[PLAN, LEDGER]);
    let old = fx.old_intent(BEFORE, &fx.ids(BEFORE)[0]).to_string();
    let out = fx.map(&old, &n1(), &clause);
    assert!(!out.status.success());
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(
        error.contains("belongs to session `other-session`"),
        "{error}"
    );
}

#[test]
fn a_session_label_matches_after_normalizing_its_generation() {
    let fx = Fixture::new();
    // The clauses a successor generation records live under `<id>/generations/2`.
    let clause = fx.grant();
    let generation = format!("{MAPPER}/generations/2");
    let rows: Vec<Value> =
        serde_json::from_str(&std::fs::read_to_string(fx.store_file(MAPPER)).unwrap()).unwrap();
    let moved: Vec<Value> = rows
        .into_iter()
        .map(|mut row| {
            row["clause"]["session"] = json!(generation);
            row
        })
        .collect();
    std::fs::remove_file(fx.store_file(MAPPER)).unwrap();
    std::fs::write(
        fx.store_file(&generation),
        serde_json::to_string(&moved).unwrap(),
    )
    .unwrap();
    let old = fx.old_intent(BEFORE, &fx.ids(BEFORE)[0]).to_string();
    assert_eq!(fx.mapped(&old, &n1(), &clause)["appended"], true);
    assert_eq!(fx.station_mappings(&n1())[0]["followed"], true);
}

#[test]
fn a_write_set_must_list_the_ledger_exactly_and_cover_the_plan() {
    let fx = Fixture::new();
    fx.affirm(MAPPER);
    let old = fx.old_intent(BEFORE, &fx.ids(BEFORE)[0]).to_string();
    for (write_set, why) in [
        (vec![PLAN], "does not list the ledger"),
        (vec![PLAN, ".eprfs/status/**"], "does not list the ledger"),
        (
            vec![LEDGER, "genesis/docs/other/*.md"],
            "does not cover the plan",
        ),
    ] {
        let clause = fx.purpose(MAPPER, &write_set);
        let out = fx.map(&old, &n1(), &clause);
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(
            !out.status.success() && error.contains(why),
            "{write_set:?}: {error}"
        );
    }
    // A glob over the plans does cover the plan, with the ledger named exactly.
    let clause = fx.purpose(MAPPER, &["genesis/docs/superpowers/plans/*.md", LEDGER]);
    assert_eq!(fx.mapped(&old, &n1(), &clause)["appended"], true);
}

#[test]
fn a_revoked_clause_admits_no_mapping() {
    let fx = Fixture::new();
    let clause = fx.grant();
    fx.covenant(
        MAPPER,
        &[
            "--kind",
            "revokesClause",
            "--party",
            MATTHEW,
            "--quote",
            "withdrawn",
            "--revokes",
            &clause,
        ],
    );
    let old = fx.old_intent(BEFORE, &fx.ids(BEFORE)[0]).to_string();
    let out = fx.map(&old, &n1(), &clause);
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success() && error.contains("revoked"),
        "{error}"
    );
}

#[test]
fn the_mapper_is_a_session_never_a_bare_as() {
    let fx = Fixture::new();
    let clause = fx.grant();
    let old = fx.old_intent(BEFORE, &fx.ids(BEFORE)[0]).to_string();
    let error = fx.refused(&[
        "flow",
        "note",
        "--on",
        &old,
        "--kind",
        "ruling",
        "--station",
        &n1(),
        "--covenant",
        &clause,
        "--as",
        "agent:mapper@x",
        "--session",
        MAPPER,
        "--reason",
        "r",
    ]);
    assert!(error.contains("never a bare `--as`"), "{error}");
    let error = fx.refused(&[
        "flow",
        "note",
        "--on",
        &old,
        "--kind",
        "ruling",
        "--station",
        &n1(),
        "--covenant",
        &clause,
        "--reason",
        "r",
    ]);
    assert!(error.contains("--session"), "{error}");
    let error = fx.refused(&[
        "flow",
        "note",
        "--on",
        &old,
        "--kind",
        "observation",
        "--station",
        &n1(),
        "--covenant",
        &clause,
        "--session",
        MAPPER,
        "--reason",
        "r",
    ]);
    assert!(error.contains("ruling"), "{error}");
}

#[test]
fn a_destination_must_be_a_station_declared_now() {
    let fx = Fixture::new();
    let clause = fx.grant();
    let old = fx.old_intent(BEFORE, &fx.ids(BEFORE)[0]).to_string();
    // A station that is only in the ledger: claimed once, then its line removed.
    fx.ok(&[
        "flow",
        "claim",
        "--on",
        &n2(),
        "--session",
        IMPLEMENTER,
        "--json",
    ]);
    fx.edit(
        PLAN,
        "---\nkind: work\n---\n\n# N\n\n- [ ] **N1** — plain work (serves push-gate-pays-once)\n",
    );
    for station in [n2(), format!("{HABIT}/Nowhere")] {
        let out = fx.map(&old, &station, &clause);
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(
            !out.status.success() && error.contains("not declared now"),
            "{station}: {error}"
        );
    }
}

#[test]
fn only_a_legacy_positional_intent_can_be_mapped() {
    let fx = Fixture::new();
    let clause = fx.grant();
    let (station_intent, _) = flow::stations::intent_for(HABIT, "N2").unwrap();
    fx.ok(&[
        "flow",
        "claim",
        "--on",
        &n2(),
        "--session",
        IMPLEMENTER,
        "--json",
    ]);
    let out = fx.map(&station_intent.to_string(), &n1(), &clause);
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success() && error.contains("not a legacy intent"),
        "{error}"
    );
    let out = fx.map(
        "bafkreigh2akiscaildcqabsyg3dfr6chu3fgpregiymsck7e7aqa4s52zy",
        &n1(),
        &clause,
    );
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success() && error.contains("names no intent"),
        "{error}"
    );
}

#[test]
fn a_second_mapping_to_a_different_station_is_refused() {
    let fx = Fixture::new();
    let clause = fx.grant();
    let old = fx.old_intent(BEFORE, &fx.ids(BEFORE)[0]).to_string();
    fx.mapped(&old, &n1(), &clause);
    let out = fx.map(&old, &n2(), &clause);
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success() && error.contains("already mapped"),
        "{error}"
    );
}

#[test]
fn an_ambiguous_slug_id_is_refused_naming_each_intent() {
    let fx = Fixture::bare();
    // `#1` on two earlier bodies.
    fx.edit(PLAN, BEFORE);
    let middle =
        "---\nkind: work\n---\n\n# N, revised\n\n- [ ] plain work\n- [ ] other plain work\n";
    fx.edit(PLAN, middle);
    fx.edit(PLAN, AFTER);
    let clause = fx.grant();
    let id = fx.ids(BEFORE)[0].clone();
    assert_eq!(fx.ids(middle)[0], id);
    let out = fx.map(&id, &n1(), &clause);
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success() && error.contains("map one by its CID"),
        "{error}"
    );
    for body in [BEFORE, middle] {
        assert!(
            error.contains(&fx.old_intent(body, &id).to_string()),
            "{error}"
        );
    }
}

#[test]
fn mappings_are_made_only_in_the_main_checkout() {
    let fx = Fixture::new();
    let clause = fx.grant();
    let old = fx.old_intent(BEFORE, &fx.ids(BEFORE)[0]).to_string();
    let linked = fx.root().join("linked");
    git(
        fx.root(),
        &["worktree", "add", "-q", linked.to_str().unwrap()],
    );
    let out = fx
        .command(&[
            "flow",
            "note",
            "--root",
            linked.to_str().unwrap(),
            "--on",
            &old,
            "--kind",
            "ruling",
            "--station",
            &n1(),
            "--covenant",
            &clause,
            "--session",
            MAPPER,
            "--reason",
            "r",
        ])
        .output()
        .unwrap();
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success() && error.contains("judged against the main checkout's tree"),
        "{error}"
    );
}

// ── Reading ────────────────────────────────────────────────────────────────────────────────────

#[test]
fn a_clause_revoked_after_mapping_reads_authority_revoked_and_is_not_followed() {
    let fx = Fixture::new();
    let clause = fx.grant();
    let old = fx.old_intent(BEFORE, &fx.ids(BEFORE)[0]).to_string();
    fx.mapped(&old, &n1(), &clause);
    fx.covenant(
        MAPPER,
        &[
            "--kind",
            "revokesClause",
            "--party",
            MATTHEW,
            "--quote",
            "withdrawn",
            "--revokes",
            &clause,
        ],
    );
    let m = &fx.station_mappings(&n1())[0];
    assert_eq!(m["followed"], false, "{m}");
    assert_eq!(m["authority"], "authority revoked");
    assert!(m["records"].as_array().unwrap().is_empty());
}

#[test]
fn an_admission_instant_outside_the_clause_validity_is_not_followed() {
    let fx = Fixture::new();
    let clause = fx.grant();
    let old = fx.old_intent(BEFORE, &fx.ids(BEFORE)[0]);
    fx.mapped(&old.to_string(), &n1(), &clause);
    // The same mapping for N2's old intent, appended outside the verb with an instant before
    // the clause was valid.
    let other = fx.old_intent(BEFORE, &fx.ids(BEFORE)[1]);
    let base = fx.note(fx.station_mappings(&n1())[0]["note"].as_str().unwrap());
    let (n2_intent, _) = flow::stations::intent_for(HABIT, "N2").unwrap();
    let mut event = variant(
        &base,
        &[
            ("station:", &n2()),
            ("station-intent:", &n2_intent.to_string()),
            ("legacy-id:", &fx.ids(BEFORE)[1]),
            ("admitted-at:", "2020-01-01T00:00:00Z"),
            ("batch:", "hand-written"),
        ],
    );
    event.resource = other;
    event.classified_as[1] = other.to_string();
    fx.append(event);
    let m = &fx.station_mappings(&n2())[0];
    assert_eq!(m["followed"], false, "{m}");
    assert!(
        m["reading"]
            .as_str()
            .unwrap()
            .contains("outside its validity"),
        "{m}"
    );
}

#[test]
fn after_the_clause_expires_a_mapping_reads_unmeasured_and_is_still_followed() {
    let fx = Fixture::new();
    let clause = fx.grant();
    let old = fx.old_intent(BEFORE, &fx.ids(BEFORE)[0]).to_string();
    let made = fx.mapped(&old, &n1(), &clause);
    let admitted = made["admitted_at"].as_str().unwrap().to_string();
    // Time passes: the clause ends one second after the admission instant, in the past now.
    let until = chrono::DateTime::parse_from_rfc3339(&admitted).unwrap() + TimeDelta::seconds(1);
    fx.set_clause(MAPPER, &clause, "validUntil", json!(until.to_rfc3339()));
    // Make sure "now" is past it.
    std::thread::sleep(std::time::Duration::from_millis(1500));
    assert!(Utc::now() > until);
    let m = &fx.station_mappings(&n1())[0];
    assert_eq!(m["followed"], true, "{m}");
    assert!(
        m["authority"]
            .as_str()
            .unwrap()
            .starts_with("unmeasured after"),
        "{m}"
    );
}

#[test]
fn two_mappings_of_one_intent_to_different_stations_are_a_conflict() {
    let fx = Fixture::new();
    let clause = fx.grant();
    let old = fx.old_intent(BEFORE, &fx.ids(BEFORE)[0]).to_string();
    let made = fx.mapped(&old, &n1(), &clause);
    let base = fx.note(made["record_cid"].as_str().unwrap());
    let (n2_intent, _) = flow::stations::intent_for(HABIT, "N2").unwrap();
    let second = fx.append(variant(
        &base,
        &[
            ("station:", &n2()),
            ("station-intent:", &n2_intent.to_string()),
        ],
    ));
    for (address, other) in [
        (n1(), second.to_string()),
        (n2(), made["record_cid"].as_str().unwrap().to_string()),
    ] {
        let m = &fx.station_mappings(&address)[0];
        assert_eq!(m["followed"], false, "{m}");
        let reading = m["reading"].as_str().unwrap();
        assert!(
            reading.contains("conflict") && reading.contains(&other),
            "{reading}"
        );
    }
}

#[test]
fn a_lone_mapping_with_a_wrong_destination_cid_is_shown_and_not_followed() {
    let fx = Fixture::new();
    let clause = fx.grant();
    let old = fx.old_intent(BEFORE, &fx.ids(BEFORE)[0]).to_string();
    let made = fx.mapped(&old, &n1(), &clause);
    let base = fx.note(made["record_cid"].as_str().unwrap());
    let other = fx.old_intent(BEFORE, &fx.ids(BEFORE)[1]);
    let mut event = variant(
        &base,
        &[
            ("station:", &n2()),
            (
                "station-intent:",
                "bafkreigh2akiscaildcqabsyg3dfr6chu3fgpregiymsck7e7aqa4s52zy",
            ),
            ("legacy-id:", &fx.ids(BEFORE)[1]),
        ],
    );
    event.resource = other;
    event.classified_as[1] = other.to_string();
    fx.append(event);
    let m = &fx.station_mappings(&n2())[0];
    assert_eq!(m["followed"], false, "{m}");
    assert!(
        m["reading"].as_str().unwrap().contains("destination CID"),
        "{m}"
    );
}

#[test]
fn a_mapping_from_the_old_intent_is_shown_on_its_own_context() {
    let fx = Fixture::new();
    let clause = fx.grant();
    let old = fx.old_intent(BEFORE, &fx.ids(BEFORE)[0]).to_string();
    fx.mapped(&old, &n1(), &clause);
    let context = fx.context(&old);
    let mappings = context["reconciliation"]["mappings"].as_array().unwrap();
    assert_eq!(mappings.len(), 1);
    assert_eq!(mappings[0]["station"], n1());
}

#[test]
fn a_mapped_review_reads_independent_only_from_neither_mapper_nor_implementer() {
    let fx = Fixture::bare();
    fx.edit(PLAN, BEFORE);
    let id = fx.ids(BEFORE)[0].clone();
    let claim = fx.ok(&[
        "flow",
        "claim",
        "--on",
        &id,
        "--session",
        IMPLEMENTER,
        "--json",
    ]);
    let commitment: Cid = claim["commitment_cid"].as_str().unwrap().parse().unwrap();
    let event = |provider: &str, action: ReaVerb, slots: &[&str]| FlowEvent {
        action,
        provider: AgentRef(provider.into()),
        receiver: AgentRef("repo:ethosengine/elohim".into()),
        resource: flow::body_cid(&format!("{provider} {slots:?}")),
        quantity: Magnitude::Count {
            value: 1.0,
            unit: "task-report".into(),
        },
        process: None,
        in_scope_of: flow::body_cid(BEFORE),
        fulfills: vec![commitment],
        satisfies: vec![],
        occurred_at: "2026-12-09T00:00:00Z".into(),
        classified_as: slots.iter().map(|s| s.to_string()).collect(),
    };
    fx.append(event(
        "agent:implementer@claude-opus-5-5",
        ReaVerb::Produce,
        &["run:report"],
    ));
    let reviewer = fx.append(event(
        "agent:reviewer@codex",
        ReaVerb::Cite,
        &["run:verdict", "x", "reason:ok", "verdict:approved"],
    ));
    let own = fx.append(event(
        "agent:implementer@claude-opus-5-5",
        ReaVerb::Cite,
        &["run:verdict", "y", "reason:mine", "verdict:approved"],
    ));
    let mapper = fx.append(event(
        MATTHEW,
        ReaVerb::Cite,
        &["run:verdict", "z", "reason:as mapper", "verdict:approved"],
    ));
    fx.edit(PLAN, AFTER);
    let clause = fx.grant();
    fx.mapped(&fx.old_intent(BEFORE, &id).to_string(), &n1(), &clause);
    let m = &fx.station_mappings(&n1())[0];
    let of = |cid: Cid| {
        m["records"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["record"] == cid.to_string())
            .unwrap_or_else(|| panic!("{cid} is listed: {m}"))["independence"]
            .as_str()
            .unwrap()
            .to_string()
    };
    // A provider string is not registration: an unpinned review is unmeasured, never independent.
    assert!(of(reviewer).starts_with("unmeasured"), "{}", of(reviewer));
    assert!(of(own).contains("the reviewer is the implementer"));
    assert!(of(mapper).contains("the reviewer is the mapper"));
}

#[test]
fn a_pinned_review_from_another_claim_and_session_reads_independent() {
    let fx = Fixture::bare();
    fx.ok(&[
        "actor",
        "claim",
        "--as",
        "agent:reviewer@codex",
        "--session",
        REVIEWER,
        "--json",
    ]);
    fx.edit(PLAN, BEFORE);
    let id = fx.ids(BEFORE)[0].clone();
    let claim = fx.ok(&[
        "flow",
        "claim",
        "--on",
        &id,
        "--session",
        IMPLEMENTER,
        "--json",
    ]);
    let commitment: Cid = claim["commitment_cid"].as_str().unwrap().parse().unwrap();
    let implementer_pin = format!("actor-claim:{}", fx.claim_pin(IMPLEMENTER));
    let reviewer_pin = format!("actor-claim:{}", fx.claim_pin(REVIEWER));
    let event = |provider: &str, action: ReaVerb, slots: &[&str]| FlowEvent {
        action,
        provider: AgentRef(provider.into()),
        receiver: AgentRef("repo:ethosengine/elohim".into()),
        resource: flow::body_cid(&format!("{provider} {slots:?}")),
        quantity: Magnitude::Count {
            value: 1.0,
            unit: "task-report".into(),
        },
        process: None,
        in_scope_of: flow::body_cid(BEFORE),
        fulfills: vec![commitment],
        satisfies: vec![],
        occurred_at: "2026-12-09T00:00:00Z".into(),
        classified_as: slots.iter().map(|s| s.to_string()).collect(),
    };
    fx.append(event(
        "agent:implementer@claude-opus-5-5",
        ReaVerb::Produce,
        &["run:report", &implementer_pin],
    ));
    let reviewer = fx.append(event(
        "agent:reviewer@codex",
        ReaVerb::Cite,
        &[
            "run:verdict",
            "x",
            "reason:ok",
            "verdict:approved",
            &reviewer_pin,
        ],
    ));
    // Another provider string, but the implementer's own pinned claim.
    let borrowed = fx.append(event(
        "agent:someone-else@x",
        ReaVerb::Cite,
        &[
            "run:verdict",
            "y",
            "reason:borrowed",
            "verdict:approved",
            &implementer_pin,
        ],
    ));
    fx.edit(PLAN, AFTER);
    let clause = fx.grant();
    fx.mapped(&fx.old_intent(BEFORE, &id).to_string(), &n1(), &clause);
    let m = &fx.station_mappings(&n1())[0];
    let of = |cid: Cid| {
        m["records"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["record"] == cid.to_string())
            .unwrap_or_else(|| panic!("{cid} is listed: {m}"))["independence"]
            .as_str()
            .unwrap()
            .to_string()
    };
    assert_eq!(of(reviewer), "independent", "{m}");
    assert!(
        of(borrowed).contains("the reviewer is the implementer"),
        "{}",
        of(borrowed)
    );
}

// ── Other stores and old ids ───────────────────────────────────────────────────────────────────

#[test]
fn the_same_legacy_intent_in_two_archives_is_one_target() {
    // The legacy intent lives only in another repository's ledger, copied into two archives.
    let elsewhere = Fixture::bare();
    let other = "genesis/docs/superpowers/plans/archived.md";
    let text = "---\nkind: work\n---\n\n# A\n\n- [ ] archived work\n";
    write(elsewhere.root(), other, text);
    git(elsewhere.root(), &["add", "-A"]);
    git(elsewhere.root(), &["commit", "-qm", "archived"]);
    elsewhere.ok(&["flow", "project", "--any-commit", "--json"]);
    let ledger = std::fs::read_to_string(elsewhere.root().join(LEDGER)).unwrap();
    let id = gaps::decompose(&gaps::slug_for(Path::new(other)), text, Vec::new()).items[0]
        .id
        .clone();
    let line = ledger
        .lines()
        .find(|l| l.contains(&format!("\"{id}\"")))
        .unwrap()
        .to_string();
    let cid = line.split('"').nth(3).unwrap().to_string();

    let fx = Fixture::new();
    for archive in ["one-20261201", "two-20261202"] {
        write(
            fx.root(),
            &format!(".eprfs/status/retired/{archive}/flows.jsonl"),
            &format!("{line}\n"),
        );
    }
    let clause = fx.grant();
    // By its slug id too: one CID, however many stores hold it.
    let made = fx.mapped(&id, &n1(), &clause);
    assert_eq!(made["legacy_intent"], cid.as_str());
    assert_eq!(
        made["found_in"],
        json!(["retired one-20261201", "retired two-20261202"])
    );
    let m = &fx.station_mappings(&n1())[0];
    assert_eq!(m["followed"], true, "{m}");
    assert_eq!(m["found_in"].as_array().unwrap().len(), 2);
}

#[test]
fn an_old_slug_id_resolves_through_its_mapping() {
    let fx = Fixture::new();
    let clause = fx.grant();
    let id = fx.ids(BEFORE)[1].clone();
    fx.mapped(&fx.old_intent(BEFORE, &id).to_string(), &n2(), &clause);
    // A claim and a note by the old id land on the station it continues.
    let claim = fx.ok(&[
        "flow",
        "claim",
        "--on",
        &id,
        "--session",
        IMPLEMENTER,
        "--json",
    ]);
    assert_eq!(claim["gap_id"], n2(), "{claim}");
    let note = fx.ok(&[
        "flow",
        "note",
        "--on",
        &id,
        "--kind",
        "observation",
        "--reason",
        "by the old id",
        "--session",
        IMPLEMENTER,
        "--json",
    ]);
    assert_eq!(note["on"], n2(), "{note}");
}

#[test]
fn an_old_slug_id_mapped_to_two_stations_is_ambiguous() {
    let fx = Fixture::bare();
    fx.edit(PLAN, BEFORE);
    let middle =
        "---\nkind: work\n---\n\n# N, revised\n\n- [ ] plain work\n- [ ] other plain work\n";
    fx.edit(PLAN, middle);
    fx.edit(PLAN, AFTER);
    let clause = fx.grant();
    let id = fx.ids(BEFORE)[0].clone();
    fx.mapped(&fx.old_intent(BEFORE, &id).to_string(), &n1(), &clause);
    fx.mapped(&fx.old_intent(middle, &id).to_string(), &n2(), &clause);
    let out = fx.run(&[
        "flow",
        "claim",
        "--on",
        &id,
        "--session",
        IMPLEMENTER,
        "--json",
    ]);
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success() && error.contains("ambiguous"),
        "{error}"
    );
}

// ── Batch ──────────────────────────────────────────────────────────────────────────────────────

#[test]
fn reconcile_maps_every_row_of_a_file_or_none() {
    let fx = Fixture::new();
    let clause = fx.grant();
    let ids = fx.ids(BEFORE);
    let first = fx.old_intent(BEFORE, &ids[0]);
    let second = fx.old_intent(BEFORE, &ids[1]);
    let bad = format!(
        "old_intent_cid\tgap_id\tproposed_station\tevidence\n{first}\t{}\t{}\tline one\n{second}\t{}\t{HABIT}/Nowhere\tline two\n",
        ids[0],
        n1(),
        ids[1]
    );
    write(fx.root(), "map-bad.tsv", &bad);
    let error = fx.refused(&[
        "flow",
        "reconcile",
        "--map",
        "map-bad.tsv",
        "--covenant",
        &clause,
        "--session",
        MAPPER,
    ]);
    assert!(error.contains("not declared now"), "{error}");

    let good = format!(
        "# candidates\nold_intent_cid\tgap_id\tproposed_station\tevidence\n{first}\t{}\t{}\tline one\n{second}\t{}\t{}\t\nbafkreigh2akiscaildcqabsyg3dfr6chu3fgpregiymsck7e7aqa4s52zy\tx#9\tnone\tno station\n",
        ids[0],
        n1(),
        ids[1],
        n2()
    );
    write(fx.root(), "map.tsv", &good);
    let outcomes = fx.ok(&[
        "flow",
        "reconcile",
        "--map",
        "map.tsv",
        "--covenant",
        &clause,
        "--session",
        MAPPER,
        "--json",
    ]);
    let outcomes = outcomes.as_array().unwrap();
    assert_eq!(outcomes.len(), 2);
    assert!(outcomes.iter().all(|o| o["appended"] == true));
    assert!(outcomes[0]["reason"]
        .as_str()
        .unwrap()
        .starts_with("reconstructed after the fact from map map.tsv"));
    assert!(outcomes[0]["reason"]
        .as_str()
        .unwrap()
        .ends_with("line one"));
    assert_eq!(fx.station_mappings(&n1())[0]["followed"], true);
    assert_eq!(fx.station_mappings(&n2())[0]["followed"], true);
}

#[test]
fn a_headerless_map_reads_intent_station_and_reason_columns() {
    let rows = mapping::parse_map(
        "\n# a comment\nbafyfirst\tpush-gate-pays-once/A\twhy\nbafysecond\t-\n",
        "m.tsv",
    )
    .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].on, "bafyfirst");
    assert_eq!(rows[0].station, "push-gate-pays-once/A");
    assert!(rows[0].reason.ends_with(": why"), "{}", rows[0].reason);
    assert!(rows[0].reason.contains("row 3"), "{}", rows[0].reason);
}

// ── Review fixes: conflicts, batches, aliases, archived history ────────────────────────────────

#[test]
fn a_conflict_holds_when_one_member_fails_its_recheck() {
    let fx = Fixture::new();
    let clause = fx.grant();
    let old = fx.old_intent(BEFORE, &fx.ids(BEFORE)[0]).to_string();
    let made = fx.mapped(&old, &n1(), &clause);
    let base = fx.note(made["record_cid"].as_str().unwrap());
    let (n2_intent, _) = flow::stations::intent_for(HABIT, "N2").unwrap();
    fx.append(variant(
        &base,
        &[
            ("station:", &n2()),
            ("station-intent:", &n2_intent.to_string()),
            ("batch:", "hand-written"),
        ],
    ));
    // N2 is no longer declared: the second mapping fails its own re-check, and the intent is
    // still conflicted.
    fx.edit(
        PLAN,
        "---\nkind: work\n---\n\n# N\n\n- [ ] **N1** — plain work (serves push-gate-pays-once)\n- [ ] other plain work\n",
    );
    let m = &fx.station_mappings(&n1())[0];
    assert_eq!(m["followed"], false, "{m}");
    assert_eq!(m["conflicted"], true, "{m}");
    assert!(m["reading"].as_str().unwrap().contains("conflict"), "{m}");
}

/// A two-row map file over N1's and N2's old intents.
fn two_row_map(fx: &Fixture) -> (Cid, Cid) {
    let ids = fx.ids(BEFORE);
    let (first, second) = (
        fx.old_intent(BEFORE, &ids[0]),
        fx.old_intent(BEFORE, &ids[1]),
    );
    write(
        fx.root(),
        "map.tsv",
        &format!(
            "{first}\t{}\tline one\n{second}\t{}\tline two\n",
            n1(),
            n2()
        ),
    );
    (first, second)
}

fn reconcile(fx: &Fixture, clause: &str) -> Vec<Value> {
    fx.ok(&[
        "flow",
        "reconcile",
        "--map",
        "map.tsv",
        "--covenant",
        clause,
        "--session",
        MAPPER,
        "--json",
    ])
    .as_array()
    .unwrap()
    .clone()
}

/// Every mapping shown under both stations, followed or not.
fn all_mappings(fx: &Fixture) -> Vec<Value> {
    let mut all = fx.station_mappings(&n1());
    all.extend(fx.station_mappings(&n2()));
    all
}

fn batch_of(fx: &Fixture, record_cid: &str) -> String {
    fx.note(record_cid)
        .classified_as
        .iter()
        .find_map(|s| s.strip_prefix("batch:").map(str::to_string))
        .unwrap()
}

#[test]
fn every_note_of_one_run_carries_one_content_derived_batch() {
    let fx = Fixture::new();
    let clause = fx.grant();
    let (first, second) = two_row_map(&fx);
    let outcomes = reconcile(&fx, &clause);
    let pairs =
        std::collections::BTreeSet::from([(first.to_string(), n1()), (second.to_string(), n2())]);
    let x = batch_of(&fx, outcomes[0]["record_cid"].as_str().unwrap());
    assert_eq!(
        x,
        batch_of(&fx, outcomes[1]["record_cid"].as_str().unwrap())
    );
    assert_eq!(x, mapping::batch_id(&pairs, &clause, MAPPER));
    // A single note is a batch over its one pair.
    let lone = Fixture::new();
    let clause = lone.grant();
    let old = lone.old_intent(BEFORE, &lone.ids(BEFORE)[0]);
    let made = lone.mapped(&old.to_string(), &n1(), &clause);
    assert_eq!(
        batch_of(&lone, made["record_cid"].as_str().unwrap()),
        mapping::batch_id(
            &std::collections::BTreeSet::from([(old.to_string(), n1())]),
            &clause,
            MAPPER
        )
    );
    assert_eq!(lone.station_mappings(&n1())[0]["followed"], true);
}

#[test]
fn a_reason_only_duplicate_cannot_complete_a_batch_with_a_missing_row() {
    // Codex counterexample 1: batch X intends I→N1 and J→N2; only I's note survives; another
    // I→N1 note with a different reason keeps X. Two notes, one pair: X is not whole.
    let fx = Fixture::new();
    let clause = fx.grant();
    two_row_map(&fx);
    let outcomes = reconcile(&fx, &clause);
    fx.drop_note(outcomes[1]["record_cid"].as_str().unwrap());
    let base = fx.note(outcomes[0]["record_cid"].as_str().unwrap());
    fx.append(variant(
        &base,
        &[("reason:", "reconstructed after the fact: again")],
    ));
    let shown = fx.station_mappings(&n1());
    assert_eq!(shown.len(), 2, "{shown:?}");
    for m in &shown {
        assert_eq!(m["followed"], false, "{m}");
        assert!(
            m["reading"].as_str().unwrap().contains("incomplete batch"),
            "{m}"
        );
    }
}

#[test]
fn a_reason_only_duplicate_does_not_poison_a_complete_batch() {
    // Codex counterexample 2: X is complete; a reason-only duplicate of I→N1 keeps X. The
    // duplicate is idempotent: every note of X is followed.
    let fx = Fixture::new();
    let clause = fx.grant();
    two_row_map(&fx);
    let outcomes = reconcile(&fx, &clause);
    let base = fx.note(outcomes[0]["record_cid"].as_str().unwrap());
    fx.append(variant(
        &base,
        &[("reason:", "reconstructed after the fact: again")],
    ));
    let all = all_mappings(&fx);
    assert_eq!(all.len(), 3, "{all:?}");
    assert!(all.iter().all(|m| m["followed"] == true), "{all:?}");
}

/// Appends a reason-only copy of batch X's first note with `changes`, then reads every mapping:
/// the copy forms its own (batch, clause, session) group and fails there, and X is untouched.
fn a_foreign_copy_leaves_its_batch_followed(
    fx: &Fixture,
    outcomes: &[Value],
    changes: &[(&str, &str)],
) -> Value {
    let base = fx.note(outcomes[0]["record_cid"].as_str().unwrap());
    let mut changes = changes.to_vec();
    changes.push(("reason:", "copied the batch id from another context"));
    let foreign = fx.append(variant(&base, &changes)).to_string();
    let all = all_mappings(fx);
    assert_eq!(all.len(), 3, "{all:?}");
    for m in &all {
        if m["note"] == foreign.as_str() {
            assert_eq!(m["followed"], false, "{m}");
        } else {
            assert_eq!(m["followed"], true, "{m}");
        }
    }
    all.into_iter()
        .find(|m| m["note"] == foreign.as_str())
        .expect("the foreign note is shown")
}

#[test]
fn a_copied_batch_id_under_another_clause_cannot_poison_the_batch() {
    let fx = Fixture::new();
    // Granted before the run, so the copy's admission instant is inside this clause too and the
    // copy fails only on recomputing its batch.
    let other = fx.grant();
    let clause = fx.purpose(MAPPER, &[PLAN, LEDGER, "elsewhere/**"]);
    assert_ne!(other, clause);
    two_row_map(&fx);
    let outcomes = reconcile(&fx, &clause);
    let foreign =
        a_foreign_copy_leaves_its_batch_followed(&fx, &outcomes, &[("covenant:", &other)]);
    let reading = foreign["reading"].as_str().unwrap();
    assert!(
        reading.contains("incomplete batch") && reading.contains(&other),
        "{foreign}"
    );
}

#[test]
fn a_copied_batch_id_from_another_session_cannot_poison_the_batch() {
    let fx = Fixture::new();
    let clause = fx.grant();
    fx.ok(&[
        "actor",
        "claim",
        "--as",
        "agent:reviewer@codex",
        "--session",
        REVIEWER,
        "--json",
    ]);
    two_row_map(&fx);
    let outcomes = reconcile(&fx, &clause);
    let pin = fx.claim_pin(REVIEWER);
    let foreign =
        a_foreign_copy_leaves_its_batch_followed(&fx, &outcomes, &[("actor-claim:", &pin)]);
    assert!(
        foreign["reading"]
            .as_str()
            .unwrap()
            .starts_with("shown, not followed"),
        "{foreign}"
    );
}

#[test]
fn rerunning_a_map_completes_its_partial_batch() {
    // Codex counterexample 3: only I's note survived. Rerunning the same file recomputes X,
    // leaves I as a no-op and appends J under X, so the batch reads whole and is followed.
    let fx = Fixture::new();
    let clause = fx.grant();
    two_row_map(&fx);
    let outcomes = reconcile(&fx, &clause);
    fx.drop_note(outcomes[1]["record_cid"].as_str().unwrap());
    let partial = fx.station_mappings(&n1());
    assert_eq!(partial[0]["followed"], false, "{partial:?}");
    let rerun = reconcile(&fx, &clause);
    assert_eq!(rerun[0]["appended"], false, "{rerun:?}");
    assert_eq!(rerun[0]["record_cid"], outcomes[0]["record_cid"]);
    assert_eq!(rerun[1]["appended"], true, "{rerun:?}");
    let all = all_mappings(&fx);
    assert_eq!(all.len(), 2, "{all:?}");
    assert!(all.iter().all(|m| m["followed"] == true), "{all:?}");
}

#[test]
fn a_conflicted_slug_id_is_ambiguous_even_when_another_revision_maps_cleanly() {
    let fx = Fixture::bare();
    fx.edit(PLAN, BEFORE);
    let middle =
        "---\nkind: work\n---\n\n# N, revised\n\n- [ ] plain work\n- [ ] other plain work\n";
    fx.edit(PLAN, middle);
    fx.edit(PLAN, AFTER);
    let clause = fx.grant();
    let id = fx.ids(BEFORE)[0].clone();
    let first = fx.old_intent(BEFORE, &id);
    let made = fx.mapped(&first.to_string(), &n1(), &clause);
    let (n2_intent, _) = flow::stations::intent_for(HABIT, "N2").unwrap();
    fx.append(variant(
        &fx.note(made["record_cid"].as_str().unwrap()),
        &[
            ("station:", &n2()),
            ("station-intent:", &n2_intent.to_string()),
            ("batch:", "hand-written"),
        ],
    ));
    // The other revision's intent maps cleanly to N1; the old id must still refuse.
    let other = fx.old_intent(middle, &id);
    fx.mapped(&other.to_string(), &n1(), &clause);
    let out = fx.run(&[
        "flow",
        "claim",
        "--on",
        &id,
        "--session",
        IMPLEMENTER,
        "--json",
    ]);
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success()
            && error.contains("ambiguous")
            && error.contains(&first.to_string())
            && error.contains(&other.to_string()),
        "{error}"
    );
}

#[test]
fn history_held_only_in_an_archive_is_reconstructed_from_there() {
    let elsewhere = Fixture::bare();
    let other = "genesis/docs/superpowers/plans/archived.md";
    let text = "---\nkind: work\n---\n\n# A\n\n- [ ] archived work\n";
    write(elsewhere.root(), other, text);
    git(elsewhere.root(), &["add", "-A"]);
    git(elsewhere.root(), &["commit", "-qm", "archived"]);
    elsewhere.ok(&["flow", "project", "--any-commit", "--json"]);
    let id = gaps::decompose(&gaps::slug_for(Path::new(other)), text, Vec::new()).items[0]
        .id
        .clone();
    let claim = elsewhere.ok(&[
        "flow",
        "claim",
        "--on",
        &id,
        "--session",
        IMPLEMENTER,
        "--json",
    ]);
    let commitment: Cid = claim["commitment_cid"].as_str().unwrap().parse().unwrap();
    let fulfilment = elsewhere.append(FlowEvent {
        action: ReaVerb::Produce,
        provider: AgentRef("agent:implementer@claude-opus-5-5".into()),
        receiver: AgentRef("repo:ethosengine/elohim".into()),
        resource: flow::body_cid("archived report"),
        quantity: Magnitude::Count {
            value: 1.0,
            unit: "task-report".into(),
        },
        process: None,
        in_scope_of: flow::body_cid(text),
        fulfills: vec![commitment],
        satisfies: vec![],
        occurred_at: "2026-12-01T00:00:00Z".into(),
        classified_as: vec!["run:report".into()],
    });
    let intent = elsewhere
        .records()
        .into_iter()
        .find_map(|(cid, record)| match record {
            FlowRecord::Intent(i)
                if i.resource_spec.classified_as.get(1).map(String::as_str) == Some(&id) =>
            {
                Some(cid)
            }
            _ => None,
        })
        .unwrap();

    let fx = Fixture::new();
    write(
        fx.root(),
        ".eprfs/status/retired/one-20261201/flows.jsonl",
        &std::fs::read_to_string(elsewhere.root().join(LEDGER)).unwrap(),
    );
    let clause = fx.grant();
    fx.mapped(&intent.to_string(), &n1(), &clause);
    let m = &fx.station_mappings(&n1())[0];
    assert_eq!(m["followed"], true, "{m}");
    let records = m["records"].as_array().unwrap();
    for (cid, kind) in [
        (intent, "intent"),
        (commitment, "commitment"),
        (fulfilment, "fulfilment"),
    ] {
        let r = records
            .iter()
            .find(|r| r["record"] == cid.to_string())
            .unwrap_or_else(|| panic!("{kind} {cid} is listed: {m}"));
        assert_eq!(r["kind"], kind);
        assert_eq!(r["found_in"], json!(["retired one-20261201"]), "{r}");
    }
}

/// Design 2026-12-10 §7, "A mapping follows its station": a mapping made to N1 while its plan
/// declared it is followed, after N1 moves into a stations file and is renamed N1b (`Was: N1`),
/// under N1b, judged against the stations file's path; its JSON carries `under` only then.
#[test]
fn a_mapping_follows_its_station_across_a_rename() {
    const FILE: &str = ".epr-meta/push-gate-pays-once.stations.md";
    let fx = Fixture::new();
    fx.affirm(MAPPER);
    let clause = fx.purpose(MAPPER, &[PLAN, LEDGER, FILE]);
    let old = fx.old_intent(BEFORE, &fx.ids(BEFORE)[0]).to_string();
    fx.mapped(&old, &n1(), &clause);
    let before = fx.station_mappings(&n1());
    assert_eq!(before.len(), 1);
    assert!(
        before[0].get("under").is_none(),
        "a mapping whose station never moved carries no `under`: {}",
        before[0]
    );
    let stations = |version: u32, body: &str| {
        format!("---\nepr-stations-version: 1\nhabit: {HABIT}\nversion: {version}\n---\n\n{body}")
    };
    fx.edit(
        FILE,
        &stations(1, "- **N1** — plain work\n\n- **N2** — other plain work\n"),
    );
    fx.edit(
        FILE,
        &stations(
            2,
            "- **N1b** — plain work\n\n  Was: N1\n\n- **N2** — other plain work\n",
        ),
    );
    let n1b = format!("{HABIT}/N1b");
    let context = fx.context(FILE);
    let assertion = context["reconciliation"]["assertions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["gap_id"] == n1b.as_str())
        .unwrap_or_else(|| panic!("N1b is read: {context}"))
        .clone();
    let mappings = assertion
        .get("mappings")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(mappings.len(), 1, "{assertion}");
    let m = &mappings[0];
    assert_eq!(m["followed"], true, "{m}");
    assert_eq!(
        m["station"],
        n1().as_str(),
        "the note records its destination"
    );
    assert_eq!(m["under"], json!([n1b]), "{m}");
}
