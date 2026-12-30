//! Backlog items as intents (design `genesis/docs/superpowers/specs/2026-12-12-backlog-items-as-intents-design.md`
//! §2, §4): the projection stages one intent per item and nothing on a second run, and
//! `epr flow backlog` reads each item's fold, lists what the tree no longer declares, narrows its
//! counts with `--item`, and claims nothing when the ledger cannot be read.

use std::path::Path;
use std::process::Command;

use elohim_epr_cli::flow::{backlog, project};
use elohim_epr_rea::{
    AgentRef, Commitment, CommitmentState, FlowRecord, FlowStore, ReaVerb, ResourceSpec,
    SidecarFlowStore,
};

const LEDGER: &str = "\
---
status: backlog
---

# A cluster

| # | Item |
|---|---|
| 1 | one |
| 2 | two |

## Row 2 — two, in full

## Row 3 — a heading row
";

const STANDALONE: &str = "\
---
status: refined
---

| # | time (UTC) | wall_ms |
|---|---|---|
| 1 | 10:00 | 812 |

| Row | What | State |
|---|---|---|
| 1 | residual | open |
";

fn write(root: &Path, rel: &str, contents: &str) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, contents).unwrap();
}

fn git(root: &Path, args: &[&str]) {
    let out = elohim_epr_cli::process::build_command("git", args, root, &[])
        .env("GIT_AUTHOR_NAME", "Fixture Author")
        .env("GIT_AUTHOR_EMAIL", "author@example.test")
        .env("GIT_COMMITTER_NAME", "Fixture Author")
        .env("GIT_COMMITTER_EMAIL", "author@example.test")
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A repository with two backlog files, the map, and an empty recipe registry.
fn tree() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(
        root,
        ".claude/epr-meta/recipes.yaml",
        "version: 1\nrecipes: []\n",
    );
    write(
        root,
        ".epr-meta/repository.yaml",
        "version: 1\nagent: repo:ethosengine/elohim\n",
    );
    write(
        root,
        &format!("{}/cluster-backlog.md", backlog::BACKLOG_DIR),
        LEDGER,
    );
    write(
        root,
        &format!("{}/standalone.md", backlog::BACKLOG_DIR),
        STANDALONE,
    );
    write(
        root,
        backlog::LEDGERS_FILE,
        "---\nepr-ledgers-version: 1\nledgers:\n  - \"*-backlog.md\"\n---\n",
    );
    write(
        root,
        &format!("{}/CLUSTERS.md", backlog::BACKLOG_DIR),
        "| Cluster | Rows |\n|---|---|\n| cluster-backlog | 3 |\n",
    );
    git(root, &["init", "-q"]);
    git(root, &["add", "-A"]);
    git(root, &["commit", "-q", "-m", "fixture"]);
    dir
}

/// The addresses this fixture declares: two files, three ledger rows, one `Row` table row.
const ADDRESSES: [&str; 6] = [
    "backlog:cluster-backlog",
    "backlog:cluster-backlog/row-1",
    "backlog:cluster-backlog/row-2",
    "backlog:cluster-backlog/row-3",
    "backlog:standalone",
    "backlog:standalone/row-1",
];

fn intent(address: &str) -> cid::Cid {
    let (slug, row) = backlog::parse_address(address).unwrap();
    backlog::intent_for(&slug, row).unwrap().0
}

fn backlog_intents(root: &Path) -> Vec<cid::Cid> {
    let mut cids: Vec<cid::Cid> = SidecarFlowStore::open(root)
        .unwrap()
        .records()
        .unwrap()
        .into_iter()
        .filter_map(|(cid, r)| match r {
            FlowRecord::Intent(i) if backlog::address_of(&i).is_some() => Some(cid),
            _ => None,
        })
        .collect();
    cids.sort();
    cids
}

fn claim(root: &Path, address: &str) {
    let (slug, _) = backlog::parse_address(address).unwrap();
    let commitment = Commitment {
        action: ReaVerb::Produce,
        provider: AgentRef("agent:implementer@test-model".into()),
        receiver: AgentRef("human:steward".into()),
        resource_spec: ResourceSpec {
            classified_as: vec!["station".into(), "h/Fixture".into()],
            quantity: None,
        },
        in_scope_of: backlog::head(&slug).unwrap(),
        valid_from: None,
        valid_until: None,
        state: CommitmentState::Active,
        satisfies: vec![intent(address)],
        bound: None,
    };
    SidecarFlowStore::open(root)
        .unwrap()
        .append(FlowRecord::Commitment(commitment))
        .unwrap();
}

fn epr(root: &Path, args: &[&str]) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_epr"))
        .args(["flow", "backlog"])
        .args(args)
        .args(["--root", root.to_str().unwrap()])
        .output()
        .expect("epr runs");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
    )
}

#[test]
fn project_stages_one_intent_per_item_and_a_second_run_none() {
    let dir = tree();
    let root = dir.path();
    let recipes = root.join(".claude/epr-meta/recipes.yaml");
    let before: Vec<Vec<u8>> = ["cluster-backlog.md", "standalone.md", "CLUSTERS.md"]
        .iter()
        .map(|f| std::fs::read(root.join(backlog::BACKLOG_DIR).join(f)).unwrap())
        .collect();

    project::project(root, &recipes).expect("project runs");
    let mut expected: Vec<cid::Cid> = ADDRESSES.iter().map(|a| intent(a)).collect();
    expected.sort();
    assert_eq!(backlog_intents(root), expected);

    let records = SidecarFlowStore::open(root)
        .unwrap()
        .records()
        .unwrap()
        .len();
    let second = project::project(root, &recipes).expect("project runs");
    assert_eq!(
        second.counts.get("intent").map_or(0, |c| c.new),
        0,
        "a second run stages no new intent"
    );
    assert_eq!(
        SidecarFlowStore::open(root)
            .unwrap()
            .records()
            .unwrap()
            .len(),
        records
    );
    let after: Vec<Vec<u8>> = ["cluster-backlog.md", "standalone.md", "CLUSTERS.md"]
        .iter()
        .map(|f| std::fs::read(root.join(backlog::BACKLOG_DIR).join(f)).unwrap())
        .collect();
    assert_eq!(before, after, "the projection edits no document");
}

#[test]
fn report_reads_every_item_open_and_writes_no_ledger_when_there_is_none() {
    let dir = tree();
    let root = dir.path();
    let report = backlog::report(root).unwrap();
    assert_eq!(report.ledger, "absent");
    assert!(!root.join(".eprfs/status/flows.jsonl").exists());
    let addresses: Vec<&str> = report.items.iter().map(|i| i.address.as_str()).collect();
    assert_eq!(addresses, ADDRESSES.to_vec());
    assert_eq!(report.by_state.get("open"), Some(&6));
    assert_eq!(report.declared_files.get("backlog"), Some(&1));
    assert_eq!(report.declared_files.get("refined"), Some(&1));
    assert!(report.duplicated_rows.is_empty());
    assert!(report.unaddressed.is_empty());
    let row2 = &report.items[2];
    assert_eq!(row2.line, Some(10), "row 2 reads at its table row");
    assert_eq!(row2.declared.as_deref(), Some("| 2 | two |"));
}

#[test]
fn a_claimed_row_reads_claimed_and_keeps_reading_when_its_number_is_reused() {
    let dir = tree();
    let root = dir.path();
    project::project(root, &root.join(".claude/epr-meta/recipes.yaml")).unwrap();
    claim(root, "backlog:cluster-backlog/row-2");
    let report = backlog::report(root).unwrap();
    assert_eq!(report.ledger, "read");
    let state = |r: &backlog::Report, a: &str| {
        r.items
            .iter()
            .find(|i| i.address == a)
            .map(|i| i.state.clone())
    };
    assert_eq!(
        state(&report, "backlog:cluster-backlog/row-2").as_deref(),
        Some("claimed")
    );
    assert_eq!(report.by_state.get("claimed"), Some(&1));

    // A second table row numbered 2 makes the number name no row; the claimed intent is still in
    // the ledger and is listed, with its state, instead of vanishing from the report (S2).
    write(
        root,
        &format!("{}/cluster-backlog.md", backlog::BACKLOG_DIR),
        &LEDGER.replace("| 2 | two |", "| 2 | two |\n| 2 | another two |"),
    );
    let report = backlog::report(root).unwrap();
    assert_eq!(state(&report, "backlog:cluster-backlog/row-2"), None);
    assert_eq!(
        report.duplicated_rows,
        vec!["cluster-backlog: 2".to_string()]
    );
    assert_eq!(report.unaddressed.len(), 1);
    assert_eq!(
        report.unaddressed[0].address,
        "backlog:cluster-backlog/row-2"
    );
    assert_eq!(report.unaddressed[0].state, "claimed");
    let (ok, text) = epr(root, &[]);
    assert!(ok);
    assert!(
        text.contains("no longer declared by this tree (1)"),
        "{text}"
    );
}

#[test]
fn item_narrows_every_count_to_that_item() {
    let dir = tree();
    let root = dir.path();
    let (ok, json) = epr(root, &["--item", "backlog:cluster-backlog/row-3", "--json"]);
    assert!(ok, "{json}");
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(v["items"].as_array().unwrap().len(), 1);
    assert_eq!(v["by_state"], serde_json::json!({ "open": 1 }));
    assert_eq!(v["declared_files"], serde_json::json!({}));

    let (ok, json) = epr(root, &["--item", "backlog:standalone", "--json"]);
    assert!(ok, "{json}");
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(v["by_state"], serde_json::json!({ "open": 1 }));
    assert_eq!(v["declared_files"], serde_json::json!({ "refined": 1 }));

    let (ok, text) = epr(root, &["--item", "backlog:standalone"]);
    assert!(ok);
    assert!(text.contains("1 items (1 files, 0 rows)"), "{text}");
    assert!(text.contains("declared: refined"), "{text}");

    let (ok, _) = epr(root, &["--item", "backlog:standalone/row-9"]);
    assert!(!ok, "an address the tree does not declare is refused");
}

#[test]
fn a_ledgers_declaration_of_an_unknown_format_refuses_the_read_by_name() {
    let dir = tree();
    let root = dir.path();
    write(
        root,
        backlog::LEDGERS_FILE,
        "---\nepr-ledgers-version: 9\nledgers:\n  - \"*.md\"\n---\n",
    );
    let out = Command::new(env!("CARGO_BIN_EXE_epr"))
        .args(["flow", "backlog", "--root", root.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains(backlog::LEDGERS_FILE), "{err}");
    assert!(err.contains("epr-ledgers-version: 9"), "{err}");
    assert!(
        project::project(root, &root.join(".claude/epr-meta/recipes.yaml")).is_err(),
        "the projection mints no row from an unread declaration"
    );
    assert!(!root.join(".eprfs/status/flows.jsonl").exists() || backlog_intents(root).is_empty());
}

#[test]
fn an_unreadable_ledger_claims_no_state_and_lists_no_item() {
    let dir = tree();
    let root = dir.path();
    // A directory where the log should be: the store cannot read it.
    std::fs::create_dir_all(root.join(".eprfs/status/flows.jsonl")).unwrap();
    let report = backlog::report(root).unwrap();
    assert!(report.ledger.starts_with("unreadable"), "{}", report.ledger);
    assert_eq!(report.by_state.get("unread"), Some(&6));
    let (ok, text) = epr(root, &[]);
    assert!(ok);
    assert!(text.contains("no state is claimed"), "{text}");
    assert!(!text.contains("backlog:cluster-backlog"), "{text}");
}

#[test]
fn a_file_owner_does_not_place_every_row_and_unknown_habits_do_not_count() {
    let dir = tree();
    let root = dir.path();
    write(root, ".epr-meta/reader.habit.md", "---\nepr-habit-version: 1\nid: reader\nstatus: red\nactive: false\ninvariant: Read one feature\nretire-when: The flow retires\nchecks: [echo read]\n---\n");
    write(
        root,
        &format!("{}/cluster-backlog.md", backlog::BACKLOG_DIR),
        &LEDGER.replace("status: backlog", "status: backlog\nserves: [reader]"),
    );
    write(
        root,
        &format!("{}/standalone.md", backlog::BACKLOG_DIR),
        &STANDALONE.replace("status: refined", "status: refined\nhabit: unknown"),
    );
    let (ok, json) = epr(root, &["--unplaced", "--json"]);
    assert!(ok, "{json}");
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    let items = v["items"].as_array().unwrap();
    assert_eq!(items.len(), 5, "{v}");
    assert!(items
        .iter()
        .all(|i| i["address"] != "backlog:cluster-backlog"));
    assert!(items
        .iter()
        .any(|i| i["address"] == "backlog:cluster-backlog/row-1"));
    assert!(items.iter().any(|i| i["address"] == "backlog:standalone"));
    assert_eq!(v["by_state"]["open"], 5);
}
