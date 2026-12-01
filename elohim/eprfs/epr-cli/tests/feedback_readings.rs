//! Records-to-stock conformance through the built CLI. Fulfilment and reclamation
//! are replayed only in test stock; the binary is also checked with those acts unapplied.
use chrono::{Duration, TimeZone, Utc};
use cid::Cid;
use elohim_epr_cli::feedback::judge;
use elohim_epr_rea::{
    atom_cid,
    feedback::{Feedback, Occurrence, Outcome, Policy, Source},
    feedback_capacity::Capacity,
    feedback_store::FeedbackStore,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    process::{Command, Output},
};

const CLAIM: &str = "fixture/problem";

fn fixture(legacy: bool) -> (tempfile::TempDir, FeedbackStore) {
    let dir = tempfile::tempdir().expect("fixture under TMPDIR");
    let mut policy: Policy = serde_json::from_value(json!({
        "id":"fixture@1", "authority":"human:fixture", "participant":"human:fixture",
        "producers":["fixture","brit"], "automaticCapture":true,"deliberateEvidence":true,
        "maxBytes":1000000,"maxRecordBytes":65536,"response":"report",
        "sharing":"separately-authorized"
    }))
    .unwrap();
    if !legacy {
        let data: Value =
            serde_json::from_str(include_str!("fixtures/feedback-store-lives.json")).unwrap();
        policy.max_bytes = 0;
        policy.max_record_bytes = 0;
        policy.capacity = Some(
            Capacity::resolve("fixture@1".into(), data["capacity"].clone(), json!({})).unwrap(),
        );
    }
    std::fs::create_dir(dir.path().join(".epr-meta")).unwrap();
    std::fs::write(
        dir.path().join(".epr-meta/feedback-policy.json"),
        serde_json::to_vec(&policy).unwrap(),
    )
    .unwrap();
    let store = FeedbackStore::new(dir.path(), policy).unwrap();
    if !legacy {
        store.migrate(true).unwrap();
    }
    (dir, store)
}

fn run(root: &Path, view: bool, machine: bool) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_epr"));
    // The cache and state homes are put inside the fixture, so that anything the command wrote
    // there would show in a comparison of the fixture's bytes.
    c.args(["feedback", "triage", "--readings", "--root"])
        .arg(root)
        .current_dir(root)
        .env("EPR_SESSION_LAZY", "1")
        .env("XDG_CACHE_HOME", root.join("xdg-cache"))
        .env("XDG_STATE_HOME", root.join("xdg-state"));
    if view {
        c.arg("--producer-view").arg(root.join("view.json"));
    }
    if machine {
        c.arg("--json");
    }
    c.output().expect("built epr")
}

fn value(output: Output) -> Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("command JSON")
}

fn reading(root: &Path) -> Value {
    value(run(root, true, true))["units"][0]["term"]["reading"].clone()
}

fn date(tick: i64) -> String {
    (Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap() + Duration::seconds(tick)).to_rfc3339()
}

fn observation(
    claim: &str,
    session: &str,
    emitter: Option<&str>,
    passed: bool,
    at: i64,
) -> Occurrence {
    Occurrence {
        source: Source {
            producer: "fixture".into(),
            run: session.into(),
            item: format!("{claim}:{at}:{passed}"),
        },
        observed_at: date(at),
        participant: Some("p".into()),
        subject: claim.into(),
        outcome: if passed {
            Outcome::Passed
        } else {
            Outcome::Failed
        },
        count: 1,
        duration_ms: None,
        impact: None,
        message: None,
        detail: emitter.map_or(Value::Null, |e| json!({"emitter":e})),
    }
}

fn append(store: &FeedbackStore, o: Occurrence, kept: bool) -> Cid {
    store.append(Feedback::Occurrence(o), kept).unwrap()
}

fn view() -> Value {
    json!({"producer":"fixture", "declaration":{"claims":[],"cures":[]},
        "head":"1.0.0","landedAt":date(100),
        "knownReleases":{"fixture:0.0.0":"0.0.0","fixture:1.0.0":"1.0.0"}})
}

fn write_view(root: &Path, view: &Value) {
    std::fs::write(root.join("view.json"), serde_json::to_vec(view).unwrap()).unwrap();
}

fn cure(claim: &str, release: &str, state: &str) -> Value {
    json!({"claim":claim,"release":release,"state":state,"cite":"fixture","summary":"fixture cure"})
}

fn declared_claim(id: &str, supersedes: Value) -> Value {
    json!({"id":id,"asserts":"fixture","contradictedBy":"fixture","validityHorizon":"P1D",
        "supersedes":supersedes,"clears":[],"polarity":"negative","severity":"error",
        "weight":1,"ceiling":"device","retireWhen":null})
}

#[test]
fn behind_head_then_head_observation_then_cure() {
    let (dir, store) = fixture(false);
    let mut v = view();
    write_view(dir.path(), &v);
    append(
        &store,
        observation(CLAIM, "s1", Some("fixture:0.0.0"), false, 101),
        false,
    );
    assert_eq!(reading(dir.path()), "stale-emitter");
    append(
        &store,
        observation(CLAIM, "s2", Some("fixture:1.0.0"), true, 102),
        false,
    );
    assert_eq!(reading(dir.path()), "open");
    v["declaration"]["cures"] = json!([cure(CLAIM, "1.0.0", "cured")]);
    write_view(dir.path(), &v);
    assert_eq!(reading(dir.path()), "cure-available");
    let output = run(dir.path(), true, false);
    assert!(output.status.success());
    let plain = String::from_utf8(output.stdout).unwrap();
    assert!(plain.contains("fixture/problem  fixture:0.0.0  cure-available  "));
    assert!(plain.contains("curePresent") && plain.contains("Declarations"));
    assert!(!plain.contains("Not judged"));
}

#[test]
fn unknown_release_before_and_after_landing_and_absent_declaration() {
    // "An unknown emitter is ordered as the earliest release" (lifecycle spec, section 6).
    // Consequently an unknown build observed AFTER landing reads stale-emitter, not unrecorded.
    for (at, expected) in [
        (99, "unrecorded"),
        (100, "unrecorded"),
        (101, "stale-emitter"),
    ] {
        let (dir, store) = fixture(false);
        write_view(dir.path(), &view());
        append(
            &store,
            observation(CLAIM, "s", Some("fixture:unknown"), false, at),
            false,
        );
        assert_eq!(reading(dir.path()), expected);
        let no_declaration = value(run(dir.path(), false, true));
        assert_eq!(no_declaration["units"][0]["term"]["reading"], "unrecorded");
        assert_eq!(
            no_declaration["declarations"],
            json!([{"producer":"fixture","source":"none","state":"absent"}])
        );
    }
}

#[test]
fn refused_declarations_name_keyword_and_document_place() {
    for (keyword, place) in [("additionalProperties", ""), ("enum", "/cures/0/state")] {
        let (dir, store) = fixture(false);
        let mut v = view();
        v["declaration"]["cures"] = json!([cure(CLAIM, "1.0.0", "cured")]);
        if keyword == "enum" {
            v["declaration"]["cures"][0]["state"] = json!("reopened");
        } else {
            v["declaration"]["unknown"] = json!(true);
        }
        // Invalid head proves refused declarations cannot lead to release interpretation.
        v["head"] = json!("not-a-release");
        write_view(dir.path(), &v);
        append(
            &store,
            observation(CLAIM, "s", Some("fixture:0.0.0"), false, 101),
            false,
        );
        let output = value(run(dir.path(), true, true));
        assert_eq!(output["units"][0]["term"]["reading"], "unrecorded");
        assert!(output["units"][0]["facts"]
            .as_array()
            .unwrap()
            .contains(&json!("declaration refused")));
        let d = &output["declarations"][0];
        assert_eq!(d["state"], "refused");
        assert_eq!(d["source"], dir.path().join("view.json").to_str().unwrap());
        assert_eq!(d["refusal"]["keyword"], keyword);
        assert_eq!(d["refusal"]["place"], place);
        let plain = run(dir.path(), true, false);
        assert!(plain.status.success());
        assert!(String::from_utf8(plain.stdout).unwrap().contains(keyword));
    }
}

#[test]
fn unmodelled_units_are_listed_counted_and_not_judged() {
    let (dir, store) = fixture(false);
    write_view(dir.path(), &view());
    append(
        &store,
        observation("fixture/missing", "s", None, false, 1),
        false,
    );
    append(
        &store,
        observation("fixture/older", "s1", Some("fixture:1.0.0"), false, 2),
        false,
    );
    append(
        &store,
        observation("fixture/older", "s2", Some("fixture:0.0.0"), false, 3),
        false,
    );
    for (i, run) in ["compacted", "retired"].iter().enumerate() {
        append(
            &store,
            observation(
                &format!("fixture/{run}"),
                run,
                Some("fixture:0.0.0"),
                false,
                4 + i as i64,
            ),
            false,
        );
    }
    append(
        &store,
        observation(
            "fixture/commit",
            "failed-session",
            Some("fixture:0.0.0"),
            false,
            6,
        ),
        false,
    );
    let pass = append(
        &store,
        observation(
            "fixture/commit",
            "pass-session",
            Some("fixture:1.0.0"),
            true,
            7,
        ),
        false,
    );
    store
        .append(
            Feedback::CommitmentLink {
                occurrence: pass,
                commitment: atom_cid(&"commitment").unwrap(),
            },
            true,
        )
        .unwrap();
    append(
        &store,
        observation("fixture/bad-emitter", "s", Some("bad emitter"), false, 8),
        false,
    );
    let result = value(run(dir.path(), true, true));
    assert_eq!(result["units"], json!([]));
    let rows = result["notJudged"].as_array().unwrap();
    assert_eq!(rows.len(), 6);
    for (claim, count, reason) in [
        ("missing", 1, "names no emitter"),
        ("older", 2, "older emitter"),
        ("compacted", 1, "later station"),
        ("retired", 1, "later station"),
        ("commit", 2, "without a session record"),
        ("bad-emitter", 1, "not a modelled release identity"),
    ] {
        let row = rows
            .iter()
            .find(|r| r["claim"] == format!("fixture/{claim}"))
            .unwrap();
        assert_eq!(row["records"], count);
        assert!(row["reason"].as_str().unwrap().contains(reason));
    }
    let plain = run(dir.path(), true, false);
    assert!(plain.status.success());
    assert!(String::from_utf8(plain.stdout)
        .unwrap()
        .contains("Not judged (6)"));
}

#[test]
fn absent_automatic_is_kept_and_automatic_true_is_covered() {
    for (legacy, expected) in [(true, "open"), (false, "cure-available")] {
        let (dir, store) = fixture(legacy);
        let mut v = view();
        v["declaration"]["cures"] = json!([cure(CLAIM, "1.0.0", "cured")]);
        write_view(dir.path(), &v);
        // Legacy append uses Entry::new, which omits automatic even for capture.
        // No manual log line is needed; capacity append uses Entry::captured.
        append(
            &store,
            observation(CLAIM, "s", Some("fixture:0.0.0"), false, 1),
            false,
        );
        assert_eq!(
            store.read().unwrap()[0].automatic,
            if legacy { None } else { Some(true) }
        );
        assert_eq!(reading(dir.path()), expected);
        // A record read as kept only because it does not say who wrote it is said on the line:
        // it is what holds this unit open.
        let unit = value(run(dir.path(), true, true))["units"][0].clone();
        let said = unit["notes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| {
                n.as_str().unwrap().contains(
                    "1 occurrence(s) that did not pass do not say whether a tool or a person wrote them",
                )
            });
        assert_eq!(said, legacy);
    }
    // A record a person wrote says so (its flag is false, not absent). It is kept because of
    // who wrote it, which is no rule of this command, so its line carries no such note.
    let (dir, store) = fixture(false);
    write_view(dir.path(), &view());
    append(
        &store,
        observation(CLAIM, "s", Some("fixture:1.0.0"), false, 101),
        true,
    );
    assert_eq!(store.read().unwrap()[0].automatic, Some(false));
    let unit = value(run(dir.path(), true, true))["units"][0].clone();
    assert_eq!(unit["term"]["reading"], "open");
    assert_eq!(unit["notes"], json!([]));
}

fn bytes(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, result: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for item in std::fs::read_dir(dir).unwrap() {
            let path = item.unwrap().path();
            if path.is_dir() {
                walk(root, &path, result);
            } else {
                result.insert(
                    path.strip_prefix(root).unwrap().into(),
                    std::fs::read(path).unwrap(),
                );
            }
        }
    }
    let mut result = BTreeMap::new();
    walk(root, root, &mut result);
    result
}

#[test]
fn local_read_preserves_every_byte_in_both_store_forms() {
    for legacy in [true, false] {
        let (dir, store) = fixture(legacy);
        write_view(dir.path(), &view());
        append(
            &store,
            observation(CLAIM, "s", Some("fixture:0.0.0"), false, 101),
            false,
        );
        if !legacy {
            // A real reclaim, not a fabricated state.json. A routine old pass is eligible.
            let mut pass =
                observation("fixture/routine", "routine", Some("fixture:0.0.0"), true, 1);
            pass.observed_at = (Utc::now() - Duration::days(90)).to_rfc3339();
            let id = append(&store, pass, false);
            store.reclaim(false).unwrap();
            assert!(dir
                .path()
                .join(".eprfs/status/feedback/state.json")
                .exists());
            assert!(!store.read().unwrap().iter().any(|e| e.cid == id));
        }
        // The whole fixture is compared, not only the store directory: the legacy log or the
        // generations and their control files, coordination locks, the flow log if the command
        // made one, and the cache and state homes `run` points inside the fixture. Every form
        // of the command is run: with and without a view, plain and JSON, and with a view the
        // schema refuses.
        std::fs::create_dir_all(dir.path().join("xdg-cache")).unwrap();
        std::fs::create_dir_all(dir.path().join("xdg-state")).unwrap();
        let before = bytes(dir.path());
        for with_view in [true, false] {
            for machine in [true, false] {
                let output = run(dir.path(), with_view, machine);
                assert!(
                    output.status.success(),
                    "{}",
                    String::from_utf8_lossy(&output.stderr)
                );
                assert_eq!(
                    bytes(dir.path()),
                    before,
                    "view {with_view}, json {machine}"
                );
            }
        }
        let mut refused = view();
        refused["declaration"]["unknown"] = json!(true);
        write_view(dir.path(), &refused);
        let before = bytes(dir.path());
        for machine in [true, false] {
            assert!(run(dir.path(), true, machine).status.success());
            assert_eq!(bytes(dir.path()), before, "refused view, json {machine}");
        }
    }
}

#[test]
fn an_empty_store_gives_no_unit_and_no_error() {
    for legacy in [true, false] {
        let (dir, _store) = fixture(legacy);
        write_view(dir.path(), &view());
        let with_view = value(run(dir.path(), true, true));
        assert_eq!(with_view["units"], json!([]));
        assert_eq!(with_view["notJudged"], json!([]));
        assert_eq!(with_view["declarations"][0]["state"], "read");
        let without = value(run(dir.path(), false, true));
        assert_eq!(
            without,
            json!({"units":[],"notJudged":[],"declarations":[],
                "tally":{"occurrences":0,"inUnits":0,"notJudged":0,"noUnit":0}})
        );
        let plain = run(dir.path(), false, false);
        assert!(plain.status.success());
        assert!(
            plain.stdout.is_empty(),
            "nothing to say about an empty store"
        );
    }
}

fn with_outcome(mut o: Occurrence, outcome: Outcome) -> Occurrence {
    o.source.item = format!("{}:{outcome:?}", o.source.item);
    o.outcome = outcome;
    o
}

#[test]
fn an_outcome_is_an_observation_or_is_listed_and_every_record_is_counted() {
    let (dir, store) = fixture(false);
    write_view(dir.path(), &view());
    let record = |claim: &str, at: i64| observation(claim, "s", Some("fixture:1.0.0"), false, at);
    // A refusal, a report and a declared detour are observations that did not pass, and the
    // line says it rests on reading them so.
    for (at, outcome) in [
        (1, Outcome::Refused),
        (2, Outcome::Reported),
        (3, Outcome::BridgeDeclared),
        (4, Outcome::FallbackDeclared),
    ] {
        append(
            &store,
            with_outcome(record("fixture/refusal", at), outcome),
            false,
        );
    }
    // A check that did not run observed nothing: no unit, and the records are listed.
    for (at, outcome) in [
        (5, Outcome::Skipped),
        (6, Outcome::Unmeasured),
        (7, Outcome::Unsupported),
        (8, Outcome::Skipped),
    ] {
        let mut o = with_outcome(record("fixture/idle", at), outcome);
        o.source.run = format!("s{at}");
        append(&store, o, false);
    }
    // Beside a real failure, the check that did not run is listed and the failure is judged.
    append(&store, record("fixture/mixed", 9), false);
    append(
        &store,
        with_outcome(record("fixture/mixed", 10), Outcome::Skipped),
        false,
    );
    // A claim that only ever passed has no unit and is counted as such.
    append(
        &store,
        observation("fixture/fine", "s", Some("fixture:1.0.0"), true, 11),
        false,
    );
    let result = value(run(dir.path(), true, true));
    let units = result["units"].as_array().unwrap();
    assert_eq!(
        units
            .iter()
            .map(|u| u["term"]["claim"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["fixture/mixed", "fixture/refusal"]
    );
    // A claim that is both judged and listed says so on its own line.
    assert_eq!(
        units[0]["notes"],
        json!(["1 more occurrence(s) of this claim are listed under Not judged"])
    );
    assert_eq!(units[1]["notes"].as_array().unwrap().len(), 1);
    let note = units[1]["notes"][0].as_str().unwrap();
    assert!(
        note.contains("bridge-declared 1, fallback-declared 1, refused 1, reported 1"),
        "{note}"
    );
    let rows = result["notJudged"].as_array().unwrap();
    let listed: Vec<(String, u64)> = rows
        .iter()
        .map(|r| {
            let reason = r["reason"].as_str().unwrap();
            assert!(reason.contains("did not run"), "{reason}");
            (
                format!(
                    "{} {}",
                    r["claim"].as_str().unwrap(),
                    reason.split(':').next().unwrap()
                ),
                r["records"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        listed,
        [
            ("fixture/idle outcome skipped".to_string(), 2),
            ("fixture/idle outcome unmeasured".to_string(), 1),
            ("fixture/idle outcome unsupported".to_string(), 1),
            ("fixture/mixed outcome skipped".to_string(), 1),
        ]
    );
    // Every occurrence is in exactly one place, and the listed rows add up to their count.
    assert_eq!(
        result["tally"],
        json!({"occurrences":11,"inUnits":5,"notJudged":5,"noUnit":1})
    );
    assert_eq!(
        rows.iter()
            .map(|r| r["records"].as_u64().unwrap())
            .sum::<u64>(),
        5
    );
    let plain = String::from_utf8(run(dir.path(), true, false).stdout).unwrap();
    assert!(plain.contains(
        "Occurrences: 11 (in units 5, not judged 5, in claims where nothing failed to pass 1)"
    ));
}

#[test]
fn a_subject_that_is_no_claim_reads_as_its_own_producers_unclassified_claim() {
    let (dir, store) = fixture(false);
    let mut brit = observation("brit:commit", "s", Some("fixture:1.0.0"), false, 1);
    brit.source.producer = "brit".into();
    append(&store, brit, false);
    append(
        &store,
        observation("fixture:other", "s", Some("fixture:1.0.0"), false, 2),
        false,
    );
    let result = value(run(dir.path(), false, true));
    assert_eq!(
        result["units"]
            .as_array()
            .unwrap()
            .iter()
            .map(|u| u["term"]["claim"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["brit/unclassified", "fixture/unclassified"]
    );
}

#[test]
fn a_line_says_when_its_reading_rests_on_a_rule_of_the_command() {
    // An old emitter observed before the landing reads open. The dating rule decides here too,
    // in the other direction: a clock that ran behind would give this same line for a failure
    // really made after the landing. So the line says what it rests on.
    let (dir, store) = fixture(false);
    write_view(dir.path(), &view());
    append(
        &store,
        observation(CLAIM, "s", Some("fixture:0.0.0"), false, 99),
        false,
    );
    let unit = value(run(dir.path(), true, true))["units"][0].clone();
    assert_eq!(unit["term"]["reading"], "open");
    let notes = unit["notes"].as_array().unwrap();
    assert_eq!(notes.len(), 1);
    let note = notes[0].as_str().unwrap();
    assert!(note.contains("made before the head landed") && note.contains("record's own time"));
    // A failure from the head release itself rests on no rule of the command: no note.
    let (dir, store) = fixture(false);
    write_view(dir.path(), &view());
    append(
        &store,
        observation(CLAIM, "s", Some("fixture:1.0.0"), false, 101),
        false,
    );
    assert_eq!(
        value(run(dir.path(), true, true))["units"][0]["notes"],
        json!([])
    );
    // The same old emitter observed after the landing reads stale-emitter, and says what that
    // rests on.
    let (dir, store) = fixture(false);
    write_view(dir.path(), &view());
    append(
        &store,
        observation(CLAIM, "s", Some("fixture:0.0.0"), false, 101),
        false,
    );
    let unit = value(run(dir.path(), true, true))["units"][0].clone();
    assert_eq!(unit["term"]["reading"], "stale-emitter");
    let notes = unit["notes"].as_array().unwrap();
    assert_eq!(notes.len(), 1);
    let note = notes[0].as_str().unwrap();
    assert!(note.contains("made after the head landed") && note.contains("record's own time"));
    // An emitter the view does not list says it was ordered as the earliest release, and when
    // that makes it read as behind the head, both notes are there.
    let (dir, store) = fixture(false);
    write_view(dir.path(), &view());
    append(
        &store,
        observation(CLAIM, "s", Some("fixture:unknown"), false, 101),
        false,
    );
    let output = run(dir.path(), true, true);
    let unit = value(output)["units"][0].clone();
    let notes: Vec<&str> = unit["notes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n.as_str().unwrap())
        .collect();
    assert_eq!(notes.len(), 2);
    assert!(notes[0].contains("earliest release"));
    assert!(notes[1].contains("record's own time"));
    let plain = String::from_utf8(run(dir.path(), true, false).stdout).unwrap();
    assert_eq!(plain.matches("  note: ").count(), 2);
    // A refusal from an old emitter after the landing rests on two rules at once, the reading of
    // the outcome and the dating, and the line carries both notes, in that order.
    let (dir, store) = fixture(false);
    write_view(dir.path(), &view());
    append(
        &store,
        with_outcome(
            observation(CLAIM, "s", Some("fixture:0.0.0"), false, 101),
            Outcome::Refused,
        ),
        false,
    );
    let unit = value(run(dir.path(), true, true))["units"][0].clone();
    assert_eq!(unit["term"]["reading"], "stale-emitter");
    let notes: Vec<&str> = unit["notes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n.as_str().unwrap())
        .collect();
    assert_eq!(notes.len(), 2);
    assert!(notes[0].contains("refused 1"));
    assert!(notes[1].contains("made after the head landed"));
}

#[test]
fn claims_file_without_head_and_view_prefix_precedence() {
    let (dir, store) = fixture(false);
    append(
        &store,
        observation(CLAIM, "s", Some("fixture:0.0.0"), false, 101),
        false,
    );
    // An older record, from before claims existed: its subject is a verb, and it reads as its
    // own producer's unclassified claim.
    let mut old = observation("brit:status", "s", Some("fixture:0.0.0"), false, 102);
    old.source.producer = "brit".into();
    append(&store, old, false);
    let file = dir.path().join(".epr-meta/feedback-claims.json");
    std::fs::write(&file,json!({"claims":[],"cures":[cure(CLAIM,"9.0.0","cured"),cure("brit/unclassified","9.0.0","cured")]}).to_string()).unwrap();
    let no_view = value(run(dir.path(), false, true));
    for u in no_view["units"].as_array().unwrap() {
        assert_eq!(u["term"]["reading"], "cure-available");
        assert!(u["facts"]
            .as_array()
            .unwrap()
            .contains(&json!("unknownRelease")));
    }
    write_view(dir.path(), &view());
    let with_view = value(run(dir.path(), true, true));
    assert_eq!(with_view["units"][1]["term"]["reading"], "stale-emitter");
    assert_eq!(
        with_view["declarations"][0]["source"],
        file.to_str().unwrap()
    );
    assert_eq!(
        with_view["declarations"][1]["source"],
        dir.path().join("view.json").to_str().unwrap()
    );
    std::fs::write(
        file,
        json!({"claims":[],"cures":[],"unexpected":true}).to_string(),
    )
    .unwrap();
    let refused = value(run(dir.path(), false, true));
    assert!(refused["units"]
        .as_array()
        .unwrap()
        .iter()
        .all(|u| u["term"]["reading"] == "unrecorded"));
}

#[test]
fn unreadable_store_is_an_error_and_flags_are_scoped() {
    let (dir, _) = fixture(true);
    std::fs::create_dir_all(dir.path().join(".eprfs/status")).unwrap();
    std::fs::write(
        dir.path().join(".eprfs/status/feedback.jsonl"),
        b"not JSON\n",
    )
    .unwrap();
    let output = run(dir.path(), false, true);
    assert!(!output.status.success());
    assert!(!output.stderr.is_empty());
    for args in [
        vec!["list", "--readings"],
        vec!["triage", "--producer-view", "x"],
        vec!["triage", "--readings", "--response", "repair"],
        vec!["triage", "--readings", "--producer-view"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_epr"))
            .arg("feedback")
            .args(args)
            .current_dir(dir.path())
            .env("EPR_SESSION_LAZY", "1")
            .output()
            .unwrap();
        assert!(!output.status.success());
    }
    let help = Command::new(env!("CARGO_BIN_EXE_epr"))
        .args(["feedback", "--help"])
        .current_dir(dir.path())
        .env("EPR_SESSION_LAZY", "1")
        .output()
        .unwrap();
    assert!(help.status.success());
    assert!(String::from_utf8(help.stdout)
        .unwrap()
        .contains("triage --readings [--json] [--producer-view FILE]"));
}

#[test]
fn producer_view_denies_unknown_fields() {
    let (dir, _) = fixture(false);
    let mut v = view();
    v["unknown"] = json!(true);
    write_view(dir.path(), &v);
    let output = run(dir.path(), true, true);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("unknown field"));
}

fn corpus(name: &str) -> String {
    // gate-reads(eprfs-live-corpus): genesis/docs/superpowers/sprints/2026-11-27-feedback-contract/fc4
    let mut root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for _ in 0..3 {
        root = root
            .parent()
            .expect("manifest dir has three ancestors")
            .to_path_buf();
    }
    let path = root
        .join("genesis/docs/superpowers/sprints/2026-11-27-feedback-contract/fc4")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn version(value: &Value) -> String {
    if let Some(n) = value.as_u64() {
        format!("{n}.0.0")
    } else {
        value
            .as_str()
            .expect("life release number or version string")
            .into()
    }
}

// Strict fixture envelopes; figures are decoded but deliberately not computed or compared.
#[derive(Deserialize, Serialize)]
#[serde(untagged)]
pub enum LifeRelease {
    Number(u64),
    Text(String),
}

#[derive(Deserialize, Serialize)]
#[serde(
    tag = "type",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum LifeEvent {
    Fail {
        release: Option<LifeRelease>,
        participant: Option<String>,
        record: String,
        after_head: Option<bool>,
        new_session: Option<bool>,
        clears: Option<String>,
        id: Option<String>,
        day: Option<String>,
        bytes: Option<u64>,
        automatic: Option<bool>,
    },
    Pass {
        release: Option<LifeRelease>,
        participant: Option<String>,
        new_session: Option<bool>,
    },
    Release {
        release: LifeRelease,
        entries: Vec<(LifeRelease, String)>,
    },
    Commit {
        session: Option<u64>,
        record_id: Option<String>,
        commitment: Option<String>,
    },
    Close {
        records: Vec<String>,
        author: String,
    },
    Fulfil {
        commitment: String,
    },
    Reclaim {
        records: Vec<String>,
    },
    Known {
        value: bool,
    },
    Supersede,
    Horizon,
    Watch,
    Condition {
        name: String,
        holds: bool,
    },
    Retire {
        #[serde(
            default,
            deserialize_with = "ruling_when_present",
            skip_serializing_if = "Option::is_none"
        )]
        ruling: Option<LifeRuling>,
    },
}

/// A retire's ruling is `true` in the older lives and "person" in the newer ones; the model
/// reads either as "a ruling was made". Nothing else is one: `false`, `null` and any other
/// value are refused, and an event with no ruling has none.
#[derive(Serialize)]
#[serde(untagged)]
pub enum LifeRuling {
    Made(bool),
    By(LifeRuler),
}

impl<'de> Deserialize<'de> for LifeRuling {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match Value::deserialize(deserializer)? {
            Value::Bool(true) => Ok(Self::Made(true)),
            Value::String(who) if who == "person" => Ok(Self::By(LifeRuler::Person)),
            other => Err(serde::de::Error::custom(format!(
                "a retire's ruling is true or \"person\", not {other}"
            ))),
        }
    }
}

/// A ruling that is present must be one: `null` is not the same as leaving it out.
fn ruling_when_present<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<LifeRuling>, D::Error> {
    LifeRuling::deserialize(deserializer).map(Some)
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum LifeRuler {
    Person,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct LifeFigures {
    pub sessions: u64,
    pub first_day: String,
    pub last_day: String,
    pub dropped: Option<u64>,
    pub bytes: Option<u64>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LifeCitation {
    pub path: String,
    pub section: String,
    pub quote: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LifeRecord {
    pub session: u64,
    pub kind: String,
    pub participant: Option<String>,
    pub at: Option<u64>,
    pub id: Option<String>,
    pub commitment: Option<String>,
    pub closed: Option<bool>,
    pub authored: Option<bool>,
    pub fulfilled: Option<bool>,
    pub automatic: Option<bool>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LifeAggregate {
    pub cure: String,
    pub participant: Option<String>,
    pub at: u64,
    pub session: u64,
    pub stands_for: Option<Vec<String>>,
    pub count: Option<std::num::NonZeroU64>,
    pub dropped: Option<u64>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LifeNote {
    pub cure: Option<String>,
    pub at: u64,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LifeDeclaration {
    pub id: String,
    pub kind: String,
    pub release: LifeRelease,
    pub state: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LifeStock {
    pub tick: Option<u64>,
    pub current: Option<String>,
    pub records: Option<Vec<LifeRecord>>,
    pub aggregates: Option<Vec<LifeAggregate>>,
    pub notes: Option<Vec<LifeNote>>,
    pub declaration: Option<Vec<LifeDeclaration>>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LifeStep {
    pub event: LifeEvent,
    pub reading: Option<judge::Reading>,
    pub state: Option<String>,
    pub rule: String,
    pub stock: Option<LifeStock>,
    pub unchanged: Option<bool>,
    pub figures: Option<LifeFigures>,
    pub figures_source: Option<String>,
    pub figures_note: Option<String>,
    #[serde(default)]
    pub positions: Vec<String>,
    pub by: Option<String>,
    pub amends: Option<String>,
    pub cite: Option<Vec<LifeCitation>>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Life {
    pub name: String,
    pub about: Option<String>,
    pub steps: Vec<LifeStep>,
    pub decision10: Option<String>,
    pub closed_precedence: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LifeStockHeader {
    pub format: String,
    pub columns: Vec<String>,
    pub steps: usize,
    pub lives_steps: usize,
    pub extra_steps: usize,
    pub starts: BTreeMap<String, judge::Stock>,
    pub runs: Vec<LifeStockRun>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LifeStockRun {
    pub name: String,
    pub life: String,
    pub posture: bool,
    pub steps: usize,
    pub closed_precedence: judge::ClosedPrecedence,
    pub positions: Vec<String>,
}

fn lives() -> Vec<Value> {
    let raw = corpus("lives.json");
    let typed: Vec<Life> = serde_json::from_str(&raw).expect("strict lives");
    let generated = corpus("stock.generated.jsonl");
    let header: LifeStockHeader =
        serde_json::from_str(generated.lines().next().unwrap()).expect("strict stock header");
    assert_eq!(header.format, "feedback-stock-v1");
    assert_eq!(header.columns, ["run", "step", "stock", "facts", "reading"]);
    assert_eq!(
        (
            header.runs.len(),
            header.steps,
            header.lives_steps,
            header.extra_steps
        ),
        (178, 1_142, 1_088, 54)
    );
    // gate-reads(eprfs-live-corpus): genesis/docs/superpowers/sprints/2026-11-27-feedback-contract/fc11/undecided.json
    let register: Vec<Value> = serde_json::from_str(&corpus("../fc11/undecided.json")).unwrap();
    for run in &header.runs {
        for id in &run.positions {
            let entries: Vec<_> = register
                .iter()
                .filter(|e| e["id"].as_str() == Some(id.as_str()))
                .collect();
            assert_eq!(entries.len(), 1, "run position {id} exists exactly once");
            assert!(entries[0]["position"].is_object(), "{id} has a position");
        }
    }
    assert_eq!(typed.len(), 168);
    assert_eq!(typed.iter().map(|l| l.steps.len()).sum::<usize>(), 1_088);
    for life in &typed {
        if let Some(order) = &life.closed_precedence {
            serde_json::from_value::<judge::ClosedPrecedence>(json!(order)).unwrap();
        }
        for step in &life.steps {
            for id in &step.positions {
                let entries: Vec<_> = register
                    .iter()
                    .filter(|e| e["id"].as_str() == Some(id.as_str()))
                    .collect();
                assert_eq!(entries.len(), 1, "position {id} exists exactly once");
                assert!(entries[0]["position"].is_object(), "{id} has a position");
            }
        }
    }
    // Preserve absent keys for the historical replay and partial-stock assertions.
    serde_json::from_str(&raw).unwrap()
}

/// Test replay only: no fulfilment or retention integration is implied by these transitions.
fn replay_record_event(s: &mut judge::Stock, e: &Value) {
    let kind = e["type"].as_str().unwrap();
    if kind == "close" {
        let ids = e["records"].as_array().unwrap();
        let author = e["author"].as_str().unwrap();
        if author.is_empty()
            || ids.is_empty()
            || !ids.iter().all(|id| {
                let matches: Vec<_> = s
                    .records
                    .iter()
                    .filter(|r| id.as_str() == Some(r.record_id().as_str()))
                    .collect();
                matches.len() == 1
                    && matches[0].is_authored()
                    && matches[0].automatic != Some(true)
                    && matches[0].participant.as_deref() == Some(author)
            })
        {
            return;
        }
    }
    if kind == "commit" {
        let record = if let Some(id) = e["recordId"].as_str() {
            s.records.iter_mut().find(|r| r.record_id() == id)
        } else {
            let session = e["session"].as_u64().unwrap();
            let index = s
                .records
                .iter()
                .position(|r| r.session == session && r.kind == "covered")
                .or_else(|| s.records.iter().position(|r| r.session == session))
                .unwrap();
            s.records.get_mut(index)
        }
        .expect("named record");
        if record.kind == "tied" || (record.kind == "kept" && e["recordId"].is_null()) {
            return;
        }
        record.authored = record.is_authored();
        record.kind = "tied".into();
        record.commitment = Some(
            e["commitment"]
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| format!("session:{}", e["session"].as_u64().unwrap())),
        );
    }
    s.tick += 1;
    match kind {
        "fail" | "pass" => {
            if e["newSession"] != false {
                s.session += 1;
            }
            let release = if e["release"].is_null() {
                s.head.clone()
            } else {
                Some(serde_json::from_value(e["release"].clone()).unwrap())
            };
            let passed = kind == "pass";
            let covered_before = s.observations.iter().any(|o| {
                !o.passed && o.record.as_deref() == Some("covered") && o.session == s.session
            });
            let participant = e["participant"].as_str().map(str::to_owned);
            s.observations.push(judge::StockObservation {
                at: s.tick,
                session: s.session,
                release: release.clone(),
                participant: participant.clone(),
                record: e["record"].as_str().map(str::to_owned),
                passed,
                after_head: e["afterHead"] == true,
            });
            if !passed {
                if s.emitter.is_none() {
                    s.emitter = release;
                }
                if e["record"] == "kept" || !covered_before {
                    s.records.push(judge::StockRecord {
                        session: s.session,
                        kind: e["record"].as_str().unwrap().into(),
                        participant,
                        at: (e["record"] == "kept").then_some(s.tick),
                        measurement: None,
                        id: e["id"].as_str().map(str::to_owned),
                        commitment: None,
                        closed: false,
                        authored: false,
                        fulfilled: false,
                        automatic: e["automatic"].as_bool(),
                    });
                }
            }
        }
        "commit" => {}
        "close" => {
            for r in &mut s.records {
                if e["records"]
                    .as_array()
                    .unwrap()
                    .contains(&json!(r.record_id()))
                {
                    r.closed = true;
                }
            }
        }
        "fulfil" => {
            for r in &mut s.records {
                if r.kind == "tied" && r.commitment.as_deref() == e["commitment"].as_str() {
                    r.fulfilled = true;
                }
            }
        }
        "reclaim" => {
            // Only the partial-group record life is selected here. Whole-unit/watch
            // disappearance remains held and is checked as supplied stock in feedback_judge.
            s.records.retain(|r| {
                !e["records"]
                    .as_array()
                    .unwrap()
                    .contains(&json!(r.record_id()))
            });
            assert!(
                !s.records.is_empty(),
                "whole-unit reclamation is outside this replay"
            );
            assert!(s.aggregates.is_empty());
        }
        "release" => {
            let release: judge::Release = serde_json::from_value(e["release"].clone()).unwrap();
            s.declaration = e["entries"]
                .as_array()
                .unwrap()
                .iter()
                .map(|entry| judge::StockDeclaration {
                    id: format!(
                        "release:{}",
                        entry[0]
                            .as_str()
                            .map(str::to_owned)
                            .unwrap_or_else(|| entry[0].to_string())
                    ),
                    kind: "release".into(),
                    release: serde_json::from_value(entry[0].clone()).unwrap(),
                    state: entry[1].as_str().unwrap().into(),
                })
                .filter(|entry| entry.release.compare(&release).is_le())
                .collect();
            s.head = Some(release);
            s.landed = s.tick;
        }
        "known" => s.known = e["value"].as_bool().unwrap(),
        "supersede" => s.superseded = true,
        other => panic!("unselected event {other}"),
    }
}

struct LifeStore {
    dir: tempfile::TempDir,
    store: FeedbackStore,
    view: Value,
    session: u64,
    records: BTreeMap<u64, Cid>,
    named_records: BTreeMap<String, Cid>,
    commitments: BTreeMap<Cid, Cid>,
    model: judge::Stock,
    retained: judge::Stock,
    emitter: Option<String>,
    unknown: bool,
    landing: i64,
}

impl LifeStore {
    fn new() -> Self {
        let (dir, store) = fixture(false);
        let mut v = view();
        // Before the first release event, an empty declaration and an earliest synthetic
        // head affect no reading. All such observations precede the first real landing.
        v["head"] = json!("0.0.0-0");
        v["landedAt"] = json!(date(0));
        v["knownReleases"] = json!({});
        let generated = corpus("stock.generated.jsonl");
        let header: Value = serde_json::from_str(generated.lines().next().unwrap()).unwrap();
        let model: judge::Stock = serde_json::from_value(header["starts"]["true"].clone()).unwrap();
        Self {
            retained: model.clone(),
            model,
            named_records: BTreeMap::new(),
            commitments: BTreeMap::new(),
            dir,
            store,
            view: v,
            session: 0,
            records: BTreeMap::new(),
            emitter: None,
            unknown: false,
            landing: 0,
        }
    }

    fn step(&mut self, event: &Value, step: usize) -> Value {
        replay_record_event(&mut self.model, event);
        if !["fulfil", "reclaim"].contains(&event["type"].as_str().unwrap()) {
            replay_record_event(&mut self.retained, event);
        }
        match event["type"].as_str().unwrap() {
            "fail" | "pass" => {
                if event["newSession"] != false {
                    self.session += 1;
                }
                let release = if event["release"].is_null() {
                    self.view["head"].as_str().unwrap().to_owned()
                } else {
                    version(&event["release"])
                };
                let emitter = format!("fixture:{release}");
                let passed = event["type"] == "pass";
                if !passed && self.emitter.is_none() {
                    self.emitter = Some(emitter.clone());
                }
                if !(self.unknown && self.emitter.as_ref() == Some(&emitter)) {
                    self.view["knownReleases"][&emitter] = json!(release);
                }
                // One clock: release at step n lands at n*100, so records between releases
                // fit strictly between their landings. A late arrival after the current
                // release is dated before it unless afterHead is explicitly true.
                // mutation-b-failure-before-head step 1 is flagged afterHead but has no
                // release yet: it is dated before the future head and remains open.
                let at = if self.landing == 0 || event["afterHead"] == true {
                    step as i64 * 100 + 1
                } else {
                    self.landing - 1
                };
                let mut o = observation(
                    CLAIM,
                    &format!("s{}", self.session),
                    Some(&emitter),
                    passed,
                    at,
                );
                o.source.item = format!("step-{step}");
                o.participant = event["participant"].as_str().map(str::to_owned);
                let id = append(&self.store, o, event["record"] == "kept");
                self.records.entry(self.session).or_insert(id);
                if !passed {
                    let name = event["id"]
                        .as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| format!("session:{}", self.session));
                    self.named_records.entry(name).or_insert(id);
                }
            }
            "release" => {
                self.landing = step as i64 * 100;
                self.view["head"] = json!(version(&event["release"]));
                self.view["landedAt"] = json!(date(self.landing));
                self.view["declaration"]["cures"] = Value::Array(
                    event["entries"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|e| cure(CLAIM, &version(&e[0]), e[1].as_str().unwrap()))
                        .collect(),
                );
            }
            "commit" => {
                let occurrence = if let Some(id) = event["recordId"].as_str() {
                    *self.named_records.get(id).expect("named occurrence")
                } else {
                    let session = event["session"].as_u64().unwrap();
                    // Legacy session-only commits do not tie a kept-only record.
                    if self
                        .model
                        .records
                        .iter()
                        .any(|r| r.session == session && r.kind == "kept")
                        && !self
                            .model
                            .records
                            .iter()
                            .any(|r| r.session == session && r.kind == "tied")
                    {
                        return self.checked_output(step);
                    }
                    *self
                        .records
                        .get(&session)
                        .expect("named session occurrence")
                };
                let name = event["commitment"]
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("session:{}", event["session"].as_u64().unwrap()));
                let commitment = atom_cid(&name).unwrap();
                let result = self.store.append(
                    Feedback::CommitmentLink {
                        occurrence,
                        commitment,
                    },
                    true,
                );
                if self
                    .commitments
                    .get(&occurrence)
                    .is_some_and(|old| *old != commitment)
                {
                    assert!(result.is_err(), "a different second commitment is refused");
                } else {
                    result.unwrap();
                    self.commitments.insert(occurrence, commitment);
                }
            }
            "close" => {
                let occurrences: Vec<_> = event["records"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|id| {
                        *self
                            .named_records
                            .get(id.as_str().unwrap())
                            .expect("named report")
                    })
                    .collect();
                self.store
                    .append(
                        Feedback::Interpretation {
                            occurrences,
                            author: event["author"].as_str().unwrap().into(),
                            at: date(step as i64 * 100 + 2),
                            summary: "fixture author closure".into(),
                            objective: Some("close".into()),
                        },
                        true,
                    )
                    .unwrap();
            }
            "fulfil" | "reclaim" => {} // Test stock only; the real store has no fulfilment reader.
            "known" => {
                self.unknown = event["value"] == false;
                if let Some(emitter) = &self.emitter {
                    if self.unknown {
                        self.view["knownReleases"]
                            .as_object_mut()
                            .unwrap()
                            .remove(emitter);
                    } else {
                        self.view["knownReleases"][emitter] =
                            json!(emitter.strip_prefix("fixture:").unwrap());
                    }
                }
            }
            "supersede" => {
                self.view["declaration"]["claims"] =
                    json!([declared_claim("fixture/replacement", json!([CLAIM]))]);
            }
            other => panic!("unselected event {other}"),
        }
        self.checked_output(step)
    }

    fn checked_output(&self, step: usize) -> Value {
        write_view(self.dir.path(), &self.view);
        let output = value(run(self.dir.path(), true, true));
        let actual = output["units"]
            .as_array()
            .unwrap()
            .first()
            .map_or(Value::Null, |u| u["term"]["reading"].clone());
        let expected = judge::read(&judge::facts(&self.retained));
        assert_eq!(
            actual,
            serde_json::to_value(expected).unwrap(),
            "binary reads unreleased retained stock at step {step}"
        );
        output
    }
}

#[test]
fn live_corpus_twenty_record_lives_through_the_binary() {
    let lives = lives();
    let selected: Vec<_> = lives
        .iter()
        .filter(|l| {
            !l["steps"].as_array().unwrap().iter().any(|s| {
                ["retire", "condition", "horizon", "watch"]
                    .contains(&s["event"]["type"].as_str().unwrap())
            })
        })
        .collect();
    assert_eq!(selected.len(), 40);
    assert_eq!(
        selected
            .iter()
            .map(|l| l["steps"].as_array().unwrap().len())
            .sum::<usize>(),
        136
    );
    let generated = corpus("stock.generated.jsonl");
    let mut lines = generated.lines();
    let header: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    let stocks: Vec<Value> = lines
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let mut disagreements = vec![];
    let mut unverified_postures = vec![];
    let mut machine_lives = 0;
    let mut checked = 0;
    for life in selected {
        let name = life["name"].as_str().unwrap();
        let steps = life["steps"].as_array().unwrap();
        let machine = life["decision10"] == "machine-may-close";
        if machine {
            machine_lives += 1;
        }
        // Four machine-posture lives have default twins in generated stock. Match EVENTS,
        // not a guessed name suffix; assert identical events before borrowing the oracle.
        let default_run = if machine {
            header["runs"].as_array().unwrap().iter().position(|r| {
                r["posture"] == true
                    && lives.iter().any(|candidate| {
                        candidate["name"] == r["life"]
                            && candidate["steps"]
                                .as_array()
                                .unwrap()
                                .iter()
                                .map(|s| &s["event"])
                                .eq(steps.iter().map(|s| &s["event"]))
                    })
            })
        } else {
            None
        };
        let mut fixture = LifeStore::new();
        // position: closed-precedence
        fixture.model.closed_precedence = serde_json::from_value(
            life.get("closedPrecedence")
                .cloned()
                .unwrap_or_else(|| json!("counter-evidence-first")),
        )
        .unwrap();
        for (index, step) in steps.iter().enumerate() {
            let before = format!("{:?}", fixture.model);
            let output = fixture.step(&step["event"], index + 1);
            if step["unchanged"] == true {
                assert_eq!(
                    format!("{:?}", fixture.model),
                    before,
                    "{name}: unchanged act"
                );
            }
            if let Some(stock) = step["stock"].as_object() {
                for (key, expected) in stock {
                    let actual = match key.as_str() {
                        "declaration" => { assert!(fixture.model.declaration.is_empty()); json!([]) },
                        "records" => Value::Array(fixture.model.records.iter().map(|r| {
                            let mut v = json!({"session":r.session,"kind":r.kind,"participant":r.participant});
                            if let Some(at) = r.at { v["at"] = json!(at); }
                            if let Some(id) = &r.id { v["id"] = json!(id); }
                            if let Some(commitment) = &r.commitment { v["commitment"] = json!(commitment); }
                            if r.authored { v["authored"] = json!(true); }
                            if r.closed { v["closed"] = json!(true); }
                            if r.fulfilled { v["fulfilled"] = json!(true); }
                            v
                        }).collect()),
                        other => panic!("unhandled selected stock assertion {other}"),
                    };
                    assert_eq!(&actual, expected, "{name}: stock {key}");
                }
            }
            let expected = if machine {
                default_run
                    .and_then(|run| {
                        stocks.iter().find(|row| {
                            row[0].as_u64() == Some(run as u64)
                                && row[1].as_u64() == Some((index + 1) as u64)
                        })
                    })
                    .map(|row| &row[4])
            } else {
                Some(&step["reading"])
            };
            let Some(expected) = expected else {
                unverified_postures.push(format!(
                    "{name} step {}: no generated default run; command success only",
                    index + 1
                ));
                continue;
            };
            checked += 1;
            let units = output["units"].as_array().unwrap();
            // The binary always uses the default order and unreleased ties; step() checks
            // that independently. This comparison covers the life, including its test-only acts.
            let facts = judge::facts(&fixture.model);
            let actual = serde_json::to_value(judge::read_with_precedence(
                &facts,
                fixture.model.closed_precedence,
            ))
            .unwrap();
            if !machine {
                assert_eq!(
                    serde_json::to_value(judge::summary_state(
                        judge::read_with_precedence(&facts, fixture.model.closed_precedence),
                        &facts
                    ))
                    .unwrap(),
                    step["state"],
                    "{name} step {}: summary",
                    index + 1
                );
            }
            if output["notJudged"] != json!([])
                || &actual != expected
                || units.len()
                    != usize::from(judge::read(&judge::facts(&fixture.retained)).is_some())
            {
                disagreements.push(format!(
                    "{name} step {}: rule mapping {actual}, life/default {expected}; not judged {}",
                    index + 1,
                    output["notJudged"]
                ));
            }
        }
    }
    assert_eq!(machine_lives, 4);
    // Do not paper over a future mapping disagreement: collect all steps, then fail honestly.
    // Inspection of the selected current lives found no differing reading under R-a..R-g.
    assert!(disagreements.is_empty(), "{}", disagreements.join("\n"));
    // A step with nothing to check it against is a failure, not a pass.
    assert!(
        unverified_postures.is_empty(),
        "{}",
        unverified_postures.join("\n")
    );
    assert_eq!(
        checked, 136,
        "every selected step is checked; binary and model boundaries are separate"
    );
}

#[test]
fn live_corpus_every_emitted_term_matches_the_draft_schema() {
    let schema: Value = serde_json::from_str(&corpus("term-reading.draft.schema.json")).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    let closed: Value =
        serde_json::from_str(&corpus("fixtures/accepted/reading/closed.json")).unwrap();
    assert!(validator.is_valid(&closed));
    let lives = lives();
    let mut checked = 0;
    for life in lives.iter().filter(|l| {
        !l["steps"].as_array().unwrap().iter().any(|s| {
            ["retire", "condition", "horizon", "watch"]
                .contains(&s["event"]["type"].as_str().unwrap())
        })
    }) {
        let mut fixture = LifeStore::new();
        for (i, step) in life["steps"].as_array().unwrap().iter().enumerate() {
            let output = fixture.step(&step["event"], i + 1);
            for unit in output["units"].as_array().unwrap() {
                let errors: Vec<_> = validator
                    .iter_errors(&unit["term"])
                    .map(|e| e.to_string())
                    .collect();
                assert!(
                    errors.is_empty(),
                    "{} step {}: {errors:?}",
                    life["name"],
                    i + 1
                );
                assert_eq!(unit["term"].as_object().unwrap().len(), 3);
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 130); // 136 steps minus six steps without a failed unit.
}

#[test]
fn passes_before_failure_and_commitment_session_selection_are_preserved() {
    let (dir, store) = fixture(false);
    let mut v = view();
    v["declaration"]["cures"] = json!([cure(CLAIM, "1.0.0", "cured")]);
    write_view(dir.path(), &v);
    // A preceding pass is part of the unit and its session, even though its emitter
    // does not name the unit. Linking it later must find that session's failure record.
    let pass = append(
        &store,
        observation(CLAIM, "s", Some("fixture:1.0.0"), true, 1),
        false,
    );
    assert_eq!(value(run(dir.path(), true, true))["units"], json!([]));
    append(
        &store,
        observation(CLAIM, "s", Some("fixture:0.0.0"), false, 2),
        false,
    );
    assert_eq!(reading(dir.path()), "cure-available");
    store
        .append(
            Feedback::CommitmentLink {
                occurrence: pass,
                commitment: atom_cid(&"session-commitment").unwrap(),
            },
            true,
        )
        .unwrap();
    // A commit turns the first covered record into kept; another covered failure in
    // that session does not create a replacement covered record (coveredBefore).
    append(
        &store,
        observation(CLAIM, "s", Some("fixture:0.0.0"), false, 3),
        false,
    );
    let result = value(run(dir.path(), true, true));
    assert_eq!(result["units"][0]["term"]["emitter"], "fixture:0.0.0");
    assert_eq!(result["units"][0]["term"]["reading"], "open");
    let facts = result["units"][0]["facts"].as_array().unwrap();
    assert!(facts.contains(&json!("keptRecordHolds")));
    assert!(!facts.contains(&json!("coveredRecords")));
}

#[test]
fn invalid_known_release_is_a_not_judged_unit() {
    let (dir, store) = fixture(false);
    let mut v = view();
    v["knownReleases"]["fixture:bad"] = json!("not-a-release");
    write_view(dir.path(), &v);
    append(
        &store,
        observation(CLAIM, "s", Some("fixture:bad"), false, 1),
        false,
    );
    let result = value(run(dir.path(), true, true));
    assert_eq!(result["units"], json!([]));
    assert_eq!(result["notJudged"][0]["records"], 1);
    assert!(result["notJudged"][0]["reason"]
        .as_str()
        .unwrap()
        .contains("release needs three numeric core identifiers"));
}

#[test]
fn life_reader_refuses_unknown_keys_and_events() {
    let raw: Vec<Value> = serde_json::from_str(&corpus("lives.json")).unwrap();
    let mut life = raw[0].clone();
    life["steps"][0]["surprise"] = json!(true);
    assert!(serde_json::from_value::<Life>(life).is_err());
    let mut life = raw[0].clone();
    life["steps"][0]["event"]["type"] = json!("send");
    assert!(serde_json::from_value::<Life>(life).is_err());
    let mut life = raw[0].clone();
    life["steps"][0]["event"]["surprise"] = json!(true);
    assert!(serde_json::from_value::<Life>(life).is_err());
}

#[test]
fn a_retire_ruling_is_true_or_person_and_nothing_else() {
    for accepted in [
        json!({"type": "retire"}),
        json!({"type": "retire", "ruling": true}),
        json!({"type": "retire", "ruling": "person"}),
    ] {
        assert!(
            serde_json::from_value::<LifeEvent>(accepted.clone()).is_ok(),
            "{accepted}"
        );
    }
    for refused in [
        json!(false),
        json!(null),
        json!("steward"),
        json!(""),
        json!(1),
    ] {
        let event = json!({"type": "retire", "ruling": refused});
        assert!(
            serde_json::from_value::<LifeEvent>(event.clone()).is_err(),
            "{event}"
        );
    }
}

#[test]
fn closing_is_atomic_across_claims_and_links_target_exact_reports() {
    let (dir, store) = fixture(false);
    write_view(dir.path(), &view());
    let a = append(
        &store,
        observation(CLAIM, "same", Some("fixture:0.0.0"), false, 1),
        true,
    );
    let b = append(
        &store,
        observation(CLAIM, "same", Some("fixture:0.0.0"), false, 2),
        true,
    );
    let mut other = observation("fixture/other", "same", Some("fixture:0.0.0"), false, 3);
    other.participant = Some("q".into());
    let c = append(&store, other, true);
    let close = |ids, at| Feedback::Interpretation {
        occurrences: ids,
        author: "p".into(),
        at: date(at),
        summary: "author closure".into(),
        objective: Some("close".into()),
    };
    store.append(close(vec![a, c], 4), true).unwrap();
    let result = value(run(dir.path(), true, true));
    assert!(result["units"]
        .as_array()
        .unwrap()
        .iter()
        .all(|u| u["term"]["reading"] == "open"));
    assert!(result["units"]
        .as_array()
        .unwrap()
        .iter()
        .all(|u| u["notes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n.as_str().unwrap().contains("closing interpretation"))));
    store
        .append(
            Feedback::CommitmentLink {
                occurrence: b,
                commitment: atom_cid(&"K").unwrap(),
            },
            true,
        )
        .unwrap();
    store.append(close(vec![a, b], 5), true).unwrap();
    let before = bytes(dir.path());
    let result = value(run(dir.path(), true, true));
    assert_eq!(bytes(dir.path()), before);
    let unit = result["units"]
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["term"]["claim"] == CLAIM)
        .unwrap();
    assert_eq!(
        unit["term"]["reading"], "open",
        "closing both reports leaves B's tie active"
    );
    assert!(unit["notes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n.as_str().unwrap().contains("no fulfilment reader")));
    assert_eq!(result["tally"]["occurrences"], 3);
}

#[test]
fn explicit_link_does_not_take_a_different_covered_record_in_the_session() {
    let (dir, store) = fixture(false);
    write_view(dir.path(), &view());
    append(
        &store,
        observation(CLAIM, "same", Some("fixture:0.0.0"), false, 1),
        false,
    );
    let authored = append(
        &store,
        observation(CLAIM, "same", Some("fixture:0.0.0"), false, 2),
        true,
    );
    store
        .append(
            Feedback::CommitmentLink {
                occurrence: authored,
                commitment: atom_cid(&"K").unwrap(),
            },
            true,
        )
        .unwrap();
    let result = value(run(dir.path(), true, true));
    let facts = result["units"][0]["facts"].as_array().unwrap();
    assert!(
        facts.contains(&json!("coveredRecords")),
        "the other record stays covered"
    );
    assert!(facts.contains(&json!("keptRecordHolds")));
}
