//! Each form has one committed sample. Today's reader reads every sample, and what this release
//! writes is, byte for byte, the sample of the form it names.
//!
//! The written values are struct literals without `..`, and every enum is listed through
//! [`every_variant`], so a new field or variant does not compile here until someone gives the new
//! shape its own form.

use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use cid::Cid;
use elohim_device_runtime::layout;
use elohim_epr_rea::feedback::{
    Entry, Feedback, Occurrence, Outcome as FeedbackOutcome, Policy, Relation, Response, Source,
};
use elohim_epr_rea::feedback_store::FeedbackStore;
use elohim_epr_rea::{
    atom_cid, AgentRef, Bound, Commitment, CommitmentState, Composition, DepEdge, EdgeSpec,
    EdgeStatus, FlowEvent, FlowRecord, FlowStore, Governor, Intent, LimitSource, Magnitude,
    ParticipantRow, PinnedRef, Process, ProcessSpec, ReaVerb, ResourceSpec, Roster, Sense,
    SidecarFlowStore, StageSpec, ValidatorRef,
};
use eprfs_core::{BlobCid, DerivationKey, FetchPolicy, KeyInput};
use eprfs_peer::{
    ChannelCounters, ChannelHead, CrossingDrop, CrossingDropOverflow, DeviceHead, DroppedHeads,
    EvictedCrossingDropTotal, FetchAuthority, FetchDone, FetchFor, FetchGap, FetchRequest,
    FetchTransport, FoldCoverage, FoldFailureClass, HeadTable, LastFoldFailure, LeaseRefusals,
    NackLeaf, NackState, OwnAnnounce, RequestedHolder, RulesState, StorePlace, HEAD_TABLE_VERSION,
};
use serde_json::{json, Value};

use super::*;
use crate::artifact::variants;
use crate::device::{read_offer, write_offer, Availability, DeviceOfferRecord};
use crate::device_key::{self, DeviceKey};
use crate::flow::station_crossing::{
    record_served_store, BindingCache, CachedStatement, LaneFreeze, LaneRevision, LaneStage,
    SignedStatement, Statement, BINDING_CACHE_REL, SERVED_STORES, STATEMENT_VERSION,
};
use crate::payload::{open_payload_store, Access};
use crate::peer::live_host;

/// The values listed, which a new variant of the enum breaks until its pattern is added here.
macro_rules! every_variant {
    ($enum:ty; $($pattern:pat => $value:expr),+ $(,)?) => {{
        const _: fn(&$enum) = |value| match value {
            $($pattern => ()),+
        };
        vec![$($value),+]
    }};
}

/// One form: what this release writes in it, if it still does, and today's reader of it.
struct Form {
    name: String,
    written: Option<Vec<u8>>,
    read: fn(&[u8]) -> Result<(), String>,
}

fn forms() -> Vec<Form> {
    let written = |name: &str, bytes: Vec<u8>, read: fn(&[u8]) -> Result<(), String>| Form {
        name: name.into(),
        written: Some(bytes),
        read,
    };
    let mut forms = vec![
        written("device-layout/v1", device_layout(), read_device_layout),
        written("device-offer/v1", device_offers(), read_device_offers),
        written(
            "feedback-checkpoint/v2",
            feedback_checkpoint(),
            read_feedback_checkpoint,
        ),
        written("feedback-log/v1", feedback_log(), read_feedback_log),
        written("fetch-answer/v1", fetch_answers(), read_lines::<FetchDone>),
        written(
            "fetch-request/v1",
            fetch_requests(),
            read_lines::<FetchRequest>,
        ),
        written("flow-log/v1", flow_log(), read_flow_log),
        written("head-table/v1", head_table(), read_head_table),
        written(
            "live-host-agreement/v1",
            live_host::sample::agreement(&device_key(1)),
            read_agreement,
        ),
        written(
            "live-host-consent/v1",
            live_host::sample::consent(&device_key(1)),
            read_consent,
        ),
        written(
            "participant-roster/v1",
            roster_lines(&roster_rows_v1()),
            read_roster,
        ),
        Form {
            name: "participant-roster/v2".into(),
            written: None,
            read: read_roster,
        },
        written("serve-statement/v1", statement().to_bytes(), read_statement),
        written("served-stores/v1", served_stores(), read_served_stores),
        written(
            "statement-cache/v1",
            statement_cache(),
            read_statement_cache,
        ),
        written(
            "storage-variant-set/v1",
            variants::sample::variant_set(&device_key(1), key_inputs()),
            read_variant_set,
        ),
    ];
    forms.extend(PayloadFormat::supported().into_iter().map(|format| Form {
        name: format!("payload-store/{format}"),
        written: format.written().then(|| payload_store(format)),
        read: read_payload_store,
    }));
    forms
}

fn sample_path(form: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/state-forms")
        .join(format!("{form}.sample"))
}

// --- the contract -------------------------------------------------------------------------------

#[test]
fn every_declared_form_has_a_reader_here_and_only_written_forms_are_written() {
    let declared = StateForms::of_this_release();
    let forms = forms();
    let names = |forms: &mut dyn Iterator<Item = &Form>| -> BTreeSet<String> {
        forms.map(|form| form.name.clone()).collect()
    };
    assert_eq!(names(&mut forms.iter()), declared.reads);
    assert_eq!(
        names(&mut forms.iter().filter(|form| form.written.is_some())),
        declared.writes
    );
    assert!(declared.writes.is_subset(&declared.reads));
}

/// The first release that opens a new payload format can be installed beside one that does not.
#[test]
fn a_payload_format_that_is_only_read_is_not_declared_written() {
    let opened = [PayloadFormat::BlobStoreV1, PayloadFormat::DirectoryV1];
    let forms = StateForms::with_payload(&opened, |format| format == PayloadFormat::DirectoryV1);
    let new = "payload-store/blob-store-v1";
    assert!(forms.reads.contains(new));
    assert!(!forms.writes.contains(new));
    assert!(forms.writes.contains("payload-store/directory-v1"));
}

#[test]
fn todays_reader_reads_every_sample() {
    for form in forms() {
        let path = sample_path(&form.name);
        let sample = std::fs::read(&path)
            .unwrap_or_else(|error| panic!("{} has no sample at {path:?}: {error}", form.name));
        (form.read)(&sample).unwrap_or_else(|error| {
            panic!(
                "this release declares that it reads {} but refuses its sample: {error}. A device \
                 can still hold that form; keep its reader",
                form.name
            )
        });
    }
}

#[test]
fn what_is_written_is_the_sample_of_its_form() {
    let failures: Vec<String> = forms()
        .iter()
        .filter_map(|form| {
            let written = form.written.as_deref()?;
            let sample = std::fs::read(sample_path(&form.name)).unwrap_or_default();
            changed_form(&form.name, &sample, written)
        })
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// The failure text when `written` is not `sample`: what changed, and what to do.
fn changed_form(form: &str, sample: &[u8], written: &[u8]) -> Option<String> {
    if sample == written {
        return None;
    }
    let at = sample
        .iter()
        .zip(written)
        .take_while(|(old, new)| old == new)
        .count();
    let near = |bytes: &[u8]| {
        let from = at.saturating_sub(60).min(bytes.len());
        let to = (at + 60).min(bytes.len());
        String::from_utf8_lossy(&bytes[from..to]).into_owned()
    };
    Some(format!(
        "this release no longer writes `{form}` as its sample {} records it. An installed epr \
         may not read the new shape. Do not edit the sample. Instead:\n\
         1. add a new form name to READS in src/state_forms.rs and keep the old one;\n\
         2. commit a sample of the new form, and keep writing the old one in this release;\n\
         3. write the new form, and name it in WRITES, one release later.\n\
         first difference at byte {at}\n  sample:  {}\n  written: {}\n\
         all that is written:\n{}",
        sample_path(form).display(),
        near(sample),
        near(written),
        String::from_utf8_lossy(written),
    ))
}

#[test]
fn a_changed_form_says_what_to_do() {
    assert_eq!(changed_form("flow-log/v1", b"{}", b"{}"), None);
    let told = changed_form("flow-log/v1", br#"{"a":1}"#, br#"{"a":1,"b":2}"#).unwrap();
    for said in [
        "READS",
        "WRITES",
        "one release later",
        "Do not edit the sample",
        r#""b":2"#,
    ] {
        assert!(told.contains(said), "{said} is missing from {told}");
    }
}

/// Why a flow-log change needs a name: one line with a field this release does not know fails the
/// read of every line.
#[test]
fn one_flow_line_with_an_unknown_field_fails_the_whole_log() {
    let sample = String::from_utf8(flow_log()).unwrap();
    let mut line: Value = serde_json::from_str(sample.lines().next().unwrap()).unwrap();
    line["record"]["addedLater"] = json!(true);
    // The newer writer's CID covers its own field, so it cannot be the CID computed here.
    line["cid"] = json!(cid("newer writer").to_string());
    let error = read_flow_log(format!("{sample}{line}\n").as_bytes()).unwrap_err();
    assert!(error.contains("addedLater"), "{error}");
}

// --- another release's answer -------------------------------------------------------------------

fn answer(reads: &[&str], writes: &[&str]) -> StateForms {
    StateForms::parse(&json!({"reads": reads, "writes": writes}).to_string()).unwrap()
}

#[test]
fn this_releases_answer_is_sorted_and_reads_back() {
    let own = StateForms::of_this_release();
    let text = json(&own);
    assert_eq!(StateForms::parse(&text).unwrap(), own);
    let value: Value = serde_json::from_str(&text).unwrap();
    for list in ["reads", "writes"] {
        let names: Vec<&str> = value[list]
            .as_array()
            .unwrap()
            .iter()
            .map(|name| name.as_str().unwrap())
            .collect();
        assert!(names.is_sorted(), "{names:?}");
    }
}

#[test]
fn a_name_or_key_from_a_newer_release_is_accepted() {
    let parsed = StateForms::parse(
        r#"{"reads":["flow-log/v2","new-store/v1"],"writes":["new-store/v1"],"addedLater":1}"#,
    )
    .unwrap();
    assert!(parsed.reads.contains("flow-log/v2"));
    assert!(parsed.writes.contains("new-store/v1"));
}

#[test]
fn a_malformed_empty_repeating_or_contradictory_answer_is_refused() {
    for (text, reason) in [
        ("", "malformed"),
        ("not json", "malformed"),
        (r#"["flow-log/v1"]"#, "malformed"),
        (r#"{"reads":["flow-log/v1"]}"#, "malformed"),
        (r#"{"reads":[],"writes":["flow-log/v1"]}"#, "empty `reads`"),
        (r#"{"reads":["flow-log/v1"],"writes":[]}"#, "empty `writes`"),
        (
            r#"{"reads":["a/v1","a/v1"],"writes":["a/v1"]}"#,
            "repeats a/v1",
        ),
        (
            r#"{"reads":["flow-log"],"writes":["a/v1"]}"#,
            "<store>/<version>",
        ),
        (
            r#"{"reads":["a/v1"],"writes":["a/v1/x"]}"#,
            "<store>/<version>",
        ),
        (r#"{"reads":["a/"],"writes":["a/v1"]}"#, "<store>/<version>"),
        (
            r#"{"reads":["x/v1"],"writes":["a/v1"]}"#,
            "writes a/v1 and does not read it",
        ),
    ] {
        let error = StateForms::parse(text).unwrap_err();
        assert!(error.contains(reason), "{text}: {error}");
    }
}

#[test]
fn only_what_the_candidate_writes_and_the_installed_cannot_read_is_named() {
    let installed = answer(&["a/v1", "b/v1"], &["a/v1", "b/v1"]);
    let reader_first = answer(&["a/v1", "a/v2", "b/v1"], &["a/v1", "b/v1"]);
    let writer = answer(&["a/v1", "a/v2", "b/v1"], &["a/v2", "b/v1"]);
    assert!(unreadable_by_installed(&reader_first, &installed).is_empty());
    assert_eq!(unreadable_by_installed(&writer, &installed), ["a/v2"]);
    assert!(unreadable_by_installed(&writer, &reader_first).is_empty());
    assert!(unreadable_by_installed(&installed, &writer).is_empty());
}

// --- shared sample values -----------------------------------------------------------------------

fn cid(label: &str) -> Cid {
    atom_cid(&label.to_string()).expect("atom CID")
}

fn blob(label: &str) -> BlobCid {
    BlobCid::compute_bytes(label.as_bytes())
}

fn agent(name: &str) -> AgentRef {
    AgentRef(format!("agent:{name}"))
}

fn private_dir() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("scratch directory");
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700))
        .expect("private scratch directory");
    dir
}

/// A key made from a fixed seed: its signatures are the same on every run.
fn device_key(seed: u8) -> DeviceKey {
    let dir = private_dir();
    let path = dir.path().join("ed25519.seed");
    std::fs::write(&path, [seed; 32]).expect("seed");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).expect("seed mode");
    DeviceKey::load(&path).expect("sample key")
}

fn lines<T: Serialize>(records: &[T]) -> Vec<u8> {
    records
        .iter()
        .map(|record| serde_json::to_string(record).expect("record JSON") + "\n")
        .collect::<String>()
        .into_bytes()
}

fn read_lines<T: serde::de::DeserializeOwned>(sample: &[u8]) -> Result<(), String> {
    for line in text(sample)?.lines() {
        serde_json::from_str::<T>(line).map_err(|error| format!("{error}: {line}"))?;
    }
    Ok(())
}

fn text(sample: &[u8]) -> Result<&str, String> {
    std::str::from_utf8(sample).map_err(|error| error.to_string())
}

// --- the flow log -------------------------------------------------------------------------------

fn flow_records() -> Vec<FlowRecord> {
    let resource_spec = || ResourceSpec {
        classified_as: vec!["sample:one".into()],
        quantity: Some(Magnitude::Count {
            value: 1.5,
            unit: "unit".into(),
        }),
    };
    let magnitudes = every_variant![Magnitude;
        Magnitude::Count { .. } => Magnitude::Count { value: 2.5, unit: "unit".into() },
        Magnitude::Vote { .. } => Magnitude::Vote { sign: -1 },
        Magnitude::Classification { .. } => Magnitude::Classification { frame_ref: cid("frame") },
    ];
    let senses = every_variant![Sense;
        Sense::Ceiling => Sense::Ceiling,
        Sense::Floor => Sense::Floor,
    ];
    let compositions = every_variant![Composition;
        Composition::Min => Composition::Min,
        Composition::Harmonic => Composition::Harmonic,
        Composition::Sum => Composition::Sum,
    ];
    let sources: Vec<LimitSource> = every_variant![LimitSource;
        LimitSource::Declared => vec![LimitSource::Declared],
        LimitSource::Folded { .. } => compositions
            .into_iter()
            .map(|rule| LimitSource::Folded { rule })
            .collect(),
    ]
    .concat();
    let states = every_variant![CommitmentState;
        CommitmentState::Proposed => CommitmentState::Proposed,
        CommitmentState::Active => CommitmentState::Active,
        CommitmentState::Fulfilled => CommitmentState::Fulfilled,
        CommitmentState::Revoked => CommitmentState::Revoked,
    ];
    let governors = every_variant![Governor;
        Governor::Compiler(_) => Governor::Compiler("crate".into()),
        Governor::Codegen(_) => Governor::Codegen("pipeline".into()),
        Governor::SchemaContract(_) => Governor::SchemaContract("contract".into()),
        Governor::Test(_) => Governor::Test("test".into()),
        Governor::CiteSeal => Governor::CiteSeal,
    ];
    let status = every_variant![EdgeStatus;
        EdgeStatus::Held { .. } => EdgeStatus::Held {
            reason: "held".into(),
            valid_from: 1_700_000_000,
            superseded_by: Some(cid("successor")),
        },
    ];

    let mut records = vec![
        FlowRecord::Intent(Intent {
            action: ReaVerb::Produce,
            resource_spec: resource_spec(),
            in_scope_of: cid("scope"),
            raised_by: agent("raiser"),
        }),
        FlowRecord::Process(Process {
            spec: PinnedRef {
                id: "recipe".into(),
                version: 1,
            },
            in_scope_of: cid("scope"),
            inputs: vec![cid("input")],
            outputs: vec![cid("output")],
            classified_as: vec!["sample:one".into()],
        }),
        FlowRecord::Spec(ProcessSpec {
            id: "recipe".into(),
            version: 1,
            stages: vec![StageSpec {
                name: "stage".into(),
                artifact_kind: "*.md".into(),
            }],
            edges: vec![EdgeSpec {
                from: "stage".into(),
                to: "next".into(),
                validators: vec![ValidatorRef { id: "check".into() }],
                meaningful: true,
            }],
        }),
    ];
    records.extend(
        states
            .into_iter()
            .zip(senses.into_iter().cycle())
            .zip(sources.into_iter().cycle())
            .map(|((state, sense), source)| {
                FlowRecord::Commitment(Commitment {
                    action: ReaVerb::Work,
                    provider: agent("provider"),
                    receiver: agent("receiver"),
                    resource_spec: resource_spec(),
                    in_scope_of: cid("scope"),
                    valid_from: Some("2026-01-01T00:00:00Z".into()),
                    valid_until: Some("2026-02-01T00:00:00Z".into()),
                    state,
                    satisfies: vec![cid("intent")],
                    bound: Some(Bound {
                        limit: 10.5,
                        unit: "unit".into(),
                        threshold_pct: 85.5,
                        sense: Some(sense),
                        source: Some(source),
                    }),
                })
            }),
    );
    records.extend(
        ReaVerb::ALL
            .into_iter()
            .zip(magnitudes.into_iter().cycle())
            .map(|(action, quantity)| {
                FlowRecord::Event(FlowEvent {
                    action,
                    provider: agent("provider"),
                    receiver: agent("receiver"),
                    resource: cid("resource"),
                    quantity,
                    process: Some(cid("process")),
                    in_scope_of: cid("scope"),
                    fulfills: vec![cid("commitment")],
                    satisfies: vec![cid("intent")],
                    occurred_at: "2026-01-01T00:00:00Z".into(),
                    classified_as: vec!["sample:one".into()],
                })
            }),
    );
    records.extend(governors.into_iter().zip(status.into_iter().cycle()).map(
        |(governor, status)| {
            FlowRecord::Edge(DepEdge {
                from: "a.md".into(),
                to: "b.md".into(),
                to_resource: Some(cid("outside")),
                desc: Some("why".into()),
                sealed_cid: matches!(governor, Governor::CiteSeal).then(|| cid("sealed")),
                governor,
                sealed_by: agent("sealer"),
                sealed_at: 1_700_000_000,
                status: Some(status),
            })
        },
    ));
    // A new record kind does not compile until a value of it is written above.
    let _: fn(&FlowRecord) = |record| match record {
        FlowRecord::Intent(_)
        | FlowRecord::Commitment(_)
        | FlowRecord::Event(_)
        | FlowRecord::Process(_)
        | FlowRecord::Spec(_)
        | FlowRecord::Edge(_) => (),
    };
    records
}

fn flow_log() -> Vec<u8> {
    let dir = private_dir();
    let mut store = SidecarFlowStore::open(dir.path()).expect("flow store");
    store.append_batch(flow_records()).expect("flow records");
    std::fs::read(store.log_path()).expect("flow log")
}

fn read_flow_log(sample: &[u8]) -> Result<(), String> {
    let read = elohim_epr_rea::decode_flow_records(text(sample)?).map_err(|e| e.to_string())?;
    if read.is_empty() {
        return Err("no record was read".into());
    }
    Ok(())
}

// --- the head table -----------------------------------------------------------------------------

fn head_table() -> Vec<u8> {
    let folded = || BTreeMap::from([("did:key:other".to_string(), 7)]);
    let drop = || CrossingDrop {
        count: 3,
        first_seen: 1_700_000_000_000,
        last_seen: 1_700_000_000_001,
    };
    let nested = |inner| {
        BTreeMap::from([(
            "did:key:other".to_string(),
            BTreeMap::from([("measure@1".to_string(), inner)]),
        )])
    };
    let failure = |class| {
        let table = HeadTable {
            version: HEAD_TABLE_VERSION,
            own: Some(ChannelHead {
                device: "did:key:own".into(),
                root: blob("own root"),
                seq: 9,
                at: 1_700_000_000_000,
                folded: folded(),
                signature: "00ff".into(),
            }),
            own_log: vec![OwnAnnounce {
                seq: 9,
                root: blob("own root"),
                at: 1_700_000_000_000,
                events: 4,
                last: Some(cid("last event").to_string()),
                // Written beside `last`, and skipped by a release without it.
                digest: None,
            }],
            store: Some(StorePlace {
                root: "/repo".into(),
                log: "/repo/.eprfs/status/flows.jsonl".into(),
            }),
            rules: Some(RulesState {
                digest: serde_json::from_value(json!("a".repeat(64))).expect("rules digest"),
                policy: "/repo/pool-policy.json".into(),
                loaded_at: 1_700_000_000_000,
                pending: Some("unreadable".into()),
            }),
            devices: BTreeMap::from([(
                "did:key:other".to_string(),
                DeviceHead {
                    seq: 7,
                    root: blob("other root"),
                    at: 1_700_000_000_000,
                    highest_at: None,
                    folded: folded(),
                    folded_at: 1_700_000_000_000,
                    events_folded: 5,
                    nack: NackLeaf {
                        refused: vec!["refused".into()],
                        quarantined: vec!["quarantined".into()],
                        refused_total: 2,
                        lease_v1: Some(LeaseRefusals {
                            total: 1,
                            cids: vec!["refused".into()],
                        }),
                    },
                    coverage: Some(FoldCoverage {
                        events: 4,
                        log_offset: 512,
                    }),
                },
            )]),
            nacks: BTreeMap::from([(
                "did:key:other".to_string(),
                NackState {
                    refused: BTreeSet::from(["refused".to_string()]),
                    unrelated: BTreeSet::from(["unrelated".to_string()]),
                    quarantined: BTreeSet::from(["quarantined".to_string()]),
                },
            )]),
            dropped: DroppedHeads {
                unadmitted: 1,
                forged: 2,
                rollback: 3,
                replayed: 4,
                malformed: 5,
            },
            crossing_drop_groups: BTreeMap::from([(
                "digest".to_string(),
                nested(BTreeMap::from([("kind".to_string(), drop())])),
            )]),
            crossing_drop_overflows: BTreeMap::from([(
                "digest".to_string(),
                CrossingDropOverflow {
                    count: 3,
                    first_seen: 1_700_000_000_000,
                    last_seen: 1_700_000_000_001,
                    devices: BTreeMap::from([("did:key:other".to_string(), drop())]),
                },
            )]),
            evicted_totals: BTreeMap::from([(
                "did:key:other".to_string(),
                EvictedCrossingDropTotal {
                    count: 3,
                    last_seen: 1_700_000_000_001,
                },
            )]),
            // Read from older tables and never written.
            legacy_crossing_drops: BTreeMap::new(),
            channel: ChannelCounters {
                advertised: BTreeMap::from([("did:key:other".to_string(), 7)]),
                projection_failures: 1,
                last_projection_error: Some("projection".into()),
                fold_failures: 2,
                fold_failures_ours: 1,
                fold_failures_invalid: 1,
                last_fold_failure: Some(LastFoldFailure {
                    device: "did:key:other".into(),
                    seq: 7,
                    at: 1_700_000_000_000,
                    reason: "fold".into(),
                    class,
                }),
                oversized_events: 1,
                over_budget_folds: 1,
                refused_connections: BTreeMap::from([("node".to_string(), 1)]),
                refused_strangers: 1,
                // Written only once a list was measured, and ignored by a release without it.
                event_lists: BTreeMap::new(),
                // Written by a daemon that knows the rule, and dropped by a release without it.
                unsettled: None,
                parts_unread: None,
                run: None,
                doubts: BTreeMap::new(),
                another_root: BTreeMap::new(),
                accepted: BTreeMap::new(),
                to_list_whole: BTreeSet::new(),
            },
        };
        let dir = private_dir();
        table.save(dir.path()).expect("save the head table");
        std::fs::read(dir.path().join(HeadTable::FILE_NAME)).expect("saved head table")
    };
    // One table holds one failure class, so the sample is one saved table for each class.
    every_variant![FoldFailureClass;
        FoldFailureClass::Ours => FoldFailureClass::Ours,
        FoldFailureClass::Invalid => FoldFailureClass::Invalid,
    ]
    .into_iter()
    .flat_map(failure)
    .collect()
}

fn read_head_table(sample: &[u8]) -> Result<(), String> {
    for table in serde_json::Deserializer::from_slice(sample).into_iter::<Value>() {
        let dir = private_dir();
        let table = table.map_err(|error| error.to_string())?;
        std::fs::write(dir.path().join(HeadTable::FILE_NAME), table.to_string())
            .map_err(|error| error.to_string())?;
        let read = HeadTable::load(dir.path()).map_err(|error| error.to_string())?;
        // Malformed coverage reads as none, so its presence is what shows it was read.
        if !read.devices.values().any(|head| head.coverage.is_some()) {
            return Err("the coverage of a folded head was not read".into());
        }
    }
    Ok(())
}

/// The sample does not hold `channel.unsettled`, because an epr that does not know the field reads
/// the table all the same and drops it. This build stands in for it with a field that no epr knows.
/// The same holds for the digest of an `own_log` entry.
#[test]
fn a_head_table_with_the_list_of_unsettled_devices_is_still_read() {
    let sample: Value = serde_json::Deserializer::from_slice(&head_table())
        .into_iter()
        .next()
        .expect("one table")
        .expect("json");
    assert_eq!(sample["channel"].get("unsettled"), None);
    for (field, value) in [
        ("unsettled", json!(["did:key:other"])),
        ("run", json!("a run")),
        ("doubts", json!({"did:key:other": 2})),
        ("accepted", json!({"did:key:other": {"event": "a record"}})),
        ("to_list_whole", json!(["did:key:other"])),
        ("a field from a later epr", json!(["did:key:other"])),
    ] {
        assert_eq!(sample["channel"].get(field), None);
        let mut table = sample.clone();
        table["channel"][field] = value;
        let bytes = serde_json::to_vec(&table).expect("bytes");
        read_head_table(&bytes).expect("the table is read");
    }
    assert_eq!(sample["own_log"][0].get("digest"), None);
    for field in ["digest", "a field from a later epr"] {
        let mut table = sample.clone();
        table["own_log"][0][field] = json!("a".repeat(64));
        let bytes = serde_json::to_vec(&table).expect("bytes");
        read_head_table(&bytes).expect("the table is read");
    }
}

// --- the serve statement, its cache and the served stores ---------------------------------------

fn statement() -> SignedStatement {
    let revision = || {
        Some(LaneRevision {
            predecessor: "legacy".into(),
            id: "revision".into(),
        })
    };
    let devices = || BTreeSet::from(["did:key:member".to_string()]);
    let key = device_key(1);
    Statement {
        version: STATEMENT_VERSION.into(),
        device: key.did_key(),
        chain_root: "did:key:chain".into(),
        repository: "repo:sample/one".into(),
        stores: vec!["incarnation".into()],
        lane_v1: Some(LaneFreeze {
            members: devices(),
            always_on: devices(),
            frozen_ms: 1_700_000_000_000,
            revision: revision(),
        }),
        lane_ready_v1: Some(LaneStage {
            members: devices(),
            always_on: devices(),
            staged_ms: 1_700_000_000_000,
            revision: revision(),
        }),
        awareness_v1: Some(crate::flow::presence::maximal_disclosure()),
    }
    .sign(|message| key.sign(message))
}

fn read_statement(sample: &[u8]) -> Result<(), String> {
    SignedStatement::verified(sample, &device_key(1).did_key()).map(drop)
}

fn statement_cache() -> Vec<u8> {
    let dir = private_dir();
    BindingCache {
        roster: Some("/repo/roster.jsonl".into()),
        chain_root: Some("did:key:chain".into()),
        devices: BTreeMap::from([(
            device_key(1).did_key(),
            CachedStatement {
                seq: 7,
                root: "root".into(),
                statement: statement(),
            },
        )]),
    }
    .save(dir.path())
    .expect("save the statement cache");
    std::fs::read(dir.path().join(BINDING_CACHE_REL)).expect("saved statement cache")
}

fn read_statement_cache(sample: &[u8]) -> Result<(), String> {
    let dir = private_dir();
    let path = dir.path().join(BINDING_CACHE_REL);
    std::fs::create_dir_all(path.parent().expect("cache directory")).map_err(|e| e.to_string())?;
    std::fs::write(&path, sample).map_err(|error| error.to_string())?;
    // An unreadable cache loads as an empty one.
    let cache = BindingCache::load(dir.path());
    if cache.devices.is_empty() || cache.roster.is_none() || cache.chain_root.is_none() {
        return Err("the statement cache read as empty".into());
    }
    Ok(())
}

const SERVED: [&str; 3] = ["repo:sample/one", "did:key:chain", "incarnation"];

fn served_stores() -> Vec<u8> {
    let [repository, chain_root, incarnation] = SERVED;
    let maximal =
        crate::flow::station_crossing::maximal_served_stores(repository, chain_root, incarnation)
            .expect("served stores JSON");
    let dir = private_dir();
    record_served_store(dir.path(), repository, chain_root, incarnation).expect("record a store");
    let written = std::fs::read(dir.path().join(SERVED_STORES)).expect("served stores");
    assert_eq!(written, maximal, "the writer leaves a field unset");
    written
}

fn read_served_stores(sample: &[u8]) -> Result<(), String> {
    let [repository, chain_root, incarnation] = SERVED;
    let dir = private_dir();
    std::fs::write(dir.path().join(SERVED_STORES), sample).map_err(|error| error.to_string())?;
    let stores = record_served_store(dir.path(), repository, chain_root, "another")
        .map_err(|error| error.to_string())?;
    if stores != [incarnation, "another"] {
        return Err(format!("the served store was not kept: {stores:?}"));
    }
    Ok(())
}

// --- the fetch queue ----------------------------------------------------------------------------

fn key_inputs() -> [KeyInput; 2] {
    let projected: KeyInput =
        serde_json::from_value(json!({"form": "projected", "cid": blob("tree")}))
            .expect("projected key input");
    let inputs = every_variant![KeyInput;
        KeyInput::Projected(_) => projected,
        KeyInput::Raw(_) => KeyInput::Raw(blob("raw")),
    ];
    <[KeyInput; 2]>::try_from(inputs).expect("two key inputs")
}

fn authorities() -> Vec<FetchAuthority> {
    let [projected, raw] = key_inputs().map(|input| DerivationKey {
        method: blob("method"),
        input,
    });
    every_variant![FetchAuthority;
        FetchAuthority::Variant { .. } => FetchAuthority::Variant {
            key: Box::new(projected),
            key_cid: blob("key"),
            requested_key: blob("requested key"),
            variant_set: blob("set"),
            produce: "produce".into(),
            output: blob("output"),
        },
        FetchAuthority::Derivation { .. } => FetchAuthority::Derivation {
            key: raw,
            key_cid: blob("key"),
        },
        FetchAuthority::Output { .. } => FetchAuthority::Output { cid: blob("output") },
    ]
}

fn requests() -> Vec<FetchRequest> {
    let transports = every_variant![FetchTransport;
        FetchTransport::Tier => FetchTransport::Tier,
        FetchTransport::IrohBlobs => FetchTransport::IrohBlobs,
    ];
    authorities()
        .into_iter()
        .zip(transports.into_iter().cycle())
        .map(|(authority, transport)| FetchRequest {
            conformance_copy: true,
            update_bytes: None,
            inputs_only: true,
            document: Some(blob("document")),
            nonce: "nonce".into(),
            authority,
            output: blob("output"),
            expect_output: Some(blob("output")),
            holders: vec![RequestedHolder {
                device: "did:key:other".into(),
                manifest: blob("manifest"),
            }],
            dest: "/dest".into(),
            scope: "scope".into(),
            transport,
            stall_s: 30,
            total_s: 600,
        })
        .collect()
}

fn fetch_requests() -> Vec<u8> {
    lines(&requests())
}

fn fetch_answers() -> Vec<u8> {
    let asked = || FetchFor {
        conformance_copy: true,
        update_bytes: None,
        inputs_only: true,
        document: Some(blob("document")),
        nonce: "nonce".into(),
        authority: FetchAuthority::Output {
            cid: blob("output"),
        },
        output: blob("output"),
        dest: "/dest".into(),
    };
    let word = || "word".to_string();
    let gaps = every_variant![FetchGap;
        FetchGap::NotInSet => FetchGap::NotInSet,
        FetchGap::SetNotAccepted => FetchGap::SetNotAccepted,
        FetchGap::AttestationInsufficient => FetchGap::AttestationInsufficient,
        FetchGap::IncompatibleRequirements { .. } =>
            FetchGap::IncompatibleRequirements { reason: word() },
        FetchGap::NoRecord => FetchGap::NoRecord,
        FetchGap::IndexWarming => FetchGap::IndexWarming,
        FetchGap::Mismatch { .. } => FetchGap::Mismatch { outputs: vec![blob("output")] },
        FetchGap::ExpectedOutputUnavailable { .. } =>
            FetchGap::ExpectedOutputUnavailable { output: blob("output") },
        FetchGap::LocalOnlyCustody { .. } =>
            FetchGap::LocalOnlyCustody { outputs: vec![blob("output")] },
        FetchGap::NoRoute { .. } => FetchGap::NoRoute { device: word() },
        FetchGap::Refused { .. } => FetchGap::Refused { device: word(), refusal: word() },
        FetchGap::ManifestTooLarge { .. } => FetchGap::ManifestTooLarge { len: 2, cap: 1 },
        FetchGap::ManifestRejected { .. } => FetchGap::ManifestRejected { reason: word() },
        FetchGap::DeadlineExceeded { .. } => FetchGap::DeadlineExceeded { fetched: 1, total: 2 },
        FetchGap::IntegrityFailed { .. } => FetchGap::IntegrityFailed { cid: blob("chunk") },
        FetchGap::DaemonDown => FetchGap::DaemonDown,
        FetchGap::TransportCannotDeliver { .. } =>
            FetchGap::TransportCannotDeliver { mode: word(), cause: Some(word()) },
        FetchGap::LocalStore { .. } => FetchGap::LocalStore { reason: word() },
        FetchGap::InstallRefused { .. } =>
            FetchGap::InstallRefused { dest: word(), reason: word() },
        FetchGap::Cancelled => FetchGap::Cancelled,
    ];
    let answers: Vec<FetchDone> = every_variant![FetchDone;
        FetchDone::InputDocument { .. } => vec![FetchDone::InputDocument {
            for_request: asked(),
            cid: blob("document"),
        }],
        FetchDone::Installed { .. } => vec![FetchDone::Installed {
            for_request: asked(),
            manifest: blob("manifest"),
            manifest_from: "did:key:other".into(),
            fetched_from: vec!["did:key:other".into()],
            chunks_fetched: 1,
            chunks_resumed: 2,
            bytes_fetched: 3,
            use_record: Some(word()),
            wasted: 4,
            seconds: 1.5,
        }],
        FetchDone::Gap { .. } => gaps
            .into_iter()
            .map(|gap| FetchDone::Gap {
                for_request: asked(),
                gap,
                reason: word(),
            })
            .collect(),
    ]
    .concat();
    lines(&answers)
}

// --- the feedback log ---------------------------------------------------------------------------

fn feedback_policies() -> Vec<Policy> {
    let measure = json!({
        "totalBytes": 180_000, "activeBytes": 50_000, "replacementBytes": 50_000,
        "controlBytes": 80_000, "recordBytes": 10_000, "triggerPercent": 85, "resetPercent": 70,
        "routineDays": 7, "resolvedDays": 30, "recentReceipts": 2, "dwellSeconds": 1,
    });
    let precedent = json!({
        "id": "sample", "version": 1, "established_by": "operator-sample", "why": "sample",
        "binding": "binding-local", "permits": ["reclaim-eligible-feedback"],
        "scope": {"path": ".eprfs/status/feedback"}, "parameter-bounds": {},
        "permitted-local-parameters": [], "measure": measure,
    });
    let capacity = elohim_epr_rea::feedback_capacity::Capacity::resolve(
        "sample@1".into(),
        precedent,
        json!({}),
    )
    .expect("capacity contract");
    // A policy holds a capacity contract or the two byte limits, never both.
    every_variant![Response;
        Response::Report => (Response::Report, None),
        Response::Propose => (Response::Propose, None),
        Response::Repair => (Response::Repair, Some(capacity)),
    ]
    .into_iter()
    .map(|(response, capacity)| {
        let limit = |bytes| if capacity.is_some() { 0 } else { bytes };
        Policy {
            id: "policy@1".into(),
            authority: "operator".into(),
            participant: Some("human:sample".into()),
            producers: vec!["producer".into()],
            automatic_capture: true,
            deliberate_evidence: true,
            max_bytes: limit(100_000),
            max_record_bytes: limit(10_000),
            capacity,
            response,
            sharing: "separately-authorized".into(),
        }
    })
    .collect()
}

fn feedback_records() -> Vec<Feedback> {
    let outcomes = every_variant![FeedbackOutcome;
        FeedbackOutcome::Reported => FeedbackOutcome::Reported,
        FeedbackOutcome::Passed => FeedbackOutcome::Passed,
        FeedbackOutcome::Failed => FeedbackOutcome::Failed,
        FeedbackOutcome::Skipped => FeedbackOutcome::Skipped,
        FeedbackOutcome::Unmeasured => FeedbackOutcome::Unmeasured,
        FeedbackOutcome::Refused => FeedbackOutcome::Refused,
        FeedbackOutcome::BridgeDeclared => FeedbackOutcome::BridgeDeclared,
        FeedbackOutcome::FallbackDeclared => FeedbackOutcome::FallbackDeclared,
        FeedbackOutcome::Unsupported => FeedbackOutcome::Unsupported,
    ];
    let relations = every_variant![Relation;
        Relation::Attempt => Relation::Attempt,
        Relation::Workaround => Relation::Workaround,
        Relation::VerifiedFix => Relation::VerifiedFix,
        Relation::AvailableRelease => Relation::AvailableRelease,
        Relation::ExperiencedRecovery => Relation::ExperiencedRecovery,
        Relation::RoutineSuccess => Relation::RoutineSuccess,
        Relation::Protected => Relation::Protected,
    ];
    let at = || "2026-01-01T00:00:00Z".to_string();
    every_variant![Feedback;
        Feedback::Occurrence(_) => outcomes
            .into_iter()
            .map(|outcome| Feedback::Occurrence(Occurrence {
                source: Source {
                    producer: "producer".into(),
                    run: "run".into(),
                    item: "item".into(),
                },
                observed_at: at(),
                participant: Some("human:sample".into()),
                subject: "subject".into(),
                outcome,
                count: 1,
                duration_ms: Some(2),
                impact: Some("impact".into()),
                message: Some("message".into()),
                detail: json!({"key": "value"}),
            }))
            .collect(),
        Feedback::Interpretation { .. } => vec![Feedback::Interpretation {
            occurrences: vec![cid("occurrence")],
            author: "author".into(),
            at: at(),
            summary: "summary".into(),
            objective: Some("objective".into()),
        }],
        Feedback::CommitmentLink { .. } => vec![Feedback::CommitmentLink {
            occurrence: cid("occurrence"),
            commitment: cid("commitment"),
        }],
        Feedback::EvidenceLink { .. } => relations
            .into_iter()
            .map(|relation| Feedback::EvidenceLink {
                occurrence: cid("occurrence"),
                evidence: cid("evidence"),
                relation,
                observer: "observer".into(),
                at: at(),
                outcome: FeedbackOutcome::Passed,
            })
            .collect::<Vec<_>>(),
    ]
    .concat()
}

fn feedback_log() -> Vec<u8> {
    let entries: Vec<Entry> = feedback_records()
        .into_iter()
        .zip(feedback_policies().into_iter().cycle())
        .map(|(record, policy)| {
            let captured = Entry::captured(policy, record, true, true).expect("feedback entry");
            // Taken apart and rebuilt, so a new field does not compile.
            let Entry {
                cid,
                policy,
                record,
                automatic,
                protected,
            } = captured;
            Entry {
                cid,
                policy,
                record,
                automatic,
                protected,
            }
        })
        .collect();
    lines(&entries)
}

/// Each record's own checks. The links between records are the store's check, not the form's.
fn read_feedback_log(sample: &[u8]) -> Result<(), String> {
    for line in text(sample)?.lines() {
        serde_json::from_str::<Entry>(line)
            .map_err(|error| error.to_string())?
            .verify()
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// The files a migrated feedback store keeps, besides its lock and its signal state.
const FEEDBACK_FILES: [&str; 3] = [
    "feedback.jsonl",
    "feedback/state.json",
    "feedback/generation-1.jsonl",
];

fn feedback_store(root: &Path) -> FeedbackStore {
    let policy = feedback_policies()
        .into_iter()
        .find(|policy| policy.capacity.is_some())
        .expect("a policy with a capacity");
    FeedbackStore::new(root, policy).expect("feedback store")
}

/// A feedback store holding one record, as a JSON object from file name to text. Its checkpoint
/// has no receipts: they are free JSON with the clock in it, and no reader parses them.
fn feedback_checkpoint() -> Vec<u8> {
    let dir = private_dir();
    let store = feedback_store(dir.path());
    store.initialize().expect("initialize the feedback store");
    store
        .append(feedback_records().swap_remove(0), true)
        .expect("retain a record");
    let status = dir.path().join(".eprfs/status");
    let files = FEEDBACK_FILES
        .map(|name| {
            let text = std::fs::read_to_string(status.join(name)).expect("feedback file");
            (name, text)
        })
        .into_iter()
        .collect::<BTreeMap<_, _>>();
    let mut text = serde_json::to_string_pretty(&files).expect("feedback files JSON");
    text.push('\n');
    text.into_bytes()
}

fn read_feedback_checkpoint(sample: &[u8]) -> Result<(), String> {
    let files: BTreeMap<String, String> =
        serde_json::from_slice(sample).map_err(|error| error.to_string())?;
    let dir = private_dir();
    let status = dir.path().join(".eprfs/status");
    std::fs::create_dir_all(status.join("feedback")).map_err(|error| error.to_string())?;
    std::fs::write(status.join("feedback.lock"), "").map_err(|error| error.to_string())?;
    for (name, text) in files {
        std::fs::write(status.join(&name), text).map_err(|error| format!("{name}: {error}"))?;
    }
    let read = feedback_store(dir.path())
        .read()
        .map_err(|error| error.to_string())?;
    if read.len() != 1 {
        return Err(format!("{} records were read, not one", read.len()));
    }
    Ok(())
}

// --- the device configuration -------------------------------------------------------------------

fn device_layout() -> Vec<u8> {
    let dir = private_dir();
    let env = |name: &str| {
        let value = match name {
            "ELOHIM_DEVICE_KEY_FILE" => dir.path().join("ed25519.seed"),
            "BIN_STORE" => "/sample/bin-store".into(),
            "ELOHIM_STATE_DIR" => "/sample/state".into(),
            "CARGO_TARGET_POOL_ROOT" => "/sample/pool".into(),
            "EPR_PROJECT_ROOT" => "/sample/repo".into(),
            _ => return None,
        };
        Some(value.into_os_string())
    };
    let resolved = layout::resolve_with(&layout::Host {
        env: &env,
        exists: &|_| false,
        cwd: None,
    })
    .expect("sample layout");
    let saved = layout::save(&resolved, &[]).expect("save the layout");
    let maximal = layout::Saved {
        version: 1,
        bin_store: Some("/sample/bin-store".into()),
        state_dir: Some("/sample/state".into()),
        cargo_pool: Some("/sample/pool".into()),
        project_root: Some("/sample/repo".into()),
    };
    assert_eq!(saved, maximal, "the writer leaves a field unset");
    std::fs::read(dir.path().join(layout::SAVED_FILE)).expect("saved layout")
}

fn read_device_layout(sample: &[u8]) -> Result<(), String> {
    let dir = private_dir();
    std::fs::write(dir.path().join(layout::SAVED_FILE), sample)
        .map_err(|error| error.to_string())?;
    layout::read_saved(dir.path())
        .map(drop)
        .map_err(|error| error.to_string())
}

/// One stored offer for each availability.
fn device_offers() -> Vec<u8> {
    every_variant![Availability;
        Availability::AlwaysOn => Availability::AlwaysOn,
        Availability::SometimesOn => Availability::SometimesOn,
    ]
    .into_iter()
    .flat_map(|availability| {
        let dir = private_dir();
        let offer = DeviceOfferRecord {
            version: 1,
            share_per_mille: Some(200),
            availability: Some(availability),
        };
        let path = write_offer(dir.path(), &offer).expect("store the offer");
        std::fs::read(path).expect("stored offer")
    })
    .collect()
}

fn read_device_offers(sample: &[u8]) -> Result<(), String> {
    for offer in serde_json::Deserializer::from_slice(sample).into_iter::<Value>() {
        let offer = offer.map_err(|error| error.to_string())?;
        let dir = private_dir();
        std::fs::write(dir.path().join("device-offer.json"), offer.to_string())
            .map_err(|error| error.to_string())?;
        if read_offer(dir.path())?.is_none() {
            return Err("the offer read as absent".into());
        }
    }
    Ok(())
}

// --- the storage variant set --------------------------------------------------------------------

fn read_variant_set(sample: &[u8]) -> Result<(), String> {
    variants::sample::read_variant_set(sample, &device_key(1).did_key())
}

// --- the participant roster ---------------------------------------------------------------------

const HANDLE: &str = "sample";

/// One row of every kind. The kinds only `participant-roster/v2` holds come last.
fn roster_rows() -> Vec<ParticipantRow> {
    let (first, second) = (device_key(1).did_key(), device_key(2).did_key());
    // Filled by `sign_row`: a signature covers every other field of its row.
    let signature = String::new;
    let mut rows = every_variant![ParticipantRow;
        ParticipantRow::Genesis { .. } => ParticipantRow::Genesis {
            handle: HANDLE.into(),
            chain_root: first.clone(),
            record_cid: cid("actor record").to_string(),
            signer: first.clone(),
            signature: signature(),
        },
        ParticipantRow::Binding { .. } => ParticipantRow::Binding {
            handle: HANDLE.into(),
            chain_root: first.clone(),
            controller: second.clone(),
            authorized_by: first.clone(),
            sig_a: signature(),
            sig_b: signature(),
            nonce: "nonce".into(),
        },
        ParticipantRow::Contest { .. } => ParticipantRow::Contest {
            handle: HANDLE.into(),
            target_cid: cid("contested").to_string(),
            by: first.clone(),
            basis: "basis".into(),
            signature: signature(),
        },
        ParticipantRow::PeerEndpoint { .. } => ParticipantRow::PeerEndpoint {
            handle: HANDLE.into(),
            chain_root: first.clone(),
            device: first.clone(),
            node_id: "cd".repeat(32),
            seq: 1,
            nonce: "nonce".into(),
            signature: signature(),
        },
        ParticipantRow::SignerBinding { .. } => ParticipantRow::SignerBinding {
            handle: HANDLE.into(),
            chain_root: first.clone(),
            device: first.clone(),
            signer: device_key(3).did_key(),
            sig_a: signature(),
            sig_b: signature(),
            nonce: "nonce".into(),
        },
    ];
    rows.iter_mut().for_each(sign_row);
    rows
}

/// The rows this release writes: every kind but the signer binding, which it only reads.
fn roster_rows_v1() -> Vec<ParticipantRow> {
    let mut rows = roster_rows();
    rows.retain(|row| !matches!(row, ParticipantRow::SignerBinding { .. }));
    rows
}

fn roster_lines(rows: &[ParticipantRow]) -> Vec<u8> {
    rows.iter()
        .map(|row| Roster::line_for(row).expect("roster line") + "\n")
        .collect::<String>()
        .into_bytes()
}

/// No release writes `participant-roster/v2` yet, so its sample is held to the rows here.
#[test]
fn the_unwritten_roster_form_holds_one_row_of_every_kind() {
    let sample = std::fs::read(sample_path("participant-roster/v2")).unwrap();
    assert_eq!(
        String::from_utf8_lossy(&sample),
        String::from_utf8_lossy(&roster_lines(&roster_rows()))
    );
}

/// Sign `row` with the sample keys it names, over the bytes its readers check.
fn sign_row(row: &mut ParticipantRow) {
    let message = row.signing_message().expect("row to sign");
    let sign = |signer: &str| {
        let key = [1, 2, 3]
            .map(device_key)
            .into_iter()
            .find(|key| key.did_key() == signer)
            .expect("a sample key");
        eprfs_meta::hex_lower(&key.sign(&message))
    };
    match row {
        ParticipantRow::Genesis {
            signer, signature, ..
        } => *signature = sign(signer),
        ParticipantRow::Binding {
            controller,
            authorized_by,
            sig_a,
            sig_b,
            ..
        } => (*sig_a, *sig_b) = (sign(authorized_by), sign(controller)),
        ParticipantRow::Contest { by, signature, .. } => *signature = sign(by),
        ParticipantRow::PeerEndpoint {
            device, signature, ..
        } => *signature = sign(device),
        ParticipantRow::SignerBinding {
            device,
            signer,
            sig_a,
            sig_b,
            ..
        } => (*sig_a, *sig_b) = (sign(device), sign(signer)),
    }
}

fn row_signatures(row: &ParticipantRow) -> Vec<(&str, &str)> {
    match row {
        ParticipantRow::Genesis {
            signer, signature, ..
        } => vec![(signer, signature)],
        ParticipantRow::Binding {
            controller,
            authorized_by,
            sig_a,
            sig_b,
            ..
        } => vec![(authorized_by, sig_a), (controller, sig_b)],
        ParticipantRow::Contest { by, signature, .. } => vec![(by, signature)],
        ParticipantRow::PeerEndpoint {
            device, signature, ..
        } => vec![(device, signature)],
        ParticipantRow::SignerBinding {
            device,
            signer,
            sig_a,
            sig_b,
            ..
        } => vec![(device, sig_a), (signer, sig_b)],
    }
}

fn read_roster(sample: &[u8]) -> Result<(), String> {
    let roster = Roster::from_jsonl(HANDLE, text(sample)?).map_err(|error| error.to_string())?;
    if roster.rows().is_empty() || !roster.set_aside().is_empty() {
        return Err("a roster row was not read".into());
    }
    for (cid, row) in roster.rows() {
        let message = row.signing_message().map_err(|error| error.to_string())?;
        for (signer, signature) in row_signatures(row) {
            if !device_key::verify(signer, &message, &unhex(signature)) {
                return Err(format!("a signature on roster row {cid} does not verify"));
            }
        }
    }
    Ok(())
}

// --- the live hosting files ---------------------------------------------------------------------

fn read_agreement(sample: &[u8]) -> Result<(), String> {
    let dir = private_dir();
    let path = dir.path().join("agreement.json");
    std::fs::write(&path, sample).map_err(|error| error.to_string())?;
    live_host::sample::read_agreement(&path)
}

fn read_consent(sample: &[u8]) -> Result<(), String> {
    let dir = private_dir();
    live_host::sample::read_consent(dir.path(), sample, device_key(1).did_key())
}

// --- the payload store --------------------------------------------------------------------------

const PAYLOAD: &[u8] = b"one stored object";

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .expect("runtime")
}

/// A payload directory as one JSON object: each file's bytes in hex, each directory as null.
fn payload_store(format: PayloadFormat) -> Vec<u8> {
    let dir = private_dir();
    let root = dir.path().join("payload");
    crate::payload::select_format(&root, format).expect("select the format");
    runtime().block_on(async {
        let opened = open_payload_store(&root, Access::Owner)
            .await
            .expect("open the payload store");
        assert_eq!(opened.format, format);
        opened
            .store
            .put_blob_verified(
                &BlobCid::compute_bytes(PAYLOAD),
                bytes::Bytes::from_static(PAYLOAD),
            )
            .await
            .expect("store an object");
    });
    let mut tree = BTreeMap::new();
    collect(&root, &root, &mut tree);
    let mut text = serde_json::to_string_pretty(&tree).expect("payload tree JSON");
    text.push('\n');
    text.into_bytes()
}

fn collect(root: &Path, dir: &Path, tree: &mut BTreeMap<String, Option<String>>) {
    for entry in std::fs::read_dir(dir).expect("payload directory") {
        let path = entry.expect("payload entry").path();
        let name = path
            .strip_prefix(root)
            .expect("inside the store")
            .display()
            .to_string();
        if path.is_dir() {
            tree.insert(name, None);
            collect(root, &path, tree);
        } else {
            let bytes = std::fs::read(&path).expect("payload file");
            tree.insert(name, Some(eprfs_meta::hex_lower(&bytes)));
        }
    }
}

fn read_payload_store(sample: &[u8]) -> Result<(), String> {
    let tree: BTreeMap<String, Option<String>> =
        serde_json::from_slice(sample).map_err(|error| error.to_string())?;
    let dir = private_dir();
    let root = dir.path().join("payload");
    let private = |path: &Path| {
        std::fs::create_dir_all(path)?;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
    };
    private(&root).map_err(|error| error.to_string())?;
    for (name, hex) in &tree {
        let path = root.join(name);
        match hex {
            None => private(&path),
            Some(hex) => std::fs::write(&path, unhex(hex)).and_then(|()| {
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
            }),
        }
        .map_err(|error| format!("{name}: {error}"))?;
    }
    runtime().block_on(async {
        let opened = open_payload_store(&root, Access::Owner)
            .await
            .map_err(|error| error.to_string())?;
        let held = opened
            .store
            .fetch_blob(&BlobCid::compute_bytes(PAYLOAD), FetchPolicy::LocalOnly)
            .await
            .map_err(|error| error.to_string())?;
        if held.bytes != PAYLOAD {
            return Err("the stored object read back differently".into());
        }
        Ok(())
    })
}

fn unhex(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).expect("hex byte"))
        .collect()
}
