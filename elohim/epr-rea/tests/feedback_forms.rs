//! The forms a feedback store has had on disk, kept as fixtures, and two tests that hold them.
//!
//! Why: every stored type refuses a field it does not know, each entry embeds its whole policy,
//! and the store decodes every entry before it writes one. A device ordinarily runs two
//! recorders at once, the one a session started with and the device's head, so a release that
//! changes a stored form can write a store an older recorder refuses whole, or refuse one an
//! older recorder wrote. Until 2026-12-01 no release had changed a form; `form-0001` is that
//! one form.
//!
//! The fixtures live under `tests/fixtures/feedback-forms/form-NNNN/`:
//!
//! - `store/`: every regular file of a migrated store's directory as the recorder left it
//!   (`state.json` and the active `generation-N.jsonl`), without locks and temporary files;
//! - `legacy/`: the `feedback.jsonl` of a store that was never migrated, written with no
//!   capacity and explicit legacy byte limits;
//! - `expected.json`: the entries' addresses, in order, for each of the two.
//!
//! No fixture path holds a `.eprfs` directory, which the repository ignores. In a scratch root
//! `store/` is copied to `.eprfs/status/feedback/` and `legacy/` to `.eprfs/status/`. Everything
//! in a fixture is synthetic and fixed: nothing is reclaimed or refused and no signal opens, so
//! no stored byte depends on the clock, the host or the process.
//!
//! The two tests. `every_committed_form_is_still_read_and_written` opens every fixture with the
//! recorder being built, reads the committed addresses, migrates the legacy log, appends one
//! record and requires every old line to stay byte for byte.
//! `the_newest_form_is_what_this_recorder_writes` builds a store from the fixed inputs and
//! requires it to equal the newest fixture byte for byte. The stored structs are built with full
//! literals and no `..`, so a field added to a stored type stops this file compiling.
//!
//! When the second test turns red the form has changed. Do not edit a fixture. Run it once with
//! `WRITE_FEEDBACK_FORM_FIXTURE=form-0002` (the next unused name; the run writes the fixture and
//! fails on purpose), then without it, and keep the first test passing for every older form: an
//! older fixture that no longer reads is a store on someone's device that no longer reads.
//!
//! Not held here: the journal of an interrupted append (`transaction.json`; the fault seam is
//! inside the crate), reclamation receipts in `state.json` and the signal latch (both carry the
//! wall clock), and the producer's spool.
#![cfg(feature = "sidecar")]

use elohim_epr_rea::{
    feedback::{Entry, Feedback, Occurrence, Outcome, Policy, Relation, Response, Source},
    feedback_capacity::{Capacity, Parameters},
    feedback_store::FeedbackStore,
};

const AT: &str = "2020-01-01T00:00:00Z";
const LATER: &str = "2020-01-02T00:00:00Z";
const CHANGE: &str = "A change of form is not cured by editing a fixture. Write the next fixture beside the old ones with WRITE_FEEDBACK_FORM_FIXTURE, and keep every older one passing every_committed_form_is_still_read_and_written.";
type Files = std::collections::BTreeMap<String, Vec<u8>>;
type Expected = std::collections::BTreeMap<String, Vec<String>>;

fn policy(legacy: bool) -> Policy {
    let parameters = Parameters {
        total_bytes: 21_000_000,
        active_bytes: 10_000_000,
        replacement_bytes: 10_000_000,
        control_bytes: 1_000_000,
        record_bytes: 100_000,
        trigger_percent: 85,
        reset_percent: 70,
        routine_days: 7,
        resolved_days: 30,
        recent_receipts: 2,
        dwell_seconds: 0,
    };
    let row = serde_json::json!({
        "id": "synthetic-form-retention", "version": 1, "binding": "binding-local",
        "permits": ["reclaim-eligible-feedback"],
        "parameter-bounds": {"routineDays":{"min":7},"resolvedDays":{"min":30},
            "controlBytes":{"min":65536},"recentReceipts":{"min":1,"max":32}},
        "established_by": "operator-fixture", "why": "synthetic form fixture",
        "supersedes": null, "scope": {"path": ".eprfs/status/feedback"},
        "measure": parameters, "permitted-local-parameters": []
    });
    // Full patterns/literals also make additions to resolver-owned stored structs visible.
    let Capacity {
        policy,
        policy_cid,
        precedent,
        parameters,
    } = Capacity::resolve(
        "synthetic-form-retention@1".into(),
        row,
        serde_json::json!({}),
    )
    .unwrap();
    let capacity = Capacity {
        policy,
        policy_cid,
        precedent,
        parameters,
    };
    Policy {
        id: "synthetic-form@1".into(),
        authority: "operator-fixture".into(),
        participant: Some("human:fixture".into()),
        producers: vec!["fixture-recorder".into(), "human".into()],
        automatic_capture: true,
        deliberate_evidence: true,
        max_bytes: if legacy { 10_000_000 } else { 0 },
        max_record_bytes: if legacy { 100_000 } else { 0 },
        capacity: if legacy { None } else { Some(capacity) },
        response: Response::Report,
        sharing: "separately-authorized".into(),
    }
}

fn occurrence(run: &str, outcome: Outcome, full: bool, at: &str) -> Feedback {
    Feedback::Occurrence(Occurrence {
        source: Source {
            producer: "fixture-recorder".into(),
            run: run.into(),
            item: "synthetic-item".into(),
        },
        observed_at: at.into(),
        participant: full.then(|| "human:fixture".into()),
        subject: "synthetic-subject".into(),
        outcome,
        count: 7,
        duration_ms: full.then_some(42),
        impact: full.then(|| "synthetic impact".into()),
        message: full.then(|| "synthetic narrative".into()),
        detail: if full {
            serde_json::json!({"synthetic": true, "count": 7})
        } else {
            serde_json::Value::Null
        },
    })
}

// The boolean pair is deliberate/protected. Only public constructors compute addresses;
// the exhaustive Entry literal makes a newly stored field a compile-time review point.
fn entry(p: &Policy, act: &(Feedback, bool, bool)) -> Entry {
    let built = if p.capacity.is_some() {
        Entry::captured(p.clone(), act.0.clone(), !act.1, act.2).unwrap()
    } else {
        Entry::new(p.clone(), act.0.clone()).unwrap()
    };
    let Entry {
        cid,
        policy,
        record,
        automatic,
        protected,
    } = built;
    Entry {
        cid,
        policy,
        record,
        automatic,
        protected,
    }
}

fn acts(p: &Policy) -> Vec<(Feedback, bool, bool)> {
    let mut acts = vec![
        (occurrence("full", Outcome::Failed, true, AT), true, false),
        (occurrence("bare", Outcome::Passed, false, AT), false, false),
        (
            occurrence("recovered", Outcome::Passed, true, LATER),
            true,
            false,
        ),
    ];
    let failed = entry(p, &acts[0]).cid;
    let bare = entry(p, &acts[1]).cid;
    let recovered = entry(p, &acts[2]).cid;
    for (run, outcome) in [
        ("reported", Outcome::Reported),
        ("skipped", Outcome::Skipped),
        ("unmeasured", Outcome::Unmeasured),
        ("refused", Outcome::Refused),
        ("bridge", Outcome::BridgeDeclared),
        ("fallback", Outcome::FallbackDeclared),
        ("unsupported", Outcome::Unsupported),
    ] {
        acts.push((occurrence(run, outcome, false, AT), false, false));
    }
    for objective in [Some("synthetic proposed objective".into()), None] {
        acts.push((
            Feedback::Interpretation {
                occurrences: vec![failed],
                author: "human:fixture".into(),
                at: LATER.into(),
                summary: "synthetic interpretation".into(),
                objective,
            },
            true,
            false,
        ));
    }
    // These two variants have no optional fields; distinct records exercise each twice.
    // Different commitments on the SAME occurrence are refused, so use two targets.
    for occurrence in [failed, bare] {
        acts.push((
            Feedback::CommitmentLink {
                occurrence,
                commitment: recovered,
            },
            true,
            false,
        ));
    }
    for relation in [
        Relation::Attempt,
        Relation::Workaround,
        Relation::VerifiedFix,
        Relation::AvailableRelease,
        Relation::ExperiencedRecovery,
        Relation::RoutineSuccess,
        Relation::Protected,
    ] {
        // RoutineSuccess must self-reference a passed, non-human, narrativeless event.
        // ExperiencedRecovery must reference a later passed event with the same human,
        // subject and producer, but a different run; all other relation values permit it.
        let (occurrence, evidence) = if relation == Relation::RoutineSuccess {
            (bare, bare)
        } else {
            (failed, recovered)
        };
        acts.push((
            Feedback::EvidenceLink {
                occurrence,
                evidence,
                relation,
                observer: "human:fixture".into(),
                at: LATER.into(),
                outcome: Outcome::Passed,
            },
            true,
            false,
        ));
    }
    // Legacy protected capture is refused: "protected capture needs capacity format
    // migration". Automatic narrative and automatic links/interpretations also refuse;
    // full occurrences and all links/interpretations therefore use deliberate authorship.
    if p.capacity.is_some() {
        acts.push((
            occurrence("protected", Outcome::Reported, true, AT),
            true,
            true,
        ));
    }
    acts.push(acts[0].clone()); // Exact retry: no new line, checkpoint, or slot flip.
    acts
}

fn scratch() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

fn fixture_root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/feedback-forms")
}

fn forms() -> Vec<std::path::PathBuf> {
    let mut forms: Vec<_> = std::fs::read_dir(fixture_root())
        .expect("no feedback forms: run the fixture writer for form-0001")
        .map(|item| item.unwrap())
        .filter(|item| {
            item.file_type().unwrap().is_dir()
                && item.file_name().to_string_lossy().starts_with("form-")
        })
        .map(|item| item.path())
        .collect();
    forms.sort();
    assert!(!forms.is_empty(), "no committed feedback forms; {CHANGE}");
    forms
}

fn files(dir: &std::path::Path) -> Files {
    let mut result = Files::new();
    for item in std::fs::read_dir(dir).unwrap() {
        let item = item.unwrap();
        assert!(
            item.file_type().unwrap().is_file(),
            "unexpected non-file: {:?}",
            item.path()
        );
        let name = item.file_name().into_string().unwrap();
        // generation.rs owns *.next scratch and signal.json.<pid>.<seq>.tmp;
        // feedback.lock and signal.json.lock are coordination, never fixture evidence.
        // transaction.json is a journal, NOT temporary: never silently filter it out.
        if name.ends_with(".lock")
            || matches!(
                name.as_str(),
                "state.next" | "transaction.next" | "legacy.next"
            )
            || (name.starts_with("signal.json.") && name.ends_with(".tmp"))
        {
            continue;
        }
        result.insert(name, std::fs::read(item.path()).unwrap());
    }
    result
}

fn write_files(dir: &std::path::Path, files: &Files) {
    std::fs::create_dir_all(dir).unwrap();
    for (name, bytes) in files {
        assert_eq!(std::path::Path::new(name).components().count(), 1);
        std::fs::write(dir.join(name), bytes).unwrap();
    }
}

fn addresses(store: &FeedbackStore) -> Vec<String> {
    store
        .read()
        .unwrap()
        .iter()
        .map(|e| e.cid.to_string())
        .collect()
}

fn active_bytes(root: &std::path::Path) -> Vec<u8> {
    let status = root.join(".eprfs/status");
    let state = status.join("feedback/state.json");
    if !state.exists() {
        return std::fs::read(status.join("feedback.jsonl")).unwrap();
    }
    let state: serde_json::Value = serde_json::from_slice(&std::fs::read(state).unwrap()).unwrap();
    let slot = state["active"].as_u64().unwrap();
    assert!(slot <= 1);
    std::fs::read(status.join(format!("feedback/generation-{slot}.jsonl"))).unwrap()
}

fn built(legacy: bool) -> (Files, Vec<String>) {
    let root = scratch();
    let p = policy(legacy);
    let store = FeedbackStore::new(root.path(), p.clone()).unwrap();
    if !legacy {
        store.migrate(true).unwrap();
    }
    let mut expected = Vec::new();
    for act in acts(&p) {
        let expected_entry = entry(&p, &act);
        expected_entry.verify().unwrap();
        let retry = expected.contains(&expected_entry.cid.to_string());
        let before = retry.then(|| active_bytes(root.path()));
        let cid = if act.2 {
            store.append_protected(act.0, act.1, true).unwrap()
        } else {
            store.append(act.0, act.1).unwrap()
        };
        assert_eq!(cid, expected_entry.cid);
        if let Some(before) = before {
            assert_eq!(active_bytes(root.path()), before, "exact retry added bytes");
        } else {
            expected.push(cid.to_string());
        }
    }
    assert_eq!(addresses(&store), expected);
    assert!(
        active_bytes(root.path()).len() < 100_000,
        "fixture must stay far below reclamation and signal thresholds"
    );
    let status = root.path().join(".eprfs/status");
    let snapshot = if legacy {
        files(&status)
    } else {
        let snapshot = files(&status.join("feedback"));
        assert!(!snapshot.contains_key("transaction.json"));
        assert!(
            !snapshot.contains_key("signal.json"),
            "signal transition would introduce wall-clock bytes"
        );
        let state: serde_json::Value = serde_json::from_slice(&snapshot["state.json"]).unwrap();
        assert_eq!(state["receipts"], serde_json::json!([]));
        assert_eq!(state["rejectedCapture"], serde_json::json!(0));
        snapshot
    };
    (snapshot, expected)
}

#[test]
fn every_committed_form_is_still_read_and_written() {
    for form in forms() {
        let expected: Expected =
            serde_json::from_slice(&std::fs::read(form.join("expected.json")).unwrap()).unwrap();
        assert!(
            expected.contains_key("store"),
            "missing store variant: {form:?}"
        );
        let mut variants: Vec<_> = std::fs::read_dir(&form)
            .unwrap()
            .map(|item| item.unwrap())
            .filter(|item| item.file_type().unwrap().is_dir())
            .map(|item| item.file_name().into_string().unwrap())
            .collect();
        variants.sort();
        assert_eq!(
            variants,
            expected.keys().cloned().collect::<Vec<_>>(),
            "every variant needs expected addresses: {form:?}"
        );
        for (variant, old_addresses) in expected {
            assert!(
                variant == "store" || variant == "legacy",
                "unknown variant {variant}"
            );
            let root = scratch();
            let status = root.path().join(".eprfs/status");
            std::fs::create_dir_all(&status).unwrap();
            // The fixture is synthetic, with a known-empty reference inventory. The public
            // migration refuses a nonempty legacy log if this inventory is missing.
            std::fs::write(status.join("flows.jsonl"), b"").unwrap();
            std::fs::write(status.join("feedback.lock"), b"").unwrap();
            let destination = if variant == "store" {
                status.join("feedback")
            } else {
                status.clone()
            };
            write_files(&destination, &files(&form.join(&variant)));
            let before = active_bytes(root.path());
            let store = FeedbackStore::new(root.path(), policy(false)).unwrap();
            assert_eq!(addresses(&store), old_addresses, "{form:?}/{variant}");
            assert_eq!(
                active_bytes(root.path()),
                before,
                "read changed {form:?}/{variant}"
            );
            if variant == "legacy" {
                store.migrate(true).unwrap();
                assert_eq!(addresses(&store), old_addresses);
                assert_eq!(
                    active_bytes(root.path()),
                    before,
                    "migration rewrote historical lines"
                );
            }
            // Reserve this source for test A; it must never enter the fixed acts/writer.
            let extra = occurrence("compatibility-probe-only", Outcome::Reported, false, LATER);
            for old in store.read().unwrap() {
                if let (Feedback::Occurrence(old), Feedback::Occurrence(new)) =
                    (&old.record, &extra)
                {
                    assert_ne!(old.source, new.source, "probe source already in fixture");
                }
            }
            let cid = store.append(extra, false).unwrap();
            let mut after_addresses = old_addresses;
            after_addresses.push(cid.to_string());
            assert_eq!(addresses(&store), after_addresses);
            let after = active_bytes(root.path());
            assert!(
                before.ends_with(b"\n"),
                "fixture must contain complete records"
            );
            assert!(
                after.starts_with(&before),
                "append removed or rewrote historical lines in {form:?}/{variant}"
            );
            assert_eq!(
                after[before.len()..]
                    .iter()
                    .filter(|&&b| b == b'\n')
                    .count(),
                1
            );
        }
    }
}

#[test]
fn the_newest_form_is_what_this_recorder_writes() {
    let (store, store_addresses) = built(false);
    let (legacy, legacy_addresses) = built(true);
    let snapshots = std::collections::BTreeMap::from([("legacy", legacy), ("store", store)]);
    let expected = Expected::from([
        ("legacy".into(), legacy_addresses),
        ("store".into(), store_addresses),
    ]);
    let mut expected_bytes = serde_json::to_vec_pretty(&expected).unwrap();
    expected_bytes.push(b'\n');
    if let Some(name) = std::env::var_os("WRITE_FEEDBACK_FORM_FIXTURE") {
        let name = name.into_string().expect("form name must be UTF-8");
        let digits = name
            .strip_prefix("form-")
            .expect("form name must be form-NNNN");
        assert!(
            digits.len() == 4 && digits.bytes().all(|b| b.is_ascii_digit()),
            "form name must be form-NNNN"
        );
        let parent = fixture_root();
        std::fs::create_dir_all(&parent).unwrap();
        let destination = parent.join(name);
        // create_dir is exclusive: neither an existing directory nor a racing writer is overwritten.
        std::fs::create_dir(&destination).unwrap_or_else(|e| {
            panic!("refusing to overwrite or create fixture {destination:?}: {e}")
        });
        for (variant, snapshot) in &snapshots {
            write_files(&destination.join(variant), snapshot);
        }
        std::fs::write(destination.join("expected.json"), &expected_bytes).unwrap();
        panic!("Fixture written to {destination:?}; run the test again without WRITE_FEEDBACK_FORM_FIXTURE. {CHANGE}");
    }
    let newest = forms().pop().unwrap();
    assert_eq!(
        std::fs::read(newest.join("expected.json")).unwrap(),
        expected_bytes,
        "address/order mismatch: {newest:?}. {CHANGE}"
    );
    for (variant, snapshot) in snapshots {
        let frozen = files(&newest.join(variant));
        assert_eq!(
            snapshot.keys().collect::<Vec<_>>(),
            frozen.keys().collect::<Vec<_>>(),
            "file set mismatch: {newest:?}/{variant}. {CHANGE}"
        );
        for (name, bytes) in snapshot {
            assert_eq!(
                bytes, frozen[&name],
                "byte mismatch: {newest:?}/{variant}/{name}. {CHANGE}"
            );
        }
    }
}
