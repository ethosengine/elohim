//! Signed channel heads and how a device judges another device's head: the signature against the
//! device's did:key, admission, and per-device `seq` order (spec §3.2–§3.3; review focus item 4).

mod support;

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use eprfs_core::BlobCid;
use eprfs_peer::{
    topic_for, Channel, ChannelHead, FoldCoverage, HeadTable, HeadVerdict, PeerError,
    ANNOUNCE_DEBOUNCE, MAX_CROSSING_DROP_ROWS_PER_RULE_GROUP, OWN_LOG_LEN, REANNOUNCE_EVERY,
};
use support::{device, household, Household};

fn root(label: &str) -> BlobCid {
    BlobCid::compute(label.as_bytes())
}

fn head_of(h: &Household, from_b: bool, seq: u64, root_label: &str) -> ChannelHead {
    let dev = if from_b { &h.b } else { &h.a };
    ChannelHead::sign(
        dev.did.clone(),
        root(root_label),
        seq,
        1_000 + seq,
        BTreeMap::new(),
        &dev.signer(),
    )
    .expect("signs")
}

#[test]
fn head_signature_verifies_against_device_did() {
    let h = household();
    let mut folded = BTreeMap::new();
    folded.insert(h.b.did.clone(), 4);
    let head = ChannelHead::sign(
        h.a.did.clone(),
        root("r1"),
        7,
        1_792_769_518_961,
        folded,
        &h.a.signer(),
    )
    .expect("signs");
    head.verify(&h.a.did, &*h.verify).expect("verifies as A");
    assert!(matches!(
        head.verify(&h.b.did, &*h.verify),
        Err(PeerError::HeadSignature { .. })
    ));

    // The wire form round-trips and still verifies.
    let wire = head.to_wire().expect("encodes");
    let back = ChannelHead::from_wire(&wire).expect("decodes");
    assert_eq!(back, head);
    back.verify(&h.a.did, &*h.verify)
        .expect("verifies after the wire");

    // Every signed field is covered, the acknowledgement vector included.
    let mut tampered = head.clone();
    tampered.folded.insert(h.b.did.clone(), 5);
    assert!(tampered.verify(&h.a.did, &*h.verify).is_err(), "folded");
    let mut tampered = head.clone();
    tampered.seq = 8;
    assert!(tampered.verify(&h.a.did, &*h.verify).is_err(), "seq");
    let mut tampered = head.clone();
    tampered.root = root("r2");
    assert!(tampered.verify(&h.a.did, &*h.verify).is_err(), "root");
    let mut tampered = head;
    tampered.at += 1;
    assert!(tampered.verify(&h.a.did, &*h.verify).is_err(), "at");

    // Junk on the wire is refused, never half-read.
    assert!(ChannelHead::from_wire(b"not a head").is_err());
}

#[test]
fn forged_head_dropped_and_counted() {
    let h = household();
    let admission = h.admission();
    let mut channel = Channel::new(h.a.did.clone(), HeadTable::default());

    // A head that names B but was signed by a key that is not B's.
    let stranger = device("Stranger", 9);
    let forged = ChannelHead::sign(
        h.b.did.clone(),
        root("r1"),
        3,
        1,
        BTreeMap::new(),
        &stranger.signer(),
    )
    .expect("signs");
    assert_eq!(
        channel.judge(&forged, &admission, &*h.verify),
        HeadVerdict::Forged
    );
    // A genuine head whose seq was raised in transit.
    let mut raised = head_of(&h, true, 3, "r1");
    raised.seq = 99;
    assert_eq!(
        channel.judge(&raised, &admission, &*h.verify),
        HeadVerdict::Forged
    );
    // A validly signed head from a device the roster does not admit.
    let unadmitted = ChannelHead::sign(
        stranger.did.clone(),
        root("r1"),
        1,
        1,
        BTreeMap::new(),
        &stranger.signer(),
    )
    .expect("signs");
    let verify_all = support::verifier(&[&h.a, &h.b, &stranger]);
    assert_eq!(
        channel.judge(&unadmitted, &admission, &*verify_all),
        HeadVerdict::Unadmitted
    );
    // This device's own head, heard back over gossip, is neither folded nor counted.
    assert_eq!(
        channel.judge(&head_of(&h, false, 1, "r1"), &admission, &*h.verify),
        HeadVerdict::Own
    );

    let table = channel.table();
    assert_eq!(table.dropped.forged, 2);
    assert_eq!(table.dropped.unadmitted, 1);
    assert!(table.devices.is_empty(), "nothing was folded");
    assert_eq!(channel.last_folded(&h.b.did), None);

    // A genuine head is still folded after the forgeries.
    let genuine = head_of(&h, true, 3, "r1");
    assert_eq!(
        channel.judge(&genuine, &admission, &*h.verify),
        HeadVerdict::Fold
    );
}

#[test]
fn lower_seq_head_refused_as_rollback() {
    let h = household();
    let admission = h.admission();
    let mut channel = Channel::new(h.a.did.clone(), HeadTable::default());
    let now = Instant::now();

    let five = head_of(&h, true, 5, "r5");
    assert_eq!(
        channel.judge(&five, &admission, &*h.verify),
        HeadVerdict::Fold
    );
    channel.folded(&five, 2, None, Default::default(), 10_000, now);
    assert_eq!(channel.last_folded(&h.b.did), Some((5, &root("r5"))));

    let three = head_of(&h, true, 3, "r3");
    assert_eq!(
        channel.judge(&three, &admission, &*h.verify),
        HeadVerdict::Rollback
    );
    assert_eq!(
        channel.judge(&five, &admission, &*h.verify),
        HeadVerdict::Replayed
    );
    let table = channel.table();
    assert_eq!((table.dropped.rollback, table.dropped.replayed), (1, 1));
    let b = &table.devices[&h.b.did];
    assert_eq!((b.seq, &b.root, b.events_folded), (5, &root("r5"), 2));
    assert_eq!(b.folded_at, 10_000);

    // The table persists with its counters and reloads to the same state.
    let dir = tempfile::tempdir().expect("tempdir");
    table.save(dir.path()).expect("saves");
    assert_eq!(&HeadTable::load(dir.path()).expect("loads"), table);
    // An absent table is an empty one.
    let empty = tempfile::tempdir().expect("tempdir");
    assert_eq!(
        HeadTable::load(empty.path()).expect("loads"),
        HeadTable::default()
    );
}

/// A device whose head table was lost counts from 1 again. Until its numbers climb past the last
/// folded one, only the number it is marked with says that it has news.
#[test]
fn a_device_that_starts_counting_again_is_heard_and_not_folded_until_it_is() {
    let h = household();
    let admission = h.admission();
    let signed = |seq, label, at| {
        ChannelHead::sign(
            h.b.did.clone(),
            root(label),
            seq,
            at,
            BTreeMap::new(),
            &h.b.signer(),
        )
        .expect("signs")
    };
    for (seq, verdict) in [(1, HeadVerdict::Rollback), (9, HeadVerdict::Replayed)] {
        let mut channel = Channel::new(h.a.did.clone(), HeadTable::default());
        let judge = |channel: &mut Channel, head: &ChannelHead| {
            let verdict = channel.judge(head, &admission, &*h.verify);
            (verdict, channel.table().channel.advertised[&h.b.did])
        };
        let nine = signed(9, "r9", 100);
        assert_eq!(judge(&mut channel, &nine), (HeadVerdict::Fold, 9));
        channel.folded(&nine, 0, None, Default::default(), 1, Instant::now());

        // Announced again on the root folded here, it has no news.
        let same = signed(seq, "r9", 101);
        assert_eq!(judge(&mut channel, &same), (verdict, 9));
        let news = signed(seq, "a new count", 102);
        assert_eq!(judge(&mut channel, &news), (verdict, 10));
        // The folded head heard once more does not clear that.
        assert_eq!(judge(&mut channel, &nine), (HeadVerdict::Replayed, 10));
        // B hears that A folded 9 of its, and goes on from there.
        let ten = signed(10, "a new count", 103);
        assert_eq!(judge(&mut channel, &ten), (HeadVerdict::Fold, 10));
        channel.folded(&ten, 1, None, Default::default(), 2, Instant::now());
        assert_eq!(channel.table().devices[&h.b.did].seq, 10);
    }
}

/// Whoever resends what a device once signed changes nothing here, however often: it was signed
/// before the head folded last. Nor can they give it a later time.
#[test]
fn an_old_head_sent_again_leaves_the_last_fold_complete() {
    let h = household();
    let admission = h.admission();
    let mut channel = Channel::new(h.a.did.clone(), HeadTable::default());
    let last = head_of(&h, true, 9, "r9");
    channel.judge(&last, &admission, &*h.verify);
    channel.folded(&last, 0, None, Default::default(), 1, Instant::now());
    for _ in 0..3 {
        // Folded here once, or never seen here at all: both are old.
        for old in (1..9).map(|seq| head_of(&h, true, seq, &format!("r{seq}"))) {
            channel.judge(&old, &admission, &*h.verify);
            let mut later = old;
            later.at = last.at + 1;
            assert_eq!(
                channel.judge(&later, &admission, &*h.verify),
                HeadVerdict::Forged
            );
        }
    }
    assert_eq!(channel.table().dropped.rollback, 24);
    assert_eq!(channel.table().channel.advertised[&h.b.did], 9);
}

/// A device's clock ran fast, was set back, and the device went on. The head folded while it ran fast
/// changes nothing when it is sent again after any later fold, or after this device restarts.
#[test]
fn a_folded_head_sent_again_after_a_clock_was_set_back_changes_nothing() {
    let h = household();
    let admission = h.admission();
    let signed = |seq, label: &str, at| {
        ChannelHead::sign(
            h.b.did.clone(),
            root(label),
            seq,
            at,
            BTreeMap::new(),
            &h.b.signer(),
        )
        .expect("signs")
    };
    let mut table = HeadTable::default();
    let fold = |table: HeadTable, head: &ChannelHead| {
        let mut channel = Channel::new(h.a.did.clone(), table);
        assert_eq!(
            channel.judge(head, &admission, &*h.verify),
            HeadVerdict::Fold
        );
        channel.folded(head, 0, None, Default::default(), 1, Instant::now());
        channel
    };
    let fast = signed(5, "r5", 1_000_000);
    table = fold(table, &fast).table().clone();
    let dir = tempfile::tempdir().expect("tempdir");
    for seq in 6..30 {
        let mut channel = fold(table, &signed(seq, &format!("r{seq}"), 1_000 - seq));
        assert_eq!(
            channel.judge(&fast, &admission, &*h.verify),
            HeadVerdict::Rollback
        );
        assert_eq!(channel.table().channel.advertised[&h.b.did], seq);
        channel.table().save(dir.path()).expect("saves");
        table = HeadTable::load(dir.path()).expect("loads");
    }
    // One that counts again is still noticed, once its clock is above all that were folded.
    let mut channel = Channel::new(h.a.did.clone(), table);
    for (at, advertised) in [(1_000_000, 29), (1_000_001, 30)] {
        channel.judge(&signed(1, "a new count", at), &admission, &*h.verify);
        assert_eq!(channel.table().channel.advertised[&h.b.did], advertised);
    }
    // Once a head has that time or a later one, it alone is kept.
    let caught_up = signed(31, "r31", 1_000_002);
    let device = fold(channel.table().clone(), &caught_up).table().devices[&h.b.did].clone();
    assert_eq!((device.at, device.highest_at), (1_000_002, None));
}

#[test]
fn a_completed_head_and_its_coverage_share_one_atomic_table_write() {
    let h = household();
    let mut channel = Channel::new(h.a.did.clone(), HeadTable::default());
    let head = head_of(&h, true, 5, "covered-root");
    channel.folded(
        &head,
        2,
        Some(FoldCoverage {
            events: 7,
            log_offset: 4_096,
        }),
        Default::default(),
        10_000,
        Instant::now(),
    );
    let dir = tempfile::tempdir().expect("tempdir");
    channel.table().save(dir.path()).expect("one table save");

    let files: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(files, [HeadTable::FILE_NAME]);
    let value: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.path().join(HeadTable::FILE_NAME)).unwrap())
            .unwrap();
    let saved = &value["devices"][&h.b.did];
    assert_eq!(saved["seq"], 5);
    assert_eq!(saved["root"], head.root.to_string());
    assert_eq!(saved["coverage"]["events"], 7);
    assert_eq!(saved["coverage"]["log_offset"], 4_096);
    assert_eq!(HeadTable::load(dir.path()).unwrap(), *channel.table());
}

#[test]
fn folding_a_newer_head_reannounces_with_updated_ack() {
    let h = household();
    let mut channel = Channel::new(h.a.did.clone(), HeadTable::default());
    let signer = h.a.signer();
    let t0 = Instant::now();

    // Nothing to announce until this device has a channel root.
    assert!(!channel.due(t0));
    assert!(channel
        .announce(t0, 1, &signer)
        .expect("announce")
        .is_none());

    channel.changed(root("a1"), t0);
    assert!(!channel.due(t0), "a change waits out the debounce");
    let t1 = t0 + ANNOUNCE_DEBOUNCE;
    assert!(channel.due(t1));
    let first = channel
        .announce(t1, 2, &signer)
        .expect("announce")
        .expect("a head");
    assert_eq!((first.seq, &first.root), (1, &root("a1")));
    assert!(first.folded.is_empty());
    assert!(!channel.due(t1), "announced");

    // B's head with seq s carries new events: folding it schedules a re-announce.
    let s = 7;
    let from_b = head_of(&h, true, s, "b1");
    let t2 = t1 + Duration::from_secs(3);
    channel.folded(&from_b, 1, None, Default::default(), 3, t2);
    assert!(!channel.due(t2));
    let t3 = t2 + ANNOUNCE_DEBOUNCE;
    assert!(
        channel.due(t3),
        "the acknowledgement goes out within the debounce"
    );
    let ack = channel
        .announce(t3, 4, &signer)
        .expect("announce")
        .expect("a head");
    assert_eq!(ack.seq, 2, "seq strictly increases");
    assert_eq!(ack.folded.get(&h.b.did), Some(&s));
    ack.verify(&h.a.did, &*h.verify).expect("the ack is signed");

    // A newer head with the same root (B acknowledging us) is recorded, but acknowledging an
    // acknowledgement would ping-pong forever: no re-announce is scheduled for it.
    let echo = head_of(&h, true, s + 1, "b1");
    channel.folded(&echo, 0, None, Default::default(), 5, t3);
    assert!(!channel.due(t3 + ANNOUNCE_DEBOUNCE));
    // The periodic re-announce still carries it.
    let t4 = t3 + REANNOUNCE_EVERY;
    assert!(channel.due(t4));
    let periodic = channel
        .announce(t4, 6, &signer)
        .expect("announce")
        .expect("a head");
    assert_eq!(periodic.seq, 3);
    assert_eq!(periodic.folded.get(&h.b.did), Some(&(s + 1)));

    // A neighbour coming up hears the current head within the debounce.
    channel.neighbor_up(t4);
    assert!(channel.due(t4 + ANNOUNCE_DEBOUNCE));

    // The own head persists, so a restarted daemon keeps seq strictly increasing.
    let restarted = Channel::new(h.a.did.clone(), channel.table().clone());
    assert_eq!(restarted.table().own.as_ref().map(|o| o.seq), Some(3));
}

#[test]
fn crossing_drop_groups_evict_the_group_with_the_oldest_latest_refusal() {
    let mut table = HeadTable::default();
    table.record_crossing_drop("rules-a", "device-a", "measure", "kind", 10);
    table.record_crossing_drop("rules-a", "device-a", "measure", "kind", 11);
    table.record_crossing_drop("rules-a", "device-b", "measure", "kind", 12);
    table.record_crossing_drop("rules-b", "device", "measure", "kind", 20);
    table.record_crossing_drop("rules-c", "device", "measure", "kind", 30);
    table.record_crossing_drop("rules-d", "device", "measure", "kind", 40);

    let groups: Vec<_> = table
        .crossing_drop_rule_groups()
        .map(|(rules, _)| rules)
        .collect();
    assert_eq!(groups, ["rules-b", "rules-c", "rules-d"]);
    assert_eq!(table.evicted_totals["device-a"].count, 2);
    assert_eq!(table.evicted_totals["device-a"].last_seen, 11);
    assert_eq!(table.evicted_totals["device-b"].count, 1);
    assert_eq!(table.evicted_totals["device-b"].last_seen, 12);
}

#[test]
fn crossing_drop_rows_over_the_group_cap_are_counted_in_overflow() {
    let mut table = HeadTable::default();
    for index in 0..MAX_CROSSING_DROP_ROWS_PER_RULE_GROUP + 2 {
        table.record_crossing_drop(
            "rules",
            "device",
            "measure",
            &format!("kind-{index:02}"),
            u64::try_from(index).expect("test index fits u64"),
        );
    }

    assert_eq!(
        table.crossing_drop_entries("rules").count(),
        MAX_CROSSING_DROP_ROWS_PER_RULE_GROUP
    );
    let overflow = table
        .crossing_drop_overflow("rules")
        .expect("overflow counter");
    assert_eq!(overflow.count, 2);
    assert_eq!(
        (overflow.first_seen, overflow.last_seen),
        (
            u64::try_from(MAX_CROSSING_DROP_ROWS_PER_RULE_GROUP).unwrap(),
            u64::try_from(MAX_CROSSING_DROP_ROWS_PER_RULE_GROUP + 1).unwrap()
        )
    );
    assert_eq!(overflow.devices["device"].count, 2);

    let dir = tempfile::tempdir().expect("tempdir");
    table.save(dir.path()).expect("persist bounded table");
    let persisted = HeadTable::load(dir.path()).expect("reload bounded table");
    assert_eq!(
        persisted.crossing_drop_entries("rules").count(),
        MAX_CROSSING_DROP_ROWS_PER_RULE_GROUP
    );
    assert_eq!(persisted.crossing_drop_overflow("rules").unwrap().count, 2);
}

#[test]
fn evicting_a_crossing_drop_group_carries_its_overflow_into_sender_totals() {
    let mut table = HeadTable::default();
    for index in 0..MAX_CROSSING_DROP_ROWS_PER_RULE_GROUP + 2 {
        table.record_crossing_drop(
            "rules-a",
            "device-a",
            "measure",
            &format!("kind-{index:02}"),
            u64::try_from(index).unwrap(),
        );
    }
    table.record_crossing_drop("rules-b", "device-b", "measure", "kind", 100);
    table.record_crossing_drop("rules-c", "device-c", "measure", "kind", 200);
    table.record_crossing_drop("rules-d", "device-d", "measure", "kind", 300);

    assert!(table.crossing_drop_entries("rules-a").next().is_none());
    assert!(table.crossing_drop_overflow("rules-a").is_none());
    assert_eq!(
        table.evicted_totals["device-a"].count,
        u64::try_from(MAX_CROSSING_DROP_ROWS_PER_RULE_GROUP + 2).unwrap()
    );
    assert_eq!(
        table.evicted_totals["device-a"].last_seen,
        u64::try_from(MAX_CROSSING_DROP_ROWS_PER_RULE_GROUP + 1).unwrap()
    );
}

#[test]
fn grouped_crossing_drops_without_bounded_history_fields_still_load() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join(HeadTable::FILE_NAME),
        r#"{
          "version": 1,
          "own": null,
          "devices": {},
          "dropped": {
            "unadmitted": 0,
            "forged": 0,
            "rollback": 0,
            "replayed": 0,
            "malformed": 0
          },
          "crossing_drop_groups": {
            "rules-a": {
              "did:key:zSender": {
                "dev-landing@1": {
                  "misses": {"count": 2, "first_seen": 11, "last_seen": 19}
                }
              }
            }
          }
        }"#,
    )
    .expect("write c1e016dec head table");

    let table = HeadTable::load(dir.path()).expect("c1e016dec shape loads");
    assert_eq!(table.crossing_drop_entries("rules-a").count(), 1);
    assert!(table.crossing_drop_overflows.is_empty());
    assert!(table.evicted_totals.is_empty());
}

#[test]
fn old_head_table_channel_without_fold_failure_fields_still_loads() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join(HeadTable::FILE_NAME),
        r#"{
          "version": 1,
          "own": null,
          "devices": {},
          "dropped": {
            "unadmitted": 0,
            "forged": 0,
            "rollback": 0,
            "replayed": 0,
            "malformed": 0
          },
          "channel": {
            "projection_failures": 0,
            "last_projection_error": null,
            "fold_failures": 3,
            "oversized_events": 0,
            "over_budget_folds": 0,
            "refused_connections": {},
            "refused_strangers": 0
          }
        }"#,
    )
    .expect("write old head table");

    let table = HeadTable::load(dir.path()).expect("old channel shape loads");
    assert_eq!(table.channel.fold_failures, 3);
    assert_eq!(table.channel.fold_failures_ours, 0);
    assert_eq!(table.channel.fold_failures_invalid, 0);
    assert!(table.channel.last_fold_failure_parts().is_none());
}

#[test]
fn old_ungrouped_crossing_drops_load_as_unknown_history() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join(HeadTable::FILE_NAME),
        r#"{
          "version": 1,
          "own": null,
          "devices": {},
          "dropped": {
            "unadmitted": 0,
            "forged": 0,
            "rollback": 0,
            "replayed": 0,
            "malformed": 0
          },
          "crossing_drops": {
            "did:key:zSender": {
              "dev-landing@1": {
                "misses": {"count": 2, "first_seen": 11, "last_seen": 19}
              }
            }
          }
        }"#,
    )
    .expect("write old head table");

    let table = HeadTable::load(dir.path()).expect("old shape loads");
    let rows: Vec<_> = table.crossing_drop_entries("unknown").collect();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].3.count, 2);
    assert!(table.legacy_crossing_drops.is_empty());

    table.save(dir.path()).expect("save migrated table");
    let saved = std::fs::read_to_string(dir.path().join(HeadTable::FILE_NAME)).expect("read table");
    assert!(saved.contains("\"crossing_drop_groups\""));
    assert!(!saved.contains("\"crossing_drops\""));
}

#[test]
fn a_device_no_longer_admitted_is_forgotten_and_its_ack_leaves_the_next_head() {
    let h = household();
    let mut channel = Channel::new(h.a.did.clone(), HeadTable::default());
    let signer = h.a.signer();
    let t0 = Instant::now();
    channel.changed(root("a1"), t0);
    let head = head_of(&h, true, 7, "b1");
    assert_eq!(
        channel.judge(&head, &h.admission(), &*h.verify),
        HeadVerdict::Fold
    );
    channel.folded(&head, 1, None, Default::default(), 3, t0);
    channel.settle(&h.b.did);
    // Still admitted: nothing is forgotten.
    assert!(channel.forget_unadmitted(|_| true).is_empty());
    assert!(channel.table().devices.contains_key(&h.b.did));
    assert!(!marked(&channel, &h.b.did));
    // B's binding was contested: its entry goes, and the next head no longer carries it.
    assert_eq!(
        channel.forget_unadmitted(|device| device != h.b.did),
        vec![h.b.did.clone()]
    );
    assert!(channel.table().devices.is_empty());
    assert_eq!(channel.table().channel.advertised.get(&h.b.did), Some(&7));
    // What it announces from now on is not recorded, so it is in doubt if it returns.
    assert!(marked(&channel, &h.b.did));
    let next = channel
        .announce(t0 + ANNOUNCE_DEBOUNCE, 2, &signer)
        .expect("announce")
        .expect("a head");
    assert!(next.folded.is_empty(), "{:?}", next.folded);
}

#[test]
fn the_topic_is_blake3_of_the_named_chain_root() {
    let chain_root = "did:key:zDeviceA";
    let expected = blake3::hash(format!("elohim/steward-channel/1/{chain_root}").as_bytes());
    assert_eq!(topic_for(chain_root).as_bytes(), expected.as_bytes());
    assert_ne!(topic_for(chain_root), topic_for("did:key:zOther"));
}

#[test]
fn a_wiped_peer_dir_recovers_its_seq_from_the_others_acks() {
    let h = household();
    let admission = h.admission();
    let signer = h.a.signer();
    // A's head table is gone; B's last head acknowledges A up to seq 40.
    let mut channel = Channel::new(h.a.did.clone(), HeadTable::default());
    let mut acked = BTreeMap::new();
    acked.insert(h.a.did.clone(), 40);
    let from_b =
        ChannelHead::sign(h.b.did.clone(), root("b1"), 9, 1, acked, &h.b.signer()).expect("signs");
    assert_eq!(
        channel.judge(&from_b, &admission, &*h.verify),
        HeadVerdict::Fold
    );
    let t0 = Instant::now();
    channel.changed(root("a1"), t0);
    let head = channel
        .announce(t0 + ANNOUNCE_DEBOUNCE, 2, &signer)
        .expect("announce")
        .expect("a head");
    assert_eq!(
        head.seq, 41,
        "the next head is above every seq the others folded"
    );

    // A forged head claiming a high acknowledgement moves nothing.
    let mut forged_ack = BTreeMap::new();
    forged_ack.insert(h.a.did.clone(), 1_000);
    let mut forged = ChannelHead::sign(
        h.b.did.clone(),
        root("b1"),
        10,
        1,
        BTreeMap::new(),
        &h.b.signer(),
    )
    .expect("signs");
    forged.folded = forged_ack;
    assert_eq!(
        channel.judge(&forged, &admission, &*h.verify),
        HeadVerdict::Forged
    );
    let next = channel
        .announce(t0 + REANNOUNCE_EVERY * 2, 3, &signer)
        .expect("announce")
        .expect("a head");
    assert_eq!(next.seq, 42);
}

#[test]
fn an_acknowledgement_at_the_top_of_the_seq_range_saturates_and_never_wraps() {
    let h = household();
    let admission = h.admission();
    let signer = h.a.signer();
    let mut channel = Channel::new(h.a.did.clone(), HeadTable::default());
    let mut acked = BTreeMap::new();
    acked.insert(h.a.did.clone(), u64::MAX);
    let from_b =
        ChannelHead::sign(h.b.did.clone(), root("b1"), 1, 1, acked, &h.b.signer()).expect("signs");
    assert_eq!(
        channel.judge(&from_b, &admission, &*h.verify),
        HeadVerdict::Fold
    );
    let t0 = Instant::now();
    channel.changed(root("a1"), t0);
    let first = channel
        .announce(t0 + ANNOUNCE_DEBOUNCE, 2, &signer)
        .expect("announce")
        .expect("a head");
    assert_eq!(first.seq, u64::MAX, "saturates at the top, no overflow");
    let again = channel
        .announce(t0 + REANNOUNCE_EVERY * 2, 3, &signer)
        .expect("announce")
        .expect("a head");
    assert_eq!(again.seq, u64::MAX, "never wraps to zero");
}

#[test]
fn each_new_root_is_logged_with_the_events_it_covers_and_reannounces_are_not() {
    let h = household();
    let mut channel = Channel::new(h.a.did.clone(), HeadTable::default());
    let signer = h.a.signer();
    let mut now = Instant::now();
    let last = |n: u64| Some(format!("event-{n}"));

    // The root is projected from the store's first 3 events; the head announcing it says so,
    // naming the last event it counted.
    channel.changed(root("a1"), now);
    channel.covers(3, last(3), Some("d3".into()));
    now += ANNOUNCE_DEBOUNCE;
    let first = channel
        .announce(now, 1_000, &signer)
        .expect("announce")
        .expect("a head");
    let log = channel.table().own_log.clone();
    assert_eq!(log.len(), 1);
    assert_eq!(
        (
            log[0].seq,
            &log[0].root,
            log[0].at,
            log[0].events,
            &log[0].last,
            log[0].digest.as_deref()
        ),
        (first.seq, &first.root, 1_000, 3, &last(3), Some("d3"))
    );

    // The periodic re-announce of an unchanged root mints a new seq but no new entry: the entry
    // that first carried each event is kept.
    now += REANNOUNCE_EVERY;
    let again = channel
        .announce(now, 2_000, &signer)
        .expect("announce")
        .expect("a head");
    assert!(again.seq > first.seq);
    assert_eq!(channel.table().own_log, log);

    // Bounded: only the last OWN_LOG_LEN roots are kept, oldest dropped first.
    for i in 0..(OWN_LOG_LEN as u64 + 10) {
        channel.changed(root(&format!("a{}", i + 2)), now);
        channel.covers(4 + i, last(4 + i), None);
        now += ANNOUNCE_DEBOUNCE;
        channel
            .announce(now, 3_000 + i, &signer)
            .expect("announce")
            .expect("a head");
    }
    let log = &channel.table().own_log;
    assert_eq!(log.len(), OWN_LOG_LEN);
    let own_seq = channel.table().own.as_ref().expect("own").seq;
    assert_eq!(log.last().map(|e| e.seq), Some(own_seq));
    assert!(log.windows(2).all(|w| w[0].seq < w[1].seq));

    // A version-1 table written before the log existed still loads, with an empty log.
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join(HeadTable::FILE_NAME),
        r#"{"version":1,"own":null,"devices":{},"dropped":{"unadmitted":0,"forged":0,"rollback":0,"replayed":0,"malformed":0}}"#,
    )
    .expect("write");
    let loaded = HeadTable::load(dir.path()).expect("loads");
    assert!(loaded.own_log.is_empty());
    assert!(loaded.store.is_none());
    // And the log persists across a save and load.
    channel.table().save(dir.path()).expect("save");
    assert_eq!(
        HeadTable::load(dir.path()).expect("loads").own_log,
        channel.table().own_log
    );
}

fn marked(channel: &Channel, device: &str) -> bool {
    let unsettled = &channel.table().channel.unsettled;
    unsettled.as_ref().is_some_and(|list| list.contains(device))
}

const WHOLE: Option<FoldCoverage> = Some(FoldCoverage {
    events: 1,
    log_offset: 10,
});

/// A counts from 1 again on a root that holds a stop, and then a late head from before arrives with
/// the recorded root. The numbers agree again, and the root in doubt is still not here.
#[test]
fn a_late_head_on_the_recorded_root_does_not_end_the_doubt() {
    let h = household();
    let admission = h.admission();
    let mut channel = Channel::new(h.a.did.clone(), HeadTable::default());
    let now = Instant::now();
    let b = h.b.did.as_str();
    let fold = |channel: &mut Channel, seq, coverage| {
        let head = head_of(&h, true, seq, "R");
        assert_eq!(
            channel.judge(&head, &admission, &*h.verify),
            HeadVerdict::Fold
        );
        channel.folded(&head, 0, coverage, Default::default(), 1, now);
    };
    fold(&mut channel, 7, WHOLE);
    channel.settle(b);
    assert!(!marked(&channel, b));
    // A periodic head on the recorded root marks nothing.
    let periodic = head_of(&h, true, 7, "R");
    channel.judge(&periodic, &admission, &*h.verify);
    assert!(!marked(&channel, b));

    let mut restarted = head_of(&h, true, 1, "S");
    restarted = ChannelHead::sign(
        restarted.device,
        restarted.root,
        1,
        9_000,
        BTreeMap::new(),
        &h.b.signer(),
    )
    .expect("signs");
    assert_eq!(
        channel.judge(&restarted, &admission, &*h.verify),
        HeadVerdict::Rollback
    );
    assert!(marked(&channel, b));
    fold(&mut channel, 8, None);
    let table = channel.table();
    assert_eq!(
        (table.channel.advertised[b], table.devices[b].seq),
        (8, 8),
        "the numbers agree"
    );
    assert!(marked(&channel, b));
}

/// Also a head that changes nothing else, by its number and by its time.
#[test]
fn an_ignored_head_on_another_root_marks_its_device() {
    let h = household();
    let admission = h.admission();
    let mut channel = Channel::new(h.a.did.clone(), HeadTable::default());
    let nine = head_of(&h, true, 9, "R");
    channel.judge(&nine, &admission, &*h.verify);
    assert!(marked(&channel, &h.b.did), "none is recorded");
    channel.folded(&nine, 0, WHOLE, Default::default(), 1, Instant::now());
    channel.settle(&h.b.did);
    let old = head_of(&h, true, 3, "S");
    channel.judge(&old, &admission, &*h.verify);
    assert_eq!(channel.table().channel.advertised[&h.b.did], 9);
    assert!(marked(&channel, &h.b.did));
}

/// The coverage of a whole fold counts every record held from the device, whichever root brought it.
#[test]
fn a_whole_fold_marks_and_settling_takes_the_recorded_number() {
    let h = household();
    let mut table = HeadTable::default();
    table.channel.advertised.insert(h.b.did.clone(), 100_000);
    let mut channel = Channel::new(h.a.did.clone(), table);
    let now = Instant::now();
    channel.settle(&h.b.did);
    assert_eq!(channel.table().channel.advertised[&h.b.did], 100_000);
    for seq in [1, 2] {
        // The second is on the recorded root.
        let head = head_of(&h, true, seq, "R");
        channel.folded(&head, 0, WHOLE, Default::default(), 1, now);
        assert!(marked(&channel, &h.b.did), "{seq}");
        channel.settle(&h.b.did);
        assert!(!marked(&channel, &h.b.did), "{seq}");
        assert_eq!(channel.table().channel.advertised[&h.b.did], seq);
    }
    // A head recorded without a listing says nothing new.
    let head = head_of(&h, true, 3, "R");
    channel.folded(&head, 0, None, Default::default(), 1, now);
    assert!(!marked(&channel, &h.b.did));
}

/// While the roster cannot be read nobody is admitted, and the recorded heads stay.
#[test]
fn a_head_heard_while_nobody_is_admitted_marks_its_device_and_does_nothing_else() {
    let h = household();
    let nobody = eprfs_peer::Admission::from_roster(&[], &h.a.did, &*h.verify);
    let mut channel = Channel::new(h.a.did.clone(), HeadTable::default());
    let judge = |channel: &mut Channel, head: &ChannelHead| {
        assert_eq!(
            channel.judge(head, &nobody, &*h.verify),
            HeadVerdict::Unadmitted
        );
        marked(channel, &h.b.did)
    };
    let news = head_of(&h, true, 8, "S");
    assert!(!judge(&mut channel, &news), "nothing is recorded of it");
    let recorded = head_of(&h, true, 7, "R");
    channel.folded(&recorded, 0, None, Default::default(), 1, Instant::now());
    let mut forged = news.clone();
    forged.seq = 9;
    assert!(!judge(&mut channel, &forged));
    assert!(!judge(&mut channel, &head_of(&h, true, 8, "R")));
    assert!(judge(&mut channel, &news));
    assert!(channel.table().channel.advertised.is_empty());
}
