//! Contract checks against the model's own FC4 cases, without copied fixtures.

use elohim_epr_cli::feedback::judge::{self, Facts, Reading};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;

fn corpus(name: &str) -> Value {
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
    let bytes = fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    serde_json::from_slice(&bytes).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    name: String,
    facts: Facts,
    expect: Option<Reading>,
    #[serde(rename = "because")]
    _because: String,
    #[serde(rename = "sequence")]
    _sequence: Option<String>,
    #[serde(rename = "step")]
    _step: Option<usize>,
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum State {
    Fixed(String),
    WithNote {
        #[serde(rename = "untilNoteWritten")]
        until_note_written: String,
        then: String,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Mapping {
    state: Option<State>,
    #[serde(rename = "unknownEmitterState")]
    unknown_emitter_state: Option<String>,
    #[serde(rename = "shownAs")]
    _shown_as: String,
    #[serde(rename = "rule")]
    _rule: String,
}

fn mapping() -> BTreeMap<String, Mapping> {
    let input = corpus("reading-to-state.json");
    let entries = input
        .as_object()
        .expect("reading mappings must be an object");
    entries
        .iter()
        .map(|(name, raw)| {
            let entry = serde_json::from_value(raw.clone())
                .unwrap_or_else(|error| panic!("reading {name}: {error}"));
            (name.clone(), entry)
        })
        .collect()
}

fn expected_state<'a>(entry: &'a Mapping, facts: &Facts) -> Option<&'a str> {
    if facts.unknown_release {
        return entry.unknown_emitter_state.as_deref();
    }
    match &entry.state {
        None => None,
        Some(State::Fixed(state)) => Some(state.as_str()),
        Some(State::WithNote {
            until_note_written,
            then,
        }) => Some(if facts.note {
            then.as_str()
        } else {
            until_note_written.as_str()
        }),
    }
}

#[test]
fn live_corpus_precedence_cases() {
    let input = corpus("precedence-cases.json");
    let cases = input.as_array().expect("precedence cases must be an array");
    let states = mapping();
    let mut seen = BTreeSet::new();
    let mut ran = 0;
    assert_eq!(cases.len(), 78, "all precedence cases");
    for raw in cases {
        let name = raw
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("<unnamed>");
        let case: Case = serde_json::from_value(raw.clone())
            .unwrap_or_else(|error| panic!("case {name}: {error}"));
        assert!(
            seen.insert(case.name.clone()),
            "case {name}: duplicate name"
        );
        let actual = judge::read(&case.facts);
        assert_eq!(actual, case.expect, "case {name}: reading");
        let expected = case.expect.and_then(|reading| {
            let key = serde_json::to_value(reading).expect("reading serializes");
            let key = key.as_str().expect("reading is a string");
            let entry = states
                .get(key)
                .unwrap_or_else(|| panic!("case {name}: no mapping for {key}"));
            expected_state(entry, &case.facts)
        });
        assert_eq!(
            judge::summary_state(actual, &case.facts),
            expected,
            "case {name}: summary state"
        );
        ran += 1;
    }
    assert_eq!(ran, cases.len(), "every precedence case must run");
}

#[test]
fn live_corpus_reading_to_state() {
    let states = mapping();
    assert!(!states.is_empty(), "reading mappings must not be empty");
    assert_eq!(states.len(), 10, "mapping must cover all ten readings");
    let mut ran = 0;
    for (name, entry) in &states {
        let reading: Reading = serde_json::from_value(Value::String(name.clone()))
            .unwrap_or_else(|error| panic!("reading {name}: {error}"));
        assert!(
            entry.unknown_emitter_state.is_none(),
            "reading {name}: unknown emitter sends nothing"
        );
        for note in [false, true] {
            for unknown_release in [false, true] {
                let facts = Facts {
                    note,
                    unknown_release,
                    ..Facts::default()
                };
                assert_eq!(
                    judge::summary_state(Some(reading), &facts),
                    expected_state(entry, &facts),
                    "reading {name}: note={note}, unknownRelease={unknown_release}"
                );
                assert_eq!(
                    judge::summary_state(None, &facts),
                    None,
                    "no reading sends nothing"
                );
            }
        }
        ran += 1;
    }
    assert_eq!(ran, states.len(), "every reading mapping must run");
}

#[test]
fn no_failure_and_reading_names() {
    assert_eq!(judge::read(&Facts::default()), None);
    for (reading, name) in [
        (Reading::Reopened, "reopened"),
        (Reading::StaleEmitter, "stale-emitter"),
        (Reading::CureAvailable, "cure-available"),
        (Reading::OnWatch, "on-watch"),
        (Reading::Retired, "retired"),
        (Reading::Closed, "closed"),
        (Reading::Superseded, "superseded"),
        (Reading::ReviewDue, "review-due"),
        (Reading::Unrecorded, "unrecorded"),
        (Reading::Open, "open"),
    ] {
        assert_eq!(
            serde_json::to_value(reading).expect("reading serializes"),
            Value::String(name.into())
        );
    }
    assert!(serde_json::from_str::<Facts>(r#"{"unknownFact":true}"#).is_err());
    assert!(serde_json::from_str::<Facts>(r#"{"failed":1}"#).is_err());
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StockHeader {
    format: String,
    columns: Vec<String>,
    steps: usize,
    lives_steps: usize,
    extra_steps: usize,
    starts: BTreeMap<String, Value>,
    runs: Vec<StockRun>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StockRun {
    name: String,
    life: String,
    posture: bool,
    closed_precedence: judge::ClosedPrecedence,
    positions: Vec<String>,
    steps: usize,
}

#[test]
fn live_corpus_stock_facts_and_readings() {
    // gate-reads(eprfs-live-corpus): genesis/docs/superpowers/sprints/2026-11-27-feedback-contract/fc4
    let mut root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for _ in 0..3 {
        root = root
            .parent()
            .expect("manifest dir has three ancestors")
            .to_path_buf();
    }
    let path = root.join(
        "genesis/docs/superpowers/sprints/2026-11-27-feedback-contract/fc4/stock.generated.jsonl",
    );
    let input = fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("run <header> step 0: {}: {error}", path.display()));
    let mut lines = input.lines();
    let header: StockHeader =
        serde_json::from_str(lines.next().expect("run <header> step 0: missing header"))
            .unwrap_or_else(|error| panic!("run <header> step 0: {error}"));
    assert_eq!(
        header.format, "feedback-stock-v1",
        "run <header> step 0: format"
    );
    assert_eq!(
        header.columns,
        ["run", "step", "stock", "facts", "reading"],
        "run <header> step 0: columns"
    );
    assert_eq!(
        header.steps,
        header.lives_steps + header.extra_steps,
        "run <header> step 0: counts"
    );
    assert_eq!(header.starts.len(), 2, "run <header> step 0: both starts");
    assert_eq!(header.runs.len(), 178);
    assert_eq!(header.lives_steps, 1_088);
    assert_eq!(header.extra_steps, 54);
    assert_eq!(header.steps, 1_142);
    // gate-reads(eprfs-live-corpus): genesis/docs/superpowers/sprints/2026-11-27-feedback-contract/fc11/undecided.json
    let positions = corpus("../fc11/undecided.json");
    let mut states: Vec<Value> = header
        .runs
        .iter()
        .map(|run| {
            assert!(
                !run.name.is_empty() && !run.life.is_empty(),
                "run {} step 0: missing identity",
                run.name
            );
            for id in &run.positions {
                let entries: Vec<_> = positions
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|entry| entry["id"].as_str() == Some(id.as_str()))
                    .collect();
                assert_eq!(entries.len(), 1, "position {id} exists exactly once");
                assert!(entries[0]["position"].is_object(), "{id} has a position");
            }
            let start = header
                .starts
                .get(&run.posture.to_string())
                .unwrap_or_else(|| panic!("run {} step 0: missing start", run.name));
            let stock: judge::Stock = serde_json::from_value(start.clone())
                .unwrap_or_else(|error| panic!("run {} step 0: {error}", run.name));
            assert_eq!(
                stock.kept_report_holds_open, run.posture,
                "run {} step 0: posture",
                run.name
            );
            let mut start = start.clone();
            // position: closed-precedence
            // The generator supplies per-run posture separately from the shared starts.
            start["closedPrecedence"] = serde_json::json!(match run.closed_precedence {
                judge::ClosedPrecedence::CounterEvidenceFirst => "counter-evidence-first",
                judge::ClosedPrecedence::CloseFirst => "close-first",
            });
            start
        })
        .collect();
    let mut counts = vec![0; header.runs.len()];
    let mut ran = 0;
    for (index, line) in lines.enumerate() {
        let raw: Value = serde_json::from_str(line).unwrap_or_else(|error| {
            panic!(
                "run <unparseable> step <unparseable>, line {}: {error}: {line}",
                index + 2
            )
        });
        let run_hint = raw
            .get(0)
            .and_then(Value::as_u64)
            .and_then(|i| usize::try_from(i).ok())
            .and_then(|i| header.runs.get(i))
            .map_or("<invalid run>", |r| r.name.as_str());
        let step_hint = raw.get(1).unwrap_or(&Value::Null);
        let (run, step, delta, true_facts, expected_reading): (
            usize,
            usize,
            BTreeMap<String, Value>,
            Vec<String>,
            Option<Reading>,
        ) = serde_json::from_value(raw.clone())
            .unwrap_or_else(|error| panic!("run {run_hint} step {step_hint}: {error}"));
        let description = header
            .runs
            .get(run)
            .unwrap_or_else(|| panic!("run {run} step {step}: undeclared run"));
        let label = format!("run {} step {step}", description.name);
        assert_eq!(step, counts[run] + 1, "{label}: sequence");
        let state = states[run]
            .as_object_mut()
            .unwrap_or_else(|| panic!("{label}: start is not an object"));
        for (key, value) in delta {
            assert!(state.contains_key(&key), "{label}: unknown stock key {key}");
            state.insert(key, value); // Whole top-level replacement, including arrays/nulls.
        }
        let stock: judge::Stock = serde_json::from_value(states[run].clone())
            .unwrap_or_else(|error| panic!("{label}: stock: {error}"));
        let mut expected = serde_json::Map::new();
        for name in true_facts {
            assert!(
                expected.insert(name.clone(), Value::Bool(true)).is_none(),
                "{label}: duplicate fact {name}"
            );
        }
        let expected: Facts = serde_json::from_value(Value::Object(expected))
            .unwrap_or_else(|error| panic!("{label}: facts: {error}"));
        let actual = judge::facts(&stock);
        assert_eq!(actual, expected, "{label}: facts");
        assert_eq!(
            judge::read_with_precedence(&actual, stock.closed_precedence),
            expected_reading,
            "{label}: reading"
        );
        counts[run] += 1;
        ran += 1;
    }
    for (run, count) in header.runs.iter().zip(counts) {
        assert_eq!(count, run.steps, "run {} step {count}: run count", run.name);
    }
    assert!(ran > 0, "run <all> step {ran}: no steps ran");
    assert_eq!(ran, header.steps, "run <all> step {ran}: total count");
}

#[test]
fn live_corpus_all_fact_combinations() {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Table {
        facts: Vec<String>,
        readings: Vec<Option<Reading>>,
        no_reading: String,
        codes: String,
    }
    let table: Table = serde_json::from_value(corpus("read-table.generated.json"))
        .expect("reading table must deserialize");
    let known = serde_json::to_value(Facts::default()).expect("facts serialize");
    let known: BTreeSet<_> = known.as_object().expect("facts object").keys().collect();
    let names: BTreeSet<_> = table.facts.iter().collect();
    assert_eq!(table.facts.len(), 17, "exactly seventeen fact names");
    assert_eq!(names.len(), 17, "no duplicate fact names");
    assert_eq!(names, known, "all and only the known facts");
    assert_eq!(table.readings.len(), 11, "ten readings and no reading");
    assert_eq!(table.no_reading, "0");
    assert_eq!(table.readings[0], None);
    assert_eq!(table.codes.len(), 131_072);
    assert_eq!(
        table
            .codes
            .chars()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<String>(),
        "0123456789a"
    );
    let mut ran = 0;
    for (index, code) in table.codes.bytes().enumerate() {
        let mut object = serde_json::Map::new();
        let mut true_facts = Vec::new();
        for (bit, name) in table.facts.iter().enumerate() {
            let value = index & (1 << bit) != 0;
            if value {
                true_facts.push(name.as_str());
            }
            object.insert(name.clone(), Value::Bool(value));
        }
        let facts: Facts = serde_json::from_value(Value::Object(object))
            .unwrap_or_else(|error| panic!("index {index}, true facts {true_facts:?}: {error}"));
        assert!(
            code.is_ascii_digit() || code.is_ascii_lowercase(),
            "index {index}: invalid code {code}"
        );
        let digit = char::from(code).to_digit(36).expect("base-36 code") as usize;
        let expected = table
            .readings
            .get(digit)
            .unwrap_or_else(|| panic!("index {index}: unknown code {code}"));
        assert_eq!(
            judge::read(&facts),
            *expected,
            "index {index}, true facts {true_facts:?}"
        );
        ran += 1;
    }
    assert_eq!(ran, 131_072, "every combination ran");
}

#[test]
fn live_corpus_release_order() {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Refusal {
        value: Value,
        throws: BTreeMap<String, String>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Table {
        refusal_probe: String,
        values: Vec<Value>,
        signs: Vec<Vec<i8>>,
        model_only: Vec<Value>,
        refused: Vec<Refusal>,
    }
    let table: Table = serde_json::from_value(corpus("release-order.generated.json"))
        .expect("release table must deserialize");
    assert_eq!(table.refusal_probe, "compareRelease(value, value)");
    assert!(!table.values.is_empty());
    assert!(!table.refused.is_empty());
    assert_eq!(table.signs.len(), table.values.len());
    let mut differences = Vec::new();
    let releases: Vec<Option<judge::Release>> = table
        .values
        .iter()
        .enumerate()
        .map(
            |(index, value)| match serde_json::from_value(value.clone()) {
                Ok(release) => Some(release),
                Err(error) => {
                    differences.push(format!(
                        "value {index} {value}: model accepts, Rust refuses: {error}"
                    ));
                    None
                }
            },
        )
        .collect();
    let mut pairs = 0;
    for (i, row) in table.signs.iter().enumerate() {
        assert_eq!(row.len(), releases.len(), "row {i}: every ordered pair");
        for (j, expected) in row.iter().enumerate() {
            assert!((-1..=1).contains(expected), "pair ({i}, {j}): sign");
            if let (Some(a), Some(b)) = (&releases[i], &releases[j]) {
                let actual = match a.compare(b) {
                    std::cmp::Ordering::Less => -1,
                    std::cmp::Ordering::Equal => 0,
                    std::cmp::Ordering::Greater => 1,
                };
                if actual != *expected {
                    differences.push(format!(
                        "pair ({i}, {j}) {} vs {}: model {expected}, Rust {actual}",
                        table.values[i], table.values[j]
                    ));
                }
            }
            pairs += 1;
        }
    }
    assert_eq!(pairs, table.values.len() * table.values.len());
    // The model's comparison does not check what it is given; a release here is a whole number
    // or MAJOR.MINOR.PATCH with optional pre-release and build parts, and anything else is
    // refused on purpose.
    assert!(!table.model_only.is_empty());
    for value in &table.model_only {
        if serde_json::from_value::<judge::Release>(value.clone()).is_ok() {
            differences.push(format!(
                "{value}: outside the release grammar, and Rust accepts it"
            ));
        }
    }
    for refusal in &table.refused {
        assert!(refusal.throws.contains_key("name"));
        assert!(refusal.throws.contains_key("message"));
        if serde_json::from_value::<judge::Release>(refusal.value.clone()).is_ok() {
            differences.push(format!(
                "{}: model throws {:?}, Rust accepts",
                refusal.value, refusal.throws
            ));
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn author_and_commitment_holds_release_independently() {
    // gate-reads(eprfs-live-corpus): genesis/docs/superpowers/sprints/2026-11-27-feedback-contract/fc4
    let mut root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for _ in 0..3 {
        root = root.parent().unwrap().to_path_buf();
    }
    let input = fs::read_to_string(root.join(
        "genesis/docs/superpowers/sprints/2026-11-27-feedback-contract/fc4/stock.generated.jsonl",
    ))
    .unwrap();
    let header: StockHeader = serde_json::from_str(input.lines().next().unwrap()).unwrap();
    let mut raw = header.starts["true"].clone();
    raw["records"] = serde_json::json!([{"session":1,"kind":"tied","participant":"p",
        "id":"A","commitment":"K","authored":true}]);
    let mut stock: judge::Stock = serde_json::from_value(raw).unwrap();
    for closed in [false, true] {
        for fulfilled in [false, true] {
            stock.records[0].closed = closed;
            stock.records[0].fulfilled = fulfilled;
            let facts = judge::facts(&stock);
            assert_eq!(facts.kept_record_holds, !closed || !fulfilled);
            assert_eq!(facts.closed, closed && fulfilled);
            assert_eq!(facts.covered_records, fulfilled);
        }
    }
    let aggregate = serde_json::json!({"cure":"release:1","participant":"p","at":3,
        "session":1,"count":1,"standsFor":["A"],"detail":{"dropped":0,"sessions":1,
        "first-day":"2026-11-01","last-day":"2026-11-01","bytes":0}});
    stock
        .aggregates
        .push(serde_json::from_value(aggregate.clone()).unwrap());
    assert!(
        !judge::facts(&stock).covered_records,
        "represented tie is not selected twice"
    );
    assert!(
        !judge::facts(&stock).closed,
        "aggregate prevents author-only closure"
    );
    let mut invalid = aggregate.clone();
    invalid["count"] = serde_json::json!(0);
    assert!(serde_json::from_value::<judge::StockAggregate>(invalid).is_err());
    let mut invalid = aggregate;
    invalid["detail"]["unknown"] = serde_json::json!(true);
    assert!(serde_json::from_value::<judge::StockAggregate>(invalid).is_err());
}
