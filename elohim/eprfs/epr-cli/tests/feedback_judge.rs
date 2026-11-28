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
struct Case {
    name: String,
    facts: Facts,
    expect: Option<Reading>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum State {
    Fixed(String),
    WithNote {
        #[serde(rename = "untilNoteWritten")]
        until_note_written: String,
        then: String,
    },
}

#[derive(Deserialize)]
struct Mapping {
    state: Option<State>,
    #[serde(rename = "unknownEmitterState")]
    unknown_emitter_state: Option<String>,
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
    assert!(!cases.is_empty(), "precedence cases must not be empty");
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
    assert_eq!(states.len(), 9, "mapping must cover all nine readings");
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
