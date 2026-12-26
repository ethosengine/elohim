use std::collections::{BTreeMap, BTreeSet};

use elohim_epr_rea::{atom_cid, AgentRef, Magnitude};
use eprfs_core::BlobCid;
use eprfs_peer::{
    CrossingAllowList, DeviceHead, FoldCoverage, NackLeaf, OwnAnnounce, ShapeRegistry, StorePlace,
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

/// The halts that stand in a log of `records`, each 10 bytes, by `heads`, with [`A`] admitted.
fn standing_of(records: &[(Cid, FlowRecord)], heads: &HeadTable) -> Vec<Halt> {
    standing_with(records, heads, &[A])
}

fn standing_with(records: &[(Cid, FlowRecord)], heads: &HeadTable, admitted: &[&str]) -> Vec<Halt> {
    let records: Vec<_> = (0..)
        .step_by(10)
        .zip(records)
        .map(|(at, (cid, record))| (at, *cid, record.clone()))
        .collect();
    let end = u64::try_from(records.len()).unwrap() * 10;
    let log = LeaseStore::from_records_with_offsets(end, records.iter().cloned());
    standing(&records, &log, heads, admitted)
}

fn stands(records: &[(Cid, FlowRecord)]) -> Vec<String> {
    standing_of(records, &HeadTable::default())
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
    let halts = standing_of(std::slice::from_ref(&folded), &HeadTable::default());
    assert_eq!(halts[0].cid, written.0.to_string());
    assert_eq!(halts[0].device.as_deref(), Some(A));
    let by_folded = event(folded.0, &UNHALT);
    assert_eq!(stands(&[folded.clone(), by_folded]).len(), 1);
    let by_written = event(written.0, &UNHALT);
    assert_eq!(stands(&[folded, by_written]), Vec::<String>::new());
}

/// A fold cut short may have brought a device's unhalt and not the halt that device pulled beside
/// it. So a folded unhalt counts only inside its device's last whole fold.
#[test]
fn a_folded_unhalt_counts_only_inside_the_whole_fold_it_came_with() {
    let halt = halt_of("one", Some("did:key:third"));
    let written = halt_of("one", None).0;
    let lift = event(written, &[UNHALT[0], UNHALT[1], "via:did:key:a"]);
    let fold = |coverage: Option<(u64, u64)>| {
        heads(Some(DeviceHead {
            coverage: coverage.map(|(events, log_offset)| FoldCoverage { events, log_offset }),
            ..head()
        }))
    };
    let log = [halt.clone(), lift.clone()];
    assert_eq!(standing_of(&log, &fold(Some((1, 20)))), []);
    for (name, table) in [
        ("beyond the whole fold", fold(Some((0, 10)))),
        ("a count the log does not hold", fold(Some((2, 20)))),
        ("no coverage", fold(None)),
        ("no head of that device", HeadTable::default()),
    ] {
        let stands = standing_of(&log, &table);
        assert_eq!(stands.len(), 1, "{name}");
        assert_eq!(stands[0].lift_not_counted.as_deref(), Some(A), "{name}");
        let said = line(&stands[0]);
        assert!(
            said.contains("an unhalt from did:key:a names it and does not count yet"),
            "{said}"
        );
        assert!(said.contains("lift the stop here"), "{said}");
        // This device's own counts wherever it stands.
        let own = [halt.clone(), lift.clone(), event(written, &UNHALT)];
        assert_eq!(standing_of(&own, &table), [], "{name}");
    }
    // Beyond the whole fold a halt still halts.
    let late = [lift, halt_of("late", Some(A))];
    assert_eq!(standing_of(&late, &fold(Some((1, 10)))).len(), 1);
}

/// A's unhalt and its own stop came in one root, and the stop did not arrive. A late head of an older
/// root was then folded whole, so its coverage counts the unhalt. The roster drops A, and the daemon
/// has not read that yet.
#[test]
fn an_unhalt_of_a_device_off_the_roster_does_not_count() {
    let halt = halt_of("one", None);
    let log = [
        halt.clone(),
        event(halt.0, &[UNHALT[0], UNHALT[1], "via:did:key:a"]),
    ];
    let table = heads(Some(DeviceHead {
        coverage: Some(FoldCoverage {
            events: 1,
            log_offset: 20,
        }),
        ..head()
    }));
    let stands = standing_with(&log, &table, &[]);
    assert_eq!(stands.len(), 1);
    let said = line(&stands[0]);
    assert!(said.contains("the roster does not admit"), "{said}");
    // Its own stop still counts.
    let own = [halt_of("its own", Some(A))];
    assert_eq!(standing_with(&own, &table, &[]).len(), 1);
    // Admitted and settled, it lifts.
    assert_eq!(standing_with(&log, &table, &[A]), []);
}

/// A mark leaves the device unknown and changes nothing about which stops stand.
#[test]
fn a_marked_device_is_unknown_and_a_stop_lifted_long_ago_stays_lifted() {
    let halt = halt_of("one", None);
    let log = [
        halt.clone(),
        event(halt.0, &[UNHALT[0], UNHALT[1], "via:did:key:a"]),
    ];
    let mut table = heads(Some(DeviceHead {
        coverage: Some(FoldCoverage {
            events: 1,
            log_offset: 20,
        }),
        ..head()
    }));
    let unknown = |table: &HeadTable| {
        let records = (0..).step_by(10).zip(log.clone());
        let store = LeaseStore::from_records_with_offsets(
            20,
            records.map(|(at, (cid, record))| (at, cid, record)),
        );
        view(&store, table, &[A], NOW, FRESH).unknown
    };
    assert_eq!(unknown(&table), []);
    mark(&mut table);
    let marked = Unknown {
        device: Some(A.into()),
        cause: NOT_FOLDED,
    };
    assert_eq!(unknown(&table), [marked]);
    // Such a device answers that it has no head, for as long as that lasts.
    assert!(NOT_FOLDED.contains("cannot project its log"));
    assert_eq!(standing_of(&log, &table), []);
    // Accepted by a person: what the numbers say does not bring the doubt back.
    table.channel.unsettled = Some(BTreeSet::new());
    table.channel.advertised.insert(A.into(), 8);
    assert_eq!(unknown(&table), []);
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
    let why = |cid, record| {
        standing_of(&[(cid, record)], &HeadTable::default())[0]
            .why
            .clone()
    };
    assert_eq!(why(cid, record), "a[2Jbc");
    let (cid, record) = halt_of(&"x".repeat(9000), Some(A));
    assert_eq!(why(cid, record).len(), WHY_MAX);
}

#[test]
fn a_why_is_one_line_of_1_to_500_characters() {
    assert!(checked_why("a red ref moved").is_ok());
    assert!(checked_why(&"é".repeat(500)).is_ok());
    for bad in ["", "  ", "two\nlines", "a\u{1b}b", &"x".repeat(501)] {
        assert!(checked_why(bad).is_err(), "{bad:?}");
    }
}

/// A note refuses the kinds the channel cannot withhold, and what a landing is decided by.
#[test]
fn a_note_refuses_every_kind_that_always_crosses() {
    use crate::flow::{
        carry::landing_offer::LANDING_OFFER_KIND,
        note::{doubt_writer, landing_writer},
    };
    for kind in eprfs_peer::LANDING_STOP_KINDS {
        assert!(landing_writer(kind).is_some(), "{kind}");
    }
    assert!(landing_writer(super::LANDING_GRANT).is_some());
    assert!(landing_writer(LANDING_OFFER_KIND).is_some());
    assert!(landing_writer("accepted").is_some());
    assert!(landing_writer("landed").is_none());
    for kind in [eprfs_peer::DOUBT_ASKED, eprfs_peer::DOUBT_ACCEPTED] {
        assert!(doubt_writer(kind).is_some(), "{kind}");
    }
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

/// What a person is told names the command, and no file to edit.
#[test]
fn a_doubt_that_a_person_may_accept_names_the_command_for_it() {
    for told in [REFUSED_HERE, NOT_FOLDED] {
        for named in ["`epr flow accept-doubt`", "`epr flow halt`", "ask"] {
            assert!(told.contains(named), "{named}: {told}");
        }
        for by_hand in [
            "remove",
            "take it out",
            "stop `epr peer serve`",
            "unsettled",
        ] {
            assert!(!told.contains(by_hand), "{by_hand}: {told}");
        }
    }
}

/// The record of an accepted doubt crosses under no policy, also one that lists its kind, and nobody
/// takes it for a stop, for a lift, or for the end of a grant.
#[test]
fn an_accepted_doubt_never_crosses_and_is_no_stop() {
    let kinds = [
        DOUBT_ASKED,
        eprfs_peer::DOUBT_ACCEPTED,
        "halt",
        "unhalt",
        "grant-end",
    ];
    let all = CrossingAllowList::new([(LANDING_MEASURE, kinds)], &ShapeRegistry::default());
    let halt = halt_of("one", None);
    for kind in kinds {
        let slots = [
            format!("reason:{kind}"),
            "measure:dev-landing@1".into(),
            "env:why=asked there".into(),
        ];
        let slots = slots.each_ref().map(String::as_str);
        let (_, written) = event(halt.0, &slots);
        let here = without_measure(written.clone());
        let admitted = |record: &FlowRecord| match record {
            FlowRecord::Event(event) => all.admits(event),
            _ => panic!("an event"),
        };
        assert!(admitted(&written), "{kind}");
        assert!(!admitted(&here), "{kind}");
        let here = (here.cid().unwrap(), here);
        assert_eq!(stands(std::slice::from_ref(&here)), Vec::<String>::new());
        assert_eq!(stands(&[halt.clone(), here]), [halt.0.to_string()]);
    }
}

/// A stop that no other device would be sent is not written at all.
#[test]
fn a_stop_that_would_not_cross_is_not_recorded() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = LocalFlowStore::open(dir.path()).unwrap();
    for extra in ["reason:landed", "measure:other@1", "via:did:key:a"] {
        let (_, record) = event(cid("scope"), &[HALT[0], HALT[1], extra]);
        assert!(append_crossing(&mut store, record).is_err(), "{extra}");
    }
    assert_eq!(store.records().unwrap().len(), 0);
    append_crossing(&mut store, halt_of("one", None).1).unwrap();
    assert_eq!(store.records().unwrap().len(), 1);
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
        highest_at: None,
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
    table.channel.unsettled = Some(BTreeSet::new());
    if let Some(head) = head {
        table.channel.advertised.insert(A.into(), head.seq);
        table.devices.insert(A.into(), head);
    }
    table
}

fn mark(table: &mut HeadTable) {
    table.channel.unsettled = Some(BTreeSet::from([A.to_string()]));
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
    // Nothing of it was ever here.
    let never = view(&log(0), &heads(None), &[A], NOW, FRESH);
    assert_eq!(never.unknown, []);
    assert_eq!(
        never.not_heard,
        [NotHeard {
            device: A.into(),
            since: None
        }]
    );
    // An unreadable policy cannot tell a silent device from another.
    let old = heads(Some(DeviceHead {
        folded_at: NOW - 1,
        ..head()
    }));
    let seen = view(&log(2), &old, &[A], NOW, None);
    let expected = Unknown {
        device: None,
        cause: NO_POLICY,
    };
    assert_eq!(seen.unknown, [expected]);
    assert_eq!(seen.not_heard.len(), 1);
}

/// Refused station records cannot be stops, whatever else was refused beside them can.
#[test]
fn only_a_refused_record_that_could_be_a_stop_is_in_doubt() {
    let mut table = heads(Some(head()));
    let nacks = table.nacks.entry(A.into()).or_default();
    nacks.refused.insert("a station record".into());
    nacks.unrelated.insert("a station record".into());
    assert_eq!(see(&table).unknown, []);
    let nacks = table.nacks.entry(A.into()).or_default();
    nacks.refused.insert("something else".into());
    assert_eq!(see(&table).unknown.len(), 1);
    // A one-shot fold may leave only that of a device. It is still named once the roster drops it.
    table.devices.clear();
    table.channel.advertised.clear();
    assert_eq!(view(&log(2), &table, &[], NOW, FRESH).not_admitted, [A]);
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
            "quarantined",
            |table| {
                let nacks = table.nacks.entry(A.into()).or_default();
                nacks.quarantined.insert("x".into());
            },
            REFUSED_HERE,
        ),
        (
            "another root heard, or a whole fold not confirmed",
            mark,
            NOT_FOLDED,
        ),
        (
            "a head heard and none ever folded",
            |table| {
                table.devices.clear();
                mark(table);
            },
            NOT_FOLDED,
        ),
        (
            "a table of a daemon that does not know the rule",
            |table| table.channel.unsettled = None,
            OLD_SERVE,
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
        // A device that is not admitted is named and blocks nothing.
        let named = View {
            not_admitted: vec![A.into()],
            ..View::default()
        };
        assert_eq!(view(&log(2), &table, &[], NOW, FRESH), named);
    }
    // Records of it are held, and neither a head heard nor a whole fold is on record.
    let expected = Unknown {
        device: Some(A.into()),
        cause: NEVER_WHOLE,
    };
    assert_eq!(see(&heads(None)).unknown, [expected]);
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
        digest: None,
    };
    let own = |entries: Vec<OwnAnnounce>| {
        let mut table = heads(Some(head()));
        table.own_log = entries;
        view(&store, &table, &[A], NOW, FRESH).unknown
    };
    let good = logged(3, store.events().last());
    assert_eq!(own(vec![logged(0, None), good.clone()]), []);
    let lost = [Unknown {
        device: None,
        cause: OWN_LOG_LOST,
    }];
    for (name, entry) in [
        ("another event there", logged(3, store.events().first())),
        ("a shorter log", logged(4, store.events().last())),
        ("no event named", logged(3, None)),
    ] {
        // Wherever in the table the entry sits.
        assert_eq!(own(vec![entry.clone(), good.clone()]), lost, "{name}");
        assert_eq!(own(vec![good.clone(), entry]), lost, "{name}");
    }
    // It announced, and the table no longer says from which log.
    let mut table = heads(Some(head()));
    let signer = |_: &[u8]| Vec::new();
    table.own = Some(
        eprfs_peer::ChannelHead::sign(
            "me".into(),
            BlobCid::compute(b"own root"),
            1,
            1,
            BTreeMap::new(),
            &signer,
        )
        .unwrap(),
    );
    let unsaid = [Unknown {
        device: None,
        cause: OWN_LOG_UNSAID,
    }];
    assert_eq!(view(&store, &table, &[A], NOW, FRESH).unknown, unsaid);
    table.own_log = vec![good];
    assert_eq!(view(&store, &table, &[A], NOW, FRESH).unknown, []);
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

    // What is written later is read from where the first read ended.
    let mut ours = ours;
    store.append(halt_of("three", None).1).unwrap();
    read_on(dir.path(), &mut ours).unwrap();
    assert_eq!(starts(&ours), starts(&read_log(dir.path()).unwrap()));
    assert_eq!(ours.records.len(), 4);
    // A log cut short meanwhile is another log.
    std::fs::write(&path, "").unwrap();
    assert!(read_on(dir.path(), &mut ours).is_err());
}

/// A record is read whole or not at all: its writer holds the lock until the last byte.
#[test]
fn a_log_is_not_read_in_the_middle_of_a_write() {
    use std::io::Write as _;

    let dir = tempfile::tempdir().unwrap();
    let mut store = LocalFlowStore::open(dir.path()).unwrap();
    store.append(halt_of("one", None).1).unwrap();
    let text = std::fs::read_to_string(store.log_path()).unwrap();
    let (first, rest) = text.split_at(text.len() / 2);
    let mut file = File::create(store.log_path()).unwrap();
    file.lock().unwrap();
    file.write_all(first.as_bytes()).unwrap();
    let root = dir.path().to_path_buf();
    let reader = std::thread::spawn(move || read_log(&root).map(|log| log.records.len()));
    std::thread::sleep(Duration::from_millis(300));
    file.write_all(rest.as_bytes()).unwrap();
    file.unlock().unwrap();
    assert_eq!(reader.join().unwrap().unwrap(), 1);
}

/// Whoever holds the log's lock reads on through its own handle. Any other handle, also one of the same
/// process, waits for that lock.
#[test]
fn the_holder_of_the_logs_lock_reads_on_without_waiting_for_itself() {
    use elohim_device_runtime::flock::Flock;

    let dir = tempfile::tempdir().unwrap();
    let mut store = LocalFlowStore::open(dir.path()).unwrap();
    store.append(halt_of("one", None).1).unwrap();
    let mut log = read_log(dir.path()).unwrap();
    store.append(halt_of("two", None).1).unwrap();
    let lock = |path: &Path| {
        let file = File::open(path).unwrap();
        Flock::exclusive_within(file, Duration::ZERO, Duration::ZERO).unwrap()
    };
    let held = lock(store.log_path()).expect("nobody else holds it");
    assert!(
        lock(store.log_path()).is_err(),
        "a second handle is refused"
    );

    let root = dir.path().to_path_buf();
    let (done, read) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let result = read_on_held(&root, held.file(), &mut log);
            done.send(result.is_ok()).unwrap();
        });
        let read = read.recv_timeout(Duration::from_secs(10));
        drop(held.file().unlock());
        assert_eq!(read, Ok(true), "it did not wait for itself");
    });
    drop(held);
    let whole = read_log(dir.path()).unwrap();
    assert_eq!(log.records.len(), 2);
    assert_eq!(log.end_offset, whole.end_offset);

    // A lock on a file that is no longer the log keeps nobody out of the log.
    let held = lock(store.log_path()).unwrap();
    let copy = dir.path().join("copy");
    std::fs::copy(store.log_path(), &copy).unwrap();
    std::fs::rename(&copy, store.log_path()).unwrap();
    let refused = read_on_held(dir.path(), held.file(), &mut log).unwrap_err();
    assert!(refused.to_string().contains("replaced"), "{refused}");
}

/// `folded` is a claim that the device holds the record, so every doubt reads as something else.
#[test]
fn a_device_holds_a_record_only_when_it_acknowledged_it_and_refused_nothing_unnamed() {
    let store = log(0);
    let record = store.events()[0].to_string();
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
            digest: None,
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
    let why = |me, states: &[&'static str], silent: usize| {
        let named = |n: usize| format!("did:key:{n}");
        let devices: Vec<_> = (0..)
            .zip(states)
            .map(|(n, state)| Reception {
                device: named(n),
                state,
            })
            .collect();
        let silent: Vec<_> = (0..silent)
            .map(|n| NotHeard {
                device: named(n),
                since: None,
            })
            .collect();
        nobody_takes_it(me, &devices, &silent).unwrap_or("sent")
    };
    assert!(why(None, &[], 0).contains("no roster"));
    assert!(why(Some("me"), &[], 0).contains("no other device"));
    assert!(why(Some("me"), &["waiting", "waiting"], 2).contains("cut off"));
    assert_eq!(why(Some("me"), &["waiting", "waiting"], 1), "sent");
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
    assert!(text.contains("a head it signed to announce"), "{text}");
    assert!(
        text.contains("not heard: did:key:a (last folded never); this record takes effect there"),
        "{text}"
    );
}

/// What a person accepted goes with the view, so that whoever decides on it can name it.
#[test]
fn the_view_names_the_devices_whose_doubt_was_accepted() {
    let mut table = heads(Some(head()));
    let word = serde_json::from_value(serde_json::json!({ "event": "the record of it" })).unwrap();
    table.channel.accepted.insert(A.into(), word);
    let fold = DeviceFold {
        root: "/served".into(),
        me: Some("did:key:me".into()),
        admission: None,
        heads: Some(table),
        freshness_s: FRESH,
        max_skew_s: None,
    };
    let log = FlowRecordPrefix {
        end_offset: 0,
        records: Vec::new(),
    };
    let now = DateTime::<Utc>::from_timestamp_millis(i64::try_from(NOW).unwrap()).unwrap();
    let (_, view) = reading(&fold, &log, &indexed(&log), now);
    assert_eq!(view.accepted, [A]);
}
