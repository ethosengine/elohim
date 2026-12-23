//! Every key and roster here is a temp file in no checkout, which is the only place a signer
//! binding is appended today.

use super::super::{binding_row, device_key, signed_row, EnrollRequest};
use super::*;

const HANDLE: &str = "sample";
const PRINT: SignerAsk = SignerAsk {
    again: false,
    append: false,
};
const APPEND: SignerAsk = SignerAsk {
    again: false,
    append: true,
};
const APPEND_AGAIN: SignerAsk = SignerAsk {
    again: true,
    append: true,
};

/// A roster founded by `a` with `b` bound to it, and a clone's Brit key.
struct Household {
    dir: tempfile::TempDir,
    a: DeviceKey,
    b: DeviceKey,
    brit: BritKey,
}

fn founding() -> String {
    super::super::ActorRecord::Witness(
        super::super::ActorWitness::new(
            "human:sample",
            "agent:orchestrator@sample-model",
            "session",
            "2026-12-23T00:00:00Z",
            "present",
        )
        .unwrap(),
    )
    .cid()
    .unwrap()
    .to_string()
}

fn household() -> Household {
    let dir = tempfile::tempdir().unwrap();
    let device = |name: &str| {
        DeviceKey::load_or_generate(&dir.path().join("keys").join(name).join("seed")).unwrap()
    };
    let (a, b) = (device("a"), device("b"));
    let home = Household {
        brit: brit_key(dir.path(), 7),
        dir,
        a,
        b,
    };
    home.add(genesis_of(HANDLE, &home.a));
    let request = EnrollRequest {
        handle: HANDLE.into(),
        controller: home.b.did_key(),
        nonce: "nonce".into(),
    };
    let (root, half) = (home.a.did_key(), String::new);
    let message = binding_row(&request, &root, &root, half(), half())
        .signing_message()
        .unwrap();
    let sign = |key: &DeviceKey| hex_lower(&key.sign(&message));
    home.add(binding_row(
        &request,
        &root,
        &root,
        sign(&home.a),
        sign(&home.b),
    ));
    home
}

/// A Brit key file as Brit keeps it: the 32 raw seed bytes.
fn brit_key(dir: &Path, seed: u8) -> BritKey {
    let path = dir.join(format!("agent-key-{seed}"));
    std::fs::write(&path, [seed; 32]).unwrap();
    BritKey::load(&path).unwrap()
}

impl Household {
    fn root(&self) -> &Path {
        self.dir.path()
    }

    fn add(&self, row: ParticipantRow) -> String {
        SidecarRoster::open(self.root(), HANDLE)
            .unwrap()
            .append(row)
            .unwrap()
            .to_string()
    }

    fn contest(&self, target_cid: &str, by: &DeviceKey) -> String {
        self.add(
            signed_row(
                ParticipantRow::Contest {
                    handle: HANDLE.into(),
                    target_cid: target_cid.into(),
                    by: by.did_key(),
                    basis: "no longer".into(),
                    signature: String::new(),
                },
                by,
            )
            .unwrap(),
        )
    }

    fn row_cid(&self, index: usize) -> String {
        read_roster(self.root(), HANDLE).unwrap().rows()[index]
            .0
            .to_string()
    }

    fn bytes(&self) -> Vec<u8> {
        std::fs::read(roster_file(self.root(), HANDLE)).unwrap()
    }

    fn signer(&self, device: &DeviceKey, ask: SignerAsk) -> ActorResult<SignerOutcome> {
        device_signer(self.root(), Some(HANDLE), device, &self.brit, ask)
    }

    /// The refusal, which leaves the roster's bytes as they were.
    fn refused(&self, device: &DeviceKey, ask: SignerAsk) -> String {
        let before = self.bytes();
        let error = self.signer(device, ask).expect_err("refused").to_string();
        assert_eq!(self.bytes(), before, "a refusal appends nothing: {error}");
        error
    }

    fn reading(&self) -> SignerReading {
        let roster = read_roster(self.root(), HANDLE).unwrap();
        let rows: Vec<_> = roster.rows().iter().map(|(_, row)| row.clone()).collect();
        read_signer(
            &rows,
            &self.a.did_key(),
            &self.brit.did_key(),
            &device_key::verify,
        )
    }
}

/// The row `device` has signed and the Brit key has not.
fn half_signed(home: &Household, device: &DeviceKey, signer: String) -> ParticipantRow {
    let mut row = ParticipantRow::SignerBinding {
        handle: HANDLE.into(),
        chain_root: home.a.did_key(),
        device: device.did_key(),
        signer,
        sig_a: String::new(),
        sig_b: String::new(),
        nonce: "nonce".into(),
    };
    let message = row.signing_message().unwrap();
    if let ParticipantRow::SignerBinding { sig_a, .. } = &mut row {
        *sig_a = hex_lower(&device.sign(&message));
    }
    row
}

#[test]
fn an_appended_row_makes_the_key_one_devices_and_a_second_run_appends_nothing() {
    let home = household();
    let before = home.bytes();
    let made = home.signer(&home.b, APPEND).unwrap();
    assert_eq!(made.act, SignerAct::Appended);
    verify_signer_binding(made.row.as_ref().unwrap(), &device_key::verify).unwrap();
    assert_eq!(
        home.reading(),
        SignerReading::OneDevice {
            device: home.b.did_key(),
            row_cid: made.row_cid.clone().unwrap(),
        }
    );
    let after = home.bytes();
    assert!(after.starts_with(&before), "existing rows keep their bytes");
    assert_eq!(
        after[before.len()..]
            .iter()
            .filter(|&&byte| byte == b'\n')
            .count(),
        1
    );

    // The same key and device again, with and without the flags.
    for ask in [PRINT, APPEND, APPEND_AGAIN] {
        let again = home.signer(&home.b, ask).unwrap();
        assert_eq!(again.act, SignerAct::AlreadyBound);
        assert_eq!(again.row_cid, made.row_cid);
        assert_eq!(again.row, None);
        assert!(again.summary().contains("nothing appended"));
    }
    assert_eq!(home.bytes(), after);
}

#[test]
fn without_append_nothing_is_written_and_the_signatures_are_not_kept() {
    let home = household();
    let before = home.bytes();
    let made = home.signer(&home.a, PRINT).unwrap();
    assert_eq!(made.act, SignerAct::NotWritten);
    assert_eq!(made.row_cid, None);
    let row = made.row.as_ref().unwrap();
    assert!(verify_signer_binding(row, &device_key::verify).is_err());
    assert!(
        matches!(row, ParticipantRow::SignerBinding { sig_a, sig_b, .. }
            if sig_a.is_empty() && sig_b.is_empty())
    );
    assert!(made.summary().contains("signatures were not kept"));
    assert_eq!(home.bytes(), before);
    assert_eq!(home.reading(), SignerReading::UnboundSigner);
}

#[test]
fn a_checkouts_roster_is_not_appended_to_until_the_release_writes_the_form() {
    let home = household();
    // A checkout keeps `.git` as a directory, a linked worktree as a file.
    std::fs::write(home.root().join(".git"), "gitdir: elsewhere\n").unwrap();
    let error = home.refused(&home.a, APPEND);
    assert!(error.contains("F6-signer-read"), "{error}");
    assert_eq!(
        home.signer(&home.a, PRINT).unwrap().act,
        SignerAct::NotWritten
    );
    // Reached through a link from outside, it is still the checkout's.
    #[cfg(unix)]
    {
        let outside = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(home.root().join(".eprfs"), outside.path().join(".eprfs"))
            .unwrap();
        let before = home.bytes();
        let error = device_signer(outside.path(), Some(HANDLE), &home.a, &home.brit, APPEND)
            .expect_err("refused")
            .to_string();
        assert!(error.contains("F6-signer-read"), "{error}");
        assert_eq!(home.bytes(), before);
    }
}

#[test]
fn a_device_that_does_not_stand_binds_no_key() {
    let home = household();
    let stranger = DeviceKey::load_or_generate(&home.root().join("keys/c/seed")).unwrap();
    assert!(home.refused(&stranger, APPEND).contains("does not stand"));
    let error = device_signer(home.root(), None, &stranger, &home.brit, APPEND).unwrap_err();
    assert!(error.to_string().contains("no participant roster"));
    home.contest(&home.row_cid(1), &home.a);
    assert!(home.refused(&home.b, APPEND).contains("does not stand"));
}

#[test]
fn a_missing_or_malformed_brit_key_is_refused_and_never_made() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("agent-key");
    let refusal = || BritKey::load(&path).err().expect("refused").to_string();
    assert!(refusal().contains("never makes one"), "{}", refusal());
    assert!(!path.exists());
    std::fs::write(&path, b"short").unwrap();
    assert!(refusal().contains("32-byte seed"), "{}", refusal());
    assert!(!refusal().contains(&*path.to_string_lossy()));
    assert_eq!(std::fs::read(&path).unwrap(), b"short");
}

#[test]
fn the_device_key_is_not_its_own_brit_key() {
    let mut home = household();
    home.brit = BritKey::load(home.a.path()).unwrap();
    assert!(home
        .refused(&home.a, APPEND)
        .contains("the device key itself"));
    // Nor does another device's key, standing or retired, become this one's signer.
    home.brit = BritKey::load(home.b.path()).unwrap();
    assert!(home.refused(&home.a, APPEND).contains("already signs for"));
    home.contest(&home.row_cid(1), &home.a);
    assert!(home.refused(&home.a, APPEND).contains("was a device key"));
}

#[test]
fn a_key_another_device_holds_is_refused() {
    let home = household();
    home.signer(&home.a, APPEND).unwrap();
    let error = home.refused(&home.b, APPEND_AGAIN);
    assert!(error.contains("already signs for"), "{error}");
}

#[test]
fn a_key_two_rows_already_claim_is_refused() {
    let home = household();
    let rows = [&home.a, &home.b].map(|device| {
        let row = half_signed(&home, device, home.brit.did_key());
        home.brit.countersign(row).unwrap()
    });
    rows.into_iter().for_each(|row| {
        home.add(row);
    });
    let error = home.refused(&home.a, APPEND_AGAIN);
    assert!(error.contains("2 rows already claim"), "{error}");
}

#[test]
fn a_contested_binding_comes_back_only_when_asked_and_with_a_new_nonce() {
    let home = household();
    let first = home.signer(&home.a, APPEND).unwrap();
    home.contest(first.row_cid.as_ref().unwrap(), &home.b);
    assert_eq!(home.reading(), SignerReading::UnboundSigner);
    let error = home.refused(&home.a, APPEND);
    assert!(
        error.contains("new nonce") && error.contains("--again"),
        "{error}"
    );
    let second = home.signer(&home.a, APPEND_AGAIN).unwrap();
    assert_ne!(
        first.row.unwrap().signing_message().unwrap(),
        second.row.unwrap().signing_message().unwrap()
    );
    assert_eq!(
        home.reading(),
        SignerReading::OneDevice {
            device: home.a.did_key(),
            row_cid: second.row_cid.unwrap(),
        }
    );
}

/// B retired: its row still claims the key, so another row would only make the key contested.
#[test]
fn a_key_a_retired_device_still_claims_is_refused_until_that_row_is_contested() {
    let home = household();
    let by_b = home.signer(&home.b, APPEND).unwrap();
    home.contest(&home.row_cid(1), &home.a);
    assert_eq!(home.reading(), SignerReading::UnboundSigner);
    let error = home.refused(&home.a, APPEND_AGAIN);
    assert!(error.contains("still claims it"), "{error}");
    home.contest(&by_b.row_cid.unwrap(), &home.a);
    home.signer(&home.a, APPEND_AGAIN).unwrap();
    assert!(matches!(home.reading(), SignerReading::OneDevice { .. }));
}

#[test]
fn another_chain_root_or_a_contested_founding_is_refused() {
    let home = household();
    device_key::write_root_pin(home.a.path(), HANDLE, &home.b.did_key()).unwrap();
    assert!(home.refused(&home.a, APPEND).contains("pinned"));

    // The root's device retired, the lineage stands and B still binds its key.
    let retired = household();
    retired.contest(&retired.row_cid(0), &retired.b);
    retired.signer(&retired.b, PRINT).unwrap();
    // The founding record contested, nobody binds one.
    let home = household();
    home.contest(&founding(), &home.b);
    let error = home.refused(&home.b, APPEND);
    assert!(error.contains("founding record"), "{error}");
    // A genesis row the root never signed founds nothing in its place.
    let mut unsigned = genesis_of(HANDLE, &home.a);
    if let ParticipantRow::Genesis {
        record_cid,
        signature,
        ..
    } = &mut unsigned
    {
        *record_cid = home.row_cid(0);
        *signature = "00".repeat(64);
    }
    home.add(unsigned);
    let error = home.refused(&home.b, APPEND);
    assert!(error.contains("founding record"), "{error}");
}

/// An append waits for the lock common to every handle, and writes nothing while it waits.
#[test]
fn an_append_does_not_proceed_while_another_holds_the_common_lock() {
    let home = household();
    let before = home.bytes();
    let held = lock_appends(home.root()).unwrap();
    std::thread::scope(|scope| {
        let append = scope.spawn(|| home.signer(&home.a, APPEND).unwrap().act);
        std::thread::sleep(Duration::from_millis(300));
        assert!(!append.is_finished());
        assert_eq!(home.bytes(), before);
        // Printing writes nothing, so it does not wait.
        home.signer(&home.a, PRINT).unwrap();
        drop(held);
        assert_eq!(append.join().unwrap(), SignerAct::Appended);
    });
}

#[test]
fn two_appends_at_once_under_two_handles_bind_the_key_once() {
    for _ in 0..40 {
        let home = household();
        let other = DeviceKey::load_or_generate(&home.root().join("keys/other/seed")).unwrap();
        SidecarRoster::open(home.root(), "other")
            .unwrap()
            .append(genesis_of("other", &other))
            .unwrap();
        let start = std::sync::Barrier::new(2);
        let bind = |handle, device| {
            start.wait();
            device_signer(home.root(), Some(handle), device, &home.brit, APPEND).is_ok()
        };
        let bound = std::thread::scope(|scope| {
            let one = scope.spawn(|| bind(HANDLE, &home.a));
            let two = scope.spawn(|| bind("other", &other));
            [one.join().unwrap(), two.join().unwrap()]
        });
        let rows = [HANDLE, "other"].map(|handle| {
            let roster = read_roster(home.root(), handle).unwrap();
            let signer = |row: &ParticipantRow| matches!(row, ParticipantRow::SignerBinding { .. });
            roster.rows().iter().filter(|(_, row)| signer(row)).count()
        });
        assert_eq!(bound.iter().filter(|&&done| done).count(), 1, "{bound:?}");
        assert_eq!(rows.iter().sum::<usize>(), 1, "{rows:?}");
    }
}

#[test]
fn the_brit_key_signs_only_a_binding_that_names_it_and_the_device_signed() {
    let home = household();
    let refusal = |row| home.brit.countersign(row).expect_err("refused").to_string();
    let whole = half_signed(&home, &home.a, home.brit.did_key());
    home.brit.countersign(whole.clone()).expect("both halves");

    let other = brit_key(home.root(), 8).did_key();
    assert!(refusal(half_signed(&home, &home.a, other)).contains("names it"));
    let contest = ParticipantRow::Contest {
        handle: HANDLE.into(),
        target_cid: founding(),
        by: home.brit.did_key(),
        basis: "basis".into(),
        signature: String::new(),
    };
    assert!(refusal(contest).contains("only a signer binding"));

    // A field moved after the device signed, and a half that is another key's or missing.
    let mut moved = whole.clone();
    if let ParticipantRow::SignerBinding { nonce, .. } = &mut moved {
        nonce.push('x');
    }
    assert!(refusal(moved).contains("half A"));
    for wrong in [hex_lower(&home.b.sign(b"other")), String::new()] {
        let mut row = whole.clone();
        if let ParticipantRow::SignerBinding { sig_a, .. } = &mut row {
            *sig_a = wrong;
        }
        assert!(refusal(row).contains("half A"));
    }
}

fn genesis_of(handle: &str, key: &DeviceKey) -> ParticipantRow {
    let row = ParticipantRow::Genesis {
        handle: handle.into(),
        chain_root: key.did_key(),
        record_cid: founding(),
        signer: key.did_key(),
        signature: String::new(),
    };
    signed_row(row, key).unwrap()
}

#[test]
fn a_key_bound_under_another_handle_is_refused_until_that_row_is_contested() {
    let mut home = household();
    let other = DeviceKey::load_or_generate(&home.root().join("keys/other/seed")).unwrap();
    let mut row = ParticipantRow::SignerBinding {
        handle: "other".into(),
        chain_root: other.did_key(),
        device: other.did_key(),
        signer: home.brit.did_key(),
        sig_a: String::new(),
        sig_b: String::new(),
        nonce: "nonce".into(),
    };
    let message = row.signing_message().unwrap();
    if let ParticipantRow::SignerBinding { sig_a, .. } = &mut row {
        *sig_a = hex_lower(&other.sign(&message));
    }
    let row = home.brit.countersign(row).unwrap();
    let row_cid = row.cid().unwrap().to_string();
    let roster = SidecarRoster::open(home.root(), "other").unwrap();
    roster.append(genesis_of("other", &other)).unwrap();
    roster.append(row).unwrap();
    for ask in [PRINT, APPEND_AGAIN] {
        let error = home.refused(&home.a, ask);
        assert!(
            error.contains("another handle, other") && error.contains(&row_cid),
            "{error}"
        );
    }

    let contest = ParticipantRow::Contest {
        handle: "other".into(),
        target_cid: row_cid,
        by: other.did_key(),
        basis: "moved".into(),
        signature: String::new(),
    };
    roster.append(signed_row(contest, &other).unwrap()).unwrap();
    home.signer(&home.a, APPEND).unwrap();

    // A device key that stands under the other handle is held there too.
    home.brit = BritKey::load(other.path()).unwrap();
    let error = home.refused(&home.a, APPEND);
    assert!(error.contains("another handle, other"), "{error}");
}

#[test]
fn another_handles_roster_that_cannot_be_read_is_never_counted_as_free() {
    let home = household();
    let path = roster_file(home.root(), "other");
    for unreadable in [&b"{\"cid\":\"torn"[..], b"\xff\xfe\n"] {
        std::fs::write(&path, unreadable).unwrap();
        for ask in [PRINT, APPEND] {
            let error = home.refused(&home.a, ask);
            assert!(
                error.contains("could not be read") && error.contains("other.jsonl"),
                "{error}"
            );
        }
    }
    std::fs::remove_file(&path).unwrap();
    home.signer(&home.a, APPEND).unwrap();
}

/// A row naming a key that can never sign is set aside by the reader. It blocks nothing here, and
/// an append leaves its bytes as they are.
#[test]
fn a_degenerate_key_is_refused_and_a_planted_one_blocks_nothing() {
    let degenerate = did_bridge::codec::core32_to_did_key(&[0; 32]);
    let error = refuse_degenerate("this clone's Brit", &degenerate).unwrap_err();
    assert!(error.to_string().contains("this clone's Brit"), "{error}");

    let home = household();
    let mut planted = half_signed(&home, &home.a, degenerate);
    if let ParticipantRow::SignerBinding { sig_b, .. } = &mut planted {
        *sig_b = "0".repeat(128);
    }
    let mut bytes = home.bytes();
    bytes.extend((Roster::line_for(&planted).unwrap() + "\n").into_bytes());
    std::fs::write(roster_file(home.root(), HANDLE), &bytes).unwrap();
    home.signer(&home.a, APPEND).unwrap();
    assert!(home.bytes().starts_with(&bytes));
    assert!(matches!(home.reading(), SignerReading::OneDevice { .. }));
}
