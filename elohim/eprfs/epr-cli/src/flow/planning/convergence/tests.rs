use super::*;
use std::fs;
use tempfile::tempdir;

const ORIGINAL: &str = "genesis/docs/superpowers/plans/original.md";
const SOURCE: &str =
    "Discover without prompting. Execute without a live vote. Record discovery twice.";
const PLAN: &str = "genesis/docs/superpowers/plans/current.md";
const REPORT: &str = "genesis/docs/superpowers/sprints/reading.json";

fn comparison(root: &Path) -> Value {
    fs::create_dir_all(root.join(ORIGINAL).parent().unwrap()).unwrap();
    fs::write(root.join(ORIGINAL), SOURCE).unwrap();
    json!({"methodCid":"method","scopeCid":"scope","sources":{(ORIGINAL):cid(SOURCE.as_bytes())},
    "forward":[
        {"id":"A","source":ORIGINAL,"passage":"Discover without prompting.","disposition":"mapped","home":"h/a","reason":"Discovery observed"},
        {"id":"B","source":ORIGINAL,"passage":"Execute without a live vote.","disposition":"mapped","home":"h/b","reason":"Execution remains open"},
        {"id":"C","source":ORIGINAL,"passage":"Record discovery twice.","disposition":"duplicate","survivor":"A","home":"h/a","reason":"Same discovery"}
    ],"reverse":{"h/a":["A","C"],"h/b":["B"]}})
}
fn read(root: &Path, c: Value) -> Assessment {
    let mut a = Assessment {
        stations: BTreeSet::from(["h/a".into(), "h/b".into()]),
        review: Some("report".into()),
        ..Assessment::default()
    };
    a.compare(root, serde_json::from_value(c).unwrap(), None);
    a
}
#[test]
fn duplicates_keep_both_origins_and_open_work_can_be_legible() {
    let tmp = tempdir().unwrap();
    let c = comparison(tmp.path());
    let a = read(tmp.path(), c.clone());
    assert_eq!(
        (a.obligations.len(), a.homes.len(), a.reconciled),
        (2, 2, 3)
    );
    assert_eq!(a.advice(), ["ready for review"]);
    assert_eq!(a.outcomes, read(tmp.path(), c).outcomes);
    let mut row = json!({"device":"no claim","household":"accepted","action":"available"});
    assert!(legible(&row, "device"));
    assert!(!legible(&row, "household"));
    row["unsupportedTick"] = json!(true);
    assert!(!legible(&row, "device"));
}
#[test]
fn lost_conditions_invented_work_and_counterexamples_survive_high_ratios() {
    let tmp = tempdir().unwrap();
    let mut c = comparison(tmp.path());
    c["reverse"]["h/invented"] = json!(["X"]);
    c["counterexamples"] = json!(["A live session acknowledged execution"]);
    c["missingDependencies"] = json!(["Resolver requires A3"]);
    let a = read(tmp.path(), c.clone());
    assert_eq!(a.reconciled, 3);
    assert_eq!(a.problems.len(), 3);
    assert_eq!(a.advice(), ["reconciliation needed"]);
    c["forward"][0]["disposition"] = json!("partial");
    assert_eq!(read(tmp.path(), c.clone()).reconciled, 2);
    c["forward"][0]["residual"] = json!("B");
    assert_eq!(read(tmp.path(), c.clone()).reconciled, 3);
    c["forward"][1]["disposition"] = json!("abandoned");
    assert!(read(tmp.path(), c).advice().contains(&"decision needed"));
}
#[test]
fn withdrawal_or_unavailable_sources_never_establish_a_clean_reading() {
    let tmp = tempdir().unwrap();
    let mut c = comparison(tmp.path());
    c["meaningCid"] = json!("earlier");
    assert!(read(tmp.path(), c.clone())
        .advice()
        .contains(&"insufficient evidence"));
    fs::write(tmp.path().join(ORIGINAL), "Edited").unwrap();
    assert_eq!(read(tmp.path(), c.clone()).assertions, None);
    fs::remove_file(tmp.path().join(ORIGINAL)).unwrap();
    assert_eq!(read(tmp.path(), c).status(), "unknown");
    assert!(governed(
        tmp.path(),
        "genesis/docs/../../.claude/memory/private.md",
        false
    )
    .is_none());
}
#[test]
fn review_is_bound_to_scope_and_distinct_reader_with_legacy_unknown() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let mut c = comparison(root);
    let historical = format!("{SOURCE}\n- [ ] Ensure discovery without prompting.\n- [ ] Ensure execution without acknowledgment.\n");
    fs::write(root.join(PLAN), &historical).unwrap();
    let run = |args: &[&str]| {
        let result = crate::process::build_command("git", args, root, &[])
            .env("GIT_AUTHOR_NAME", "Fixture")
            .env("GIT_COMMITTER_NAME", "Fixture")
            .env("GIT_AUTHOR_EMAIL", "fixture@example.test")
            .env("GIT_COMMITTER_EMAIL", "fixture@example.test")
            .output()
            .unwrap();
        assert!(result.status.success());
        String::from_utf8(result.stdout).unwrap()
    };
    run(&["init", "-q"]);
    run(&["add", PLAN]);
    run(&["commit", "-qm", "Original plan"]);
    let revision = run(&["rev-parse", "HEAD"]);
    c["sources"] = json!({(PLAN):cid(historical.as_bytes())});
    let text = format!("---\nplanningReview: {REPORT}\n---\nRetain the original question.\n");
    let declared = stations::Declared::default();
    let read = || {
        assess(
            root,
            PLAN,
            &text,
            &declared,
            &json!({"cid":"method"}),
            0,
            None,
        )
    };
    fs::write(root.join(PLAN), &text).unwrap();
    assert_eq!(read().status(), "unknown");
    assert_eq!(read().review, None);
    c["scopeCid"] = json!(read().scope);
    c["forward"] = json!([{"id":"A","source":PLAN,"passage":"- [ ] Ensure discovery without prompting.","disposition":"reference","home":PLAN,"reason":"Keep the historical passage","decision":"Record discovery twice."}]);
    let mut second = c["forward"][0].clone();
    second["id"] = json!("B");
    second["passage"] = json!("- [ ] Ensure execution without acknowledgment.");
    c["forward"].as_array_mut().unwrap().push(second);
    c["reverse"] = json!({(PLAN):["A","B"]});
    let mut doc = json!({"planning":{"sourceRevision":revision.trim(),"plan":PLAN,"sessions":{"implementer":"writer","reader":"reader"},"comparison":c}});
    let save = |v: &Value| fs::write(root.join(REPORT), v.to_string()).unwrap();
    fs::create_dir_all(root.join(REPORT).parent().unwrap()).unwrap();
    save(&doc);
    assert_eq!(read().status(), "reviewed");
    let mut fragment = doc.clone();
    fragment["planning"]["comparison"]["forward"][1]["passage"] = json!("- [ ] Ensure");
    save(&fragment);
    assert!(read()
        .problems
        .iter()
        .any(|p| p.contains("Missing original candidate")));
    let mut unrelated = doc.clone();
    unrelated["planning"]["comparison"]["sources"] = json!({(ORIGINAL):cid(SOURCE.as_bytes())});
    save(&unrelated);
    assert_eq!(read().status(), "unknown");
    save(&doc);
    let mut inventory = Population::default();
    inventory.observe(root, PLAN, &text, &declared, &json!({"cid":"method"}), 0);
    inventory.observe(
        root,
        ORIGINAL,
        SOURCE,
        &declared,
        &json!({"cid":"method"}),
        0,
    );
    let rollup = inventory.finish(json!({}), None);
    assert_eq!(rollup["reviews"]["reviewed"], 1);
    assert_eq!(rollup["reviews"]["unreviewed"], 1);
    doc["planning"]["sessions"]["reader"] = json!("writer/generations/2");
    save(&doc);
    assert_eq!(read().status(), "unknown");
    doc["planning"]["sessions"]["reader"] = json!("new-reader");
    doc["planning"]["comparison"]["scopeCid"] = json!("old");
    save(&doc);
    assert_eq!(read().status(), "unknown");
    save(&json!({"planning":{"forward":["A"],"reverse":["B"]}}));
    assert_eq!(read().assertions, None);
}
#[test]
fn a_full_or_silent_peer_does_not_rewrite_the_local_record() {
    let population = || Population {
        stations: BTreeSet::from(["h/a".into()]),
        ..Population::default()
    };
    let mut view = View {
        meaning: None,
        rows: vec![
            json!({"address":"h/a","device":"no claim","household":"no claim","action":"available"}),
        ],
        summary: json!({"peerHeads":1,"freshCompleteHeads":1}),
        issues: vec![],
        peer_warnings: vec![],
    };
    let first = population().finish(json!({}), Some(&view));
    assert_eq!(first["progress"]["household"]["legible"], 1);
    view.peer_warnings.push("withheld".into());
    let second = population().finish(json!({}), Some(&view));
    assert_eq!(second["progress"]["household"]["legible"], Value::Null);
    assert_eq!(first["progress"]["device"], second["progress"]["device"]);
}

#[test]
fn only_the_declared_observations_can_advise_and_a_changed_method_requires_rereading() {
    let tmp = tempdir().unwrap();
    let path = measures::default_measures(tmp.path());
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let rows = PINS.map(|p| {
        json!({"id":p.split_once('@').unwrap().0, "version":1,
        "status":"active", "default-authority":"observation", "procedure":"read"})
    });
    let mut doc = json!({"measures":rows,"lenses":[{"id":"planning-convergence",
        "version":1,"status":"active","binding":"observation","consumes":PINS}]});
    let load = |d: &Value| {
        fs::write(&path, d.to_string()).unwrap();
        method(tmp.path())
    };
    let first = load(&doc).unwrap();
    doc["unrelated"] = json!(true);
    assert_eq!(first["cid"], load(&doc).unwrap()["cid"]);
    doc["measures"][0]["procedure"] = json!("another procedure");
    assert_ne!(first["cid"], load(&doc).unwrap()["cid"]);
    doc["lenses"][0]["binding"] = json!("binding-local");
    assert!(load(&doc).is_err());
    doc["lenses"][0]["binding"] = json!("observation");
    doc["measures"]
        .as_array_mut()
        .unwrap()
        .push(rows[0].clone());
    assert!(load(&doc).is_err());
}

#[test]
fn a_complete_count_cannot_resolve_a_different_meaning_or_conceal_a_dispute() {
    let tmp = tempdir().unwrap();
    let mut c = comparison(tmp.path());
    c["meaningCid"] = json!("proposal");
    let assess = |input: Value| {
        let mut a = Assessment {
            stations: BTreeSet::from(["h/a".into(), "h/b".into()]),
            meaning: Some(
                json!({"proposalCid":"proposal","sourcesLocated":[true,true],
                "relation":"broader","rightOnly":{"execution-without-session":true}}),
            ),
            ..Assessment::default()
        };
        a.compare(tmp.path(), serde_json::from_value(input).unwrap(), None);
        a
    };
    let lost = assess(c.clone());
    assert_eq!(lost.reconciled, 3);
    assert_eq!(lost.advice(), ["reconciliation needed"]);
    c["forward"][1]["predicates"] = json!(["execution-without-session"]);
    c["decisions"] = json!(["One steward has withdrawn approval"]);
    assert_eq!(assess(c).advice(), ["decision needed"]);
}

#[test]
fn a_residual_needs_an_accounted_destination_outside_the_cycle() {
    let tmp = tempdir().unwrap();
    let mut c = comparison(tmp.path());
    for (idx, other) in [(0, "B"), (1, "A")] {
        c["forward"][idx]["disposition"] = json!("partial");
        c["forward"][idx]["residual"] = json!(other);
    }
    let cycle = read(tmp.path(), c.clone());
    assert!(cycle.advice().contains(&"reconciliation needed"));
    assert!(!cycle.outcomes.values().all(|v| *v));
    c["forward"][1]["disposition"] = json!("mapped");
    c["reverse"]["h/b"] = json!([]);
    assert_eq!(read(tmp.path(), c).reconciled, 1);
}

#[test]
fn inventory_does_not_credit_a_challenged_tick_or_regression() {
    for flag in ["unsupportedTick", "regressed"] {
        let mut row = json!({"address":"h/a","device":"no claim","household":"no claim","action":"available"});
        row[flag] = json!(true);
        let view = View {
            meaning: None,
            rows: vec![row],
            summary: json!({"peerHeads":1,"freshCompleteHeads":1}),
            issues: vec![],
            peer_warnings: vec![],
        };
        let p = Population {
            stations: BTreeSet::from(["h/a".into()]),
            ..Population::default()
        };
        let result = p.finish(json!({}), Some(&view));
        assert_eq!(result["progress"]["device"]["legible"], 0);
        assert_eq!(result["progress"]["household"]["legible"], 0);
    }
}

#[test]
fn only_bounded_direct_feature_links_can_locate_meaning() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let path = "genesis/a2o/features/test.feature";
    fs::create_dir_all(root.join("genesis/a2o/features")).unwrap();
    fs::write(root.join(path), "scenario").unwrap();
    fs::write(root.join("genesis/a2o/private.feature"), "private").unwrap();
    let read = |links: &str| {
        let fm = flow::parse_frontmatter(&format!("---\n{links}\n---\n"));
        linked_scenarios(root, &fm).collect::<Vec<_>>()
    };
    assert_eq!(read(&format!("relatedNodeIds: [{path}]")), ["scenario"]);
    assert!(governed(root, path, false).is_none());
    assert!(read(&format!("traces: [{path}]")).is_empty());
    assert!(read("relatedNodeIds: [genesis/a2o/features/../private.feature]").is_empty());
    let missing = "  - genesis/a2o/features/missing.feature\n".repeat(32);
    assert!(read(&format!("relatedNodeIds:\n{missing}  - {path}")).is_empty());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(
            root.join(path),
            root.join("genesis/a2o/features/link.feature"),
        )
        .unwrap();
        assert!(read("relatedNodeIds: [genesis/a2o/features/link.feature]").is_empty());
    }
    fs::write(root.join(path), vec![b'a'; 2_097_153]).unwrap();
    assert!(read(&format!("relatedNodeIds: [{path}]")).is_empty());
}
