//! This test pins what the store's code does, so it must run in the gate and pipeline a store change pays; it reads only a fixture inside this crate, not the documentation tree.
//! The fixture is generated from the lives and holds only steps fixed by code; genesis/orchestrator/feedback-store-model.test.mjs fails on drift and names WRITE_FEEDBACK_STORE_FIXTURE=1 to regenerate it.
//! A rule decided by the designer but not implemented in code is not included.
use chrono::{DateTime, Duration, Utc};
use cid::Cid;
use elohim_epr_rea::{
    atom_cid,
    feedback::{Entry, Feedback, Policy},
    feedback_capacity::Capacity,
    feedback_store::FeedbackStore,
};
use serde_json::{json, Value};
use std::{collections::BTreeMap, fmt::Debug, path::Path};

fn checked<T, E: Debug>(result: Result<T, E>, context: &str) -> T {
    result.unwrap_or_else(|error| panic!("{context}: {error:?}"))
}

fn fixture() -> Value {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/feedback-store-lives.json");
    checked(
        serde_json::from_slice(&checked(std::fs::read(path), "fixture read")),
        "fixture JSON",
    )
}

// elohim/epr-rea/src/feedback_store/generation.rs:709: resolve a local test precedent.
fn policy(fixture: &Value, base: &Value, parameters: Value, context: &str) -> Policy {
    let mut policy: Policy = checked(serde_json::from_value(base.clone()), context);
    policy.capacity = Some(checked(
        Capacity::resolve("fixture@1".into(), fixture["capacity"].clone(), parameters),
        context,
    ));
    policy
}

fn setup(fixture: &Value, context: &str) -> (tempfile::TempDir, FeedbackStore) {
    let root = checked(tempfile::tempdir(), context);
    let store = checked(
        FeedbackStore::new(
            root.path(),
            policy(fixture, &fixture["policy"], json!({}), context),
        ),
        context,
    );
    // Establishes the empty flows log, so unknown references are observable, not unreadable.
    checked(store.migrate(true), context);
    (root, store)
}

// Keep the small precedent in every reopened store and every serialized entry.
fn life_fixture(fixture: &Value, life: &Value) -> Value {
    let mut fixture = fixture.clone();
    if let Some(capacity) = life.get("capacity").and_then(Value::as_object) {
        for (key, value) in capacity {
            if key != "policyCid" {
                fixture["capacity"]["measure"][key] = value.clone();
            }
        }
        fixture["capacity"]["measure"]["replacementBytes"] = capacity["activeBytes"].clone();
        fixture["capacity"]["measure"]["controlBytes"] = json!(80000);
        fixture["capacity"]["measure"]["totalBytes"] =
            json!(2 * capacity["activeBytes"].as_u64().expect("active bytes") + 80000);
        fixture["capacity"]["why"] = json!("test");
        fixture["capacity"]["permitted-local-parameters"] = json!([]);
    }
    fixture
}

// Option (a): preserve source identity, narrative absence and existing detail references.
// CID JSON encoding can change length when padding changes the CID. Search deterministically;
// an identical retry gets identical bytes. Failure to reach the stated size fails the test.
fn padded_record(mut value: Value, entry: &Value, policy: &Policy, context: &str) -> Feedback {
    let target = entry["bytes"].as_u64().expect(context);
    assert_eq!(value["kind"], "occurrence", "{context}: padding kind");
    if value["detail"].is_null() {
        value["detail"] = json!({});
    }
    assert!(value["detail"].is_object(), "{context}: detail object");
    assert!(value["detail"].get("fixturePadding").is_none());
    let automatic = entry["automatic"].as_bool().expect(context);
    let protected = entry["protected"].as_bool().expect(context);
    let mut padding = 0_usize;
    for attempt in 0..1000 {
        value["detail"]["fixturePadding"] = json!(format!("{attempt:04}:{}", "x".repeat(padding)));
        let record: Feedback = checked(serde_json::from_value(value.clone()), context);
        let captured = checked(
            Entry::captured(policy.clone(), record.clone(), automatic, protected),
            context,
        );
        let size = checked(serde_json::to_vec(&captured), context).len() as u64 + 1;
        if size == target {
            return record;
        }
        padding = checked(
            usize::try_from((padding as u64 + target).checked_sub(size).expect(context)),
            context,
        );
    }
    panic!("{context}: could not pad serialized entry plus newline to {target}");
}

fn generation_bytes(held: &Value, entries: &BTreeMap<u64, Entry>, context: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    for ordinal in ordinals(held, context) {
        bytes.extend(checked(
            serde_json::to_vec(entries.get(&ordinal).expect(context)),
            context,
        ));
        bytes.push(b'\n');
    }
    bytes
}

fn compare_capacity(
    store: &FeedbackStore,
    expected: &Value,
    entries: &BTreeMap<u64, Entry>,
    started: DateTime<Utc>,
    last_receipt: &mut Option<DateTime<Utc>>,
    context: &str,
) {
    let report = checked(store.capacity(), context);
    assert_eq!(
        json!(report.retained_bytes),
        expected["retainedBytes"],
        "{context}: bytes"
    );
    assert_eq!(
        json!(report.rejected_capture),
        expected["rejectedCapture"],
        "{context}: refusals"
    );
    let receipts = expected["receiptFields"].as_array().expect(context);
    assert_eq!(
        report.recent_receipts.len(),
        receipts.len(),
        "{context}: receipt count"
    );
    // generation::receipt dates the act with Utc::now(), not the record's observedAt/at.
    // No public clock injection: compare parseability, execution bounds and ordering,
    // including across steps when the bounded receipt window has evicted its predecessor.
    let inspected = Utc::now();
    let mut previous = started;
    for (actual, expected) in report.recent_receipts.iter().zip(receipts) {
        let at: DateTime<Utc> = checked(serde_json::from_value(actual["at"].clone()), context);
        assert!(at >= previous && at <= inspected, "{context}: receipt time");
        previous = at;
        for field in ["beforeBytes", "afterBytes", "removedRecords"] {
            assert_eq!(actual[field], expected[field], "{context}: receipt {field}");
        }
        assert_eq!(
            actual["policyCid"],
            json!(report.policy.policy_cid),
            "{context}: receipt policy"
        );
        for (side, digest) in [("before", "beforeDigest"), ("after", "afterDigest")] {
            let bytes = generation_bytes(&expected[side], entries, context);
            assert_eq!(
                actual[digest],
                json!(checked(atom_cid(&bytes.as_slice()), context).to_string()),
                "{context}: receipt {digest}"
            );
        }
    }
    if !receipts.is_empty() {
        if let Some(last) = *last_receipt {
            assert!(previous >= last, "{context}: latest receipt time regressed");
        }
        *last_receipt = Some(previous);
    }
    // Checkpoint active slot, checkpoint CID/digest and observation-call count are private.
    // The public report exposes the committed bytes, rejection count and full receipts above.
}

// None records absence; Some records exact bytes. Only NotFound means absence.
fn signal_snapshot(root: &Path, context: &str) -> Option<Vec<u8>> {
    match std::fs::read(root.join(".eprfs/status/feedback/signal.json")) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => panic!("{context}: signal snapshot: {error}"),
    }
}

fn compare_signal(name: &str, step: &Value, before: &Option<Vec<u8>>, after: &Option<Vec<u8>>) {
    let number = step["step"].as_u64().expect(name);
    let context = format!("{name} step {number}");
    match step["expected"]["capacityObservation"]
        .as_str()
        .expect(name)
    {
        "not observed" => assert_eq!(after, before, "{context}: no capacity observation"),
        "observed" => {
            // AlgedonicLatch persists declarer/target/bound_ref and open keys with
            // since/safe_since/safe_cause, only when next != open. It does not persist
            // stock or an observation counter. These are the only visible transitions
            // in these fixed lives: opening Approach/Breach, or clearing at zero dwell.
            let kinds = match (name, number) {
                ("exact-fit-held-retry", 1) | ("refusal-then-smaller-success", 4) => {
                    Some(vec!["algedonic-approach", "algedonic-breach"])
                }
                ("near-bound-success-reclaims", 2) | ("reset-target-leaves-eligible", 3) => {
                    Some(vec!["algedonic-approach"])
                }
                ("reset-target-leaves-eligible", 4) => Some(vec![]),
                _ => None,
            };
            if let Some(kinds) = kinds {
                assert_ne!(
                    after, before,
                    "{context}: observation must change latch state"
                );
                let state: Value = checked(
                    serde_json::from_slice(after.as_ref().expect(&context)),
                    &context,
                );
                let actual: Vec<_> = state["open"]
                    .as_array()
                    .expect(&context)
                    .iter()
                    .map(|key| key["kind"].as_str().expect(&context))
                    .collect();
                assert_eq!(actual, kinds, "{context}: observed latch transition");
            } else {
                // All other observed steps are below the edge with no open keys, or
                // retain the same open keys above reset. No persist occurs, even for
                // repeated STORE refusals. Unchanged bytes cannot prove observation.
                assert_eq!(
                    after, before,
                    "{context}: observation has no visible transition"
                );
                eprintln!("{context}: model observed; signal file cannot witness this call");
            }
            // No metadata proxy is needed here: every possible persist in these lives
            // changes the final open-key list. Stable-state observations do not rewrite
            // identical bytes at all; mtime/inode checks cannot expose those calls.
        }
        other => panic!("{context}: unknown capacity observation {other}"),
    }
}

fn materialize(value: &Value, ids: &BTreeMap<u64, Cid>, context: &str) -> Value {
    if let Some(ordinal) = value.get("ordinal").and_then(Value::as_u64) {
        return checked(
            serde_json::to_value(
                ids.get(&ordinal)
                    .unwrap_or_else(|| panic!("{context}: unknown ordinal {ordinal}")),
            ),
            context,
        );
    }
    if let Some(external) = value.get("external") {
        return checked(
            serde_json::to_value(checked(atom_cid(external), context)),
            context,
        );
    }
    match value {
        Value::Array(values) => Value::Array(
            values
                .iter()
                .map(|v| materialize(v, ids, context))
                .collect(),
        ),
        Value::Object(values) => Value::Object(
            values
                .iter()
                .map(|(k, v)| (k.clone(), materialize(v, ids, context)))
                .collect(),
        ),
        _ => value.clone(),
    }
}

fn ordinals(value: &Value, context: &str) -> Vec<u64> {
    value
        .as_array()
        .unwrap_or_else(|| panic!("{context}: expected ordinal array"))
        .iter()
        .map(|v| {
            v.as_u64()
                .unwrap_or_else(|| panic!("{context}: expected ordinal"))
        })
        .collect()
}

#[test]
fn a_bare_address_in_a_record_is_a_reference_a_kind_prefixed_one_is_not() {
    // retention.rs:17-38 scans every value; :81-82 and :100-105 protect unknown references.
    // :128-134 and :181-194 make an old automatic non-human pass without narrative or
    // dependencies routine and reclaimable after seven days. No recovery is needed.
    let fixture = fixture();
    let outside = checked(
        atom_cid(&"not held in feedback or flows"),
        "outside address",
    );
    let at = (Utc::now() - Duration::days(90)).to_rfc3339();
    for (key, prefix) in [("emitter", "release"), ("grant", "clause")] {
        for bare in [true, false] {
            let context = format!("detail.{key} bare={bare}");
            let (_root, store) = setup(&fixture, &context);
            let mut value = checked(
                serde_json::to_value(occurrence("old", "pass", "passed", &at)),
                &context,
            );
            value["detail"] = json!({});
            value["detail"][key] = json!(if bare {
                outside.to_string()
            } else {
                format!("{prefix}:{outside}")
            });
            let record: Feedback = checked(serde_json::from_value(value), &context);
            let cid = checked(store.append(record, false), &context);
            checked(store.reclaim(false), &context);
            let held: Vec<_> = checked(store.read(), &context)
                .iter()
                .map(|e| e.cid)
                .collect();
            assert_eq!(held, if bare { vec![cid] } else { vec![] }, "{context}");
        }
    }
}

#[test]
fn code_fixed_lives_use_the_real_store() {
    let fixture = fixture();
    let mut capacity_driven = Vec::new();
    let mut capacity_partial = Vec::new();
    for life in fixture["driven"]
        .as_array()
        .expect("driven list")
        .iter()
        .chain(
            fixture["partlyDriven"]
                .as_array()
                .expect("partly driven list"),
        )
    {
        let fixture = life_fixture(&fixture, life);
        let is_capacity = life.get("capacity").is_some();
        if is_capacity {
            if life.get("notDriven").is_some() {
                capacity_partial.push(capacity_identity(life));
                assert_eq!(life["name"], "refused-after-reclaim-then-retried");
                assert_eq!(life["drivenSteps"], 6);
                assert_eq!(life["notDriven"]["step"], 7);
            } else {
                capacity_driven.push(capacity_identity(life));
            }
        }
        let now = Utc::now();
        let reclaim_day = life["reclaimDay"].as_i64().expect("reclaim day");
        let name = life["name"].as_str().expect("life name");
        let (root, mut store) = setup(&fixture, name);
        let mut ids = BTreeMap::<u64, Cid>::new();
        let mut captured = BTreeMap::<u64, Entry>::new();
        let mut last_receipt = None;
        let mut signal = signal_snapshot(root.path(), name);
        let steps = life["steps"].as_array().expect(name);
        assert!(!steps.is_empty(), "{name}: driven life must execute steps");
        assert_eq!(
            json!(steps.len()),
            life["drivenSteps"],
            "{name}: step count"
        );
        for step in steps {
            let context = format!("{name} step {}", step["step"]);
            let act = &step["act"];
            let expected = &step["expected"];
            let before = checked(store.read(), &context);
            match act["type"].as_str().expect(&context) {
                "append" | "link" => {
                    let entry = &act["entry"];
                    let policy = policy(&fixture, &entry["policy"], json!({}), &context);
                    store = checked(FeedbackStore::new(root.path(), policy.clone()), &context);
                    let mut value = materialize(&entry["record"], &ids, &context);
                    for key in ["observedAt", "at"] {
                        if let Some(day) = value.get(key).and_then(Value::as_i64) {
                            value[key] =
                                json!((now - Duration::days(reclaim_day - day)).to_rfc3339());
                        }
                    }
                    let record: Feedback = if is_capacity {
                        padded_record(value, entry, &policy, &context)
                    } else {
                        checked(serde_json::from_value(value), &context)
                    };
                    let automatic = entry["automatic"].as_bool().expect(&context);
                    let protected = entry["protected"].as_bool().expect(&context);
                    if is_capacity {
                        let measured = checked(
                            Entry::captured(policy, record.clone(), automatic, protected),
                            &context,
                        );
                        assert_eq!(
                            json!(checked(serde_json::to_vec(&measured), &context).len() + 1),
                            entry["bytes"],
                            "{context}: exact serialized incoming line"
                        );
                    }
                    let result = store.append_protected(record.clone(), !automatic, protected);
                    if let Some(refusal) = expected["refusal"].as_str() {
                        let error = result.expect_err(&context);
                        assert_eq!(error.to_string(), refusal, "{context}: exact refusal");
                    } else {
                        let cid = checked(result, &context);
                        let returned = &expected["returned"];
                        let ordinal = returned["ordinal"].as_u64().expect(&context);
                        if returned["new"] == true {
                            assert!(!before.iter().any(|e| e.cid == cid), "{context}: new entry");
                            assert!(
                                ids.insert(ordinal, cid).is_none(),
                                "{context}: fresh ordinal"
                            );
                            let entries = checked(store.read(), &context);
                            let held = entries.iter().find(|e| e.cid == cid).expect(&context);
                            captured.insert(ordinal, held.clone());
                            assert_eq!(held.record, record, "{context}: exact new record");
                            assert_eq!(held.automatic, Some(automatic), "{context}: provenance");
                            assert_eq!(
                                held.protected,
                                protected.then_some(true),
                                "{context}: protection"
                            );
                        } else {
                            assert_eq!(ids.get(&ordinal), Some(&cid), "{context}: held retry");
                        }
                    }
                }
                "reclaim" => {
                    assert_eq!(
                        act["target"], 0,
                        "{context}: only byte-independent target zero"
                    );
                    store = checked(
                        FeedbackStore::new(
                            root.path(),
                            policy(
                                &fixture,
                                &fixture["policy"],
                                json!({
                                    "routineDays": act["routineDays"], "resolvedDays": act["resolvedDays"],
                                    "recentReceipts": act["recentReceipts"]
                                }),
                                &context,
                            ),
                        ),
                        &context,
                    );
                    checked(store.reclaim(false), &context);
                    let after = checked(store.read(), &context);
                    let selected: Vec<_> = before
                        .iter()
                        .filter(|e| !after.iter().any(|a| a.cid == e.cid))
                        .map(|e| {
                            *ids.iter()
                                .find(|(_, cid)| **cid == e.cid)
                                .expect(&context)
                                .0
                        })
                        .collect();
                    assert_eq!(
                        selected,
                        ordinals(&expected["selected"], &context),
                        "{context}: selected"
                    );
                }
                "read" => {}
                other => panic!("{context}: unsupported act {other}"),
            }
            if is_capacity {
                let after = signal_snapshot(root.path(), &context);
                compare_signal(name, step, &signal, &after);
                signal = after;
            }
            let entries = checked(store.read(), &context);
            let held: Vec<_> = entries
                .iter()
                .map(|e| {
                    *ids.iter()
                        .find(|(_, cid)| **cid == e.cid)
                        .expect(&context)
                        .0
                })
                .collect();
            assert_eq!(
                held,
                ordinals(&expected["held"], &context),
                "{context}: held ordinals"
            );
            let links = entries
                .iter()
                .filter(|e| {
                    matches!(
                        &e.record,
                        Feedback::EvidenceLink { .. } | Feedback::CommitmentLink { .. }
                    )
                })
                .count();
            assert_eq!(json!(links), expected["links"], "{context}: links");
            let report = checked(store.capacity(), &context);
            assert_eq!(
                json!(report.recent_receipts.len()),
                expected["receipts"],
                "{context}: receipts"
            );
            if is_capacity {
                compare_capacity(
                    &store,
                    expected,
                    &captured,
                    now,
                    &mut last_receipt,
                    &context,
                );
            }
        }
    }
    capacity_driven.sort_unstable();
    assert_eq!(
        capacity_driven,
        vec![
            "automatic-reclaim-fits | 10000 90 80 | a- a- a- r-",
            "exact-fit-held-retry | 12000 100 0 | a- r- a- aC aS r-",
            "incoming-reference-survives | 12000 100 0 | a- a- a- r-",
            "near-bound-success-reclaims | 16000 50 0 | a- a- a- r-",
            "oversized-retry | 16000 100 0 | a- aR r- aR r-",
            "reclaim-then-refuse | 12000 100 0 | a- a- aS r- aS r-",
            "refusal-then-smaller-success | 12000 100 0 | a- aS r- a- r-",
            "reset-target-leaves-eligible | 16000 55 50 | a- a- a- a- r-",
        ],
        "complete capacity lives actually driven, each named with its bounds and its steps"
    );
    assert_eq!(
        capacity_partial,
        vec!["refused-after-reclaim-then-retried | 12000 100 0 | a- a- aS r- aS r-"],
        "capacity prefix actually driven, named with its bounds and its steps"
    );
}

/// A capacity life's name bound to what makes it that life: its bounds and, for each driven step,
/// the act's first letter and how it ended (`-` accepted, `R` refused for the record limit, `S`
/// refused for the store limit, `C` refused for another reason). Two lives swapped in the fixture
/// then differ from the list in the test, which a list of names alone would not catch.
fn capacity_identity(life: &Value) -> String {
    let capacity = &life["capacity"];
    let steps = life["steps"]
        .as_array()
        .expect("capacity life steps")
        .iter()
        .map(|step| {
            let act = step["act"]["type"].as_str().expect("act type");
            let ended = match step["expected"]["refusal"].as_str() {
                None => '-',
                Some(text) if text.contains("record retention limit") => 'R',
                Some(text) if text.contains("store retention limit") => 'S',
                Some(_) => 'C',
            };
            format!("{}{ended}", &act[..1])
        })
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        "{} | {} {} {} | {steps}",
        life["name"].as_str().expect("capacity life name"),
        capacity["activeBytes"],
        capacity["triggerPercent"],
        capacity["resetPercent"],
    )
}

fn occurrence(run: &str, item: &str, outcome: &str, at: &str) -> Feedback {
    checked(
        serde_json::from_value(json!({
            "kind": "occurrence", "source": {"producer": "brit", "run": run, "item": item},
            "observedAt": at, "participant": "alice", "subject": "claim", "outcome": outcome,
            "count": 1, "durationMs": null, "impact": null, "message": null, "detail": null
        })),
        "direct occurrence fixture",
    )
}

fn link(occurrence: Cid, evidence: Cid, relation: &str, at: &str) -> Feedback {
    checked(
        serde_json::from_value(json!({
            "kind": "evidenceLink", "occurrence": occurrence, "evidence": evidence,
            "relation": relation, "observer": "alice", "outcome": "passed", "at": at
        })),
        "direct link fixture",
    )
}

fn append(store: &FeedbackStore, record: Feedback, context: &str) -> Cid {
    let deliberate = !matches!(&record, Feedback::Occurrence(_));
    checked(store.append(record, deliberate), context)
}

fn recovered(store: &FeedbackStore, run: &str, pass_at: &str, context: &str) -> (Cid, Cid, Cid) {
    let original = append(
        store,
        occurrence(run, "failure", "failed", "2000-01-01T00:00:00Z"),
        context,
    );
    let pass = append(
        store,
        occurrence("later-pass", "pass", "passed", pass_at),
        context,
    );
    let recovery = append(
        store,
        link(original, pass, "experienced-recovery", pass_at),
        context,
    );
    (original, pass, recovery)
}

#[test]
fn external_release_evidence_protects_the_whole_resolved_group() {
    // elohim/epr-rea/src/feedback_store/retention.rs:81,102: unknown refs protect their group.
    let fixture = fixture();
    for variant in ["no-link", "held-evidence", "external-evidence"] {
        let context = format!("external release {variant}");
        let (_root, store) = setup(&fixture, &context);
        let (original, pass, recovery) =
            recovered(&store, "old-failure", "2000-01-02T00:00:00Z", &context);
        let mut group = vec![original, pass, recovery];
        if variant != "no-link" {
            let evidence = if variant == "held-evidence" {
                pass
            } else {
                checked(atom_cid(&"release outside store and flows"), &context)
            };
            group.push(append(
                &store,
                link(
                    original,
                    evidence,
                    "available-release",
                    "2000-01-03T00:00:00Z",
                ),
                &context,
            ));
        }
        checked(store.reclaim(false), &context);
        let held: Vec<_> = checked(store.read(), &context)
            .iter()
            .map(|e| e.cid)
            .collect();
        if variant == "external-evidence" {
            assert_eq!(held, group, "{context}: whole group protected");
        } else {
            assert!(
                held.is_empty(),
                "{context}: resolved control must be reclaimed"
            );
        }
    }
}

#[test]
fn compacted_item_is_not_a_content_address_reference() {
    // elohim/epr-rea/src/feedback_store/retention.rs:17: parses whole strings, not substrings.
    let fixture = fixture();
    let outside = checked(atom_cid(&"outside compacted item"), "compacted item");
    for item in ["control".to_owned(), format!("compacted:{outside}")] {
        let context = format!("compacted item {item}");
        let (_root, store) = setup(&fixture, &context);
        append(
            &store,
            occurrence("old", &item, "passed", "2000-01-01T00:00:00Z"),
            &context,
        );
        checked(store.reclaim(false), &context);
        assert!(
            checked(store.read(), &context).is_empty(),
            "{context}: reclaimed like control"
        );
    }
}

#[test]
fn compacted_run_recovery_ages_as_a_group() {
    // elohim/epr-rea/src/feedback_store/retention.rs:181: all occurrences covered, newest age >= resolvedDays.
    // Same participant, subject and producer; distinct runs and non-earlier successful evidence.
    let fixture = fixture();
    let now = Utc::now();
    for (age, reclaimed) in [(29, false), (31, true)] {
        let context = format!("compacted recovery age {age}");
        let (_root, store) = setup(&fixture, &context);
        let at = (now - Duration::days(age)).to_rfc3339();
        let (original, pass, recovery) = recovered(&store, "compacted", &at, &context);
        checked(store.reclaim(false), &context);
        let held: Vec<_> = checked(store.read(), &context)
            .iter()
            .map(|e| e.cid)
            .collect();
        assert_eq!(
            held,
            if reclaimed {
                vec![]
            } else {
                vec![original, pass, recovery]
            },
            "{context}: resolved age"
        );
    }
}

#[test]
fn a_second_recovery_to_a_different_later_pass_is_held() {
    // elohim/epr-rea/src/feedback_store.rs:233: validates each recovery, with no one-link limit.
    let fixture = fixture();
    let context = "second recovery";
    let (_root, store) = setup(&fixture, context);
    let (original, pass, first) = recovered(&store, "failed", "2000-01-02T00:00:00Z", context);
    let later = append(
        &store,
        occurrence("second-pass", "pass", "passed", "2000-01-03T00:00:00Z"),
        context,
    );
    let second = append(
        &store,
        link(
            original,
            later,
            "experienced-recovery",
            "2000-01-03T00:00:00Z",
        ),
        context,
    );
    assert_ne!(first, second, "{context}: distinct link");
    let held: Vec<_> = checked(store.read(), context)
        .iter()
        .map(|e| e.cid)
        .collect();
    assert_eq!(
        held,
        vec![original, pass, first, later, second],
        "{context}: both recoveries held"
    );
}

#[test]
fn interpretation_requires_evidence_and_time_changes_identity() {
    // elohim/epr-rea/src/feedback_store.rs:195; feedback_store/generation.rs:406: evidence required, exact retry only.
    let fixture = fixture();
    let context = "interpretation";
    let (_root, store) = setup(&fixture, context);
    let interpretation = |occurrences, at: &str| Feedback::Interpretation {
        occurrences,
        author: "alice".into(),
        at: at.into(),
        summary: "same summary".into(),
        objective: None,
    };
    let error = store
        .append(interpretation(vec![], "2000-01-02T00:00:00Z"), true)
        .expect_err(context);
    assert_eq!(
        error.to_string(),
        "invalid feedback: interpretation needs evidence, author and summary",
        "{context}: exact refusal"
    );
    assert!(
        checked(store.read(), context).is_empty(),
        "{context}: refusal retained nothing"
    );
    let occurrence = append(
        &store,
        occurrence("failure", "failure", "failed", "2000-01-01T00:00:00Z"),
        context,
    );
    let first = append(
        &store,
        interpretation(vec![occurrence], "2000-01-02T00:00:00Z"),
        context,
    );
    let second = append(
        &store,
        interpretation(vec![occurrence], "2000-01-03T00:00:00Z"),
        context,
    );
    assert_ne!(
        first, second,
        "{context}: times distinguish interpretations"
    );
    let held: Vec<_> = checked(store.read(), context)
        .iter()
        .map(|e| e.cid)
        .collect();
    assert_eq!(
        held,
        vec![occurrence, first, second],
        "{context}: both held"
    );
}
