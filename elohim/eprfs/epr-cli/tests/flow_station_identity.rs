//! A station is seated in its habit's scope: identity that survives every edit to a plan
//! (`genesis/docs/superpowers/specs/2026-12-08-station-seated-in-habit-scope-design.md`, §11).
//!
//! Identity, Grammar, Wording, Collision and removal, Old shape, and Lookup. Station lines are
//! copied verbatim from the two plans the design was written against.
#![cfg(unix)]
use elohim_epr_cli::flow::{self, gaps, stations};
use elohim_epr_rea::{
    AgentRef, Commitment, CommitmentState, FlowEvent, FlowRecord, FlowStore, Intent, Magnitude,
    ReaVerb, ResourceSpec, SidecarFlowStore,
};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use tempfile::TempDir;

/// Parent plan `2026-10-29-native-dev-tooling-over-peers-plan.md`, lines 421–444, verbatim.
const PARENT_A: &str = "- [ ] **A — eprfs-core slice 4 is what the gate keys on: a component's view can be asked for by its `.epr-meta` root, and ark's closure-metadata projection is retired** (serves push-gate-pays-once)";
const PARENT_A_STATE: &str = "State: `walk_spine`, `project_view` and `derive_or_reuse` exist in eprfs-core (`walk.rs`,
`derive.rs`). ark's `material.rs` still builds its view from the closure's field names over one
metadata node. Since `c71f584f8` (2026-11-22) `ark task source-root` projects a listed set of real source
files, and `GATE_SOURCE_VIEW=shadow` (default off) prints that candidate beside the present key
for the orchestrator gate. First two-device reading at that commit: the candidate root was equal
on shem and ethosengine (812 files) and the present key was not. The gate still keys on closure
metadata; the shadow decides nothing.";
const PARENT_A_VERIFY: &str =
    "Verify: the `P` vectors are green, and ark keys one task on a projected root of real source trees.";
const PARENT_B: &str = "- [x] **B — gate selection resolves through `brit build affected`, with no `rakia` name left on the reuse path** (serves push-gate-pays-once)";
const PARENT_B_VERIFY: &str = "Verify: a reuse hit on a device with no `rakia` on PATH; with sibling worktrees present, a `sophia`
change selects `elohim:build-angular`.";

/// Carry plan `2026-12-02-unattended-gate-carry-plan.md`, lines 27 and 37, verbatim.
const CARRY_X1: &str = "- [x] **X1** — Use one machinery inventory for row 141’s recipe key and the governance check. Verify coverage of imports, spawned programs, recipe paths and policies. An unresolved lookup withholds an equality result.";
const CARRY_F3B: &str = "- [ ] **F3b** — Give the remaining long gates the same execution-root coverage as `eprfs`: an audited inventory for each, in the form F3 set. Three inventories are complete. Split from F3 on 2026-12-06, when F3 was ticked on its own “Met means” sentence.";

const PLAN: &str = "genesis/docs/superpowers/plans/parent.md";
const HELD_PLAN: &str = "genesis/docs/superpowers/held/plans/parent.md";
const SESSION: &str = "station-fixture";

fn parent_text(a_verify: &str, extra_between: &str) -> String {
    format!(
        "---\nid: parent\nkind: work\nstatus: open\nserves: [push-gate-pays-once, sprint-lands-each-closure-once]\n---\n\n# Parent\n\n## Stations\n\n{PARENT_A}\n\n{PARENT_A_STATE}\n{extra_between}\n{a_verify}\n\n{PARENT_B}\n\n{PARENT_B_VERIFY}\n"
    )
}

fn git(root: &Path, args: &[&str]) -> String {
    let mut command = elohim_epr_cli::process::build_command("git", args, root, &[]);
    let out = command
        .env("GIT_AUTHOR_NAME", "Fixture")
        .env("GIT_COMMITTER_NAME", "Fixture")
        .env("GIT_AUTHOR_EMAIL", "fixture@example.test")
        .env("GIT_COMMITTER_EMAIL", "fixture@example.test")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().into()
}

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn habit(id: &str) -> String {
    format!("---\nepr-habit-version: 1\nid: {id}\nstatus: red\nactive: false\ninvariant: Stations keep their records\nretire-when: The design retires\nchecks: [echo fixture]\n---\n")
}

const RECIPES: &str = "version: 1\nrecipes:\n  - id: fixture\n    version: 1\n    description: Station fixture\n    stages:\n      - {name: spec, artifactKind: 'doc:spec', paths: ['genesis/docs/superpowers/specs/*.md']}\n      - {name: plan, artifactKind: 'doc:plan', paths: ['genesis/docs/superpowers/plans/*.md']}\n    edges: []\n";

struct Fixture {
    temporary: TempDir,
    root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let temporary = TempDir::new().unwrap();
        let root = temporary.path().join("repo");
        std::fs::create_dir_all(&root).unwrap();
        git(&root, &["init", "-q"]);
        write(
            &root,
            ".epr-meta/repository.yaml",
            "version: 1\nagent: repo:fixture/stations\n",
        );
        for id in [
            "push-gate-pays-once",
            "sprint-lands-each-closure-once",
            "acts-attributed-to-participants",
        ] {
            write(&root, &format!(".epr-meta/{id}.habit.md"), &habit(id));
        }
        write(&root, ".claude/epr-meta/recipes.yaml", RECIPES);
        write(&root, PLAN, &parent_text(PARENT_A_VERIFY, ""));
        git(&root, &["add", "."]);
        git(&root, &["commit", "-qm", "fixture"]);
        let fixture = Self { temporary, root };
        fixture.ok(&["flow", "project", "--any-commit", "--json"]);
        fixture.ok(&[
            "actor",
            "claim",
            "--as",
            "agent:implementer@claude-opus-5-5",
            "--session",
            SESSION,
            "--json",
        ]);
        fixture
    }

    fn epr(&self, args: &[&str]) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_epr"));
        for (name, _) in std::env::vars().filter(|(name, _)| {
            name.starts_with("ELOHIM_") || name.starts_with("EPR_") || name.starts_with("GIT_")
        }) {
            command.env_remove(name);
        }
        command
            .args(args)
            .current_dir(&self.root)
            .env("EPR_UNDER_TEST", "1")
            .env("XDG_CONFIG_HOME", self.temporary.path().join("config"))
            .env("XDG_CACHE_HOME", self.temporary.path().join("cache-home"))
            .env(
                "ELOHIM_DEVICE_KEY_FILE",
                self.temporary.path().join("absent-device"),
            )
            .output()
            .unwrap()
    }

    fn ok(&self, args: &[&str]) -> Value {
        let out = self.epr(args);
        assert!(
            out.status.success(),
            "{args:?}: {} {}",
            String::from_utf8_lossy(&out.stderr),
            String::from_utf8_lossy(&out.stdout)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }

    fn claim(&self, on: &str) -> Value {
        self.ok(&["flow", "claim", "--on", on, "--session", SESSION, "--json"])
    }

    fn records(&self) -> Vec<(cid::Cid, FlowRecord)> {
        SidecarFlowStore::open(&self.root)
            .unwrap()
            .records()
            .unwrap()
    }

    fn context(&self, path: &str) -> flow::context::ContextResult {
        flow::context::context(&self.root, path).unwrap()
    }

    fn commit_all(&self, message: &str) {
        git(&self.root, &["add", "-A"]);
        git(&self.root, &["commit", "-qm", message]);
    }
}

/// `(address, intent, state, commitment CIDs)` for every station assertion of a reading.
fn station_rows(
    result: &flow::reconciliation::Reconciliation,
) -> Vec<(String, String, String, Vec<String>)> {
    let mut rows: Vec<_> = result
        .assertions
        .iter()
        .filter(|a| a.station.is_some())
        .map(|a| {
            (
                a.gap_id.clone().unwrap_or_default(),
                a.intent.clone().unwrap_or_default(),
                a.authored_state.clone().unwrap_or_default(),
                a.commitments.iter().map(|c| c.commitment.clone()).collect(),
            )
        })
        .collect();
    rows.sort();
    rows
}

fn fm(text: &str) -> flow::Frontmatter {
    flow::parse_frontmatter(text)
}

// ── Grammar ─────────────────────────────────────────────────────────────────────────────────

#[test]
fn names_are_read_from_both_real_plan_forms() {
    let parent = parent_text(PARENT_A_VERIFY, "");
    let lines = gaps::stations(&parent, &fm(&parent));
    let names: Vec<_> = lines
        .stations
        .iter()
        .map(|s| (s.name.as_str(), s.habit.as_str(), s.ticked))
        .collect();
    assert_eq!(
        names,
        vec![
            ("A", "push-gate-pays-once", false),
            ("B", "push-gate-pays-once", true)
        ],
        "the whole-title-in-bold form gives the token before the dash, and the suffix is read off"
    );
    assert!(lines.stations[0].title.starts_with("eprfs-core slice 4"));
    assert!(!lines.stations[0].title.contains("serves"));

    // The carry plan's lines carry no suffix; one frontmatter habit is lent to them.
    let carry =
        format!("---\nserves: [sprint-lands-each-closure-once]\n---\n\n{CARRY_X1}\n{CARRY_F3B}\n");
    let lines = gaps::stations(&carry, &fm(&carry));
    let names: Vec<_> = lines
        .stations
        .iter()
        .map(|s| (s.name.as_str(), s.habit.as_str()))
        .collect();
    assert_eq!(
        names,
        vec![
            ("X1", "sprint-lands-each-closure-once"),
            ("F3b", "sprint-lands-each-closure-once")
        ]
    );
    let scalar = format!("---\nserves: sprint-lands-each-closure-once\n---\n\n{CARRY_X1}\n");
    assert_eq!(
        gaps::stations(&scalar, &fm(&scalar)).stations[0].habit,
        "sprint-lands-each-closure-once"
    );

    // As the carry plan stands (two habits in its frontmatter), no habit is lent: unplaced.
    let two = format!(
        "---\nserves: [sprint-lands-each-closure-once, acts-attributed-to-participants]\n---\n\n{CARRY_X1}\n"
    );
    let lines = gaps::stations(&two, &fm(&two));
    assert!(lines.stations.is_empty());
    assert_eq!(lines.unplaced.len(), 1);
    assert!(lines.unplaced[0].reason.contains("names 2 habits"));

    // A named line serving two habits is reported by line. A checkbox with no name is not a
    // station at all, and not unplaced either: it stays a positional working item (§5).
    let odd =
        "- [ ] a plain checkbox\n- [ ] **Z** — two (serves a, b)\n- [ ] **Y** — ok (serves a)\n";
    let lines = gaps::stations(odd, &fm(odd));
    assert_eq!(lines.stations.len(), 1);
    assert_eq!(lines.stations[0].name, "Y");
    let unplaced: Vec<_> = lines.unplaced.iter().map(|u| u.line).collect();
    assert_eq!(unplaced, vec![2]);
    // A name outside the grammar is no name.
    let bad = "- [ ] **_x** — title (serves a)\n";
    assert!(gaps::stations(bad, &fm(bad)).stations.is_empty());
}

#[test]
fn a_qualified_suffix_parses_and_resolves_through_claim_habit() {
    let temporary = TempDir::new().unwrap();
    let root = temporary.path().join("parent");
    let source = temporary.path().join("source");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(&source).unwrap();
    git(&source, &["init", "-q"]);
    write(
        &source,
        ".epr-meta/repository.yaml",
        "version: 1\nagent: repo:fixture/tool\n",
    );
    write(&source, ".epr-meta/native.habit.md", &habit("native"));
    git(&source, &["add", ".epr-meta"]);
    git(&source, &["commit", "-qm", "owner"]);
    git(&root, &["init", "-q"]);
    write(
        &root,
        ".epr-meta/repository.yaml",
        "version: 1\nagent: repo:fixture/parent\n",
    );
    write(&root, ".epr-meta/local.habit.md", &habit("local"));
    write(&root, ".claude/epr-meta/recipes.yaml", RECIPES);
    write(
        &root,
        PLAN,
        "# Q\n\n- [ ] **Q1** — qualified (serves modules/tool#native)\n- [ ] **Q2** — absent (serves modules/tool#absent)\n- [ ] **Q3** — local (serves local)\n",
    );
    git(
        &root,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "-q",
            source.to_str().unwrap(),
            "modules/tool",
        ],
    );
    git(&root, &["add", "."]);
    git(&root, &["commit", "-qm", "parent"]);

    let text = std::fs::read_to_string(root.join(PLAN)).unwrap();
    let lines = gaps::stations(&text, &fm(&text));
    assert_eq!(lines.stations[0].habit, "modules/tool#native");

    let declared = stations::declared(&root);
    let q1 = declared
        .find("modules/tool#native/Q1")
        .expect("Q1 declared");
    let (cid, intent) = q1.intent().unwrap();
    assert_eq!(cid.to_string(), q1.intent);
    assert_eq!(
        intent.in_scope_of,
        flow::habits::habit_resource("modules/tool#native").unwrap()
    );
    assert!(declared.find("local/Q3").is_some());
    assert!(declared.find("modules/tool#absent/Q2").is_none());
    assert!(declared
        .unplaced
        .iter()
        .any(|u| u.line == 4 && u.reason.contains("does not resolve")));
}

// ── Wording ─────────────────────────────────────────────────────────────────────────────────

fn wording_of(text: &str, name: &str) -> (String, String) {
    let lines = gaps::stations(text, &fm(text));
    let station = lines.stations.iter().find(|s| s.name == name).unwrap();
    (station.wording.clone(), station.span.clone())
}

#[test]
fn the_wording_span_is_the_declaration_and_its_check() {
    let base = parent_text(PARENT_A_VERIFY, "");
    let (a, _) = wording_of(&base, "A");

    // Editing A's column-zero Verify reads stale.
    let reverified = parent_text(
        "Verify: the `P` vectors are green, and ark keys two tasks on a projected root.",
        "",
    );
    let (_, span) = wording_of(&reverified, "A");
    assert_eq!(
        stations::wording_verdict(&a, &span),
        flow::edges::Verdict::Stale
    );

    // Ticking A, editing station B below it, or adding a State paragraph under A does not.
    let ticked = base.replacen("- [ ] **A —", "- [x] **A —", 1);
    let edited_b = base.replace("no `rakia` name left", "no `rakia` name anywhere");
    let more_state = parent_text(PARENT_A_VERIFY, "\nState: a second state paragraph.\n");
    for (label, text) in [
        ("tick", ticked),
        ("edit B", edited_b),
        ("state", more_state),
    ] {
        let (_, span) = wording_of(&text, "A");
        assert_eq!(
            stations::wording_verdict(&a, &span),
            flow::edges::Verdict::Ok,
            "{label} must not stale A"
        );
    }

    // On carry station F3b, appending a journal entry to the running journal does not.
    let carry = format!(
        "---\nserves: [sprint-lands-each-closure-once]\n---\n\n## Delivery stations\n\n{CARRY_X1}\n{CARRY_F3B}\n\nA checked item means its checks passed.\n\n## Journal\n\n2026-12-06: F3 split.\n"
    );
    let (f3b, _) = wording_of(&carry, "F3b");
    let journaled = format!("{carry}\n2026-12-08: another entry. Verify: nothing here.\n");
    let (_, span) = wording_of(&journaled, "F3b");
    assert_eq!(
        stations::wording_verdict(&f3b, &span),
        flow::edges::Verdict::Ok
    );

    // A nested named checkbox does not stale its parent.
    let nested = "- [ ] **P** — parent (serves h)\n  - [ ] **P1** — child (serves h)\n\nVerify: parent check.\n";
    let (p, _) = wording_of(nested, "P");
    let child_edit = nested.replace("child", "renamed child");
    let (_, span) = wording_of(&child_edit, "P");
    assert_eq!(
        stations::wording_verdict(&p, &span),
        flow::edges::Verdict::Ok
    );
}

// ── Identity ────────────────────────────────────────────────────────────────────────────────

#[test]
fn every_edit_in_the_graduation_trigger_keeps_station_identity_and_records() {
    let fx = Fixture::new();
    let a = fx.claim("push-gate-pays-once/A");
    assert_eq!(a["gap_id"], "push-gate-pays-once/A");
    let records = fx.records();
    let commitment = records
        .iter()
        .find_map(|(cid, r)| match r {
            FlowRecord::Commitment(c) if cid.to_string() == a["commitment_cid"] => Some(c.clone()),
            _ => None,
        })
        .unwrap();
    let slots = &commitment.resource_spec.classified_as;
    assert!(slots.contains(&format!("declared-in:{PLAN}")), "{slots:?}");
    assert!(
        slots.iter().any(|s| s.starts_with("wording:sha256:")),
        "{slots:?}"
    );
    assert!(slots.contains(&"habit:push-gate-pays-once".to_string()));
    assert_eq!(
        commitment.in_scope_of,
        flow::habits::habit_resource("push-gate-pays-once").unwrap()
    );
    assert!(
        records
            .iter()
            .any(|(cid, r)| matches!(r, FlowRecord::Intent(_)) && cid.to_string() == a["intent"]),
        "the intent is stored by the projector or minted at claim"
    );
    // No tick mints a promise: the ticked B has no commitment.
    assert!(!records
        .iter()
        .any(|(_, r)| matches!(r, FlowRecord::Commitment(c)
        if c.provider.0 == "tool:decompose-claim")));

    let baseline = station_rows(&fx.context(PLAN).reconciliation);
    assert_eq!(baseline.len(), 2);
    assert_eq!(baseline[0].0, "push-gate-pays-once/A");
    assert_eq!(baseline[0].2, "claimed");
    assert_eq!(
        baseline[0].3,
        vec![a["commitment_cid"].as_str().unwrap().to_string()]
    );
    assert_eq!(baseline[1].2, "open", "a typed tick is not state");

    let original = std::fs::read_to_string(fx.root.join(PLAN)).unwrap();
    let edits: Vec<(&str, String)> = vec![
        (
            "append a journal section",
            format!("{original}\n## Journal\n\n2026-12-08: progress.\n"),
        ),
        (
            "tick a box",
            original.replacen("- [ ] **A —", "- [x] **A —", 1),
        ),
        (
            "insert a station above",
            original.replacen(
                PARENT_A,
                &format!(
                    "- [ ] **A0 — a new first station** (serves push-gate-pays-once)\n\n{PARENT_A}"
                ),
                1,
            ),
        ),
        (
            "reword another station",
            original.replace(
                "no `rakia` name left on the reuse path",
                "no other oracle on the path",
            ),
        ),
    ];
    for (label, text) in edits {
        write(&fx.root, PLAN, &text);
        let rows: Vec<_> = station_rows(&fx.context(PLAN).reconciliation)
            .into_iter()
            .filter(|r| r.0 != "push-gate-pays-once/A0")
            .collect();
        assert_eq!(
            rows, baseline,
            "{label} moved a station's identity or records"
        );
        write(&fx.root, PLAN, &original);
    }

    // Move the plan to held/ and back.
    std::fs::create_dir_all(fx.root.join(HELD_PLAN).parent().unwrap()).unwrap();
    std::fs::rename(fx.root.join(PLAN), fx.root.join(HELD_PLAN)).unwrap();
    let held = stations::declared(&fx.root);
    assert_eq!(
        held.find("push-gate-pays-once/A").map(|s| s.path.as_str()),
        Some(HELD_PLAN),
        "a held plan's stations are found"
    );
    assert_eq!(
        station_rows(&fx.context(HELD_PLAN).reconciliation),
        baseline
    );
    std::fs::rename(fx.root.join(HELD_PLAN), fx.root.join(PLAN)).unwrap();
    assert_eq!(station_rows(&fx.context(PLAN).reconciliation), baseline);

    // The claim's sealed wording reads `ok` until A's own check changes; then `stale`, and the
    // claim is still A's (a reworded check asks for a re-verify, it never orphans).
    let wording = |reading: &flow::reconciliation::Reconciliation| {
        reading
            .assertions
            .iter()
            .find(|r| r.gap_id.as_deref() == Some("push-gate-pays-once/A"))
            .and_then(|r| r.commitments.first())
            .and_then(|c| c.wording.clone())
    };
    assert_eq!(
        wording(&fx.context(PLAN).reconciliation).as_deref(),
        Some("ok")
    );
    write(
        &fx.root,
        PLAN,
        &original.replace(PARENT_A_VERIFY, "Verify: a different check entirely."),
    );
    let reworded = fx.context(PLAN).reconciliation;
    assert_eq!(wording(&reworded).as_deref(), Some("stale"));
    assert_eq!(station_rows(&reworded)[0].3, baseline[0].3);
}

// ── Collision and removal ───────────────────────────────────────────────────────────────────

#[test]
fn a_collision_mints_neither_line_and_a_removed_line_reads_undeclared() {
    let fx = Fixture::new();
    let other = "genesis/docs/superpowers/plans/other.md";
    write(
        &fx.root,
        other,
        "# Other\n\n- [ ] **A — the same name under the same habit** (serves push-gate-pays-once)\n",
    );
    let declared = stations::declared(&fx.root);
    assert!(declared.find("push-gate-pays-once/A").is_none());
    let collision = declared
        .collisions
        .iter()
        .find(|c| c.address == "push-gate-pays-once/A")
        .expect("collision named");
    assert_eq!(collision.at.len(), 2);
    assert!(collision.at.iter().any(|at| at.starts_with(PLAN)));
    assert!(collision.at.iter().any(|at| at.starts_with(other)));
    let reading = fx.context(PLAN).reconciliation;
    assert_eq!(reading.collisions.len(), 1);
    assert!(reading
        .assertions
        .iter()
        .all(|a| a.gap_id.as_deref() != Some("push-gate-pays-once/A")));
    let claim = fx.epr(&[
        "flow",
        "claim",
        "--on",
        "push-gate-pays-once/A",
        "--session",
        SESSION,
        "--json",
    ]);
    assert!(
        !claim.status.success(),
        "a colliding name cannot be claimed"
    );
    std::fs::remove_file(fx.root.join(other)).unwrap();

    // Removal: claim B, then delete its line.
    let b = fx.claim("push-gate-pays-once/B");
    let original = std::fs::read_to_string(fx.root.join(PLAN)).unwrap();
    write(&fx.root, PLAN, &original.replace(PARENT_B, ""));
    let reading = fx.context(PLAN).reconciliation;
    let undeclared = reading
        .historical_candidates
        .iter()
        .find(|c| c.linkage == "undeclared")
        .expect("the removed station reads undeclared");
    assert_eq!(undeclared.record, b["intent"].as_str().unwrap());
    assert!(undeclared.label.contains(PLAN), "{}", undeclared.label);
    assert!(fx
        .records()
        .iter()
        .any(|(cid, _)| cid.to_string() == b["commitment_cid"]));
}

// ── Old shape ───────────────────────────────────────────────────────────────────────────────

#[test]
fn old_shape_records_appended_after_new_ones_change_no_station_reading() {
    let fx = Fixture::new();
    fx.claim("push-gate-pays-once/A");
    let before = station_rows(&fx.context(PLAN).reconciliation);
    let scope = flow::body_cid_of_file(&fx.root.join(PLAN)).unwrap();
    let mut store = SidecarFlowStore::open(&fx.root).unwrap();
    let legacy_spec = |tag: &str| ResourceSpec {
        classified_as: vec![tag.to_string(), "plans__parent#1".into()],
        quantity: None,
    };
    let intent = store
        .append(FlowRecord::Intent(Intent {
            action: ReaVerb::Produce,
            resource_spec: legacy_spec("gap:open"),
            in_scope_of: scope,
            raised_by: AgentRef("tool:decompose".into()),
        }))
        .unwrap();
    let commitment = |provider: &str, tag: &str| {
        FlowRecord::Commitment(Commitment {
            action: ReaVerb::Produce,
            provider: AgentRef(provider.into()),
            receiver: AgentRef("repo:fixture/stations".into()),
            resource_spec: legacy_spec(tag),
            in_scope_of: scope,
            valid_from: None,
            valid_until: None,
            state: CommitmentState::Active,
            satisfies: vec![intent],
            bound: None,
        })
    };
    let tool_claim = store
        .append(commitment("tool:decompose-claim", "gap:claimed"))
        .unwrap();
    let human_claim = store
        .append(commitment("human:fixture", "gap:claimed"))
        .unwrap();
    let report = store
        .append(FlowRecord::Event(FlowEvent {
            action: ReaVerb::Produce,
            provider: AgentRef("human:fixture".into()),
            receiver: AgentRef("repo:fixture/stations".into()),
            resource: flow::body_cid("report"),
            quantity: Magnitude::Count {
                value: 1.0,
                unit: "task-report".into(),
            },
            process: None,
            in_scope_of: scope,
            fulfills: vec![human_claim],
            satisfies: vec![],
            occurred_at: "2026-12-08T00:00:00Z".into(),
            classified_as: vec!["report:DONE".into(), "plans__parent#1".into()],
        }))
        .unwrap();
    drop(store);
    let reading = fx.context(PLAN);
    assert_eq!(station_rows(&reading.reconciliation), before);
    let history: Vec<_> = reading
        .reconciliation
        .historical_candidates
        .iter()
        .map(|c| c.record.clone())
        .collect();
    for legacy in [intent, tool_claim, human_claim] {
        assert!(
            history.contains(&legacy.to_string()),
            "{legacy} listed as history"
        );
    }
    assert!(
        stations::legacy_records(&fx.records(), &stations::declared(&fx.root)).contains(&report)
    );
    assert!(
        reading.intents.iter().all(|i| i.cid != intent.to_string()),
        "a legacy intent is never listed as a live intent"
    );
    assert!(
        reading
            .actionable
            .ranked
            .iter()
            .chain(&reading.actionable.blocked)
            .all(|w| w.gap_id.as_deref() != Some("plans__parent#1")),
        "a legacy record is never actionable"
    );
}

// ── Lookup ──────────────────────────────────────────────────────────────────────────────────

#[test]
fn an_unclaimed_station_appears_in_every_reader() {
    let fx = Fixture::new();
    // context
    let reading = fx.context(PLAN);
    let a = reading
        .reconciliation
        .assertions
        .iter()
        .find(|a| a.gap_id.as_deref() == Some("push-gate-pays-once/A"))
        .expect("context lists the unclaimed station");
    assert_eq!(a.authored_state.as_deref(), Some("open"));
    assert!(reading
        .intents
        .iter()
        .any(|i| i.gap_id.as_deref() == Some("push-gate-pays-once/A")
            && i.state.as_deref() == Some("open")));
    assert!(
        reading
            .actionable
            .ranked
            .iter()
            .chain(&reading.actionable.blocked)
            .any(|w| w.gap_id.as_deref() == Some("push-gate-pays-once/A")
                && w.authored_line.is_some())
    );

    // participate
    let probes = flow::participate::Probes {
        berth: Some(fx.root.join("no-berth")),
        device_key: Some(fx.root.join("no-device-key")),
    };
    let participation =
        flow::participate::participate_with(&fx.root, "genesis", 20, &probes).unwrap();
    let group = participation
        .groups
        .iter()
        .find(|g| g.source == flow::participate::STATIONS)
        .unwrap();
    assert!(group
        .items
        .iter()
        .any(|i| i.reference == "push-gate-pays-once/A"));

    // ledger
    let ledger = flow::ledger::ledger(&fx.root, PLAN).unwrap();
    assert!(ledger
        .stations
        .iter()
        .any(|s| s.address == "push-gate-pays-once/A" && s.state == "open"));

    // the immutable view capture
    let declaration = serde_json::json!({
        "version":1, "purpose":"Read a plan's stations from captured bytes",
        "sources": {
            "subjects":{"path": PLAN,"reader":"frontmatter"},
            "habits":{"path":".epr-meta","pattern":"*.habit.md","reader":"habit"},
            "flows":{"path":".eprfs/status/flows.jsonl","reader":"flows"},
            "actors":{"path":".eprfs/status/actors.jsonl","reader":"actors"}
        },
        "subjects":"subjects", "identity":"id", "select":{"op":"eq","field":"kind","value":"work"},
        "fields":["status"], "readings":{"stations":{"reader":"reconciliation","input":"flows"}},
        "bounds":{"max_files":100,"max_bytes":1048576,"max_depth":8}, "capture":"selected"
    });
    write(&fx.root, "view.json", &declaration.to_string());
    let captured = elohim_epr_cli::view::project(&fx.root, "view.json").unwrap();
    let assertions = &captured.projection.subjects[0].readings["stations"]["value"]["assertions"];
    assert!(
        assertions
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["gap_id"] == "push-gate-pays-once/A"),
        "{assertions}"
    );

    // A station declared in a spec, or in a held plan, is found.
    write(
        &fx.root,
        "genesis/docs/superpowers/specs/design.md",
        "- [ ] **S1** — a spec station (serves sprint-lands-each-closure-once)\n",
    );
    write(
        &fx.root,
        "genesis/docs/superpowers/held/plans/parked.md",
        "- [ ] **H1** — a held station (serves sprint-lands-each-closure-once)\n",
    );
    let declared = stations::declared(&fx.root);
    assert!(declared.find("sprint-lands-each-closure-once/S1").is_some());
    assert!(declared.find("sprint-lands-each-closure-once/H1").is_some());
    fx.commit_all("lookup");
}

// ── Unnamed lines keep today's behaviour (§5, ruled 2026-12-09) ─────────────────────────────

const UNNAMED_PLAN: &str = "genesis/docs/superpowers/plans/unnamed.md";

impl Fixture {
    /// Write one document, commit it and re-project, as a steward's edit would.
    fn edit(&self, path: &str, text: &str) {
        write(&self.root, path, text);
        self.commit_all(&format!("edit {path}"));
        self.ok(&["flow", "project", "--any-commit", "--json"]);
    }
}

/// The intent the projector minted for a positional item before the station-identity design:
/// slot 0 `gap:<state>`, slot 1 the `<slug>#n` id, scoped to the document body.
fn positional_intent(state: &str, id: &str, scope: cid::Cid) -> (cid::Cid, Intent) {
    let intent = Intent {
        action: ReaVerb::Produce,
        resource_spec: ResourceSpec {
            classified_as: vec![format!("gap:{state}"), id.to_string()],
            quantity: None,
        },
        in_scope_of: scope,
        raised_by: AgentRef("tool:decompose".into()),
    };
    (elohim_epr_rea::atom_cid(&intent).unwrap(), intent)
}

fn ids_of(path: &str, text: &str) -> Vec<String> {
    gaps::decompose(&gaps::slug_for(Path::new(path)), text, Vec::new())
        .items
        .into_iter()
        .map(|item| item.id)
        .collect()
}

#[test]
fn a_plan_with_only_unnamed_boxes_reads_the_same_items_as_before_the_design() {
    let fx = Fixture::new();
    // A `serves` habit is lent only to NAMED lines; it never turns an unnamed line into a station.
    let text = "---\nkind: work\nserves: [push-gate-pays-once]\n---\n\n# U\n\n- [ ] first plain item\n- [x] second plain item\n";
    fx.edit(UNNAMED_PLAN, text);
    let ids = ids_of(UNNAMED_PLAN, text);
    assert_eq!(ids.len(), 2);
    let scope = flow::body_cid(text);
    let records = fx.records();
    let (open, _) = positional_intent("open", &ids[0], scope);
    let (claimed, claimed_intent) = positional_intent("claimed", &ids[1], scope);

    // project: byte-identical positional intents, and the CLAIMED box's tool commitment, as before.
    for cid in [open, claimed] {
        assert!(
            records.iter().any(|(c, _)| c == &cid),
            "positional intent {cid} minted exactly as before"
        );
    }
    let tool_claim = Commitment {
        action: ReaVerb::Produce,
        provider: AgentRef("tool:decompose-claim".into()),
        receiver: AgentRef("repo:fixture/stations".into()),
        resource_spec: claimed_intent.resource_spec.clone(),
        in_scope_of: scope,
        valid_from: None,
        valid_until: None,
        state: CommitmentState::Active,
        satisfies: vec![claimed],
        bound: None,
    };
    let tool_claim = elohim_epr_rea::atom_cid(&tool_claim).unwrap();
    assert!(records.iter().any(|(c, _)| c == &tool_claim));
    assert!(
        !records
            .iter()
            .any(|(_, r)| matches!(r, FlowRecord::Intent(i)
            if i.resource_spec.classified_as.first().map(String::as_str) == Some("station")
                && i.resource_spec.classified_as[1].starts_with("push-gate-pays-once/")
                && i.resource_spec.classified_as[1] != "push-gate-pays-once/A"
                && i.resource_spec.classified_as[1] != "push-gate-pays-once/B")),
        "no station is minted from an unnamed line"
    );

    // context: both items, labelled `unnamed` with the naming hint; no station; nothing unplaced.
    let reading = fx.context(UNNAMED_PLAN);
    for (cid, id) in [(open, &ids[0]), (claimed, &ids[1])] {
        let row = reading
            .intents
            .iter()
            .find(|i| i.cid == cid.to_string())
            .unwrap_or_else(|| panic!("context lists {id}"));
        assert_eq!(row.gap_id.as_deref(), Some(id.as_str()));
        assert_eq!(row.naming.as_deref(), Some(stations::UNNAMED_HINT));
    }
    let assertions: Vec<_> = reading
        .reconciliation
        .assertions
        .iter()
        .map(|a| (a.gap_id.clone().unwrap_or_default(), a.naming.clone()))
        .collect();
    for id in &ids {
        assert!(
            assertions.contains(&(id.clone(), Some(stations::UNNAMED_HINT.to_string()))),
            "{id} reads as an unnamed assertion: {assertions:?}"
        );
    }
    assert!(station_rows(&reading.reconciliation).is_empty());
    assert!(reading.reconciliation.unplaced.is_empty());
    assert!(reading.reconciliation.historical_candidates.is_empty());
    assert!(reading
        .actionable
        .ranked
        .iter()
        .chain(&reading.actionable.blocked)
        .any(|w| w.gap_id.as_deref() == Some(ids[0].as_str())
            && w.naming.as_deref() == Some(stations::UNNAMED_HINT)));

    // participate lists the open item as before; ledger shows the tool claim as before.
    let probes = flow::participate::Probes {
        berth: Some(fx.root.join("no-berth")),
        device_key: Some(fx.root.join("no-device-key")),
    };
    let participation =
        flow::participate::participate_with(&fx.root, "genesis", 50, &probes).unwrap();
    let group = participation
        .groups
        .iter()
        .find(|g| g.source == flow::participate::STATIONS)
        .unwrap();
    assert!(group.items.iter().any(|i| i.reference == ids[0]));
    let ledger = flow::ledger::ledger(&fx.root, UNNAMED_PLAN).unwrap();
    assert!(ledger.stations.is_empty());
    assert!(ledger
        .entries
        .iter()
        .any(|e| e.cid == tool_claim.to_string()));
}

#[test]
fn a_plan_mixing_named_and_unnamed_lines_shows_stations_and_unnamed_items() {
    let fx = Fixture::new();
    let text = "---\nkind: work\n---\n\n# M\n\n- [ ] **M1** — a named station (serves push-gate-pays-once)\n- [ ] a plain line\n- [ ] **M2** — named, but serving no habit\n";
    fx.edit(UNNAMED_PLAN, text);
    let ids = ids_of(UNNAMED_PLAN, text);
    let scope = flow::body_cid(text);
    let records = fx.records();
    let reading = fx.context(UNNAMED_PLAN);

    // The named, placed line is a station, and its positional twin is never minted.
    let rows = station_rows(&reading.reconciliation);
    assert_eq!(
        rows.iter().map(|r| r.0.as_str()).collect::<Vec<_>>(),
        vec!["push-gate-pays-once/M1"]
    );
    assert_eq!(rows[0].2, "open");
    let (twin, _) = positional_intent("open", &ids[0], scope);
    assert!(!records.iter().any(|(c, _)| c == &twin));

    // The plain line is an `unnamed` positional item; the named but unplaceable line keeps its
    // positional item too, labelled with why it is not a station.
    let naming = |id: &str| {
        reading
            .intents
            .iter()
            .find(|i| i.gap_id.as_deref() == Some(id))
            .unwrap_or_else(|| panic!("context lists {id}"))
            .naming
            .clone()
            .unwrap_or_default()
    };
    assert_eq!(naming(&ids[1]), stations::UNNAMED_HINT);
    let m2 = naming(&ids[2]);
    assert!(
        m2.starts_with("named but not a station:") && m2.contains("serves"),
        "{m2}"
    );
    assert_eq!(reading.reconciliation.unplaced.len(), 1);
    assert_eq!(reading.reconciliation.unplaced[0].line, 9);
    assert!(reading.reconciliation.historical_candidates.is_empty());
}

#[test]
fn naming_a_line_starts_the_station_open_and_leaves_its_positional_records_as_they_read() {
    let fx = Fixture::new();
    let before = "---\nkind: work\n---\n\n# N\n\n- [ ] plain work\n- [ ] other plain work\n";
    fx.edit(UNNAMED_PLAN, before);
    let ids = ids_of(UNNAMED_PLAN, before);
    let (old_intent, _) = positional_intent("open", &ids[0], flow::body_cid(before));
    let claim = fx.claim(&ids[0]);
    let human_claim = claim["commitment_cid"].as_str().unwrap().to_string();

    let after = "---\nkind: work\n---\n\n# N\n\n- [ ] **N1** — plain work (serves push-gate-pays-once)\n- [ ] other plain work\n";
    fx.edit(UNNAMED_PLAN, after);
    let reading = fx.context(UNNAMED_PLAN);

    let rows = station_rows(&reading.reconciliation);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, "push-gate-pays-once/N1");
    assert_eq!(rows[0].2, "open", "the station starts open");
    assert!(
        rows[0].3.is_empty(),
        "the positional claim does not move onto the station"
    );

    // Step 3 (ruled 2026-12-09, P1d): the records on the earlier body are NOT turned into the
    // station's history by their `<slug>#n` ordinal. They read as they did before the design (on
    // an earlier body, so never live here), and only an explicit mapping (§7.2) joins them.
    let history: Vec<_> = reading
        .reconciliation
        .historical_candidates
        .iter()
        .collect();
    for record in [old_intent.to_string(), human_claim.clone()] {
        assert!(
            history
                .iter()
                .all(|c| c.record != record || !c.linkage.contains("named station")),
            "{record} is not made named-station history by its ordinal: {history:?}"
        );
    }
    assert!(reading
        .intents
        .iter()
        .all(|i| i.cid != old_intent.to_string()));
    assert!(reading.commitments.iter().all(|c| c.cid != human_claim));
    let history: Vec<String> = history.iter().map(|c| c.record.clone()).collect();
    // The other line is still unnamed, and its positional item is current, not history.
    let other = flow::body_cid(after);
    let (other_intent, _) = positional_intent("open", &ids_of(UNNAMED_PLAN, after)[1], other);
    assert!(reading
        .intents
        .iter()
        .any(|i| i.cid == other_intent.to_string()
            && i.naming.as_deref() == Some(stations::UNNAMED_HINT)));
    assert!(!history.contains(&other_intent.to_string()));
}

/// P1d (NEW P1): inserting a named station above an unnamed item never hands the unnamed item's
/// old claim to the new line, though both carried `#1` on their own bodies.
#[test]
fn inserting_a_named_line_above_an_unnamed_item_moves_none_of_its_records() {
    let fx = Fixture::new();
    let before = "---\nkind: work\n---\n\n# I\n\n- [ ] plain work\n";
    fx.edit(UNNAMED_PLAN, before);
    let ids = ids_of(UNNAMED_PLAN, before);
    let claim = fx.claim(&ids[0]);
    let old_claim = claim["commitment_cid"].as_str().unwrap().to_string();
    let after = "---\nkind: work\n---\n\n# I\n\n- [ ] **I1** — inserted (serves push-gate-pays-once)\n- [ ] plain work\n";
    fx.edit(UNNAMED_PLAN, after);
    let reading = fx.context(UNNAMED_PLAN);
    assert!(
        reading
            .reconciliation
            .historical_candidates
            .iter()
            .all(|c| c.record != old_claim || !c.linkage.contains("named station")),
        "the unnamed item's old claim is not the inserted station's history"
    );
    let records = fx.records();
    let declared = stations::declared(&fx.root);
    assert!(
        !stations::legacy_records(&records, &declared)
            .contains(&old_claim.parse::<cid::Cid>().unwrap()),
        "a record on an earlier body is never legacy by ordinal"
    );
}

/// P1d (#7): a commitment that satisfies a legacy intent is history with it, whatever its slot 1
/// holds and whichever body it is scoped to; its report and notes come with it.
#[test]
fn a_legacy_commitment_on_an_earlier_body_is_listed_by_its_link() {
    let fx = Fixture::new();
    let scope = flow::body_cid_of_file(&fx.root.join(PLAN)).unwrap();
    let earlier = flow::body_cid("an earlier body of the plan");
    let (intent, legacy_intent) = positional_intent("open", "plans__parent#1", scope);
    let mut store = SidecarFlowStore::open(&fx.root).unwrap();
    store.append(FlowRecord::Intent(legacy_intent)).unwrap();
    let claim = store
        .append(FlowRecord::Commitment(Commitment {
            action: ReaVerb::Produce,
            provider: AgentRef("human:fixture".into()),
            receiver: AgentRef("repo:fixture/stations".into()),
            resource_spec: ResourceSpec {
                classified_as: vec!["gap:claimed".into(), "renamed-before-the-claim".into()],
                quantity: None,
            },
            in_scope_of: earlier,
            valid_from: None,
            valid_until: None,
            state: CommitmentState::Active,
            satisfies: vec![intent],
            bound: None,
        }))
        .unwrap();
    drop(store);
    let report = event_on(&fx, ReaVerb::Produce, claim, &["report:DONE"]);
    let history: Vec<String> = fx
        .context(PLAN)
        .reconciliation
        .historical_candidates
        .iter()
        .map(|c| c.record.clone())
        .collect();
    for record in [intent, claim, report] {
        assert!(
            history.contains(&record.to_string()),
            "{record} is listed by its link: {history:?}"
        );
    }
}

#[test]
fn a_claim_on_an_unnamed_item_warns_once_and_refuses_nothing() {
    let fx = Fixture::new();
    let text = "---\nkind: work\n---\n\n# W\n\n- [ ] plain work\n- [ ] other plain work\n- [ ] **U1** — named under no habit\n";
    fx.edit(UNNAMED_PLAN, text);
    let ids = ids_of(UNNAMED_PLAN, text);
    let warnings_in = |stream: &[u8]| -> Vec<String> {
        String::from_utf8_lossy(stream)
            .lines()
            .filter(|l| l.contains("warning:"))
            .map(str::to_string)
            .collect()
    };

    // With --json (P1d): the warning is in the JSON `warnings` array, and not on stderr.
    let out = fx.epr(&[
        "flow",
        "claim",
        "--on",
        &ids[0],
        "--session",
        SESSION,
        "--json",
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(warnings_in(&out.stderr).is_empty(), "nothing on stderr");
    let outcome: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(outcome["appended"], true);
    let warnings = outcome["warnings"].as_array().expect("a warnings array");
    assert_eq!(warnings.len(), 1, "{outcome}");
    let warning = warnings[0].as_str().unwrap();
    assert!(warning.contains("will not survive an edit to the document"));
    assert!(warning.contains("(`**<Name>** — `)"));

    // Without --json: once on stderr, and never on stdout.
    let out = fx.epr(&["flow", "claim", "--on", &ids[1], "--session", SESSION]);
    assert!(out.status.success());
    let on_stderr = warnings_in(&out.stderr);
    assert_eq!(on_stderr.len(), 1, "{on_stderr:?}");
    assert!(on_stderr[0].contains("(`**<Name>** — `)"));
    assert!(warnings_in(&out.stdout).is_empty());

    // A named line that is not a station gets its reason, not the naming hint.
    let out = fx.epr(&[
        "flow",
        "claim",
        "--on",
        &ids[2],
        "--session",
        SESSION,
        "--json",
    ]);
    assert!(out.status.success());
    let outcome: Value = serde_json::from_slice(&out.stdout).unwrap();
    let warning = outcome["warnings"][0].as_str().unwrap().to_string();
    assert!(warning.contains("named but not a station:"), "{warning}");
    assert!(!warning.contains("(`**<Name>** — `)"), "{warning}");

    // A claim on a station carries no such warning.
    let out = fx.epr(&[
        "flow",
        "claim",
        "--on",
        "push-gate-pays-once/A",
        "--session",
        SESSION,
        "--json",
    ]);
    assert!(out.status.success());
    assert!(!String::from_utf8_lossy(&out.stderr).contains("warning:"));
    let outcome: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(outcome.get("warnings").is_none());
}

// ── P1c: the code review of d51bde4cbc (FIX FIRST), one test per finding ────────────────────

/// The commitment record of a claim outcome.
fn commitment_of(fx: &Fixture, claim: &Value) -> (cid::Cid, Commitment) {
    let cid: cid::Cid = claim["commitment_cid"].as_str().unwrap().parse().unwrap();
    let commitment = fx
        .records()
        .into_iter()
        .find_map(|(c, r)| match r {
            FlowRecord::Commitment(k) if c == cid => Some(k),
            _ => None,
        })
        .unwrap();
    (cid, commitment)
}

fn event_on(fx: &Fixture, action: ReaVerb, fulfills: cid::Cid, slots: &[&str]) -> cid::Cid {
    event_by(fx, "human:fixture", action, fulfills, slots)
}

fn event_by(
    fx: &Fixture,
    provider: &str,
    action: ReaVerb,
    fulfills: cid::Cid,
    slots: &[&str],
) -> cid::Cid {
    let mut store = SidecarFlowStore::open(&fx.root).unwrap();
    store
        .append(FlowRecord::Event(FlowEvent {
            action,
            provider: AgentRef(provider.into()),
            receiver: AgentRef("repo:fixture/stations".into()),
            resource: flow::body_cid(&format!("report {slots:?}")),
            quantity: Magnitude::Count {
                value: 1.0,
                unit: "task-report".into(),
            },
            process: None,
            in_scope_of: flow::habits::habit_resource("push-gate-pays-once").unwrap(),
            fulfills: vec![fulfills],
            satisfies: vec![],
            occurred_at: "2026-12-09T00:00:00Z".into(),
            classified_as: slots.iter().map(|s| s.to_string()).collect(),
        }))
        .unwrap()
}

fn state_of(fx: &Fixture, path: &str, address: &str) -> String {
    station_rows(&fx.context(path).reconciliation)
        .into_iter()
        .find(|row| row.0 == address)
        .map(|row| row.2)
        .unwrap_or_else(|| panic!("{address} is a station of {path}"))
}

/// Finding 1: any fulfilling event discharges a claim, exactly as `standing_claims` decides.
#[test]
fn a_claim_discharged_by_any_event_no_longer_reads_claimed() {
    let fx = Fixture::new();
    let claim = fx.claim("push-gate-pays-once/A");
    assert_eq!(state_of(&fx, PLAN, "push-gate-pays-once/A"), "claimed");
    let (commitment, _) = commitment_of(&fx, &claim);
    event_on(&fx, ReaVerb::Cite, commitment, &["report:DONE"]);
    assert_eq!(
        state_of(&fx, PLAN, "push-gate-pays-once/A"),
        "discharged, unattributed",
        "a Cite discharge leaves no standing claim, so the station is not shown as claimed"
    );
    // The writer agrees: the station may be claimed afresh, with no --supersede.
    let participation = flow::participate::participate_with(
        &fx.root,
        "genesis",
        50,
        &flow::participate::Probes {
            berth: Some(fx.root.join("no-berth")),
            device_key: Some(fx.root.join("no-device-key")),
        },
    )
    .unwrap();
    let group = participation
        .groups
        .iter()
        .find(|g| g.source == flow::participate::STATIONS)
        .unwrap();
    assert!(group
        .items
        .iter()
        .any(|i| i.reference == "push-gate-pays-once/A"));
}

/// Finding 2: `fulfilled` needs the Produce fulfilment's own actor to be the pinned claim.
#[test]
fn a_report_by_another_actor_does_not_fulfil_a_pinned_claim() {
    let fx = Fixture::new();
    let claim = fx.claim("push-gate-pays-once/A");
    let (commitment, record) = commitment_of(&fx, &claim);
    let pinned = record
        .resource_spec
        .classified_as
        .iter()
        .find_map(|s| s.strip_prefix("actor-claim:"))
        .expect("the claim pins the registered actor claim")
        .to_string();
    event_on(&fx, ReaVerb::Produce, commitment, &["report:DONE"]);
    assert_eq!(
        state_of(&fx, PLAN, "push-gate-pays-once/A"),
        "discharged, unattributed",
        "an unpinned report against a pinned claim lends it no standing"
    );
    // The claimant's pin copied onto another provider's report lends it nothing (P1d, #2).
    event_by(
        &fx,
        "human:fixture",
        ReaVerb::Produce,
        commitment,
        &["report:DONE", &format!("actor-claim:{pinned}")],
    );
    assert_eq!(
        state_of(&fx, PLAN, "push-gate-pays-once/A"),
        "discharged, unattributed",
        "a pin copied onto another provider's report is not the claimant's fulfilment"
    );
    // The claimant's own fulfilment, made through its session, is.
    event_by(
        &fx,
        "agent:implementer@claude-opus-5-5",
        ReaVerb::Produce,
        commitment,
        &["report:DONE", &format!("actor-claim:{pinned}")],
    );
    assert_eq!(state_of(&fx, PLAN, "push-gate-pays-once/A"), "fulfilled");
}

/// P1d (#2): the claimant fulfils its own claim through `epr flow fulfill` and its session.
#[test]
fn the_claimant_fulfilling_its_own_claim_reads_fulfilled() {
    let fx = Fixture::new();
    let claim = fx.claim("push-gate-pays-once/A");
    let (commitment, _) = commitment_of(&fx, &claim);
    write(&fx.root, "reports/a.md", "# A\n\nDone.\n");
    fx.ok(&[
        "flow",
        "fulfill",
        "--on",
        &commitment.to_string(),
        "--report",
        "reports/a.md",
        "--status",
        "DONE",
        "--session",
        SESSION,
        "--json",
    ]);
    assert_eq!(state_of(&fx, PLAN, "push-gate-pays-once/A"), "fulfilled");
}

/// Finding 4: removing a plan's last checkbox keeps its claimed station's history.
#[test]
fn removing_the_last_checkbox_keeps_a_claimed_station_in_history() {
    let fx = Fixture::new();
    let a = fx.claim("push-gate-pays-once/A");
    fx.edit(
        PLAN,
        "---\nid: parent\nkind: work\n---\n\n# Parent\n\nEvery station has moved on.\n",
    );
    let reading = fx.context(PLAN).reconciliation;
    let undeclared = reading
        .historical_candidates
        .iter()
        .find(|c| c.linkage == "undeclared")
        .expect("the station whose line is gone reads undeclared");
    assert_eq!(undeclared.record, a["intent"].as_str().unwrap());
}

/// Finding 5a: a file outside the recipe stages declares no station, in context or ledger.
#[test]
fn a_named_line_outside_the_recipe_stages_is_no_station() {
    let fx = Fixture::new();
    fx.edit(
        "README.md",
        "# Readme\n\n- [ ] **R1** — a readme line (serves push-gate-pays-once)\n",
    );
    let reading = fx.context("README.md");
    assert!(station_rows(&reading.reconciliation).is_empty());
    assert!(reading
        .actionable
        .ranked
        .iter()
        .chain(&reading.actionable.blocked)
        .all(|w| w.gap_id.as_deref() != Some("push-gate-pays-once/R1")));
    assert!(flow::ledger::ledger(&fx.root, "README.md")
        .unwrap()
        .stations
        .is_empty());
    assert!(stations::declared(&fx.root)
        .find("push-gate-pays-once/R1")
        .is_none());
}

/// Finding 5b: the habit queue reads stored station intents only while they are declared.
#[test]
fn the_habit_queue_never_lists_a_removed_or_colliding_station() {
    let fx = Fixture::new();
    fx.claim("push-gate-pays-once/A");
    fx.claim("push-gate-pays-once/B");
    let habit = ".epr-meta/push-gate-pays-once.habit.md";
    let queued = |fx: &Fixture| -> Vec<String> {
        let reading = fx.context(habit);
        reading
            .actionable
            .ranked
            .iter()
            .chain(&reading.actionable.blocked)
            .filter_map(|w| w.gap_id.clone())
            .collect()
    };
    assert!(queued(&fx).contains(&"push-gate-pays-once/A".to_string()));
    // B's line is removed; A collides with a second declaration.
    let original = std::fs::read_to_string(fx.root.join(PLAN)).unwrap();
    write(&fx.root, PLAN, &original.replace(PARENT_B, ""));
    fx.edit(
        "genesis/docs/superpowers/plans/other.md",
        "# Other\n\n- [ ] **A — again** (serves push-gate-pays-once)\n",
    );
    let queue = queued(&fx);
    assert!(
        !queue.contains(&"push-gate-pays-once/B".to_string()),
        "{queue:?}"
    );
    assert!(
        !queue.contains(&"push-gate-pays-once/A".to_string()),
        "{queue:?}"
    );
}

fn participation(fx: &Fixture) -> flow::participate::ParticipationResult {
    flow::participate::participate_with(
        &fx.root,
        "genesis",
        50,
        &flow::participate::Probes {
            berth: Some(fx.root.join("no-berth")),
            device_key: Some(fx.root.join("no-device-key")),
        },
    )
    .unwrap()
}

fn lists_station(result: &flow::participate::ParticipationResult, address: &str) -> bool {
    result
        .groups
        .iter()
        .find(|g| g.source == flow::participate::STATIONS)
        .is_some_and(|g| g.items.iter().any(|i| i.reference == address))
}

/// Finding 6: participation lists declared stations with no flow log, and with no label map.
#[test]
fn participation_lists_declared_stations_before_projection_and_without_labels() {
    let fx = Fixture::new();
    std::fs::remove_file(fx.root.join(".eprfs/status/labels.json")).unwrap();
    assert!(lists_station(&participation(&fx), "push-gate-pays-once/A"));
    std::fs::remove_file(fx.root.join(".eprfs/status/flows.jsonl")).unwrap();
    assert!(lists_station(&participation(&fx), "push-gate-pays-once/A"));
}

/// P1d (NEW P2): a ledger that exists but cannot be decoded leaves every station's state unknown.
/// It is never read as `open`, and no claim is invited on it.
#[test]
fn an_undecodable_ledger_leaves_station_state_unavailable_and_invites_no_claim() {
    let fx = Fixture::new();
    fx.claim("push-gate-pays-once/A");
    let log = fx.root.join(".eprfs/status/flows.jsonl");
    let mut text = std::fs::read_to_string(&log).unwrap();
    text.push_str("{not a flow record}\n");
    std::fs::write(&log, text).unwrap();
    let result = participation(&fx);
    let item = result
        .groups
        .iter()
        .filter(|g| g.source == flow::participate::STATIONS)
        .flat_map(|g| &g.items)
        .find(|i| i.reference == "push-gate-pays-once/A")
        .expect("the declared station is still listed");
    assert!(
        item.state.starts_with("unavailable"),
        "its state is unknown, not open: {}",
        item.state
    );
    assert!(
        !item.taking.contains("epr flow claim"),
        "no claim is invited: {}",
        item.taking
    );
}

/// Finding 7: a legacy report and a note on a legacy claim are visible in history.
#[test]
fn legacy_reports_and_notes_are_listed_as_history() {
    let fx = Fixture::new();
    let scope = flow::body_cid_of_file(&fx.root.join(PLAN)).unwrap();
    let (intent, legacy_intent) = positional_intent("open", "plans__parent#1", scope);
    let mut store = SidecarFlowStore::open(&fx.root).unwrap();
    store.append(FlowRecord::Intent(legacy_intent)).unwrap();
    let claim = store
        .append(FlowRecord::Commitment(Commitment {
            action: ReaVerb::Produce,
            provider: AgentRef("human:fixture".into()),
            receiver: AgentRef("repo:fixture/stations".into()),
            resource_spec: ResourceSpec {
                classified_as: vec!["gap:claimed".into(), "plans__parent#1".into()],
                quantity: None,
            },
            in_scope_of: scope,
            valid_from: None,
            valid_until: None,
            state: CommitmentState::Active,
            satisfies: vec![intent],
            bound: None,
        }))
        .unwrap();
    drop(store);
    let report = event_on(
        &fx,
        ReaVerb::Produce,
        claim,
        &["report:DONE", "plans__parent#1"],
    );
    let mut store = SidecarFlowStore::open(&fx.root).unwrap();
    let note = store
        .append(FlowRecord::Event(FlowEvent {
            action: ReaVerb::Cite,
            provider: AgentRef("human:fixture".into()),
            receiver: AgentRef("repo:fixture/stations".into()),
            resource: claim,
            quantity: Magnitude::Count {
                value: 1.0,
                unit: "run-note".into(),
            },
            process: None,
            in_scope_of: scope,
            fulfills: vec![],
            satisfies: vec![],
            occurred_at: "2026-12-09T00:00:01Z".into(),
            classified_as: vec!["run:verdict".into(), "reason:looked".into()],
        }))
        .unwrap();
    drop(store);
    let history: Vec<String> = fx
        .context(PLAN)
        .reconciliation
        .historical_candidates
        .iter()
        .map(|c| c.record.clone())
        .collect();
    for record in [intent, claim, report, note] {
        assert!(
            history.contains(&record.to_string()),
            "{record} is visible as history: {history:?}"
        );
    }
}

/// Finding 8: `(serves …)` counts only as the line's last token; anywhere else it is prose.
#[test]
fn a_serves_phrase_inside_the_title_is_prose() {
    let fx = Fixture::new();
    let plan = "genesis/docs/superpowers/plans/prose.md";
    fx.edit(
        plan,
        "---\nkind: work\nserves: push-gate-pays-once\n---\n\n- [ ] **P1** — explain (serves sprint-lands-each-closure-once) syntax\n- [ ] **P2** — tagged (serves sprint-lands-each-closure-once) @requires:shem\n",
    );
    let declared = stations::declared(&fx.root);
    let p1 = declared
        .in_path(plan)
        .find(|s| s.address.ends_with("/P1"))
        .expect("P1 placed");
    assert_eq!(
        p1.address, "push-gate-pays-once/P1",
        "the lent habit places it"
    );
    assert!(p1.title.contains("(serves sprint-lands-each-closure-once)"));
    // A trailing `@requires:` tag is line metadata, not title prose.
    assert!(declared.find("sprint-lands-each-closure-once/P2").is_some());
    assert!(station_rows(&fx.context(plan).reconciliation)
        .iter()
        .any(|row| row.0 == "push-gate-pays-once/P1"));
}

/// P1d (#8): the suffix opens its own token, after whitespace or the bold name's closing `**`.
#[test]
fn a_serves_phrase_glued_to_a_word_is_prose() {
    let fx = Fixture::new();
    let plan = "genesis/docs/superpowers/plans/glued.md";
    fx.edit(
        plan,
        "---\nkind: work\nserves: push-gate-pays-once\n---\n\n- [ ] **G1** — explain(serves sprint-lands-each-closure-once)\n- [ ] **G2 — a parent-form title**(serves sprint-lands-each-closure-once)\n",
    );
    let declared = stations::declared(&fx.root);
    assert!(
        declared.find("push-gate-pays-once/G1").is_some(),
        "a glued `(serves …)` is title prose, so the lent habit places G1: {:?}",
        declared
            .in_path(plan)
            .map(|s| &s.address)
            .collect::<Vec<_>>()
    );
    assert!(declared.find("sprint-lands-each-closure-once/G1").is_none());
    assert!(
        declared.find("sprint-lands-each-closure-once/G2").is_some(),
        "a suffix right after the closing `**` is still the line's own suffix"
    );
}

/// Finding 9: a hard break added inside a multiline Verify paragraph makes a claim's wording stale.
#[test]
fn a_hard_break_in_the_check_reads_stale() {
    let fx = Fixture::new();
    fx.edit(
        PLAN,
        &parent_text("Verify: the first line\nand the second.", ""),
    );
    let claim = fx.claim("push-gate-pays-once/A");
    fx.edit(
        PLAN,
        &parent_text("Verify: the first line  \nand the second.", ""),
    );
    let reading = fx.context(PLAN).reconciliation;
    let evidence = reading
        .assertions
        .iter()
        .flat_map(|a| &a.commitments)
        .find(|c| c.commitment == claim["commitment_cid"].as_str().unwrap())
        .expect("the claim is read");
    assert_eq!(evidence.wording.as_deref(), Some("stale"));
}

fn view_declaration(fx: &Fixture) -> elohim_epr_cli::view::Captured {
    let declaration = serde_json::json!({
        "version":1, "purpose":"Read plans and held plans from captured bytes",
        "sources": {
            "subjects":{"path": ["genesis/docs/superpowers/plans", "genesis/docs/superpowers/held/plans"], "pattern":"*.md", "reader":"frontmatter"},
            "habits":{"path":".epr-meta","pattern":"*.habit.md","reader":"habit"},
            "flows":{"path":".eprfs/status/flows.jsonl","reader":"flows"},
            "actors":{"path":".eprfs/status/actors.jsonl","reader":"actors"}
        },
        "subjects":"subjects", "identity":"$path", "select":{"op":"eq","field":"kind","value":"work"},
        "fields":["status"], "readings":{"stations":{"reader":"reconciliation","input":"flows"}},
        "bounds":{"max_files":100,"max_bytes":1048576,"max_depth":8}, "capture":"selected"
    });
    write(&fx.root, "view.json", &declaration.to_string());
    elohim_epr_cli::view::project(&fx.root, "view.json").unwrap()
}

fn view_reading(captured: &elohim_epr_cli::view::Captured, path: &str) -> Value {
    captured
        .projection
        .subjects
        .iter()
        .find(|s| s.source == path)
        .unwrap_or_else(|| panic!("{path} captured"))
        .readings["stations"]
        .clone()
}

/// Finding 3: the view applies the collision rule across every captured copy, validates habits
/// against the captured declarations, and keeps a collision diagnostic when it is unavailable.
#[test]
fn the_view_refuses_what_context_refuses() {
    let fx = Fixture::new();
    fx.claim("push-gate-pays-once/A");
    let text = std::fs::read_to_string(fx.root.join(PLAN)).unwrap();
    write(&fx.root, HELD_PLAN, &text);
    let unknown = "genesis/docs/superpowers/plans/unknown.md";
    write(
        &fx.root,
        unknown,
        "---\nkind: work\n---\n\n- [ ] **U1** — unknown habit (serves no-such-habit)\n",
    );
    let twice = "genesis/docs/superpowers/plans/twice.md";
    write(
        &fx.root,
        twice,
        "---\nkind: work\n---\n\n- [ ] **C1** — one (serves acts-attributed-to-participants)\n- [ ] **C1** — two (serves acts-attributed-to-participants)\n",
    );
    let captured = view_declaration(&fx);
    for path in [PLAN, HELD_PLAN] {
        let reading = view_reading(&captured, path);
        let shown = reading["value"]["assertions"]
            .as_array()
            .map(|a| a.iter().any(|x| x["gap_id"] == "push-gate-pays-once/A"))
            .unwrap_or(false);
        assert!(
            !shown,
            "{path}: a live and held copy refuse each other: {reading}"
        );
        assert!(
            reading.to_string().contains("push-gate-pays-once/A"),
            "{path}: the collision is named: {reading}"
        );
    }
    let reading = view_reading(&captured, unknown);
    assert!(
        !reading
            .to_string()
            .contains("\"gap_id\":\"no-such-habit/U1\""),
        "an unknown habit yields no view-only station: {reading}"
    );
    let reading = view_reading(&captured, twice);
    assert_eq!(reading["state"], "unavailable");
    assert!(
        reading["collisions"].as_array().is_some_and(|c| c
            .iter()
            .any(|x| x["address"] == "acts-attributed-to-participants/C1")),
        "the collision survives an unavailable reading: {reading}"
    );
}

/// A view over the given subject directories, with the given habit directories captured.
fn view_over(fx: &Fixture, subjects: &[&str], habits: &[&str]) -> elohim_epr_cli::view::Captured {
    let declaration = serde_json::json!({
        "version":1, "purpose":"Read some documents from captured bytes",
        "sources": {
            "subjects":{"path": subjects, "pattern":"*.md", "reader":"frontmatter"},
            "habits":{"path": habits, "pattern":"*.habit.md", "reader":"habit"},
            "flows":{"path":".eprfs/status/flows.jsonl","reader":"flows"},
            "actors":{"path":".eprfs/status/actors.jsonl","reader":"actors"}
        },
        "subjects":"subjects", "identity":"$path", "select":{"op":"eq","field":"kind","value":"work"},
        "fields":["status"], "readings":{"stations":{"reader":"reconciliation","input":"flows"}},
        "bounds":{"max_files":100,"max_bytes":1048576,"max_depth":8}, "capture":"selected"
    });
    write(&fx.root, "view.json", &declaration.to_string());
    elohim_epr_cli::view::project(&fx.root, "view.json").unwrap()
}

fn shows_station(reading: &Value, address: &str) -> bool {
    reading["value"]["assertions"]
        .as_array()
        .is_some_and(|a| a.iter().any(|x| x["gap_id"] == address))
}

/// P1d (#3): the view decides stations from the whole repository's declaration set, never from
/// the documents it happens to capture.
#[test]
fn the_view_decides_stations_from_the_repository_declaration_set() {
    let fx = Fixture::new();
    fx.claim("push-gate-pays-once/A");
    // A held copy the view does not capture still collides with the live line.
    let text = std::fs::read_to_string(fx.root.join(PLAN)).unwrap();
    write(&fx.root, HELD_PLAN, &text);
    // A frontmatter document outside the recipe stages declares nothing.
    let notes = "notes/far.md";
    write(
        &fx.root,
        notes,
        "---\nkind: work\n---\n\n- [ ] **N1** — a note line (serves push-gate-pays-once)\n",
    );
    // An ordinary directory is not a gitlink, so `vendor#v` does not resolve.
    write(&fx.root, "vendor/.epr-meta/v.habit.md", &habit("v"));
    let qualified = "genesis/docs/superpowers/plans/qualified.md";
    write(
        &fx.root,
        qualified,
        "---\nkind: work\n---\n\n- [ ] **Q1** — a vendored habit (serves vendor#v)\n",
    );
    let captured = view_over(
        &fx,
        &["genesis/docs/superpowers/plans", "notes"],
        &[".epr-meta", "vendor/.epr-meta"],
    );
    let reading = view_reading(&captured, PLAN);
    assert!(
        !shows_station(&reading, "push-gate-pays-once/A"),
        "the uncaptured held copy collides: {reading}"
    );
    assert!(
        reading.to_string().contains("push-gate-pays-once/A"),
        "the collision is named: {reading}"
    );
    assert!(
        !shows_station(&view_reading(&captured, notes), "push-gate-pays-once/N1"),
        "a document outside the recipe stages declares no station"
    );
    assert!(
        !shows_station(&view_reading(&captured, qualified), "vendor#v/Q1"),
        "a qualified habit needs a committed gitlink"
    );
}

/// P1d (#3): when the repository's declaration set cannot be read, the view reads no station
/// and attaches no claim, and says why.
#[test]
fn an_unreadable_declaration_set_attaches_no_claim_in_the_view() {
    let fx = Fixture::new();
    fx.claim("push-gate-pays-once/A");
    std::fs::write(
        fx.root.join(".claude/epr-meta/recipes.yaml"),
        "recipes: [unterminated\n",
    )
    .unwrap();
    let captured = view_over(&fx, &["genesis/docs/superpowers/plans"], &[".epr-meta"]);
    let reading = view_reading(&captured, PLAN);
    assert!(
        !shows_station(&reading, "push-gate-pays-once/A"),
        "no claim is attached: {reading}"
    );
    assert!(
        reading
            .to_string()
            .contains("station declarations could not be read"),
        "the reading says the station state is unavailable: {reading}"
    );
}

// ── P2: Resolution, the box, and Acceptance (§6, §7.5, §11) ─────────────────────────────────

const A: &str = "push-gate-pays-once/A";
const REVIEW_SESSION: &str = "station-review";
const ACCEPT_SESSION: &str = "station-accept";

impl Fixture {
    /// Register `as_` for `session`; returns the claim's CID.
    fn actor(&self, as_: &str, session: &str) -> String {
        self.ok(&[
            "actor",
            "claim",
            "--as",
            as_,
            "--session",
            session,
            "--json",
        ])["recordCid"]
            .as_str()
            .unwrap()
            .to_string()
    }

    fn ledger_bytes(&self) -> Vec<u8> {
        std::fs::read(self.root.join(".eprfs/status/flows.jsonl")).unwrap()
    }

    /// `epr flow fulfill --on <on>` with a fresh report, as `session`.
    fn fulfil(&self, on: &str, session: &str) -> Output {
        write(&self.root, "reports/a.md", "# A\n\nDone.\n");
        self.epr(&[
            "flow",
            "fulfill",
            "--on",
            on,
            "--report",
            "reports/a.md",
            "--status",
            "DONE",
            "--session",
            session,
            "--json",
        ])
    }

    fn verdict(&self, on: &str, session: &str) -> Output {
        self.epr(&[
            "flow",
            "note",
            "--on",
            on,
            "--kind",
            "verdict",
            "--verdict",
            "approved",
            "--reason",
            "technical review passed",
            "--session",
            session,
            "--json",
        ])
    }
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn json(out: &Output) -> Value {
    assert!(out.status.success(), "{}", stderr(out));
    serde_json::from_slice(&out.stdout).unwrap()
}

/// Append a second standing commitment on station A, by another provider.
fn second_claim_on_a(fx: &Fixture, provider: &str) -> cid::Cid {
    let (intent, _) = stations::intent_for("push-gate-pays-once", "A").unwrap();
    SidecarFlowStore::open(&fx.root)
        .unwrap()
        .append(FlowRecord::Commitment(Commitment {
            action: ReaVerb::Produce,
            provider: AgentRef(provider.into()),
            receiver: AgentRef("repo:fixture/stations".into()),
            resource_spec: ResourceSpec {
                classified_as: vec!["gap:claimed".into(), A.into()],
                quantity: None,
            },
            in_scope_of: flow::habits::habit_resource("push-gate-pays-once").unwrap(),
            valid_from: Some("2026-12-09T01:00:00Z".into()),
            valid_until: None,
            state: CommitmentState::Active,
            satisfies: vec![intent],
            bound: None,
        }))
        .unwrap()
}

/// §11 Resolution, as P2e ruling 1 states it: with two standing claims on one station, fulfil by
/// address takes the newest; the older is history, which no fulfil reaches (P2f ruling 2).
#[test]
fn with_two_standing_claims_a_fulfil_by_station_takes_the_newest() {
    let fx = Fixture::new();
    let first = fx.claim(A)["commitment_cid"].as_str().unwrap().to_string();
    let second = second_claim_on_a(&fx, "agent:other@claude-opus-5-5");
    let before = fx.ledger_bytes();
    let out = fx.fulfil(A, SESSION);
    assert!(
        !out.status.success(),
        "the newest is not this session's claim"
    );
    let err = stderr(&out);
    assert!(
        err.contains(&second.to_string()) && !err.contains(&first),
        "{err}"
    );
    assert_eq!(before, fx.ledger_bytes(), "nothing is appended");
    // The older claim is history: an exact CID reaches it for notes and reviews, never for a
    // fulfil (P2f ruling 2).
    let out = fx.fulfil(&first, SESSION);
    assert!(
        stderr(&out).contains(&format!("{first} is history")),
        "{}",
        stderr(&out)
    );
    assert_eq!(before, fx.ledger_bytes(), "nothing is appended");
}

/// §11 Resolution and Fulfil refusal: a fulfil whose actor is not the verified registered claim
/// pinned to the commitment is refused for a station, and the refusal prints the cure.
#[test]
fn a_fulfil_without_the_verified_claimant_is_refused_with_the_cure() {
    let fx = Fixture::new();
    fx.claim(A);
    let before = fx.ledger_bytes();
    // A session with no actor claim.
    let out = fx.fulfil(A, "unclaimed-session");
    assert!(!out.status.success());
    let err = stderr(&out);
    assert!(
        err.contains("epr actor claim --as ") && err.contains("--session unclaimed-session"),
        "{err}"
    );
    assert!(
        err.contains(&format!(
            "epr flow fulfill --on {} --report reports/a.md --status DONE --json --session unclaimed-session",
            CLAIMED_CID
        )),
        "the fulfil to repeat, on the exact CID the claim prints: {err}"
    );
    // Another registered actor, in another session, is not the claimant.
    fx.actor("agent:reviewer@claude-opus-5-5", REVIEW_SESSION);
    let out = fx.fulfil(A, REVIEW_SESSION);
    assert!(!out.status.success());
    assert!(
        stderr(&out).contains("the session holding its claim fulfils it"),
        "{}",
        stderr(&out)
    );
    // A named --as pins no claim.
    write(&fx.root, "reports/a.md", "# A\n\nDone.\n");
    let out = fx.epr(&[
        "flow",
        "fulfill",
        "--on",
        A,
        "--report",
        "reports/a.md",
        "--status",
        "DONE",
        "--as",
        "agent:implementer@claude-opus-5-5",
    ]);
    assert!(!out.status.success());
    assert!(
        stderr(&out).contains("--as pins no registered actor claim"),
        "{}",
        stderr(&out)
    );
    assert_eq!(before, fx.ledger_bytes(), "no refusal appends");
    // The claimant's own session is verified.
    assert!(json(&fx.fulfil(A, SESSION))["appended"].as_bool().unwrap());
    assert_eq!(state_of(&fx, PLAN, A), "fulfilled");
}

/// §6 The box: a fulfil on a station ticks its line in this checkout; a missing line is reported
/// and the record stands.
#[test]
fn a_fulfil_on_a_station_ticks_its_line_here_and_reports_a_missing_line() {
    let fx = Fixture::new();
    fx.claim(A);
    let outcome = json(&fx.fulfil(A, SESSION));
    let at = outcome["ticked"].as_str().expect("the box is ticked");
    assert!(at.starts_with(&format!("{PLAN}:")), "{at}");
    let text = std::fs::read_to_string(fx.root.join(PLAN)).unwrap();
    let line: usize = at.rsplit(':').next().unwrap().parse().unwrap();
    assert!(
        text.lines()
            .nth(line - 1)
            .unwrap()
            .starts_with("- [x] **A — "),
        "{text}"
    );
    assert_eq!(
        text.replacen("- [x] **A — ", "- [ ] **A — ", 1),
        parent_text(PARENT_A_VERIFY, ""),
        "only the box changed"
    );
    assert_eq!(state_of(&fx, PLAN, A), "fulfilled");

    // A station whose line has gone: the record stands and the missing line is reported.
    let fx = Fixture::new();
    fx.claim(A);
    fx.edit(
        PLAN,
        &parent_text(PARENT_A_VERIFY, "").replace(PARENT_A, "Station A was withdrawn."),
    );
    let outcome = json(&fx.fulfil(A, SESSION));
    assert!(outcome["appended"].as_bool().unwrap(), "the record stands");
    assert!(outcome.get("ticked").is_none());
    assert!(
        outcome["tick_missing"]
            .as_str()
            .unwrap()
            .contains("no declaring line"),
        "{outcome}"
    );

    // A commitment another record already discharged: the claimant's fulfil appends nothing,
    // so the box is not ticked over a discharge that is not this verified fulfilment.
    let fx = Fixture::new();
    let claim = fx.claim(A);
    let (commitment, _) = commitment_of(&fx, &claim);
    event_on(&fx, ReaVerb::Produce, commitment, &["report:DONE"]);
    let outcome = json(&fx.fulfil(&commitment.to_string(), SESSION));
    assert!(!outcome["appended"].as_bool().unwrap());
    assert!(outcome.get("ticked").is_none(), "{outcome}");
    assert!(
        std::fs::read_to_string(fx.root.join(PLAN))
            .unwrap()
            .contains(PARENT_A),
        "the box stays as typed"
    );
}

/// §11 Resolution, as P2e ruling 1 states it: with a fulfilled commitment and a newer standing
/// claim, a verdict by station form is refused on the newest; a verdict by exact CID binds to the
/// CID given. A verdict on an unclaimed
/// station is refused rather than filed against the intent; an observation still lands there.
#[test]
fn a_verdict_by_station_needs_one_fulfilled_unaccepted_commitment() {
    let fx = Fixture::new();
    fx.actor("agent:reviewer@claude-opus-5-5", REVIEW_SESSION);
    let (intent, _) = stations::intent_for("push-gate-pays-once", "A").unwrap();

    // Unclaimed: a verdict is refused; an observation lands on the intent, as today.
    let out = fx.verdict(A, REVIEW_SESSION);
    assert!(!out.status.success(), "a verdict never lands on the intent");
    assert!(
        stderr(&out).contains("has no commitment"),
        "{}",
        stderr(&out)
    );
    let observation = fx.ok(&[
        "flow",
        "note",
        "--on",
        A,
        "--kind",
        "observation",
        "--reason",
        "looked at it",
        "--json",
    ]);
    assert_eq!(observation["resource"], intent.to_string());

    // Fulfilled, then a newer standing claim by another actor.
    let fulfilled = fx.claim(A)["commitment_cid"].as_str().unwrap().to_string();
    json(&fx.fulfil(A, SESSION));
    let newer = second_claim_on_a(&fx, "agent:other@claude-opus-5-5");
    let before = fx.ledger_bytes();
    let out = fx.verdict(A, REVIEW_SESSION);
    assert!(!out.status.success());
    let err = stderr(&out);
    assert!(
        err.contains(&format!("newest commitment {newer}"))
            && err.contains("is claimed")
            && err.contains("it awaits its claimant's fulfil")
            && err.contains("History CIDs are for notes and reviews only")
            && !err.contains("pass an exact"),
        "{err}"
    );
    assert_eq!(before, fx.ledger_bytes());
    let bound = json(&fx.verdict(&fulfilled, REVIEW_SESSION));
    assert_eq!(bound["resource"], fulfilled, "the exact CID binds");
}

/// The appointment, report and acceptance a station's acceptance needs, built through the verbs.
struct Accepting {
    acceptor: String,
    commitment: String,
    fulfillment: String,
    review: String,
    appointment: String,
}

fn accept_args<'a>(on: &'a str, a: &'a Accepting) -> Vec<&'a str> {
    vec![
        "flow",
        "note",
        "--on",
        on,
        "--kind",
        "verdict",
        "--verdict",
        "approved",
        "--reason",
        "used it against its intent",
        "--purpose",
        "acceptance",
        "--appointment",
        &a.appointment,
        "--fulfillment",
        &a.fulfillment,
        "--review",
        &a.review,
        "--report",
        "acceptance.json",
        "--session",
        ACCEPT_SESSION,
        "--json",
    ]
}

/// Claim A, fulfil it by `fulfilment` (or the claimant's own verb), review by `reviewer`,
/// appoint an independent acceptor, and write the acceptance report.
fn accepting(fx: &Fixture, fulfilment: Option<&str>, reviewer: (&str, Option<&str>)) -> Accepting {
    let acceptor = fx.actor("agent:acceptor@claude-opus-5-5", ACCEPT_SESSION);
    let claim = fx.claim(A);
    let commitment = claim["commitment_cid"].as_str().unwrap().to_string();
    let (fulfillment, resource) = match fulfilment {
        None => {
            let out = json(&fx.fulfil(A, SESSION));
            (
                out["record_cid"].as_str().unwrap().to_string(),
                out["evidence"].as_str().unwrap().to_string(),
            )
        }
        Some(provider) => {
            let (cid, _) = commitment_of(fx, &claim);
            let event = event_by(fx, provider, ReaVerb::Produce, cid, &["report:DONE"]);
            let resource = fx
                .records()
                .into_iter()
                .find_map(|(c, r)| match r {
                    FlowRecord::Event(e) if c == event => Some(e.resource),
                    _ => None,
                })
                .unwrap();
            write(&fx.root, "reports/a.md", "report [\"report:DONE\"]");
            (event.to_string(), resource.to_string())
        }
    };
    let mut review_args = vec![
        "flow",
        "note",
        "--on",
        commitment.as_str(),
        "--kind",
        "verdict",
        "--verdict",
        "approved",
        "--reason",
        "technical review passed",
        "--json",
    ];
    match reviewer {
        (session, None) => review_args.extend(["--session", session]),
        (_, Some(named)) => review_args.extend(["--as", named]),
    }
    let review = fx.ok(&review_args)["record_cid"]
        .as_str()
        .unwrap()
        .to_string();
    let appointment = fx.ok(&[
        "flow",
        "note",
        "--on",
        &commitment,
        "--kind",
        "ruling",
        "--reason",
        "appoint an independent acceptor",
        "--appoint",
        &acceptor,
        "--json",
    ])["record_cid"]
        .as_str()
        .unwrap()
        .to_string();
    let report = serde_json::json!({
        "intent": "the station does what it says", "revision": "fixture",
        "environment": "isolated repository", "actions": ["read the report"],
        "observations": ["it holds"], "limitations": [],
        "evidence": [{"path": "reports/a.md", "cid": resource}],
    });
    write(&fx.root, "acceptance.json", &report.to_string());
    Accepting {
        acceptor,
        commitment,
        fulfillment,
        review,
        appointment,
    }
}

/// §11 End to end on a scratch plan: actor claim → claim → fulfil → verdict → appoint →
/// acceptance reads established, all by the station's address.
#[test]
fn end_to_end_a_station_is_claimed_fulfilled_reviewed_appointed_and_accepted() {
    let fx = Fixture::new();
    fx.actor("agent:reviewer@claude-opus-5-5", REVIEW_SESSION);
    let a = accepting(&fx, None, (REVIEW_SESSION, None));
    let accepted = fx.ok(&accept_args(A, &a));
    assert_eq!(
        accepted["resource"], a.commitment,
        "the station form resolves"
    );
    assert_eq!(state_of(&fx, PLAN, A), "accepted");
    // Accepted, the station's newest commitment is not fulfilled and unaccepted.
    let out = fx.epr(&accept_args(A, &a));
    assert!(!out.status.success());
    assert!(
        stderr(&out).contains("is accepted, so the station form is refused. Next: done"),
        "{}",
        stderr(&out)
    );
}

/// §11 Acceptance: an approving review by the fulfilling actor is not established (self-review);
/// a review whose session cannot be observed is not established (independence unmeasured).
#[test]
fn a_self_review_or_an_unmeasured_reviewer_does_not_establish_acceptance() {
    let fx = Fixture::new();
    let a = accepting(&fx, None, (SESSION, None));
    let out = fx.epr(&accept_args(&a.commitment, &a));
    assert!(!out.status.success());
    assert!(
        stderr(&out).contains("not established: self-review"),
        "{}",
        stderr(&out)
    );
    assert_ne!(state_of(&fx, PLAN, A), "accepted");

    let fx = Fixture::new();
    let a = accepting(&fx, None, ("", Some("agent:reviewer@claude-opus-5-5")));
    let out = fx.epr(&accept_args(&a.commitment, &a));
    assert!(!out.status.success());
    assert!(
        stderr(&out).contains("not established: reviewer independence unmeasured"),
        "{}",
        stderr(&out)
    );
    assert_ne!(state_of(&fx, PLAN, A), "accepted");
}

/// §11 Acceptance: an acceptance given by exact CID over an unattributed fulfilment reads `not
/// established`, at admission and when the record arrives by another path.
#[test]
fn an_acceptance_over_an_unattributed_fulfilment_is_not_established() {
    let fx = Fixture::new();
    fx.actor("agent:reviewer@claude-opus-5-5", REVIEW_SESSION);
    let a = accepting(&fx, Some("human:fixture"), (REVIEW_SESSION, None));
    let out = fx.epr(&accept_args(&a.commitment, &a));
    assert!(!out.status.success());
    assert!(
        stderr(&out).contains("not established: fulfilment unattributed"),
        "{}",
        stderr(&out)
    );

    // The same acceptance appended by another path is read, and reads not established.
    let records = fx.records();
    let commitment: cid::Cid = a.commitment.parse().unwrap();
    let scope = records
        .iter()
        .find_map(|(c, r)| match r {
            FlowRecord::Commitment(k) if *c == commitment => Some(k.in_scope_of),
            _ => None,
        })
        .unwrap();
    let acceptor = &a.acceptor;
    let report = std::fs::read_to_string(fx.root.join("acceptance.json")).unwrap();
    SidecarFlowStore::open(&fx.root)
        .unwrap()
        .append(FlowRecord::Event(FlowEvent {
            action: ReaVerb::Cite,
            provider: AgentRef("agent:acceptor@claude-opus-5-5".into()),
            receiver: AgentRef("repo:fixture/stations".into()),
            resource: commitment,
            quantity: Magnitude::Count {
                value: 1.0,
                unit: "run-note".into(),
            },
            process: None,
            in_scope_of: flow::repository_scope(&fx.root).unwrap(),
            fulfills: vec![],
            satisfies: vec![],
            occurred_at: "2026-12-09T02:00:00Z".into(),
            classified_as: vec![
                "run:verdict".into(),
                a.commitment.clone(),
                "reason:used it".into(),
                "verdict:approved".into(),
                "purpose:acceptance".into(),
                format!("appointment:{}", a.appointment),
                format!("fulfillment:{}", a.fulfillment),
                format!("review:{}", a.review),
                "report-path:acceptance.json".into(),
                format!("report-cid:{}", flow::body_cid(&report)),
                format!("scope-cid:{scope}"),
                format!("actor-claim:{acceptor}"),
            ],
        }))
        .unwrap();
    let reading = fx.context(PLAN).reconciliation;
    let assertion = reading
        .assertions
        .iter()
        .find(|x| x.gap_id.as_deref() == Some(A))
        .unwrap();
    let evidence = assertion
        .commitments
        .iter()
        .find(|c| c.commitment == a.commitment)
        .unwrap();
    assert_eq!(evidence.acceptance, "acceptance-unestablished");
    assert!(
        evidence
            .issues
            .iter()
            .any(|i| i.contains("not established: fulfilment unattributed")),
        "{:?}",
        evidence.issues
    );
    assert_eq!(state_of(&fx, PLAN, A), "discharged, unattributed");
}

/// §11 Acceptance: a fresh claim without its own fulfilment cannot be accepted, and a review of
/// another commitment on the same station does not count.
#[test]
fn a_fresh_claim_or_a_review_of_another_commitment_cannot_carry_an_acceptance() {
    let fx = Fixture::new();
    fx.actor("agent:reviewer@claude-opus-5-5", REVIEW_SESSION);
    let a = accepting(&fx, None, (REVIEW_SESSION, None));
    let fresh = second_claim_on_a(&fx, "agent:other@claude-opus-5-5").to_string();
    // By station form: the newest commitment is the fresh standing claim.
    let out = fx.epr(&accept_args(A, &a));
    assert!(!out.status.success());
    assert!(
        stderr(&out).contains(&format!("newest commitment {fresh}")),
        "{}",
        stderr(&out)
    );
    // By the fresh claim's CID: the fulfilment and review it names are another commitment's.
    let out = fx.epr(&accept_args(&fresh, &a));
    assert!(!out.status.success());
    assert!(stderr(&out).contains("acceptance:"), "{}", stderr(&out));
    assert_ne!(state_of(&fx, PLAN, A), "accepted");
}

/// §7.1: acceptance and appointment are the main ledger's. From a linked worktree both refuse
/// and print the command to run in the main checkout.
#[test]
fn an_acceptance_or_appointment_from_a_linked_worktree_is_refused_with_the_main_command() {
    let fx = Fixture::new();
    let worktree = fx.temporary.path().join("linked");
    git(
        &fx.root,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "linked",
            worktree.to_str().unwrap(),
        ],
    );
    let run = |args: &[&str]| -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_epr"));
        for (name, _) in std::env::vars().filter(|(name, _)| {
            name.starts_with("ELOHIM_") || name.starts_with("EPR_") || name.starts_with("GIT_")
        }) {
            command.env_remove(name);
        }
        command
            .args(args)
            .current_dir(&worktree)
            .env("EPR_UNDER_TEST", "1")
            .env("XDG_CONFIG_HOME", fx.temporary.path().join("config"))
            .env("ELOHIM_DEVICE_KEY_FILE", fx.temporary.path().join("absent"))
            .output()
            .unwrap()
    };
    let main = std::fs::canonicalize(&fx.root).unwrap();
    let out = run(&[
        "flow",
        "note",
        "--on",
        A,
        "--kind",
        "ruling",
        "--reason",
        "appoint",
        "--appoint",
        "bafyreiexample",
    ]);
    assert!(!out.status.success());
    let err = stderr(&out);
    assert!(
        err.contains("an appointment is judged against the main checkout's tree"),
        "{err}"
    );
    assert!(
        err.contains(&format!("epr flow note --root {} --on {A}", main.display())),
        "{err}"
    );
    let out = run(&[
        "flow",
        "note",
        "--on",
        A,
        "--kind",
        "verdict",
        "--verdict",
        "approved",
        "--reason",
        "used it",
        "--purpose",
        "acceptance",
    ]);
    assert!(!out.status.success());
    assert!(stderr(&out).contains("an acceptance is judged against the main checkout's tree"));
}

/// §13 readers: the placement budget reads a named station's column from the ledger, never its
/// typed box; a positional item keeps its box. The walk names a claimed station whose line is gone.
#[test]
fn placement_and_the_walk_read_stations_from_their_declarations() {
    let fx = Fixture::new();
    let row = |fx: &Fixture| {
        let report = flow::placement::placement(&fx.root, None).unwrap();
        let row = report
            .gaps
            .per_doc
            .iter()
            .find(|r| r.doc == PLAN)
            .cloned()
            .unwrap();
        (row.open, row.claimed)
    };
    // B is typed `[x]` but nothing fulfils it: it is work still open, not a claim to verify.
    assert_eq!(row(&fx), (2, 0));
    fx.claim(A);
    assert_eq!(row(&fx), (2, 0), "claimed is still work to finish");
    json(&fx.fulfil(A, SESSION));
    assert_eq!(row(&fx), (1, 1), "fulfilled is a claim to verify");

    let fx = Fixture::new();
    fx.claim(A);
    fx.edit(
        PLAN,
        &parent_text(PARENT_A_VERIFY, "").replace(PARENT_A, "Station A was withdrawn."),
    );
    let status = flow::walk::status(&fx.root).unwrap();
    let undeclared: Vec<_> = status
        .diagnostics
        .iter()
        .filter(|d| d.code == "undeclared")
        .collect();
    assert_eq!(undeclared.len(), 1, "{:?}", status.diagnostics);
    assert_eq!(undeclared[0].subject, A);
    assert!(
        undeclared[0].message.contains(PLAN),
        "{}",
        undeclared[0].message
    );
}

// ── P2b: the review's fixes (rulings 1–8 and the P2 items) ──────────────────────────────────

/// A recipe whose plan stage carries one pattern the walk cannot read: the declaration set is
/// incomplete.
fn break_the_declaration_walk(fx: &Fixture) {
    write(
        &fx.root,
        ".claude/epr-meta/recipes.yaml",
        &RECIPES.replace(
            "paths: ['genesis/docs/superpowers/plans/*.md']",
            "paths: ['genesis/docs/superpowers/plans/*.md', 'genesis/docs/superpowers/notes/***.md']",
        ),
    );
}

/// P2b ruling 1: an incomplete declaration set reads `unavailable`, attaches no claim, and names
/// what could not be read. A partial set is never read as complete.
#[test]
fn an_incomplete_declaration_set_reads_unavailable_and_attaches_no_claim() {
    let fx = Fixture::new();
    fx.claim(A);
    break_the_declaration_walk(&fx);
    let context = fx.context(PLAN);
    assert!(
        station_rows(&context.reconciliation).is_empty(),
        "no station is read from a partial set"
    );
    let text = serde_json::to_string(&context).unwrap();
    assert!(
        text.contains("station declarations unavailable"),
        "the reading says why: {text}"
    );
    assert!(
        text.contains("notes/***.md"),
        "and names the unread path: {text}"
    );
}

/// P2b ruling 2: independence is judged on the reviewer's pinned registered claim. A review whose
/// pinned claim is the fulfiller's actor, in another session, is a self-review even when the
/// review states another provider.
#[test]
fn independence_is_judged_on_the_reviewers_pinned_claim_not_its_stated_provider() {
    let fx = Fixture::new();
    fx.actor("agent:implementer@claude-opus-5-5", REVIEW_SESSION);
    let mut a = accepting(&fx, None, (REVIEW_SESSION, None));
    let review: cid::Cid = a.review.parse().unwrap();
    let mut forged = fx
        .records()
        .into_iter()
        .find_map(|(c, r)| match r {
            FlowRecord::Event(e) if c == review => Some(e),
            _ => None,
        })
        .unwrap();
    forged.provider = AgentRef("agent:reviewer@claude-opus-5-5".into());
    a.review = SidecarFlowStore::open(&fx.root)
        .unwrap()
        .append(FlowRecord::Event(forged))
        .unwrap()
        .to_string();
    let out = fx.epr(&accept_args(&a.commitment, &a));
    assert!(!out.status.success());
    assert!(
        stderr(&out).contains("not established: self-review"),
        "{}",
        stderr(&out)
    );
    assert_ne!(state_of(&fx, PLAN, A), "accepted");
}

/// Remove the station intent's own record from the ledger, keeping every commitment on it.
fn drop_intent_record(fx: &Fixture, address: &str) {
    let (habit, name) = address.rsplit_once('/').unwrap();
    let (intent, _) = stations::intent_for(habit, name).unwrap();
    let log = fx.root.join(".eprfs/status/flows.jsonl");
    let text = std::fs::read_to_string(&log).unwrap();
    let kept: String = text
        .lines()
        .filter(|line| {
            serde_json::from_str::<Value>(line).unwrap()["cid"] != intent.to_string().as_str()
        })
        .map(|line| format!("{line}\n"))
        .collect();
    assert!(
        kept.len() < text.len(),
        "the intent record was in the ledger"
    );
    std::fs::write(&log, kept).unwrap();
}

/// P2b ruling 3: the station checks are keyed on the commitment's own station slots, so a ledger
/// that lacks the intent's record still runs them, at fulfil and at acceptance.
#[test]
fn a_missing_intent_record_still_runs_the_station_checks() {
    let fx = Fixture::new();
    let claim = fx.claim(A);
    let commitment = claim["commitment_cid"].as_str().unwrap().to_string();
    drop_intent_record(&fx, A);
    let before = fx.ledger_bytes();
    let out = fx.fulfil(&commitment, "unclaimed-session");
    assert!(!out.status.success(), "the claimant check still runs");
    assert!(stderr(&out).contains("refused"), "{}", stderr(&out));
    assert_eq!(before, fx.ledger_bytes());

    let fx = Fixture::new();
    fx.actor("agent:reviewer@claude-opus-5-5", REVIEW_SESSION);
    let a = accepting(&fx, Some("human:fixture"), (REVIEW_SESSION, None));
    drop_intent_record(&fx, A);
    let out = fx.epr(&accept_args(&a.commitment, &a));
    assert!(!out.status.success());
    assert!(
        stderr(&out).contains("not established: fulfilment unattributed"),
        "{}",
        stderr(&out)
    );
}

/// P2b ruling 4: a commitment bound by a `--bind-actor` ruling is fulfilled by the session holding
/// the bound claim; any other session is refused with both binding forms and the full original
/// command, `--commit` included.
#[test]
fn a_bind_actor_ruling_binds_a_station_and_the_cure_keeps_every_argument() {
    let fx = Fixture::new();
    // A claim by a named `--as` pins no registered actor claim.
    let claim = fx.ok(&[
        "flow",
        "claim",
        "--on",
        A,
        "--as",
        "agent:implementer@claude-opus-5-5",
        "--json",
    ]);
    let commitment = claim["commitment_cid"].as_str().unwrap().to_string();
    let head = git(&fx.root, &["rev-parse", "HEAD"]).trim().to_string();
    write(&fx.root, "reports/a.md", "# A\n\nDone.\n");
    let args = [
        "flow",
        "fulfill",
        "--on",
        A,
        "--report",
        "reports/a.md",
        "--status",
        "DONE",
        "--commit",
        &head,
        "--session",
        "unclaimed-session",
    ];
    let out = fx.epr(&args);
    assert!(!out.status.success());
    let err = stderr(&out);
    assert!(err.contains("--bind-actor"), "names the ruling form: {err}");
    assert!(err.contains("--supersede"), "names the direct pin: {err}");
    assert!(
        err.contains(&format!(
            "epr flow fulfill --on {A} --report reports/a.md --status DONE --commit {head} --session unclaimed-session"
        )),
        "repeats every argument: {err}"
    );
    // Bind it to this session's registered claim of the same actor; that session fulfils it.
    let session_claim = fx.actor("agent:implementer@claude-opus-5-5", SESSION);
    fx.ok(&[
        "flow",
        "note",
        "--on",
        &commitment,
        "--kind",
        "ruling",
        "--bind-actor",
        &session_claim,
        "--session",
        SESSION,
        "--reason",
        "the implementer took this claim",
        "--json",
    ]);
    assert!(json(&fx.fulfil(A, SESSION))["appended"].as_bool().unwrap());
}

/// Append a copy of `commitment` at a later time: a third claim on the same station.
fn another_claim_like(fx: &Fixture, commitment: &Commitment, at: &str) -> cid::Cid {
    let mut copy = commitment.clone();
    copy.valid_from = Some(at.into());
    copy.state = CommitmentState::Active;
    SidecarFlowStore::open(&fx.root)
        .unwrap()
        .append(FlowRecord::Commitment(copy))
        .unwrap()
}

/// P2e ruling 1 (replacing P2b ruling 6): only the newest commitment is read. Fulfilled A, standing
/// B, fulfilled C: the newest, C, is fulfilled, so fulfil by station form is refused rather than
/// selecting B, which is history and reachable by its exact CID.
#[test]
fn fulfilled_standing_fulfilled_refuses_on_the_newest() {
    let fx = Fixture::new();
    let claim = fx.claim(A);
    let (_, first) = commitment_of(&fx, &claim);
    json(&fx.fulfil(A, SESSION));
    second_claim_on_a(&fx, "agent:other@claude-opus-5-5");
    let third = another_claim_like(&fx, &first, "2026-12-09T02:00:00Z");
    json(&fx.fulfil(&third.to_string(), SESSION));
    let out = fx.fulfil(A, SESSION);
    assert!(
        !out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(
        stderr(&out).contains(&format!("newest commitment {third}"))
            && stderr(&out).contains("is fulfilled"),
        "{}",
        stderr(&out)
    );
}

const REWORDED_VERIFY: &str = "Verify: ark keys one task on a projected root, measured twice.";

/// P2b ruling 7: a reworded station is listed `stale: revalidate` in context and placement, the
/// resolver treats its commitments as before, and a new claim carries the new wording seal.
#[test]
fn a_reworded_station_reads_stale_and_resolves_as_before() {
    let fx = Fixture::new();
    fx.actor("agent:reviewer@claude-opus-5-5", REVIEW_SESSION);
    let claim = fx.claim(A);
    let (_, first) = commitment_of(&fx, &claim);
    json(&fx.fulfil(A, SESSION));
    fx.edit(PLAN, &parent_text(REWORDED_VERIFY, ""));
    let state = state_of(&fx, PLAN, A);
    assert!(state.contains("stale: revalidate"), "{state}");
    let report = flow::placement::placement(&fx.root, None).unwrap();
    let row = report.gaps.per_doc.iter().find(|r| r.doc == PLAN).unwrap();
    assert_eq!(row.stale, 1, "listed, never dropped");
    // The verdict resolves to the one fulfilled, unaccepted commitment, exactly as before.
    let verdict = json(&fx.verdict(A, REVIEW_SESSION));
    assert_eq!(verdict["resource"], claim["commitment_cid"]);
    // A new claim is allowed and carries the new wording.
    let again = fx.claim(A);
    let (_, second) = commitment_of(&fx, &again);
    let wording = |c: &Commitment| {
        c.resource_spec
            .classified_as
            .iter()
            .find(|s| s.starts_with("wording:"))
            .cloned()
            .unwrap()
    };
    assert_ne!(wording(&first), wording(&second));
}

/// P2b ruling 8: a linked worktree whose `commondir` cannot be read cannot establish the main
/// checkout, and appointment and acceptance refuse rather than fall back to the worktree.
#[test]
fn an_unreadable_commondir_fails_the_main_ledger_guard_closed() {
    let fx = Fixture::new();
    let worktree = fx.temporary.path().join("linked");
    git(
        &fx.root,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "linked",
            worktree.to_str().unwrap(),
        ],
    );
    let commondir = fx.root.join(".git/worktrees/linked/commondir");
    std::fs::remove_file(&commondir).unwrap();
    std::fs::create_dir(&commondir).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_epr"))
        .args([
            "flow",
            "note",
            "--on",
            A,
            "--kind",
            "ruling",
            "--reason",
            "appoint",
            "--appoint",
            "bafyreiexample",
        ])
        .current_dir(&worktree)
        .env("EPR_UNDER_TEST", "1")
        .env("XDG_CONFIG_HOME", fx.temporary.path().join("config"))
        .env("ELOHIM_DEVICE_KEY_FILE", fx.temporary.path().join("absent"))
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(
        stderr(&out).contains("cannot establish the main checkout"),
        "{}",
        stderr(&out)
    );
}

/// P2 item: an observation addressed by `<habit>/<name>` resolves through the declaration lookup,
/// so it lands on a station declared but not yet projected.
#[test]
fn an_observation_by_address_lands_before_projection() {
    let fx = Fixture::new();
    let text = parent_text(PARENT_A_VERIFY, "")
        + "\n- [ ] **N — a station added after projection** (serves push-gate-pays-once)\n";
    write(&fx.root, PLAN, &text);
    fx.commit_all("declare N");
    let out = fx.ok(&[
        "flow",
        "note",
        "--on",
        "push-gate-pays-once/N",
        "--kind",
        "observation",
        "--reason",
        "seen before projection",
        "--session",
        SESSION,
        "--json",
    ]);
    let (intent, _) = stations::intent_for("push-gate-pays-once", "N").unwrap();
    assert_eq!(out["resource"], intent.to_string());
}

/// P2 item: a technical verdict on a station's intent CID is refused, naming the commitment to
/// pass instead.
#[test]
fn a_verdict_on_a_station_intent_cid_is_refused_naming_the_commitment() {
    let fx = Fixture::new();
    fx.actor("agent:reviewer@claude-opus-5-5", REVIEW_SESSION);
    let claim = fx.claim(A);
    json(&fx.fulfil(A, SESSION));
    let (intent, _) = stations::intent_for("push-gate-pays-once", "A").unwrap();
    let out = fx.verdict(&intent.to_string(), REVIEW_SESSION);
    assert!(!out.status.success());
    let err = stderr(&out);
    assert!(err.contains("is the intent of station"), "{err}");
    assert!(
        err.contains(claim["commitment_cid"].as_str().unwrap()),
        "names the commitment: {err}"
    );
}

/// P2 item: a claim given a station's exact intent CID goes through the declaration lookup and
/// carries the wording seal, `declared-in:` and the habit; an undeclared station intent refuses.
#[test]
fn a_claim_by_station_intent_cid_carries_the_declaration() {
    let fx = Fixture::new();
    let (intent, _) = stations::intent_for("push-gate-pays-once", "A").unwrap();
    let claim = fx.claim(&intent.to_string());
    let (_, commitment) = commitment_of(&fx, &claim);
    let slots = &commitment.resource_spec.classified_as;
    assert!(slots.iter().any(|s| s.starts_with("wording:")), "{slots:?}");
    assert!(slots.contains(&format!("declared-in:{PLAN}")), "{slots:?}");
    assert!(
        slots.contains(&"habit:push-gate-pays-once".to_string()),
        "{slots:?}"
    );

    let fx = Fixture::new();
    fx.edit(
        PLAN,
        &parent_text(PARENT_A_VERIFY, "").replace(PARENT_A, "Station A was withdrawn."),
    );
    let out = fx.epr(&[
        "flow",
        "claim",
        "--on",
        &intent.to_string(),
        "--session",
        SESSION,
        "--json",
    ]);
    assert!(!out.status.success());
    assert!(stderr(&out).contains("is not declared"), "{}", stderr(&out));
}

/// P2 item: the plan's walk frontier includes the claims on the plan's declared stations, which
/// are scoped to their habits rather than to the plan's body.
#[test]
fn the_walk_frontier_includes_the_plans_station_claims() {
    let fx = Fixture::new();
    let claim = fx.claim(A);
    let walk = flow::walk::walk(&fx.root, PLAN).unwrap();
    assert!(
        walk.frontier
            .unfulfilled_commitments
            .iter()
            .any(|c| c.commitment.cid == claim["commitment_cid"].as_str().unwrap()),
        "{:?}",
        walk.frontier.unfulfilled_commitments
    );
}

/// P2 item: an unreadable declaration register reads `unavailable` in placement and never falls
/// back to the typed boxes; the named lines count in neither column.
#[test]
fn placement_reads_unavailable_when_the_declarations_cannot_be_read() {
    let fx = Fixture::new();
    break_the_declaration_walk(&fx);
    let report = flow::placement::placement(&fx.root, None).unwrap();
    assert!(
        report.gaps.stations_unavailable.is_some(),
        "the reason is said"
    );
    if let Some(row) = report.gaps.per_doc.iter().find(|r| r.doc == PLAN) {
        assert_eq!(
            (row.open, row.claimed),
            (0, 0),
            "no typed box is read for a named line"
        );
    }
}

// ── P2c: the review of P2b (rulings 1–10) ───────────────────────────────────────────────────

/// The placeholder the fulfil cure prints for the commitment CID its claim step prints
/// (`CLAIMED_CID`), spelled out so the cure is read as a reader reads it.
const CLAIMED_CID: &str = "<commitment-cid>";

/// The one line context prints wherever stations are shown (`LEDGER_SCOPE`).
const LEDGER_SCOPE: &str =
    "station state is this device's ledger and what has folded from no other device yet";

impl Fixture {
    /// Run one printed command line through the shell, with this fixture's isolation and this
    /// build's `epr` first on PATH: the cure is run exactly as a reader would paste it.
    fn shell(&self, line: &str) -> Output {
        self.shell_at(&self.root, line)
    }

    /// `shell`, run from `cwd` rather than the checkout.
    fn shell_at(&self, cwd: &Path, line: &str) -> Output {
        let bin = Path::new(env!("CARGO_BIN_EXE_epr")).parent().unwrap();
        let path = format!(
            "{}:{}",
            bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut command = Command::new("sh");
        for (name, _) in std::env::vars().filter(|(name, _)| {
            name.starts_with("ELOHIM_") || name.starts_with("EPR_") || name.starts_with("GIT_")
        }) {
            command.env_remove(name);
        }
        command
            .arg("-c")
            .arg(line)
            .current_dir(cwd)
            .env("PATH", path)
            .env("EPR_UNDER_TEST", "1")
            .env("XDG_CONFIG_HOME", self.temporary.path().join("config"))
            .env("XDG_CACHE_HOME", self.temporary.path().join("cache-home"))
            .env(
                "ELOHIM_DEVICE_KEY_FILE",
                self.temporary.path().join("absent-device"),
            )
            .output()
            .unwrap()
    }
}

/// P2c ruling 1: replay uses the join reconciliation uses. A commitment that satisfies station A
/// but whose label names another station is malformed: its acceptance reads `not established:
/// station label disagrees`, never an acceptance over a commitment on no station.
#[test]
fn p2c_a_label_disagreeing_with_satisfies_does_not_establish_acceptance() {
    let fx = Fixture::new();
    fx.actor("agent:reviewer@claude-opus-5-5", REVIEW_SESSION);
    let acceptor = fx.actor("agent:acceptor@claude-opus-5-5", ACCEPT_SESSION);
    let claim = fx.claim(A);
    let (_, first) = commitment_of(&fx, &claim);
    let mut mislabelled = first.clone();
    mislabelled.resource_spec.classified_as[1] = "push-gate-pays-once/Z".into();
    mislabelled.valid_from = Some("2026-12-09T03:00:00Z".into());
    let target = SidecarFlowStore::open(&fx.root)
        .unwrap()
        .append(FlowRecord::Commitment(mislabelled))
        .unwrap();
    // An unattributed Produce: exactly what the station checks refuse.
    let event = event_by(
        &fx,
        "human:fixture",
        ReaVerb::Produce,
        target,
        &["report:DONE"],
    );
    let resource = fx
        .records()
        .into_iter()
        .find_map(|(c, r)| match r {
            FlowRecord::Event(e) if c == event => Some(e.resource),
            _ => None,
        })
        .unwrap();
    write(&fx.root, "reports/a.md", "report [\"report:DONE\"]");
    let target = target.to_string();
    let review = fx.ok(&[
        "flow",
        "note",
        "--on",
        &target,
        "--kind",
        "verdict",
        "--verdict",
        "approved",
        "--reason",
        "technical review passed",
        "--session",
        REVIEW_SESSION,
        "--json",
    ])["record_cid"]
        .as_str()
        .unwrap()
        .to_string();
    let appointment = fx.ok(&[
        "flow",
        "note",
        "--on",
        &target,
        "--kind",
        "ruling",
        "--reason",
        "appoint an independent acceptor",
        "--appoint",
        &acceptor,
        "--json",
    ])["record_cid"]
        .as_str()
        .unwrap()
        .to_string();
    let report = serde_json::json!({
        "intent": "the station does what it says", "revision": "fixture",
        "environment": "isolated repository", "actions": ["read the report"],
        "observations": ["it holds"], "limitations": [],
        "evidence": [{"path": "reports/a.md", "cid": resource.to_string()}],
    });
    write(&fx.root, "acceptance.json", &report.to_string());
    let a = Accepting {
        acceptor,
        commitment: target.clone(),
        fulfillment: event.to_string(),
        review,
        appointment,
    };
    let before = fx.ledger_bytes();
    let out = fx.epr(&accept_args(&target, &a));
    assert!(
        !out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(
        stderr(&out).contains("not established: station label disagrees"),
        "{}",
        stderr(&out)
    );
    assert_eq!(before, fx.ledger_bytes(), "nothing is appended");
}

/// P2c ruling 4, as P2d ruling 1 states it: the newest commitment decides. A claim newer than an
/// acceptance, under changed
/// wording, reads `claimed`; the acceptance is listed as history on its own commitment, which
/// carries its own stale reading; placement lists the new standing work.
#[test]
fn p2c_a_claim_newer_than_an_acceptance_decides_the_station() {
    let fx = Fixture::new();
    fx.actor("agent:reviewer@claude-opus-5-5", REVIEW_SESSION);
    let a = accepting(&fx, None, (REVIEW_SESSION, None));
    fx.ok(&accept_args(A, &a));
    assert_eq!(state_of(&fx, PLAN, A), "accepted");
    // Open work in the plan: station B alone while A is accepted.
    let open = |fx: &Fixture| {
        let report = flow::placement::placement(&fx.root, None).unwrap();
        let row = report.gaps.per_doc.iter().find(|r| r.doc == PLAN).unwrap();
        row.open
    };
    let before = open(&fx);
    fx.edit(PLAN, &parent_text(REWORDED_VERIFY, ""));
    let again = fx.claim(A);
    assert_eq!(
        state_of(&fx, PLAN, A),
        "claimed",
        "the newest commitment wins"
    );
    let context = serde_json::to_value(fx.context(PLAN)).unwrap();
    let row = context["reconciliation"]["assertions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["gap_id"] == A)
        .unwrap();
    let commitment = |cid: &str| {
        row["commitments"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["commitment"] == cid)
            .unwrap()
            .clone()
    };
    let earlier = commitment(&a.commitment);
    assert_eq!(earlier["history"], "accepted", "{earlier}");
    assert_eq!(earlier["wording"], "stale", "stale on its own commitment");
    let newer = commitment(again["commitment_cid"].as_str().unwrap());
    assert!(newer.get("history").is_none(), "{newer}");
    assert_eq!(newer["wording"], "ok");
    assert_eq!(open(&fx), before + 1, "the new standing work is listed");
}

/// A matched declaring path whose metadata cannot be read: a dangling link in the plan stage.
fn hide_a_declaring_document(fx: &Fixture) {
    std::os::unix::fs::symlink(
        fx.root.join("genesis/docs/superpowers/plans/missing.md"),
        fx.root.join("genesis/docs/superpowers/plans/ghost.md"),
    )
    .unwrap();
}

/// P2c ruling 5: an incomplete declaration set authorises no write. Claim and resolution by
/// address refuse `declarations incomplete: <path>`; a fulfil by exact CID records, and its tick
/// is refused with the same reason.
#[test]
fn p2c_an_incomplete_set_refuses_claim_resolution_and_the_tick() {
    let fx = Fixture::new();
    let claim = fx.claim(A);
    let commitment = claim["commitment_cid"].as_str().unwrap().to_string();
    hide_a_declaring_document(&fx);
    let before = fx.ledger_bytes();
    let out = fx.epr(&["flow", "claim", "--on", A, "--session", SESSION, "--json"]);
    assert!(!out.status.success());
    assert!(
        stderr(&out).contains("declarations incomplete: genesis/docs/superpowers/plans/ghost.md"),
        "{}",
        stderr(&out)
    );
    let out = fx.fulfil(A, SESSION);
    assert!(!out.status.success());
    assert!(
        stderr(&out).contains("declarations incomplete"),
        "{}",
        stderr(&out)
    );
    assert_eq!(before, fx.ledger_bytes(), "no refusal appends");
    let fulfilled = json(&fx.fulfil(&commitment, SESSION));
    assert!(fulfilled["appended"].as_bool().unwrap());
    assert!(
        fulfilled["tick_missing"]
            .as_str()
            .is_some_and(|why| why.contains("declarations incomplete")),
        "{fulfilled}"
    );
    assert!(std::fs::read_to_string(fx.root.join(PLAN))
        .unwrap()
        .contains(PARENT_A));
}

/// P2c ruling 6: a technical verdict is refused on a station's intent CID even when no Intent row
/// is stored, once an observation by address has made that CID a known resource.
#[test]
fn p2c_a_verdict_on_an_intent_known_only_by_an_observation_is_refused() {
    let fx = Fixture::new();
    fx.actor("agent:reviewer@claude-opus-5-5", REVIEW_SESSION);
    let text = parent_text(PARENT_A_VERIFY, "")
        + "\n- [ ] **N — a station added after projection** (serves push-gate-pays-once)\n";
    write(&fx.root, PLAN, &text);
    fx.commit_all("declare N");
    fx.ok(&[
        "flow",
        "note",
        "--on",
        "push-gate-pays-once/N",
        "--kind",
        "observation",
        "--reason",
        "seen before projection",
        "--session",
        SESSION,
        "--json",
    ]);
    let (intent, _) = stations::intent_for("push-gate-pays-once", "N").unwrap();
    assert!(
        !fx.records()
            .iter()
            .any(|(c, r)| *c == intent && matches!(r, FlowRecord::Intent(_))),
        "no Intent row is stored"
    );
    let before = fx.ledger_bytes();
    let out = fx.verdict(&intent.to_string(), REVIEW_SESSION);
    assert!(!out.status.success());
    let err = stderr(&out);
    assert!(err.contains("is the intent of station"), "{err}");
    assert!(err.contains("push-gate-pays-once/N"), "{err}");
    assert_eq!(before, fx.ledger_bytes());
}

/// P2c ruling 8 (as amended): the cure printed for a session that does not hold the claim runs
/// as printed: register, claim again, then fulfil the exact commitment that claim printed. No
/// `--bind-actor` is offered for a commitment with a direct pin.
#[test]
fn p2c_the_printed_cure_runs_as_printed() {
    let fx = Fixture::new();
    fx.claim(A);
    let out = fx.fulfil(A, "fresh-session");
    assert!(!out.status.success());
    let err = stderr(&out);
    assert!(!err.contains("--bind-actor"), "{err}");
    let steps: Vec<String> = err
        .lines()
        .skip_while(|line| !line.starts_with("Bind it to this session"))
        .skip(1)
        .take_while(|line| line.starts_with("  epr "))
        .map(|line| line.trim().to_string())
        .collect();
    assert_eq!(steps.len(), 3, "{err}");
    assert!(steps[0].starts_with("epr actor claim --as "), "{err}");
    // No envelope declares this session's model (P2d ruling 2): the operator supplies it.
    let registered = fx.shell(&steps[0].replace("<model>", "claude-opus-5-5"));
    assert!(registered.status.success(), "{}", stderr(&registered));
    let claimed = json(&fx.shell(&steps[1]));
    let cid = claimed["commitment_cid"].as_str().unwrap();
    assert!(steps[2].contains(CLAIMED_CID), "{err}");
    let fulfilled = json(&fx.shell(&steps[2].replace(CLAIMED_CID, cid)));
    assert!(fulfilled["appended"].as_bool().unwrap(), "{fulfilled}");
    assert_eq!(fulfilled["commitment"], cid);
}

/// P2c item 10: station state is this device's ledger, said once per context output, and as a
/// top-level `scope` field under `--json`.
#[test]
fn p2c_context_says_station_state_is_this_devices_ledger_once() {
    let fx = Fixture::new();
    fx.claim(A);
    let out = fx.epr(&["flow", "context", PLAN]);
    assert!(out.status.success(), "{}", stderr(&out));
    let text = String::from_utf8_lossy(&out.stdout);
    assert_eq!(
        text.matches(LEDGER_SCOPE).count(),
        1,
        "once per output, not per station: {text}"
    );
    let context = fx.ok(&["flow", "context", PLAN, "--json"]);
    assert_eq!(context["scope"], LEDGER_SCOPE);
}

// ---------------------------------------------------------------------------
// P2d: the newest commitment decides a station (ruling 1), recovery registers the acting
// session's own actor (ruling 2), every cure line names its root (ruling 3), and the device-scope
// notice on a habit scope CID (ruling 4).
// ---------------------------------------------------------------------------

const REWORDED_AGAIN: &str = "Verify: ark keys one task on a projected root, measured three times.";

/// Open work in the plan, as placement counts it.
fn open_in_plan(fx: &Fixture) -> usize {
    let report = flow::placement::placement(&fx.root, None).unwrap();
    report
        .gaps
        .per_doc
        .iter()
        .find(|r| r.doc == PLAN)
        .unwrap()
        .open
}

/// Station A's context row, as JSON.
fn row_of_a(fx: &Fixture) -> Value {
    let context = serde_json::to_value(fx.context(PLAN)).unwrap();
    context["reconciliation"]["assertions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["gap_id"] == A)
        .unwrap()
        .clone()
}

/// One listed commitment of a context row.
fn listed(row: &Value, cid: &str) -> Value {
    row["commitments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["commitment"] == cid)
        .unwrap_or_else(|| panic!("{cid} not listed: {row}"))
        .clone()
}

/// P2d ruling 1, the review's P1 scenario: accept, reword, claim, fulfil, reword, claim. The newest
/// commitment, a standing claim, decides: A reads `claimed` and placement counts it open. Every
/// older commitment is history with its own state and wording reading.
#[test]
fn p2d_the_newest_claim_decides_over_an_older_fulfilment_and_acceptance() {
    let fx = Fixture::new();
    fx.actor("agent:reviewer@claude-opus-5-5", REVIEW_SESSION);
    let a = accepting(&fx, None, (REVIEW_SESSION, None));
    fx.ok(&accept_args(A, &a));
    let before = open_in_plan(&fx);
    fx.edit(PLAN, &parent_text(REWORDED_VERIFY, ""));
    let second = fx.claim(A);
    assert!(json(&fx.fulfil(A, SESSION))["appended"].as_bool().unwrap());
    fx.edit(PLAN, &parent_text(REWORDED_AGAIN, ""));
    let third = fx.claim(A);
    assert_eq!(
        state_of(&fx, PLAN, A),
        "claimed",
        "the newest commitment decides"
    );
    assert_eq!(
        open_in_plan(&fx),
        before + 1,
        "the standing claim is open work"
    );
    let row = row_of_a(&fx);
    let first = listed(&row, &a.commitment);
    assert_eq!(first["history"], "accepted", "{first}");
    assert_eq!(first["wording"], "stale", "{first}");
    let fulfilled = listed(&row, second["commitment_cid"].as_str().unwrap());
    assert_eq!(fulfilled["history"], "fulfilled", "{fulfilled}");
    assert_eq!(fulfilled["wording"], "stale", "{fulfilled}");
    let newest = listed(&row, third["commitment_cid"].as_str().unwrap());
    assert!(newest.get("history").is_none(), "{newest}");
    assert_eq!(newest["wording"], "ok", "{newest}");
}

/// P2d ruling 1, the review's P2 scenario: accept, reword, claim, fulfil, accept. The revalidation
/// is accepted, so the station reads accepted and clean; the older acceptance is history.
#[test]
fn p2d_an_accepted_revalidation_reads_clean() {
    let fx = Fixture::new();
    fx.actor("agent:reviewer@claude-opus-5-5", REVIEW_SESSION);
    let first = accepting(&fx, None, (REVIEW_SESSION, None));
    fx.ok(&accept_args(A, &first));
    fx.edit(PLAN, &parent_text(REWORDED_VERIFY, ""));
    let second = accepting(&fx, None, (REVIEW_SESSION, None));
    fx.ok(&accept_args(A, &second));
    assert_eq!(state_of(&fx, PLAN, A), "accepted", "no stale suffix");
    let row = row_of_a(&fx);
    assert_eq!(
        row["acceptance"], "accepted",
        "no revalidation is requested: {row}"
    );
    assert!(row["issues"].as_array().is_none_or(Vec::is_empty), "{row}");
    let earlier = listed(&row, &first.commitment);
    assert_eq!(earlier["history"], "accepted", "{earlier}");
    assert_eq!(earlier["wording"], "stale", "{earlier}");
    let newest = listed(&row, &second.commitment);
    assert!(newest.get("history").is_none(), "{newest}");
    assert_eq!(newest["wording"], "ok", "{newest}");
}

/// The cure's lines, in order.
fn cure_steps(err: &str) -> Vec<String> {
    err.lines()
        .skip_while(|line| !line.starts_with("Bind it to this session"))
        .skip(1)
        .take_while(|line| line.starts_with("  epr "))
        .map(|line| line.trim().to_string())
        .collect()
}

/// P2d ruling 2: a fresh session taking over registers ITS OWN actor: the old claim's role and
/// this session's model. With no envelope to declare that model, the line carries `<model>` and
/// says so; it never copies the previous claimant's model.
#[test]
fn p2d_recovery_registers_the_acting_session_never_the_old_claimant() {
    let fx = Fixture::new();
    fx.claim(A);
    let err = stderr(&fx.fulfil(A, "fresh-session"));
    let steps = cure_steps(&err);
    assert!(
        steps[0].starts_with("epr actor claim --as 'agent:implementer@<model>' "),
        "{err}"
    );
    assert!(
        !steps[0].contains("claude-opus-5-5"),
        "the previous claimant's model is never copied: {err}"
    );
    assert!(err.contains("declares no model"), "{err}");
}

/// P2d ruling 3: every printed line names the root the failing command ran with, so the cure runs
/// as printed from any working directory.
#[test]
fn p2d_every_cure_line_names_the_root_it_ran_with() {
    let fx = Fixture::new();
    fx.claim(A);
    write(&fx.root, "reports/a.md", "# A\n\nDone.\n");
    let root = fx.root.to_str().unwrap();
    let elsewhere = fx.temporary.path();
    let out = fx.shell_at(
        elsewhere,
        &format!(
            "epr flow fulfill --on {A} --report reports/a.md --status DONE --session \
             fresh-session --json --root {root}"
        ),
    );
    assert!(!out.status.success());
    let err = stderr(&out);
    let steps = cure_steps(&err);
    assert_eq!(steps.len(), 3, "{err}");
    for step in &steps {
        assert!(step.contains(&format!("--root {root}")), "{step}\n{err}");
    }
    let run = |line: &str| fx.shell_at(elsewhere, line);
    let registered = run(&steps[0].replace("<model>", "claude-opus-5-5"));
    assert!(registered.status.success(), "{}", stderr(&registered));
    let claimed = json(&run(&steps[1]));
    let cid = claimed["commitment_cid"].as_str().unwrap();
    let fulfilled = json(&run(&steps[2].replace(CLAIMED_CID, cid)));
    assert!(fulfilled["appended"].as_bool().unwrap(), "{fulfilled}");
}

/// P2d ruling 4: context on a habit scope CID shows station assertions with no location; the
/// device-scope notice is printed whenever any is shown.
#[test]
fn p2d_context_on_a_habit_scope_cid_says_the_device_scope() {
    let fx = Fixture::new();
    fx.claim(A);
    let scope = fx
        .records()
        .into_iter()
        .find_map(|(_, record)| match record {
            FlowRecord::Intent(i)
                if i.resource_spec.classified_as.get(1).map(String::as_str) == Some(A) =>
            {
                Some(i.in_scope_of.to_string())
            }
            _ => None,
        })
        .unwrap();
    let context = fx.ok(&["flow", "context", &scope, "--json"]);
    let shown = context["reconciliation"]["assertions"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["gap_id"] == A && r.get("station").is_none_or(Value::is_null));
    assert!(shown, "the station is shown without a location: {context}");
    assert_eq!(context["scope"], LEDGER_SCOPE, "{context}");
    let out = fx.epr(&["flow", "context", &scope]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout)
            .matches(LEDGER_SCOPE)
            .count(),
        1
    );
}

// ---------------------------------------------------------------------------
// P2e: ruling 1 applied everywhere. Address resolution reads only the newest commitment (ruling
// 1), only the newest drives the assertion and ACTIONABLE (ruling 2), and recovery takes the role
// from an unbound claim's provider (ruling 3).
// ---------------------------------------------------------------------------

const SESSION_B: &str = "station-b";

/// Fulfil `commitment` by exact CID as `session`, review it, appoint an independent acceptor, and
/// write the acceptance report: an `Accepting` for a commitment the fixture did not claim itself.
fn accepting_exact(fx: &Fixture, commitment: &str, session: &str) -> Accepting {
    let acceptor = fx.actor("agent:acceptor@claude-opus-5-5", ACCEPT_SESSION);
    let done = json(&fx.fulfil(commitment, session));
    assert!(done["appended"].as_bool().unwrap(), "{done}");
    let fulfillment = done["record_cid"].as_str().unwrap().to_string();
    let resource = done["evidence"].as_str().unwrap().to_string();
    let review = json(&fx.verdict(commitment, REVIEW_SESSION))["record_cid"]
        .as_str()
        .unwrap()
        .to_string();
    let appointment = fx.ok(&[
        "flow",
        "note",
        "--on",
        commitment,
        "--kind",
        "ruling",
        "--reason",
        "appoint an independent acceptor",
        "--appoint",
        &acceptor,
        "--json",
    ])["record_cid"]
        .as_str()
        .unwrap()
        .to_string();
    write_acceptance_report(fx, &resource, "it holds");
    Accepting {
        acceptor,
        commitment: commitment.to_string(),
        fulfillment,
        review,
        appointment,
    }
}

fn write_acceptance_report(fx: &Fixture, resource: &str, observed: &str) {
    let report = serde_json::json!({
        "intent": "the station does what it says", "revision": "fixture",
        "environment": "isolated repository", "actions": ["read the report"],
        "observations": [observed], "limitations": [],
        "evidence": [{"path": "reports/a.md", "cid": resource}],
    });
    write(&fx.root, "acceptance.json", &report.to_string());
}

/// Session B takes station A over through the printed cure: registers, claims with
/// `--supersede`, and returns the new commitment's CID.
fn session_b_takes_over(fx: &Fixture) -> String {
    fx.actor("agent:implementer@claude-opus-5-5", SESSION_B);
    fx.ok(&[
        "flow",
        "claim",
        "--on",
        A,
        "--supersede",
        "--session",
        SESSION_B,
        "--json",
    ])["commitment_cid"]
        .as_str()
        .unwrap()
        .to_string()
}

/// Whether ACTIONABLE lists station A, ranked or blocked.
fn actionable_lists_a(context: &Value) -> bool {
    ["ranked", "blocked"].iter().any(|list| {
        context["actionable"][list]
            .as_array()
            .is_some_and(|items| items.iter().any(|item| item["gap_id"] == A))
    })
}

/// P2e ruling 1, the review's P1 scenario: A claims, B cures and fulfils its replacement by exact
/// CID, then A resumes and runs the documented `fulfill --on <habit>/<name>`. The newest
/// commitment is B's, fulfilled, so the address is refused and nothing is appended against A's
/// claim, which is history.
#[test]
fn p2e_a_resumed_claimant_cannot_fulfil_its_history_by_address() {
    let fx = Fixture::new();
    fx.claim(A);
    let replacement = session_b_takes_over(&fx);
    assert!(json(&fx.fulfil(&replacement, SESSION_B))["appended"]
        .as_bool()
        .unwrap());
    let before = fx.ledger_bytes();
    let out = fx.fulfil(A, SESSION);
    assert!(
        !out.status.success(),
        "a second Produce landed on history: {}",
        String::from_utf8_lossy(&out.stdout)
    );
    let err = stderr(&out);
    assert!(
        err.contains(&format!("newest commitment {replacement}"))
            && err.contains("is fulfilled")
            && err.contains("Next: it awaits review")
            && err.contains("History CIDs are for notes and reviews only"),
        "{err}"
    );
    assert_eq!(before, fx.ledger_bytes(), "nothing is appended");
    assert_eq!(state_of(&fx, PLAN, A), "fulfilled");
}

/// P2e ruling 2, the review's first P2 scenario: after B's replacement is accepted, A's older,
/// unfulfilled claim is history. It never sets `acceptance-unestablished` or asks for
/// `resume-with-owner`.
#[test]
fn p2e_an_unfulfilled_history_claim_leaves_an_accepted_station_accepted() {
    let fx = Fixture::new();
    fx.actor("agent:reviewer@claude-opus-5-5", REVIEW_SESSION);
    let first = fx.claim(A)["commitment_cid"].as_str().unwrap().to_string();
    let replacement = session_b_takes_over(&fx);
    let b = accepting_exact(&fx, &replacement, SESSION_B);
    fx.ok(&accept_args(&replacement, &b));
    assert_eq!(state_of(&fx, PLAN, A), "accepted");
    let row = row_of_a(&fx);
    assert_eq!(row["acceptance"], "accepted", "{row}");
    assert_eq!(listed(&row, &first)["history"], "claimed", "{row}");
    let context = serde_json::to_value(fx.context(PLAN)).unwrap();
    assert!(!actionable_lists_a(&context), "{}", context["actionable"]);
}

/// P2e ruling 2, the review's second P2 scenario: the acceptance report is updated at its path
/// during revalidation. The older acceptance's pin no longer matches, but it is history: the
/// freshly accepted station stays accepted and is not sent back to `revalidate`.
#[test]
fn p2e_a_report_updated_at_its_path_leaves_the_revalidation_accepted() {
    let fx = Fixture::new();
    fx.actor("agent:reviewer@claude-opus-5-5", REVIEW_SESSION);
    let first = accepting(&fx, None, (REVIEW_SESSION, None));
    fx.ok(&accept_args(A, &first));
    fx.edit(PLAN, &parent_text(REWORDED_VERIFY, ""));
    let second = accepting(&fx, None, (REVIEW_SESSION, None));
    let resource = fx
        .records()
        .into_iter()
        .find_map(|(cid, record)| match record {
            FlowRecord::Event(e) if cid.to_string() == second.fulfillment => {
                Some(e.resource.to_string())
            }
            _ => None,
        })
        .unwrap();
    write_acceptance_report(&fx, &resource, "it holds under the new wording");
    // By exact CID, so this pins the reading alone (the address form is ruling 1's, pinned above).
    fx.ok(&accept_args(&second.commitment, &second));
    assert_eq!(state_of(&fx, PLAN, A), "accepted");
    let row = row_of_a(&fx);
    assert_eq!(row["acceptance"], "accepted", "{row}");
    let context = serde_json::to_value(fx.context(PLAN)).unwrap();
    assert!(!actionable_lists_a(&context), "{}", context["actionable"]);
}

/// P2e ruling 3: a claim made with `--as agent:<role>@…` carries no registered pin. Recovery takes
/// the role from that provider, and the printed registration passes role validation: the whole
/// cure runs as printed, with only the session's model filled in.
#[test]
fn p2e_recovery_takes_the_role_from_an_unbound_claims_provider() {
    let fx = Fixture::new();
    fx.ok(&[
        "flow",
        "claim",
        "--on",
        A,
        "--as",
        "agent:implementer@claude-opus-5-5",
        "--json",
    ]);
    let out = fx.fulfil(A, "fresh-session");
    assert!(!out.status.success());
    let err = stderr(&out);
    let steps = cure_steps(&err);
    assert_eq!(steps.len(), 3, "{err}");
    assert!(
        steps[0].starts_with("epr actor claim --as 'agent:implementer@<model>' "),
        "{err}"
    );
    let registered = fx.shell(&steps[0].replace("<model>", "claude-opus-5-5"));
    assert!(registered.status.success(), "{}", stderr(&registered));
    let claimed = json(&fx.shell(&steps[1]));
    let cid = claimed["commitment_cid"].as_str().unwrap();
    let fulfilled = json(&fx.shell(&steps[2].replace(CLAIMED_CID, cid)));
    assert!(fulfilled["appended"].as_bool().unwrap(), "{fulfilled}");
}

// ---------------------------------------------------------------------------
// P2f: a supersede on a station always appends a new commitment (ruling 1), and a fulfil applies
// only to the station's newest commitment, by address or by exact CID (ruling 2).
// ---------------------------------------------------------------------------

/// The review's scenario, end to end: A claims, B takes over with `--supersede` and leaves its
/// claim standing, A resumes and fulfils by address. The refusal's printed cure is run as printed
/// (only the claim's printed CID carried forward): A's reclaim appends a NEW commitment that names
/// B's as superseded, and A's retry fulfils that newest commitment, so the station reads fulfilled
/// and its box is ticked.
#[test]
fn p2f_the_printed_cure_after_a_takeover_fulfils_the_newest_commitment() {
    let fx = Fixture::new();
    let original = fx.claim(A)["commitment_cid"].as_str().unwrap().to_string();
    let takeover = session_b_takes_over(&fx);
    let out = fx.fulfil(A, SESSION);
    assert!(!out.status.success(), "B's claim is the newest");
    let err = stderr(&out);
    let steps = cure_steps(&err);
    assert_eq!(
        steps.len(),
        2,
        "A holds its claim, so no registration: {err}"
    );
    let claimed = json(&fx.shell(&steps[0]));
    assert_eq!(claimed["appended"], true, "{claimed}");
    let cid = claimed["commitment_cid"].as_str().unwrap();
    assert_ne!(cid, original, "never A's history CID");
    let (_, commitment) = commitment_of(&fx, &claimed);
    assert!(
        commitment
            .resource_spec
            .classified_as
            .contains(&format!("supersedes:{takeover}")),
        "{:?}",
        commitment.resource_spec.classified_as
    );
    let fulfilled = json(&fx.shell(&steps[1].replace(CLAIMED_CID, cid)));
    assert!(fulfilled["appended"].as_bool().unwrap(), "{fulfilled}");
    assert_eq!(fulfilled["commitment"], cid);
    assert_eq!(state_of(&fx, PLAN, A), "fulfilled");
    assert!(
        !std::fs::read_to_string(fx.root.join(PLAN))
            .unwrap()
            .contains(PARENT_A),
        "the box is ticked"
    );
}

/// P2f ruling 2: a fulfil naming a history commitment by exact CID is refused, naming the newest;
/// nothing is appended and nothing is ticked. A note still reaches history by exact CID.
#[test]
fn p2f_a_fulfil_by_exact_cid_on_history_is_refused() {
    let fx = Fixture::new();
    let original = fx.claim(A)["commitment_cid"].as_str().unwrap().to_string();
    let takeover = session_b_takes_over(&fx);
    let before = fx.ledger_bytes();
    let out = fx.fulfil(&original, SESSION);
    assert!(
        !out.status.success(),
        "history was fulfilled: {}",
        String::from_utf8_lossy(&out.stdout)
    );
    let err = stderr(&out);
    assert!(
        err.contains(&format!("{original} is history"))
            && err.contains(&format!("newest commitment is {takeover}"))
            && err.contains(&format!(
                "take it over with `epr flow claim --on {A} --supersede`"
            ))
            && err.contains("history CIDs are for notes and reviews only"),
        "{err}"
    );
    assert_eq!(before, fx.ledger_bytes(), "nothing is appended");
    assert!(std::fs::read_to_string(fx.root.join(PLAN))
        .unwrap()
        .contains(PARENT_A));
    let note = fx.ok(&[
        "flow",
        "note",
        "--on",
        &original,
        "--kind",
        "observation",
        "--reason",
        "history stays addressable",
        "--json",
    ]);
    assert_eq!(note["resource"], original);
}

/// P2f ruling 1: a supersede on a station never returns an existing CID, even when the caller's
/// own earlier claim would otherwise be reproduced byte for byte.
#[test]
fn p2f_a_supersede_on_a_station_always_appends() {
    let fx = Fixture::new();
    let original = fx.claim(A)["commitment_cid"].as_str().unwrap().to_string();
    let takeover = session_b_takes_over(&fx);
    let again = fx.ok(&[
        "flow",
        "claim",
        "--on",
        A,
        "--supersede",
        "--session",
        SESSION,
        "--json",
    ]);
    assert_eq!(again["appended"], true, "{again}");
    let cid = again["commitment_cid"].as_str().unwrap();
    assert!(cid != original && cid != takeover, "{again}");
    assert_eq!(state_of(&fx, PLAN, A), "claimed");
}

/// Station-records-cross confirm-3 blocker (design §3): a folded crossing envelope is never read
/// as local evidence. A sibling's unbound claim that cites `supersedes:` this device's own
/// commitment, and a sibling's acceptance naming that commitment, leave every local station
/// reading, the acceptance state and the actionable queue exactly as they were; the records only
/// appear as crossed readings, unbound, and in the scope line.
#[test]
fn a_folded_envelope_citing_a_local_commitment_changes_no_local_reading() {
    use elohim_epr_cli::flow::station_crossing::{crossing_event, StationRecord};
    let fx = Fixture::new();
    let claim = fx.claim(A);
    let (local, _) = commitment_of(&fx, &claim);
    let before = fx.ok(&["flow", "context", PLAN, "--json"]);
    let (intent, _) = stations::intent_for("push-gate-pays-once", "A").unwrap();
    let remote = flow::body_cid("a sibling's own claim");
    let store = flow::body_cid("a sibling's store incarnation");
    let record =
        |kind: &'static str, record: cid::Cid, commitment: cid::Cid, verdict: Option<&str>| {
            StationRecord {
                kind,
                record,
                commitment,
                intent,
                address: A.to_string(),
                evidence: None,
                verdict: verdict.map(str::to_string),
                supersedes: Some(local),
                wording: None,
                prose: None,
                provider: AgentRef("agent:implementer@elsewhere".into()),
                receiver: AgentRef("repo:fixture/stations".into()),
                in_scope_of: flow::habits::habit_resource("push-gate-pays-once").unwrap(),
                occurred_at: "2026-12-13T00:00:00Z".into(),
                attribution: Vec::new(),
            }
        };
    let mut store_handle = SidecarFlowStore::open(&fx.root).unwrap();
    let mut prev = None;
    for station_record in [
        record("claim", remote, remote, None),
        record(
            "accept",
            flow::body_cid("a sibling's acceptance"),
            local,
            Some("approved"),
        ),
    ] {
        let event = crossing_event(&station_record, &store, prev.as_ref());
        prev = Some(FlowRecord::Event(event.clone()).cid().unwrap());
        let mut folded = event;
        folded
            .classified_as
            .push("via:did:key:z6MkSiblingDeviceForTheFixture".into());
        store_handle.append(FlowRecord::Event(folded)).unwrap();
    }
    let after = fx.ok(&["flow", "context", PLAN, "--json"]);
    for field in ["reconciliation", "actionable"] {
        assert_eq!(before[field], after[field], "{field} moved: {after}");
    }
    assert_eq!(state_of(&fx, PLAN, A), "claimed");
    let crossed = after["crossed"].as_array().expect("crossed readings");
    assert_eq!(crossed.len(), 1, "{after}");
    assert_eq!(
        crossed[0]["bound"], false,
        "no statement is cached: {after}"
    );
    assert_eq!(crossed[0]["claimed"], false);
    assert!(after["scope"]
        .as_str()
        .unwrap()
        .starts_with("station state is this device's ledger and what has folded from "));
    assert_ne!(after["scope"], LEDGER_SCOPE);
}

/// Review of 592cddbc25, finding 1: a folded envelope whose `resource` IS the accepted local
/// commitment, carrying `supersedes:` without `purpose:acceptance`, changes no local reading. The
/// station stays accepted, and the placement count, the backlog and the context reconciliation
/// read exactly as before the fold.
#[test]
fn a_folded_envelope_on_an_accepted_commitment_leaves_acceptance_placement_and_backlog() {
    use elohim_epr_cli::flow::station_crossing::{crossing_event, StationRecord};
    let fx = Fixture::new();
    fx.actor("agent:reviewer@claude-opus-5-5", REVIEW_SESSION);
    let a = accepting(&fx, None, (REVIEW_SESSION, None));
    fx.ok(&accept_args(A, &a));
    assert_eq!(state_of(&fx, PLAN, A), "accepted");
    let read = || {
        (
            fx.ok(&["flow", "context", PLAN, "--json"])["reconciliation"].clone(),
            fx.ok(&["flow", "report", "placement", "--json"])["gaps"].clone(),
            fx.ok(&["flow", "backlog", "--json"]),
        )
    };
    let before = read();
    assert!(!before.1.is_null(), "the placement report carries its gaps");
    let commitment: cid::Cid = a.commitment.parse().unwrap();
    let (intent, _) = stations::intent_for("push-gate-pays-once", "A").unwrap();
    let record = StationRecord {
        kind: "claim",
        record: commitment,
        commitment,
        intent,
        address: A.to_string(),
        evidence: None,
        verdict: None,
        supersedes: Some(flow::body_cid("an older claim on the sibling")),
        wording: None,
        prose: None,
        provider: AgentRef("agent:implementer@elsewhere".into()),
        receiver: AgentRef("repo:fixture/stations".into()),
        in_scope_of: flow::habits::habit_resource("push-gate-pays-once").unwrap(),
        occurred_at: "2026-12-13T00:00:00Z".into(),
        attribution: Vec::new(),
    };
    let mut event = crossing_event(&record, &flow::body_cid("a sibling store"), None);
    assert_eq!(
        event.resource, commitment,
        "the envelope is on the commitment"
    );
    event
        .classified_as
        .push("via:did:key:z6MkSiblingDeviceForTheFixture".into());
    SidecarFlowStore::open(&fx.root)
        .unwrap()
        .append(FlowRecord::Event(event))
        .unwrap();
    assert_eq!(state_of(&fx, PLAN, A), "accepted");
    let after = read();
    assert_eq!(before.0, after.0, "reconciliation moved");
    assert_eq!(before.1, after.1, "the placement count moved");
    assert_eq!(before.2, after.2, "the backlog moved");
}

/// A note addressed to a station binds to the station's record, not to the declaring file's bytes,
/// so it reads back on the declaration's screen after the station's words are changed.
#[test]
fn a_note_on_a_station_reads_back_after_the_stations_file_is_reworded() {
    let fx = Fixture::new();
    let written = fx.ok(&[
        "flow",
        "note",
        "--on",
        A,
        "--kind",
        "observation",
        "--reason",
        "the projected root keys on closure metadata because material.rs reads field names",
        "--session",
        SESSION,
        "--json",
    ]);
    let note = written["record_cid"].as_str().unwrap().to_string();
    let shown = |fx: &Fixture| {
        fx.context(PLAN)
            .notes
            .iter()
            .find(|n| n.cid == note)
            .map(|n| n.via.clone())
    };
    assert_eq!(
        shown(&fx),
        Some(Some(A.to_string())),
        "read back before the edit"
    );

    fx.edit(PLAN, &parent_text(REWORDED_VERIFY, ""));
    assert_eq!(
        shown(&fx),
        Some(Some(A.to_string())),
        "read back, still via its station, after the station was reworded"
    );
}

/// Findings-closed-at-fulfilment: a fulfil on a station reports each finding still open on it,
/// with the note that would disposition it. A finding on the station's intent (written before any
/// claim) counts, an open correction counts, a closed finding is not listed whatever spelling of
/// its CID the closure used, the fulfil is recorded either way, and a station with nothing open
/// reports nothing.
#[test]
fn a_fulfil_on_a_station_lists_the_findings_left_open_on_it() {
    let fx = Fixture::new();
    let note = |kind: &str, reason: &str, closes: Option<&str>| -> String {
        let mut args = vec![
            "flow",
            "note",
            "--on",
            A,
            "--kind",
            kind,
            "--reason",
            reason,
            "--session",
            SESSION,
            "--json",
        ];
        if let Some(closes) = closes {
            args.extend(["--closes", closes]);
        }
        fx.ok(&args)["record_cid"].as_str().unwrap().to_string()
    };
    // Before any claim, the station has only its intent: the note stands on that.
    let early = note(
        "observation",
        "the intent was written before its brief",
        None,
    );
    fx.claim(A);
    let open = note(
        "observation",
        "the root keys on closure metadata because material.rs reads field names",
        None,
    );
    let stale = note("correction", "STALE: the brief names a retired gate", None);
    let corrected = note("correction", "STALE: the brief names the old path", None);
    let became = note("observation", "a cause that became a rule", None);
    // The closure names the finding in another valid spelling of the same CID.
    let became_base58 = became
        .parse::<cid::Cid>()
        .unwrap()
        .to_string_of_base(cid::multibase::Base::Base58Btc)
        .unwrap();
    assert_ne!(became_base58, became);
    let ruling = note(
        "ruling",
        "became genesis/orchestrator/.epr-meta#gate-reads",
        Some(&became_base58),
    );
    note(
        "observation",
        "understood, no action: the path was retired",
        Some(&corrected),
    );

    let outcome = json(&fx.fulfil(A, SESSION));
    assert!(
        outcome["appended"].as_bool().unwrap(),
        "a fulfil with an open finding is still recorded: {outcome}"
    );
    let findings = outcome["open_findings"].as_array().expect("open findings");
    let before = fx.records().len();
    let sprint = fx.ok(&["flow", "stations", "--sprint", "--on", PLAN, "--json"]);
    assert_eq!(fx.records().len(), before, "a read appended to the ledger");
    let station = sprint["stations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["address"] == A)
        .expect("station in scoped sprint");
    let why = &station["why"];
    assert_eq!(why["openFindingCount"], findings.len());
    assert_eq!(
        why["openFindings"],
        serde_json::json!(findings.iter().map(|f| &f["cid"]).collect::<Vec<_>>())
    );
    assert_eq!(why["rulingCount"], 1);
    assert_eq!(why["rulings"], serde_json::json!([{ "cid": ruling }]));
    let listed: Vec<(&str, &str)> = findings
        .iter()
        .map(|f| (f["cid"].as_str().unwrap(), f["kind"].as_str().unwrap()))
        .collect();
    assert_eq!(
        listed,
        vec![
            (early.as_str(), "run:observation"),
            (open.as_str(), "run:observation"),
            (stale.as_str(), "run:correction"),
        ],
        "{outcome}"
    );
    for (finding, cid) in findings.iter().zip([&early, &open, &stale]) {
        assert_eq!(finding["subject"], A);
        let close = finding["close"].as_str().unwrap();
        assert_eq!(
            close,
            format!(
                "epr flow note --on {A} --kind observation --closes {cid} --reason '<disposition>'"
            )
        );
        assert!(one_command(close), "{close}");
    }

    // The same listing, as a person reads it: each close is one command, and the reason forms
    // stand apart as text. The station form is refused once its commitment is fulfilled, so the
    // repeat names the commitment by its CID; it appends nothing and still lists the findings.
    let commitment = outcome["commitment"].as_str().unwrap().to_string();
    let human = fx.epr(&[
        "flow",
        "fulfill",
        "--on",
        &commitment,
        "--report",
        "reports/a.md",
        "--status",
        "DONE",
        "--session",
        SESSION,
    ]);
    assert!(human.status.success(), "{human:?}");
    let human = String::from_utf8(human.stdout).unwrap();
    assert!(human.contains("findings left open: 3"), "{human}");
    assert!(
        human.contains(
            "reason, one of: became <policy id@version, guard or .epr-meta path> · superseded \
             by <CID> · understood, no action: <why>"
        ),
        "{human}"
    );
    let commands: Vec<&str> = human
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("epr flow note"))
        .collect();
    assert_eq!(commands.len(), 3, "{human}");
    assert!(commands.iter().all(|line| one_command(line)), "{human}");

    // A valid closure of an observation is no corrections-ledger issue.
    let concerns = fx.epr(&["flow", "concerns", "--corrections", "--json"]);
    assert!(concerns.status.success(), "{concerns:?}");
    let concerns = String::from_utf8(concerns.stdout).unwrap();
    assert!(
        !concerns.contains("closure names unknown correction"),
        "{concerns}"
    );

    let quiet = Fixture::new();
    quiet.claim(A);
    let outcome = json(&quiet.fulfil(A, SESSION));
    assert!(
        outcome.get("open_findings").is_none(),
        "nothing open, nothing reported: {outcome}"
    );
}

/// Whether a printed line is one shell command: no `|`, `;`, `&` or newline outside single quotes.
fn one_command(line: &str) -> bool {
    let mut quoted = false;
    for c in line.chars() {
        match c {
            '\'' => quoted = !quoted,
            '|' | ';' | '&' | '\n' if !quoted => return false,
            _ => {}
        }
    }
    !quoted
}

#[test]
fn sprint_scope_matches_context_for_all_39_stations_of_nine_inactive_habits() {
    let fx = Fixture::new();
    let mut plan =
        String::from("---\nid: parent\nkind: work\nstatus: open\n---\n\n## Stations\n\n");
    for n in 0..9 {
        let id = format!("inactive-{n}");
        write(&fx.root, &format!(".epr-meta/{id}.habit.md"), &habit(&id));
        let mut file = format!("---\nepr-stations-version: 1\nhabit: {id}\nversion: 1\n---\n\n");
        for i in (n..39).step_by(9) {
            let title = format!("deliver number {i}");
            plan.push_str(&format!("- [ ] **S{i}** — {title} (serves {id})\n\n"));
            file.push_str(&format!(
                "- **S{i}** — {title}\n\n  Verify: check delivery {i}\n\n"
            ));
        }
        file.push_str(
            "- **Outside** — outside the plan\n\n  Verify: only the habit includes this\n",
        );
        write(&fx.root, &format!(".epr-meta/{id}.stations.md"), &file);
    }
    fx.edit(PLAN, &plan);
    fx.claim("inactive-0/S0");
    let read = fx.ok(&["flow", "stations", "--sprint", "--on", PLAN, "--json"]);
    let rows = read["stations"].as_array().unwrap();
    assert_eq!(rows.len(), 39);
    assert_eq!(read["habits"].as_object().unwrap().len(), 9);
    assert_eq!(read["skipped"], 0);
    let expected = station_rows(&fx.context(PLAN).reconciliation);
    assert_eq!(expected.len(), 39);
    for (address, _, state, _) in expected {
        let row = rows.iter().find(|r| r["address"] == address).unwrap();
        assert_eq!(row["state"], state);
        assert_eq!(row["activeHabit"], false);
    }
    let plain = fx.epr(&["flow", "stations", "--sprint", "--on", PLAN]);
    assert!(plain.status.success());
    let output = String::from_utf8(plain.stdout).unwrap();
    assert_eq!(
        output.lines().filter(|line| line.starts_with('[')).count(),
        39
    );
    assert!(!output.contains("more ·"));
    let atom = fx.ok(&[
        "flow",
        "stations",
        "--sprint",
        "--on",
        ".epr-meta/inactive-0.habit.md",
        "--json",
    ]);
    assert_eq!(atom["stations"].as_array().unwrap().len(), 6);
    assert!(atom["stations"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["address"] == "inactive-0/Outside"));
    let bare = fx.ok(&["flow", "stations", "--sprint", "--json"]);
    assert_eq!(bare["version"], "station-sprint@1");
    assert_eq!(bare["skipped"], 47);
    assert!(!fx
        .epr(&["flow", "stations", "--sprint", "--on", "missing.md"])
        .status
        .success());
}

#[path = "support/station_rollup.rs"]
mod station_rollup;
