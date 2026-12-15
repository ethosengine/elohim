//! Deterministic verifier double. Production callers verify with the admitted device key.
use elohim_live_session::{
    focus::{room, Board, Focus, Reject, Replay, SignedFocus},
    Limits, EXPIRY_MS,
};
use sha2::{Digest, Sha512};

fn sig(bytes: &[u8]) -> Vec<u8> {
    Sha512::digest(bytes).to_vec()
}

fn frame() -> Focus {
    Focus {
        device: "did:key:zSender".into(),
        room: room("steward-a", "repo:example"),
        session: "session-1".into(),
        generation: 1,
        seq: 2,
        issued_ms: 100_000,
        station: Some("station:habit/name".into()),
    }
}

fn receive(b: &mut Board, frame: SignedFocus, wall: u64, mono: u64) -> Result<(), Reject> {
    b.receive(frame, wall, mono, |device, bytes, signature| {
        device == "did:key:zSender" && sig(bytes) == signature
    })
}

fn board() -> Board {
    Board::new(frame().room, Limits::default(), Replay::default())
}

#[test]
fn direct_then_two_relays_then_restart_do_not_refresh_or_replay() {
    let mut b = board();
    let signed = frame().sign(sig).unwrap();
    receive(&mut b, signed.clone(), 100_001, 20).unwrap();
    for now in [10_000, 25_000] {
        assert!(receive(&mut b, signed.clone(), 100_000 + now, now).is_err());
    }
    assert_eq!(b.current(100_020, 20).count(), 1);
    assert_eq!(b.current(100_020, 20 + EXPIRY_MS).count(), 0);
    let bytes = serde_json::to_string(b.replay()).unwrap();
    assert!(!bytes.contains("habit/name"));
    assert!(!bytes.contains("session-1"));
    let mut reopened = Board::new(
        frame().room,
        Limits::default(),
        serde_json::from_str(&bytes).unwrap(),
    );
    assert!(receive(&mut reopened, signed, 110_000, 0).is_err());
    let newer = Focus {
        generation: 2,
        seq: 1,
        ..frame()
    };
    receive(&mut reopened, newer.sign(sig).unwrap(), 110_000, 1).unwrap();
    let stale = Focus { seq: 9, ..frame() };
    assert!(receive(&mut reopened, stale.sign(sig).unwrap(), 110_001, 2).is_err());
}

#[test]
fn bounded_room_rejects_fixture_replay_forgery_and_unknown_fields() {
    let mut b = board();
    let mut signed = frame().sign(sig).unwrap();
    signed.focus.station = Some("station:habit/fake".into());
    assert!(receive(&mut b, signed, 100_001, 20).is_err());
    for isolated in [
        room("fixture", "repo:example"),
        room("steward-a", "repo:other"),
    ] {
        let other = Focus {
            room: isolated,
            ..frame()
        };
        assert!(receive(&mut b, other.sign(sig).unwrap(), 100_001, 20).is_err());
    }
    for bad in [
        "artifact:private/file",
        "station:../../private",
        "station:bad/\n",
        "station:a/b/c",
    ] {
        assert!(Focus {
            station: Some(bad.into()),
            ..frame()
        }
        .sign(sig)
        .is_err());
    }
    let mut json = serde_json::to_value(frame().sign(sig).unwrap()).unwrap();
    json["focus"]["activity"] = "working".into();
    assert!(serde_json::from_value::<SignedFocus>(json).is_err());
    let old = frame().sign(sig).unwrap();
    assert!(receive(&mut b, old.clone(), 100_000 + EXPIRY_MS, 0).is_err());
    assert!(receive(&mut b, old, 1, 0).is_err());
    assert_eq!(b.current(100_001, 20).count(), 0);
}

#[test]
fn expiry_and_clean_leave_remove_focus_but_leave_is_forwardable() {
    let mut b = board();
    receive(&mut b, frame().sign(sig).unwrap(), 129_999, 0).unwrap();
    assert_eq!(b.current(130_000, 1).count(), 0);
    let left = Focus {
        station: None,
        seq: 3,
        issued_ms: 130_000,
        ..frame()
    };
    receive(&mut b, left.sign(sig).unwrap(), 130_000, 2).unwrap();
    assert_eq!(b.current(130_000, 2).count(), 0);
    assert_eq!(b.latest(130_000, 2).count(), 1);
    assert_eq!(b.latest(160_000, 2).count(), 0);
}

#[test]
fn per_session_caps_survive_generation_rollover_and_release_after_expiry() {
    let limits = Limits {
        max_senders: 1,
        max_frames_per_window: 1,
        ..Limits::default()
    };
    let mut b = Board::new(frame().room, limits, Replay::default());
    receive(&mut b, frame().sign(sig).unwrap(), 100_001, 1).unwrap();
    let newer = Focus {
        generation: 2,
        ..frame()
    };
    assert!(receive(&mut b, newer.sign(sig).unwrap(), 100_002, 2).is_err());
    let mut second = Focus {
        session: "session-2".into(),
        ..frame()
    };
    assert!(receive(&mut b, second.clone().sign(sig).unwrap(), 100_002, 2).is_err());
    b.retain(|_| false);
    assert_eq!(b.current(100_002, 2).count(), 0);
    assert!(receive(&mut b, frame().sign(sig).unwrap(), 100_003, 3).is_err());
    second.issued_ms = 170_000;
    receive(&mut b, second.sign(sig).unwrap(), 170_000, 70_000).unwrap();
    assert_eq!(b.current(170_000, 70_000).count(), 1);
}

#[test]
fn same_version_cannot_replace_a_focus_or_extend_its_lifetime() {
    let mut b = board();
    receive(&mut b, frame().sign(sig).unwrap(), 100_001, 0).unwrap();
    let replacement = Focus {
        issued_ms: 120_000,
        station: Some("station:habit/replaced".into()),
        ..frame()
    };
    assert_eq!(
        receive(
            &mut b,
            replacement.clone().sign(sig).unwrap(),
            120_001,
            20_000
        ),
        Err(Reject::Replay)
    );
    assert_eq!(b.current(130_000, 29_999).count(), 0);
    let changed = Focus {
        seq: 3,
        ..replacement
    };
    receive(&mut b, changed.clone().sign(sig).unwrap(), 120_002, 20_001).unwrap();
    assert_eq!(b.current(120_003, 20_002).next().unwrap().focus, changed);
    b.retain(|_| false);
    assert!(!format!("{b:?}").contains("habit/replaced"));
}

#[test]
fn failed_admission_and_oversize_never_consume_a_slot() {
    let mut b = board();
    let msg = frame().sign(sig).unwrap();
    assert_eq!(
        b.receive(msg.clone(), 100_001, 0, |_, _, _| false),
        Err(Reject::Unauthenticated)
    );
    receive(&mut b, msg.clone(), 100_002, 1).unwrap();
    let mut small = Board::new(
        frame().room,
        Limits {
            max_frame_bytes: 128,
            ..Limits::default()
        },
        Replay::default(),
    );
    assert_eq!(
        receive(&mut small, msg, 100_001, 0),
        Err(Reject::Register(elohim_live_session::Dropped::TooLarge))
    );
    assert_eq!(small.latest(100_002, 1).count(), 0);
}
