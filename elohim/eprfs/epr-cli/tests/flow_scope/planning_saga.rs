//! Run the actual recipe and declarations with synthetic reports in a disposable repository.
use super::{repo_root, write};
use serde_json::{json, Value};
use std::{collections::BTreeMap, fs, path::Path, process::Command};

const PLAN: &str = "genesis/docs/superpowers/plans/2026-07-25-resiliency-saga-valueflow-plan.md";
const SAGA: &str = "genesis/a2o/features/dataplane/resiliency-saga";
const LEDGER: &str = ".eprfs/status/flows.jsonl";
const POLICY: &str = ".epr-meta/elohim/planning-pilots.json";
const METHOD: &str = ".epr-meta/elohim/algorithms/planning-focus.json";
const COUNT: &str = "concern:saga-10-card-tells-truth";
const RECONCILE: &str = "dataplane-convergence/Card-reconcile";
const RENDERED: &str = "dataplane-convergence/Card-rendered";

fn fixture_command(root: &Path, args: &[&str]) {
    let out = elohim_epr_cli::process::build_command("git", args, root, &[])
        .env("GIT_AUTHOR_NAME", "Fixture")
        .env("GIT_COMMITTER_NAME", "Fixture")
        .env("GIT_AUTHOR_EMAIL", "fixture@example.invalid")
        .env("GIT_COMMITTER_EMAIL", "fixture@example.invalid")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn run_flow(root: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_epr"))
        .current_dir(root)
        .env_remove("EPR_STORE")
        .env("BIN_STORE", root.join(".git/test-bin-store"))
        .args(["flow"])
        .args(args)
        .arg("--root")
        .arg(root)
        .arg("--json")
        .output()
        .unwrap()
}

fn flow(root: &Path, args: &[&str]) -> Value {
    let out = run_flow(root, args);
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn chapters(root: &Path) -> BTreeMap<String, String> {
    let mut chapters = BTreeMap::new();
    for line in fs::read_to_string(root.join(LEDGER)).unwrap().lines() {
        let row: Value = serde_json::from_str(line).unwrap();
        let record = &row["record"];
        let tags = &record["resourceSpec"]["classifiedAs"];
        if record["kind"] == "commitment" && tags[0] == "a2o:scenario-green" {
            let path = tags[1].as_str().unwrap();
            assert!(path.starts_with(SAGA));
            assert!(
                chapters
                    .insert(path.to_owned(), row["cid"].as_str().unwrap().to_owned())
                    .is_none(),
                "duplicate {path}"
            );
        }
    }
    assert_eq!(chapters.len(), 12);
    chapters
}

fn report(root: &Path, n: u8, success: bool) -> Value {
    report_for(root, n, success, "saga-10-card-tells-truth")
}

fn report_for(root: &Path, n: u8, success: bool, concern: &str) -> Value {
    let passed = u8::from(success);
    let failed = 1 - passed;
    let status = if success { "passed" } else { "failed" };
    let report = json!({
        "generatedAt":format!("2026-12-26T00:00:0{n}Z"), "runId":format!("fixture-{n}"),
        "profile":"alpha", "findings":[], "summary":{
            "scenarios":{"total":1,"skipped":0,"pending":0,"passed":passed,"failed":failed},
            "findings":{"total":0,"bySource":{},"byPillar":{}},
            "byConcern":{(concern):{
                "passed":passed,"failed":failed,"pending":0,"scenarios":[{
                    "name":"fixture count","status":status,
                    "surface":"features/dataplane/resiliency-saga/10-card-tells-truth.feature"
                }]
            }}
        }
    });
    write(root, "fixture.json", &report.to_string());
    flow(root, &["fulfill", "fixture.json"])
}

fn assert_consumers(root: &Path, cid: &str, health: &str) {
    for direction in [
        &["--dependencies"][..],
        &["--impact", "--station", COUNT][..],
    ] {
        let mut args = vec!["planning", "--on", PLAN, "--limit", "20"];
        args.extend_from_slice(direction);
        let page = flow(root, &args);
        let edges = page["relations"]["items"].as_array().unwrap();
        let mut seen = Vec::new();
        for edge in edges
            .iter()
            .filter(|e| e["to"] == COUNT && e["kind"] == "validatedBy")
        {
            assert_eq!(edge["health"], health, "{edge}");
            assert_eq!(edge["commitment"], cid);
            seen.push(edge["from"].as_str().unwrap());
        }
        seen.sort_unstable();
        assert_eq!(seen, [RECONCILE, RENDERED], "{edges:?}");
        if health == "regressed" && direction[0] == "--dependencies" {
            for address in seen {
                let row = page["stations"]["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|s| s["address"] == address)
                    .unwrap();
                assert_eq!(row["closureHeld"], true);
                assert_eq!(row["device"], "no claim");
            }
        }
    }
}

fn assert_ranking(root: &Path) {
    let policy: Value = serde_json::from_slice(&fs::read(root.join(POLICY)).unwrap()).unwrap();
    let args = [
        "planning",
        "--on",
        PLAN,
        "--perspective",
        "focus",
        "--focus",
        RENDERED,
        "--explain",
        "--limit",
        "1",
    ];
    // After expiry the same test guards against accidental promotion.
    let deadline = policy["expiresUnixByPlan"]
        .get(PLAN)
        .unwrap_or(&policy["expiresUnix"])
        .as_u64()
        .unwrap();
    if elohim_epr_cli::flow::arrival::now() >= deadline {
        assert!(!run_flow(root, &args).status.success());
        return;
    }
    let declared = flow(
        root,
        &["planning", "--on", PLAN, "--perspective", "declaration"],
    );
    let focus = flow(root, &args);
    assert_eq!(focus["cid"], declared["cid"]);
    assert_eq!(focus["stations"]["omitted"], 3);
    let first = &focus["stations"]["items"][0];
    assert_ne!(declared["stations"]["items"][0]["address"], RENDERED);
    assert_eq!(first["address"], RENDERED);
    assert_eq!(first["action"], "blocked");
    assert!(first["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|reason| reason == "explicitFocus"));
    let other = declared["stations"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["address"] == RENDERED)
        .unwrap();
    for field in [
        "device",
        "household",
        "commitment",
        "waiting",
        "closureHeld",
    ] {
        assert_eq!(other[field], first[field]);
    }
}

#[test]
fn live_corpus_saga_composition_preserves_commitments_and_tracks_regression() {
    // gate-reads(eprfs-live-corpus): .epr-meta/elohim/algorithms/planning-focus.json
    // gate-reads(eprfs-live-corpus): .epr-meta/elohim/planning-pilots.json
    // gate-reads(eprfs-live-corpus): .epr-meta/repository.yaml
    // gate-reads(eprfs-live-corpus): .claude/epr-meta/recipes.yaml
    // gate-reads(eprfs-live-corpus): genesis/a2o/features/dataplane/resiliency-saga
    // gate-reads(eprfs-live-corpus): genesis/docs/superpowers/plans/2026-07-25-resiliency-saga-valueflow-plan.md
    // gate-reads(eprfs-live-corpus): elohim/elohim-storage/.epr-meta/dataplane-convergence.habit.md
    // gate-reads(eprfs-live-corpus): elohim/elohim-storage/.epr-meta/dataplane-convergence.stations.md
    // gate-reads(eprfs-live-corpus): genesis/agentic/.epr-meta/planning-converges.habit.md
    // gate-reads(eprfs-live-corpus): genesis/agentic/.epr-meta/planning-converges.stations.md
    let source = repo_root().unwrap();
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    let copy = |path: &str| write(root, path, &fs::read_to_string(source.join(path)).unwrap());
    fixture_command(root, &["init", "-q"]);
    copy(".epr-meta/repository.yaml");
    copy(".claude/epr-meta/recipes.yaml");
    for entry in fs::read_dir(source.join(SAGA)).unwrap() {
        let path = entry.unwrap().path();
        if path
            .extension()
            .is_some_and(|ext| ext == "feature" || ext == "md")
        {
            copy(path.strip_prefix(&source).unwrap().to_str().unwrap());
        }
    }
    fixture_command(
        root,
        &[
            "add",
            ".epr-meta/repository.yaml",
            ".claude/epr-meta/recipes.yaml",
            SAGA,
        ],
    );
    fixture_command(root, &["commit", "-qm", "Original saga"]);
    let project = || flow(root, &["project", "--any-commit"]);
    project();
    let original = chapters(root);
    let cid = &original[&format!("{SAGA}/10-card-tells-truth.feature")];
    let untouched = fs::read(root.join(LEDGER)).unwrap();
    assert_eq!(
        report_for(root, 0, true, "another-check")["fulfilled_new"],
        0
    );
    assert_eq!(fs::read(root.join(LEDGER)).unwrap(), untouched);
    // Before concern-aware reporting only the surface was recorded.
    let feature = format!("{SAGA}/10-card-tells-truth.feature");
    let body = fs::read_to_string(root.join(&feature)).unwrap();
    write(root, &feature, &body.replace("@concern:", "@old:"));
    assert_eq!(report(root, 0, true)["fulfilled_new"], 1);
    let old = fs::read(root.join(LEDGER)).unwrap();
    write(root, &feature, &body);
    assert_eq!(report(root, 1, true)["refulfilled"], 1);
    assert!(fs::read(root.join(LEDGER)).unwrap().starts_with(&old));
    let original_bytes = fs::read(root.join(LEDGER)).unwrap();
    for path in [
        PLAN,
        METHOD,
        POLICY,
        "elohim/elohim-storage/.epr-meta/dataplane-convergence.habit.md",
        "elohim/elohim-storage/.epr-meta/dataplane-convergence.stations.md",
        "genesis/agentic/.epr-meta/planning-converges.habit.md",
        "genesis/agentic/.epr-meta/planning-converges.stations.md",
    ] {
        copy(path);
        fixture_command(root, &["add", path]);
    }
    fixture_command(root, &["commit", "-qm", "Compose the existing checks"]);
    project();
    let before = fs::read(root.join(LEDGER)).unwrap();
    assert!(before.starts_with(&original_bytes));
    let page = flow(root, &["planning", "--on", PLAN, "--limit", "2"]);
    assert_eq!(page["issues"]["total"], 0, "{page}");
    assert!(page["peerWarnings"]["items"].is_array());
    assert_eq!(page["stations"]["total"], 4);
    assert_eq!(page["stations"]["nextOffset"], 2);
    let short = flow(
        root,
        &["planning", "--on", PLAN, "--dependencies", "--limit", "2"],
    );
    let first = short["relations"]["items"].as_array().unwrap();
    assert_eq!(first.len(), 2);
    assert!(first.iter().all(|edge| edge["required"] == true));
    let context = flow(root, &["context", PLAN]);
    // The isolated plan omits some cited documents, which may separately block a claim.
    let suggestions = &context["actionable"];
    let rendered = ["ranked", "blocked"]
        .into_iter()
        .flat_map(|key| suggestions[key].as_array().unwrap())
        .find(|r| r["gap_id"] == RENDERED)
        .unwrap_or_else(|| panic!("missing {RENDERED} in {suggestions}"));
    assert!(rendered["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|reason| reason
            .as_str()
            .is_some_and(|s| s.contains(&format!("waiting on {RECONCILE}")))));
    assert_ranking(root);
    assert_consumers(root, cid, "fulfilled");
    project();
    report(root, 1, true);
    assert_eq!(fs::read(root.join(LEDGER)).unwrap(), before);
    assert_eq!(report(root, 2, false)["regressions_dismissed"], 1);
    assert_consumers(root, cid, "regressed");
    assert_eq!(report(root, 3, true)["refulfilled"], 1);
    assert_consumers(root, cid, "recovered");
    assert_eq!(chapters(root), original);

    // Isolate the one changing input after exercising the real graph.
    // No other missing proof can mask a failed transition in this control.
    let path = "elohim/elohim-storage/.epr-meta/dataplane-convergence.stations.md";
    let text = fs::read_to_string(root.join(path))
        .unwrap()
        .replace("  After: Card-holders", "")
        .replace("  After: Card-reconcile", "")
        .replace("concern:saga-06-heads-converge, ", "")
        .replace("concern:saga-09-projectors-carry, ", "");
    write(root, path, &text);
    fixture_command(root, &["add", path]);
    fixture_command(root, &["commit", "-qm", "Isolate one proof"]);
    let check = |held: bool| {
        let page = flow(root, &["planning", "--on", PLAN, "--dependencies"]);
        let row = |a: &str| {
            page["stations"]["items"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["address"] == a)
                .unwrap()
        };
        for a in [RECONCILE, RENDERED] {
            assert_eq!(row(a)["closureHeld"], held, "{page}");
        }
        assert_eq!(row("planning-converges/Resiliency")["closureHeld"], false);
    };
    check(false);
    report(root, 4, false);
    check(true);
    report(root, 5, true);
    check(false);
    // Two tags on one feature can disagree independently.
    write(root, &feature, &format!("@concern:alternate\n{body}"));
    report(root, 6, true);
    report_for(root, 7, true, "alternate");
    report_for(root, 8, false, "alternate");
    check(false);
}
