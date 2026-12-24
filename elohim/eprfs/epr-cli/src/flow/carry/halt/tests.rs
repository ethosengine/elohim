use std::collections::BTreeMap;

use elohim_epr_rea::{atom_cid, AgentRef, Magnitude};
use eprfs_core::BlobCid;
use eprfs_peer::{
    CrossingAllowList, DeviceHead, FoldCoverage, NackLeaf, ShapeRegistry, StorePlace,
};

use super::*;

const A: &str = "did:key:a";
const NOW: u64 = 1_000_000_000;
const FRESH: Option<u64> = Some(90);

fn cid(label: &str) -> Cid {
    atom_cid(&label.to_string()).unwrap()
}

/// One landing event with exactly these slots after its tag and subject.
fn event(resource: Cid, slots: &[&str]) -> (Cid, FlowRecord) {
    let mut classified_as = vec!["dev-landing:fixture".to_string(), String::new()];
    classified_as.extend(slots.iter().map(ToString::to_string));
    let record = FlowRecord::Event(FlowEvent {
        action: ReaVerb::Cite,
        provider: AgentRef("human:fixture".into()),
        receiver: AgentRef("repo:fixture".into()),
        resource,
        quantity: Magnitude::Count {
            value: 1.0,
            unit: "dev-landing".into(),
        },
        process: None,
        in_scope_of: cid("scope"),
        fulfills: Vec::new(),
        satisfies: Vec::new(),
        occurred_at: "2026-01-02T00:00:00Z".into(),
        classified_as,
    });
    (record.cid().unwrap(), record)
}

const HALT: [&str; 2] = ["reason:halt", "measure:dev-landing@1"];
const UNHALT: [&str; 2] = ["reason:unhalt", "measure:dev-landing@1"];

fn halt_of(why: &str, via: Option<&str>) -> (Cid, FlowRecord) {
    let mut slots = vec![
        HALT[0].to_string(),
        HALT[1].to_string(),
        format!("env:why={why}"),
    ];
    slots.extend(via.map(|via| format!("via:{via}")));
    event(
        cid("scope"),
        &slots.iter().map(String::as_str).collect::<Vec<_>>(),
    )
}

fn stands(records: &[(Cid, FlowRecord)]) -> Vec<String> {
    standing(records.iter().map(|(cid, record)| (cid, record)))
        .into_iter()
        .map(|halt| halt.cid)
        .collect()
}

#[test]
fn an_unhalt_lifts_the_one_halt_it_names_whatever_the_order() {
    let (first, second) = (halt_of("one", None), halt_of("two", None));
    let lift = |on: &(Cid, FlowRecord)| event(on.0, &UNHALT);
    assert_eq!(stands(&[]), Vec::<String>::new());
    assert_eq!(stands(&[first.clone(), second.clone()]).len(), 2);
    assert_eq!(
        stands(&[first.clone(), second.clone(), lift(&first)]),
        [second.0.to_string()]
    );
    assert_eq!(
        stands(&[lift(&second), lift(&first), second.clone(), first.clone()]),
        Vec::<String>::new()
    );
}

/// A fold adds `via:` and so a new CID. An unhalt from any device names the one the halt was
/// written with.
#[test]
fn a_folded_halt_is_known_by_the_cid_its_own_device_gave_it() {
    let written = halt_of("one", None);
    let folded = halt_of("one", Some(A));
    assert_ne!(written.0, folded.0);
    let halts = standing([(&folded.0, &folded.1)]);
    assert_eq!(halts[0].cid, written.0.to_string());
    assert_eq!(halts[0].device.as_deref(), Some(A));
    let by_folded = event(folded.0, &UNHALT);
    assert_eq!(stands(&[folded.clone(), by_folded]).len(), 1);
    let by_written = event(written.0, &[UNHALT[0], UNHALT[1], "via:did:key:other"]);
    assert_eq!(stands(&[folded, by_written]), Vec::<String>::new());
}

#[test]
fn a_malformed_halt_halts_and_a_malformed_unhalt_lifts_nothing() {
    for slots in [
        vec!["reason:halt", "measure:dev-landing@1"],
        vec!["reason:halt", "reason:landed", "measure:dev-landing@1"],
        vec!["reason:halt", "reason:unhalt", "measure:dev-landing@1"],
        vec!["reason:halt", "measure:dev-landing@1", "measure:other@1"],
        vec![
            "reason:halt",
            "measure:dev-landing@1",
            "env:at=never",
            "env:why",
        ],
        vec!["reason:halt", "measure:dev-landing@1", "via:a", "via:b"],
    ] {
        assert_eq!(stands(&[event(cid("scope"), &slots)]).len(), 1, "{slots:?}");
    }
    let halt = halt_of("one", None);
    for slots in [
        vec!["reason:unhalt"],
        vec!["reason:unhalt", "measure:other@1"],
        vec!["reason:unhalt", "measure:dev-landing@1", "measure:other@1"],
        vec!["reason:unhalt", "reason:landed", "measure:dev-landing@1"],
        vec!["reason:unhalt", "reason:unhalt", "measure:dev-landing@1"],
        vec!["reason:withdraw", "measure:dev-landing@1"],
    ] {
        let lift = event(halt.0, &slots);
        assert_eq!(stands(&[halt.clone(), lift]).len(), 1, "{slots:?}");
    }
    let not_halts = [
        event(cid("scope"), &["reason:halt", "measure:other@1"]),
        event(cid("scope"), &["reason:grant-end", "measure:dev-landing@1"]),
    ];
    assert_eq!(stands(&not_halts), Vec::<String>::new());
}

#[test]
fn another_devices_words_reach_the_terminal_without_control_characters() {
    let (cid, record) = halt_of("a\u{1b}[2Jb\nc", Some(A));
    assert_eq!(standing([(&cid, &record)])[0].why, "a[2Jbc");
    let (cid, record) = halt_of(&"x".repeat(9000), Some(A));
    assert_eq!(standing([(&cid, &record)])[0].why.len(), WHY_MAX);
}

#[test]
fn a_why_is_one_line_of_1_to_500_characters() {
    assert!(checked_why("a red ref moved").is_ok());
    assert!(checked_why(&"é".repeat(500)).is_ok());
    for bad in ["", "  ", "two\nlines", "a\u{1b}b", &"x".repeat(501)] {
        assert!(checked_why(bad).is_err(), "{bad:?}");
    }
}

/// The kinds a note refuses are the kinds the channel cannot withhold.
#[test]
fn a_note_refuses_every_kind_that_always_crosses() {
    assert_eq!(
        crate::flow::note::STOP_KINDS,
        eprfs_peer::LANDING_STOP_KINDS
    );
    let nothing = CrossingAllowList::new(
        Vec::<(String, Vec<String>)>::new(),
        &ShapeRegistry::default(),
    );
    for slots in [HALT, UNHALT] {
        let (_, record) = event(cid("scope"), &slots);
        let FlowRecord::Event(event) = record else {
            panic!("an event");
        };
        assert!(nothing.admits(&event));
    }
}

/// A log of `folded` events from [`A`] and then one of this device's own. Every record is 10 bytes.
fn log(folded: usize) -> LeaseStore {
    let mut records: Vec<_> = (0..folded)
        .map(|n| halt_of(&n.to_string(), Some(A)))
        .collect();
    records.push(halt_of("own", None));
    let end = u64::try_from(records.len()).unwrap() * 10;
    LeaseStore::from_records_with_offsets(
        end,
        (0..)
            .step_by(10)
            .zip(records)
            .map(|(at, (cid, record))| (at, cid, record)),
    )
}

fn head() -> DeviceHead {
    DeviceHead {
        seq: 7,
        root: BlobCid::compute(b"a root"),
        at: 1,
        folded: BTreeMap::new(),
        folded_at: NOW,
        events_folded: 2,
        nack: NackLeaf::default(),
        coverage: Some(FoldCoverage {
            events: 2,
            log_offset: 20,
        }),
    }
}

fn heads(head: Option<DeviceHead>) -> HeadTable {
    let mut table = HeadTable {
        store: Some(StorePlace {
            root: "/served".into(),
            log: "/served/flows.jsonl".into(),
        }),
        ..HeadTable::default()
    };
    if let Some(head) = head {
        table.channel.advertised.insert(A.into(), head.seq);
        table.devices.insert(A.into(), head);
    }
    table
}

fn see(heads: &HeadTable) -> View {
    view(&log(2), heads, &[A], NOW, FRESH)
}

#[test]
fn a_silent_device_is_named_and_leaves_nothing_unknown() {
    assert_eq!(see(&heads(Some(head()))), View::default());
    for (age, silent) in [(90_000_i64, false), (90_001, true), (-1, true)] {
        let folded_at = NOW.checked_add_signed(-age).unwrap();
        let seen = see(&heads(Some(DeviceHead {
            folded_at,
            ..head()
        })));
        assert_eq!(seen.unknown, [], "{age}");
        assert_eq!(seen.not_heard.len(), usize::from(silent), "{age}");
        assert!(seen.not_heard.iter().all(|device| device.since.is_some()));
    }
    let never = see(&heads(None));
    assert_eq!(never.unknown, []);
    assert_eq!(
        never.not_heard,
        [NotHeard {
            device: A.into(),
            since: None
        }]
    );
    // An unreadable budget vouches for nobody and blocks nothing.
    let old = heads(Some(DeviceHead {
        folded_at: NOW - 1,
        ..head()
    }));
    let seen = view(&log(2), &old, &[A], NOW, None);
    assert_eq!((seen.unknown.len(), seen.not_heard.len()), (0, 1));
}

#[test]
fn what_was_heard_and_cannot_be_read_is_unknown() {
    type Spoil = fn(&mut HeadTable);
    let cases: [(&str, Spoil, &str); 9] = [
        (
            "refused",
            |table| {
                let nacks = table.nacks.entry(A.into()).or_default();
                nacks.refused.insert("x".into());
            },
            REFUSED_HERE,
        ),
        (
            "refused and no lease",
            |table| {
                let nacks = table.nacks.entry(A.into()).or_default();
                nacks.unrelated.insert("x".into());
            },
            REFUSED_HERE,
        ),
        (
            "quarantined",
            |table| {
                let nacks = table.nacks.entry(A.into()).or_default();
                nacks.quarantined.insert("x".into());
            },
            REFUSED_HERE,
        ),
        (
            "a later head heard",
            |table| {
                table.channel.advertised.insert(A.into(), 8);
            },
            NOT_FOLDED,
        ),
        (
            "a head heard and none ever folded",
            |table| table.devices.clear(),
            NOT_FOLDED,
        ),
        (
            "no coverage",
            |table| table.devices.get_mut(A).unwrap().coverage = None,
            NOT_COVERED,
        ),
        (
            "fewer records than were folded",
            |table| {
                table.devices.get_mut(A).unwrap().coverage = Some(FoldCoverage {
                    events: 3,
                    log_offset: 20,
                });
            },
            NOT_COVERED,
        ),
        (
            "a boundary inside a record",
            |table| {
                table.devices.get_mut(A).unwrap().coverage = Some(FoldCoverage {
                    events: 2,
                    log_offset: 15,
                });
            },
            NOT_COVERED,
        ),
        (
            "a boundary past the log",
            |table| {
                table.devices.get_mut(A).unwrap().coverage = Some(FoldCoverage {
                    events: 2,
                    log_offset: 40,
                });
            },
            NOT_COVERED,
        ),
    ];
    for (name, spoil, cause) in cases {
        let mut table = heads(Some(head()));
        spoil(&mut table);
        let expected = Unknown {
            device: Some(A.into()),
            cause,
        };
        assert_eq!(see(&table).unknown, [expected], "{name}");
        // Silence does not excuse what is known to be unreadable.
        let later = view(&log(2), &table, &[A], NOW + 86_400_000, FRESH);
        assert_eq!(later.unknown.len(), 1, "{name}");
        // A device that is not admitted is not asked about.
        assert_eq!(view(&log(2), &table, &[], NOW, FRESH), View::default());
    }
    // Which log holds the stops is not known, whoever is admitted.
    let mut nowhere = heads(Some(head()));
    nowhere.store = None;
    let expected = Unknown {
        device: None,
        cause: NO_STORE,
    };
    assert_eq!(see(&nowhere).unknown, [expected]);
    // More than the last whole fold has arrived: nothing is missing.
    let mut more = heads(Some(head()));
    more.devices.get_mut(A).unwrap().coverage = Some(FoldCoverage {
        events: 1,
        log_offset: 10,
    });
    assert_eq!(see(&more).unknown, []);
}

#[test]
fn this_devices_own_log_must_still_hold_what_it_announced() {
    let store = log(2);
    let logged = |events: u64, last: Option<&Cid>| OwnAnnounce {
        seq: 1,
        root: BlobCid::compute(b"own root"),
        at: 1,
        events,
        last: last.map(ToString::to_string),
    };
    let own = |entries: Vec<OwnAnnounce>| {
        let mut table = heads(Some(head()));
        table.own_log = entries;
        view(&store, &table, &[A], NOW, FRESH).unknown
    };
    let good = logged(3, store.events.last());
    assert_eq!(own(vec![logged(0, None), good.clone()]), []);
    let lost = [Unknown {
        device: None,
        cause: OWN_LOG_LOST,
    }];
    for (name, entry) in [
        ("another event there", logged(3, store.events.first())),
        ("a shorter log", logged(4, store.events.last())),
        ("no event named", logged(3, None)),
    ] {
        // Wherever in the table the entry sits.
        assert_eq!(own(vec![entry.clone(), good.clone()]), lost, "{name}");
        assert_eq!(own(vec![good.clone(), entry]), lost, "{name}");
    }
}

/// The offsets and positions are the ones the daemon counts, envelopes and blank lines included.
#[test]
fn the_log_is_read_with_the_stores_own_offsets_and_creates_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let empty = read_log(dir.path()).unwrap();
    assert_eq!((empty.end_offset, empty.records.len()), (0, 0));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);

    let mut store = LocalFlowStore::open(dir.path()).unwrap();
    let envelope = event(
        cid("scope"),
        &["reason:claim", "measure:station-record@1", "via:did:key:a"],
    );
    store.append(halt_of("é", None).1).unwrap();
    store.append(envelope.1).unwrap();
    let path = store.log_path().to_path_buf();
    let mut text = std::fs::read_to_string(&path).unwrap();
    text.push('\n');
    std::fs::write(&path, text).unwrap();
    store.append(halt_of("two", None).1).unwrap();

    let ours = read_log(dir.path()).unwrap();
    let theirs = crate::flow::ledger_view::open_raw_for_crossing(dir.path())
        .unwrap()
        .records_with_offsets()
        .unwrap();
    let starts = |log: &FlowRecordPrefix| -> Vec<(u64, Cid)> {
        log.records.iter().map(|(at, cid, _)| (*at, *cid)).collect()
    };
    assert_eq!(ours.records.len(), 3);
    assert_eq!(starts(&ours), starts(&theirs));
    assert_eq!(ours.end_offset, theirs.end_offset);
}

/// `folded` is a claim that the device holds the record, so every doubt reads as something else.
#[test]
fn a_device_holds_a_record_only_when_it_acknowledged_it_and_refused_nothing_unnamed() {
    let store = log(0);
    let record = store.events[0].to_string();
    let state = |acked: Option<u64>, nack: NackLeaf, last: Option<&str>| {
        let mut table = heads(Some(DeviceHead {
            folded: acked
                .map(|seq| ("me".to_string(), seq))
                .into_iter()
                .collect(),
            nack,
            ..head()
        }));
        table.own_log.push(OwnAnnounce {
            seq: 5,
            root: BlobCid::compute(b"own root"),
            at: 1,
            events: 1,
            last: last.map(str::to_string),
        });
        reception(&store, &table, Some("me"), &record, A)
    };
    let listed = |cid: &str, total| NackLeaf {
        refused: vec![cid.into()],
        refused_total: total,
        ..NackLeaf::default()
    };
    let own = Some(record.as_str());
    assert_eq!(state(None, NackLeaf::default(), own), "waiting");
    assert_eq!(state(Some(4), NackLeaf::default(), own), "waiting");
    assert_eq!(state(Some(5), NackLeaf::default(), own), "folded");
    assert_eq!(state(Some(5), listed("another", 1), own), "folded");
    assert_eq!(state(Some(5), listed(&record, 1), own), "refused");
    assert_eq!(state(Some(5), listed(&record, 2), own), "refused");
    assert_eq!(state(Some(5), listed("another", 2), own), "unknown");
    assert_eq!(state(Some(4), listed("another", 2), own), "waiting");
    // An announcement counted over another log says nothing of this one.
    assert_eq!(state(Some(5), NackLeaf::default(), Some("x")), "waiting");
}

#[test]
fn a_record_nobody_is_known_to_take_is_not_sent() {
    let why = |me, others, silent| nobody_takes_it(me, others, silent).unwrap_or("sent");
    assert!(why(None, 0, 0).contains("no roster"));
    assert!(why(Some("me"), 0, 0).contains("no other device"));
    assert!(why(Some("me"), 2, 2).contains("cut off"));
    assert_eq!(why(Some("me"), 2, 1), "sent");
}

/// Sent, and one device is asleep: the person reads that it is not stopped yet.
#[test]
fn a_sent_record_names_the_device_it_has_not_reached() {
    let text = Recorded {
        kind: "halt",
        cid: "bafy".into(),
        sent: true,
        not_sent: None,
        devices: Vec::new(),
        not_heard: vec![NotHeard {
            device: A.into(),
            since: None,
        }],
    }
    .text();
    assert!(text.contains("announced to your other devices"), "{text}");
    assert!(
        text.contains("not heard: did:key:a (last folded never); this record takes effect there"),
        "{text}"
    );
}
