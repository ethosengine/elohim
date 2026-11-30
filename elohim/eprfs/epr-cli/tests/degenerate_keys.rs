//! RUSTSEC-2026-0620 follow-up: a key that cannot be used to sign safely (small-order, the
//! identity, the all-zero key) is refused where it ENTERS a device verb; a stored roster row that
//! names one is SET ASIDE where a roster is read (the integrator's ruling on read).
//!
//! Each verb runs through the built `epr` binary with the device key named on the CHILD only (as
//! `tests/actor_witness.rs` does). Each entry refusal is checked three ways: a non-zero exit, a
//! message naming the key and why, and the `.eprfs/` tree byte for byte unchanged.
//!
//! What is not driven here, and why: this device's OWN key cannot be degenerate (its point is a
//! clamped scalar times the base point, so no seed file yields a small-order key), so the
//! own-key refusals in `enroll`, `authorize`, `bind`, `endpoint` and `actor claim` (the last
//! through `RecordSignature::new`) are proved at the predicate (`elohim-epr` `proof` tests and
//! `elohim-epr-rea`'s `a_record_signature_refuses_a_degenerate_signer`), not through a key file.
//!
//! The read verbs (`actor current`, `witness`, `contest`, `device enroll`, `device contest`,
//! `device endpoint`, `peer status`; `device status` in `tests/device_arrival.rs`) are driven over
//! a degenerate genesis planted in a second, brand-new roster file and in the steward's own file:
//! the verb gives the answer it gives without the row, warns once naming the file, the row and
//! its key, and exits as it would. A binding in which a real signer vouched for a degenerate
//! controller is refused on its own, said once, and the chain stands.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use elohim_epr_cli::actor::{device_authorize, device_bind, device_enroll, witness};
use elohim_epr_cli::device_key::{self, DeviceKey};
use elohim_epr_rea::{ParticipantRow, Roster};
use tempfile::TempDir;

const SUBJECT: &str = "human:matthew";
const WITNESS: &str = "agent:orchestrator@claude-fable-5-1";
const SESSION: &str = "witness-session";
const BASIS: &str = "operator of this stewarded device; present in this session";
const NODE_A: &str = "a1a2a3a4a5a6a7a8a9b0b1b2b3b4b5b6b7b8b9c0c1c2c3c4c5c6c7c8c9d0d1d2";
const ROSTER: &str = ".eprfs/status/participants/matthew.jsonl";

fn git(root: &Path, args: &[&str]) {
    let out = elohim_epr_cli::process::build_command("git", args, root, &[])
        .env("GIT_AUTHOR_NAME", "Fixture Author")
        .env("GIT_AUTHOR_EMAIL", "author@example.test")
        .env("GIT_COMMITTER_NAME", "Fixture Author")
        .env("GIT_COMMITTER_EMAIL", "author@example.test")
        .output()
        .expect("git runs");
    assert!(out.status.success(), "git {args:?} failed");
}

/// A committed tempdir repo — a HEAD to date records against, and nothing else.
fn fixture() -> TempDir {
    let dir = TempDir::new().unwrap();
    std::fs::create_dir_all(dir.path().join(".epr-meta")).unwrap();
    std::fs::write(
        dir.path().join(".epr-meta/repository.yaml"),
        "version: 1\nagent: repo:ethosengine/elohim\n",
    )
    .unwrap();
    std::fs::write(dir.path().join("README.md"), "fixture\n").unwrap();
    git(dir.path(), &["init", "-q"]);
    git(dir.path(), &["add", "-A"]);
    git(dir.path(), &["commit", "-q", "-m", "fixture"]);
    dir
}

/// A device key in its own temp directory (never the config-home key).
fn device(keys: &TempDir, name: &str) -> (PathBuf, DeviceKey) {
    let path = keys.path().join(name).join("ed25519.seed");
    let key = DeviceKey::load_or_generate(&path).unwrap();
    (path, key)
}

fn epr(root: &Path, key_file: &Path, args: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_epr"));
    command
        .args(args)
        .arg("--root")
        .arg(root)
        .env(device_key::DEVICE_KEY_ENV, key_file)
        .env_remove("CLAUDE_CODE_SESSION_ID")
        .env_remove("CLAUDE_SESSION_ID")
        .env_remove("ELOHIM_SESSION_ID");
    command.output().expect("epr runs")
}

/// A did:key over a degenerate Ed25519 key: the all-zero key (y = 0, order 4) or the identity.
fn degenerate(identity: bool) -> String {
    let mut key = [0u8; 32];
    if identity {
        key[0] = 1;
    }
    did_bridge::codec::core32_to_did_key(&key)
}

/// Every file under `.eprfs/`, by path, with its bytes: "nothing written" is this, unchanged.
fn eprfs_tree(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else {
                out.insert(path.clone(), std::fs::read(&path).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(&root.join(".eprfs"), &mut out);
    out
}

/// The refusal: a non-zero exit, nothing on stdout, and a message naming `named` and why.
fn assert_refused(out: &Output, named: &[&str]) {
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success(),
        "refused with a non-zero exit: {stderr}"
    );
    assert!(
        out.stdout.is_empty(),
        "nothing printed to carry on: {stderr}"
    );
    assert!(
        stderr.contains("cannot be used to sign safely")
            && stderr.contains("generate a new device key"),
        "says why and what to do: {stderr}"
    );
    for name in named {
        assert!(stderr.contains(name), "names {name}: {stderr}");
    }
}

#[test]
fn authorize_refuses_a_degenerate_controller_and_signs_nothing() {
    let dir = fixture();
    let keys = TempDir::new().unwrap();
    let root = dir.path();
    let (key_file, a) = device(&keys, "a");
    witness(root, SUBJECT, WITNESS, SESSION, BASIS, false, &a).unwrap();
    for zero in [degenerate(false), degenerate(true)] {
        let request = serde_json::json!({
            "handle": "matthew",
            "controller": zero,
            "nonce": "ab".repeat(16),
        })
        .to_string();
        let before = eprfs_tree(root);
        let out = epr(root, &key_file, &["actor", "device", "authorize", &request]);
        assert_refused(&out, &[&zero, "controller"]);
        assert_eq!(eprfs_tree(root), before, "nothing written");
    }
}

#[test]
fn bind_refuses_a_degenerate_authorizer_or_chain_root_and_keeps_the_enrolment() {
    let dir = fixture();
    let keys = TempDir::new().unwrap();
    let root = dir.path();
    let (_, a) = device(&keys, "a");
    let (key_file_b, b) = device(&keys, "b");
    witness(root, SUBJECT, WITNESS, SESSION, BASIS, false, &a).unwrap();
    let request = device_enroll(root, "matthew", &b).unwrap();
    for (field, role) in [
        ("authorizedBy", "authorizing device"),
        ("chainRoot", "chain root"),
    ] {
        let zero = degenerate(field == "chainRoot");
        let mut authorization = serde_json::json!({
            "handle": "matthew",
            "controller": b.did_key(),
            "nonce": request.nonce,
            "chainRoot": a.did_key(),
            "authorizedBy": a.did_key(),
            "sigA": "01".repeat(64),
        });
        authorization[field] = serde_json::Value::String(zero.clone());
        let before = eprfs_tree(root);
        let out = epr(
            root,
            &key_file_b,
            &["actor", "device", "bind", &authorization.to_string()],
        );
        assert_refused(&out, &[&zero, role]);
        // Nothing appended, and the pending enrolment (its nonce) is not spent.
        assert_eq!(eprfs_tree(root), before, "{field}: nothing written");
    }
}

// ---------------------------------------------------------------------------
// Read verbs: a degenerate row is set aside, said once, and the answer is unchanged.
// ---------------------------------------------------------------------------

const PARTICIPANTS: &str = ".eprfs/status/participants";
const STRANGER: &str = ".eprfs/status/participants/stranger.jsonl";

/// Where a degenerate genesis is planted.
#[derive(Clone, Copy, Debug)]
enum Plant {
    /// A second, brand-new roster file, `stranger.jsonl`, holding only that row.
    NewFile,
    /// The steward's own `matthew.jsonl`, ahead of its honest rows.
    StewardFile,
}

const PLANTS: [Plant; 2] = [Plant::NewFile, Plant::StewardFile];

/// A genesis row about `handle` under a degenerate key, shape-valid, signed with any 64 bytes:
/// what anyone who can land a commit could put in a roster file.
fn degenerate_genesis_of(handle: &str, key: &str) -> (String, String) {
    let row = ParticipantRow::Genesis {
        handle: handle.into(),
        chain_root: key.into(),
        record_cid: elohim_epr::cid::compute_cid(b"a founding record").to_string(),
        signer: key.into(),
        signature: "01".repeat(64),
    };
    (
        row.cid().unwrap().to_string(),
        Roster::line_for(&row).unwrap(),
    )
}

/// Plant one degenerate genesis `at`. Returns its CID, its key and the file it is in.
fn plant(root: &Path, at: Plant) -> (String, String, &'static str) {
    std::fs::create_dir_all(root.join(PARTICIPANTS)).unwrap();
    match at {
        Plant::NewFile => {
            let zero = degenerate(false);
            let (cid, line) = degenerate_genesis_of("stranger", &zero);
            std::fs::write(root.join(STRANGER), format!("{line}\n")).unwrap();
            (cid, zero, STRANGER)
        }
        Plant::StewardFile => {
            let identity = degenerate(true);
            let (cid, line) = degenerate_genesis_of("matthew", &identity);
            let honest = std::fs::read_to_string(root.join(ROSTER)).unwrap_or_default();
            std::fs::write(root.join(ROSTER), format!("{line}\n{honest}")).unwrap();
            (cid, identity, ROSTER)
        }
    }
}

/// The stderr lines that start with `prefix`.
fn lines_starting<'a>(stderr: &'a str, prefix: &str) -> Vec<&'a str> {
    stderr
        .lines()
        .filter(|line| line.starts_with(prefix))
        .collect()
}

/// The set-aside row was said exactly once, in the ruling's words, naming its file, CID and key,
/// and nothing about it is a refusal.
fn assert_ignored_once(out: &Output, cid: &str, key: &str, file: &str) {
    let stderr = String::from_utf8_lossy(&out.stderr);
    let warnings = lines_starting(&stderr, "warning: ignored: ");
    assert_eq!(warnings.len(), 1, "one warning: {stderr}");
    for needle in [
        cid,
        key,
        file,
        "can never sign",
        "remove the row; it was not written by this checkout's verbs",
    ] {
        assert!(warnings[0].contains(needle), "names {needle}: {stderr}");
    }
    assert_eq!(stderr.matches(cid).count(), 1, "said once: {stderr}");
    for absent in [
        "cannot be used to sign safely",
        "generate a new device key",
        "unwitnessed",
    ] {
        assert!(!stderr.contains(absent), "never {absent:?}: {stderr}");
    }
}

/// The verb answered (exit 0).
fn assert_answered(out: &Output) {
    assert!(
        out.status.success(),
        "the verb answers: {}\n{}",
        String::from_utf8_lossy(&out.stderr),
        String::from_utf8_lossy(&out.stdout)
    );
}

#[test]
fn current_answers_as_without_a_set_aside_genesis_and_warns_once() {
    let forms: [&[&str]; 3] = [
        &["actor", "current", "--device"],
        &["actor", "current", "--device", "--json"],
        &["actor", "current", "--session", "a-fresh-session"],
    ];
    for at in PLANTS {
        let dir = fixture();
        let keys = TempDir::new().unwrap();
        let root = dir.path();
        let (key_file, a) = device(&keys, "a");
        witness(root, SUBJECT, WITNESS, SESSION, BASIS, false, &a).unwrap();
        let without: Vec<Output> = forms.iter().map(|f| epr(root, &key_file, f)).collect();
        let (cid, zero, file) = plant(root, at);
        let before = eprfs_tree(root);
        for (args, without) in forms.iter().zip(&without) {
            let out = epr(root, &key_file, args);
            assert_answered(&out);
            assert_eq!(out.status.code(), without.status.code(), "{at:?} {args:?}");
            assert_eq!(
                out.stdout, without.stdout,
                "{at:?} {args:?}: the answer it gives without the row"
            );
            assert!(String::from_utf8_lossy(&out.stdout).contains("human:matthew"));
            assert_ignored_once(&out, &cid, &zero, file);
        }
        assert_eq!(eprfs_tree(root), before, "{at:?}: a read writes nothing");
    }
}

#[test]
fn witness_answers_as_without_a_set_aside_genesis() {
    let witness_args = [
        "actor",
        "witness",
        "--subject",
        SUBJECT,
        "--as",
        WITNESS,
        "--session",
        SESSION,
        "--basis",
        BASIS,
    ];
    // A steward file holding only the degenerate genesis reads as no roster: the witness founds
    // the honest chain beside the set-aside row, and A stands on it.
    let dir = fixture();
    let keys = TempDir::new().unwrap();
    let root = dir.path();
    let (key_file, _) = device(&keys, "a");
    let (cid, zero, file) = plant(root, Plant::StewardFile);
    let out = epr(root, &key_file, &witness_args);
    assert_answered(&out);
    assert!(String::from_utf8_lossy(&out.stdout).contains("genesis"));
    assert_ignored_once(&out, &cid, &zero, file);
    let current = epr(root, &key_file, &["actor", "current", "--device"]);
    assert_answered(&current);
    assert!(String::from_utf8_lossy(&current.stdout).contains("standing human:matthew"));

    // Over A's chain, B (not bound) witnesses: unbound, as without the row.
    for at in PLANTS {
        let dir = fixture();
        let keys = TempDir::new().unwrap();
        let root = dir.path();
        let (_, a) = device(&keys, "a");
        let (key_file_b, _) = device(&keys, "b");
        witness(root, SUBJECT, WITNESS, SESSION, BASIS, false, &a).unwrap();
        let (cid, zero, file) = plant(root, at);
        let out = epr(root, &key_file_b, &witness_args);
        assert_answered(&out);
        assert!(
            String::from_utf8_lossy(&out.stdout).contains("unbound"),
            "{at:?}"
        );
        assert_ignored_once(&out, &cid, &zero, file);
    }
}

#[test]
fn contest_answers_as_without_a_set_aside_genesis() {
    let contest_args = [
        "actor",
        "contest",
        "--subject",
        SUBJECT,
        "--as",
        WITNESS,
        "--session",
        SESSION,
        "--basis",
        BASIS,
    ];
    for at in PLANTS {
        let dir = fixture();
        let keys = TempDir::new().unwrap();
        let root = dir.path();
        let (key_file, a) = device(&keys, "a");
        witness(root, SUBJECT, WITNESS, SESSION, BASIS, false, &a).unwrap();
        let (cid, zero, file) = plant(root, at);
        let out = epr(root, &key_file, &contest_args);
        assert_answered(&out);
        assert!(
            String::from_utf8_lossy(&out.stdout).contains("contest"),
            "{at:?}"
        );
        assert_ignored_once(&out, &cid, &zero, file);
    }
}

#[test]
fn enroll_answers_as_without_a_set_aside_genesis() {
    for at in PLANTS {
        let dir = fixture();
        let keys = TempDir::new().unwrap();
        let root = dir.path();
        let (_, a) = device(&keys, "a");
        let (key_file_b, _) = device(&keys, "b");
        witness(root, SUBJECT, WITNESS, SESSION, BASIS, false, &a).unwrap();
        let (cid, zero, file) = plant(root, at);
        let out = epr(
            root,
            &key_file_b,
            &["actor", "device", "enroll", "--handle", "matthew"],
        );
        assert_answered(&out);
        assert!(
            root.join(PARTICIPANTS)
                .join(".enroll-matthew.json")
                .is_file(),
            "{at:?}: the pending enrolment is written"
        );
        assert_ignored_once(&out, &cid, &zero, file);
    }
}

#[test]
fn device_contest_answers_as_without_a_set_aside_genesis() {
    for at in PLANTS {
        for named in [true, false] {
            let dir = fixture();
            let keys = TempDir::new().unwrap();
            let root = dir.path();
            let (key_file, a) = device(&keys, "a");
            let (_, b) = device(&keys, "b");
            witness(root, SUBJECT, WITNESS, SESSION, BASIS, false, &a).unwrap();
            let request = device_enroll(root, "matthew", &b).unwrap();
            let authorization =
                device_authorize(root, &serde_json::to_string(&request).unwrap(), &a).unwrap();
            device_bind(root, &serde_json::to_string(&authorization).unwrap(), &b).unwrap();
            let (cid, zero, file) = plant(root, at);
            let target = b.did_key();
            let mut args = vec![
                "actor", "device", "contest", "--device", &target, "--basis", BASIS,
            ];
            if named {
                args.extend(["--handle", "matthew"]);
            }
            let out = epr(root, &key_file, &args);
            assert_answered(&out);
            assert_ignored_once(&out, &cid, &zero, file);
        }
    }
}

#[test]
fn endpoint_answers_as_without_a_set_aside_genesis_and_appends_its_own() {
    for at in PLANTS {
        for named in [true, false] {
            let dir = fixture();
            let keys = TempDir::new().unwrap();
            let root = dir.path();
            let (key_file, a) = device(&keys, "a");
            witness(root, SUBJECT, WITNESS, SESSION, BASIS, false, &a).unwrap();
            let (cid, zero, file) = plant(root, at);
            let mut args = vec!["actor", "device", "endpoint", "--node-id", NODE_A];
            if named {
                args.extend(["--handle", "matthew"]);
            }
            let out = epr(root, &key_file, &args);
            assert_answered(&out);
            assert!(
                String::from_utf8_lossy(&out.stdout).contains("\"appended\": true"),
                "{at:?} {args:?}"
            );
            assert_ignored_once(&out, &cid, &zero, file);
        }
    }
}

/// A binding in which A (a member) signed its half over a body naming a degenerate controller:
/// a real signer vouched for a key that can never sign. Appended to A's roster; returns its CID
/// and the key.
fn plant_vouched_binding(root: &Path, a: &DeviceKey) -> (String, String) {
    let identity = degenerate(true);
    let mut row = ParticipantRow::Binding {
        handle: "matthew".into(),
        chain_root: a.did_key(),
        controller: identity.clone(),
        authorized_by: a.did_key(),
        sig_a: String::new(),
        sig_b: "01".repeat(64),
        nonce: "ef".repeat(16),
    };
    let half: String = a
        .sign(&row.signing_message().unwrap())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if let ParticipantRow::Binding { sig_a, .. } = &mut row {
        *sig_a = half;
    }
    let mut roster = std::fs::read_to_string(root.join(ROSTER)).unwrap();
    roster.push_str(&Roster::line_for(&row).unwrap());
    roster.push('\n');
    std::fs::write(root.join(ROSTER), roster).unwrap();
    (row.cid().unwrap().to_string(), identity)
}

/// The vouched binding was refused on its own and said once, naming the row, the key and who
/// vouched; the chain stands.
fn assert_vouched_refused_once(out: &Output, cid: &str, key: &str, by: &str) {
    let stderr = String::from_utf8_lossy(&out.stderr);
    let warnings = lines_starting(&stderr, "warning: refused: ");
    assert_eq!(warnings.len(), 1, "one notice: {stderr}");
    for needle in [
        cid,
        key,
        by,
        ROSTER,
        "vouched",
        "that binding is refused and admits nobody",
        "stands",
        "remove the row",
    ] {
        assert!(warnings[0].contains(needle), "names {needle}: {stderr}");
    }
    assert!(
        lines_starting(&stderr, "warning: ignored: ").is_empty(),
        "{stderr}"
    );
    assert!(!stderr.contains("generate a new device key"), "{stderr}");
}

#[test]
fn a_binding_vouching_for_a_degenerate_controller_is_refused_alone_and_said() {
    let dir = fixture();
    let keys = TempDir::new().unwrap();
    let root = dir.path();
    let (key_file, a) = device(&keys, "a");
    witness(root, SUBJECT, WITNESS, SESSION, BASIS, false, &a).unwrap();
    let without = epr(root, &key_file, &["actor", "current", "--device", "--json"]);
    let (cid, key) = plant_vouched_binding(root, &a);
    let out = epr(root, &key_file, &["actor", "current", "--device", "--json"]);
    assert_answered(&out);
    assert_eq!(
        out.stdout, without.stdout,
        "A still stands, as without the row"
    );
    assert_vouched_refused_once(&out, &cid, &key, &a.did_key());

    // The degenerate controller is no member: contesting it as a device of the chain is the
    // ordinary refusal for a device that is not bound, and the notice is still said once.
    let out = epr(
        root,
        &key_file,
        &[
            "actor", "device", "contest", "--device", &key, "--basis", BASIS,
        ],
    );
    assert!(
        !out.status.success(),
        "the degenerate controller is bound to nothing"
    );
    assert_vouched_refused_once(&out, &cid, &key, &a.did_key());
}

#[cfg(feature = "peer")]
#[test]
fn peer_status_answers_as_without_a_set_aside_genesis_and_says_a_vouched_binding() {
    let peer = |root: &Path, key_file: &Path, config: &Path, args: &[&str]| -> Output {
        Command::new(env!("CARGO_BIN_EXE_epr"))
            .args(args)
            .arg("--root")
            .arg(root)
            .env(device_key::DEVICE_KEY_ENV, key_file)
            .env("XDG_CONFIG_HOME", config)
            .env("XDG_CACHE_HOME", config.join("cache"))
            .env_remove("CLAUDE_CODE_SESSION_ID")
            .env_remove("CLAUDE_SESSION_ID")
            .env_remove("ELOHIM_SESSION_ID")
            .output()
            .expect("epr runs")
    };
    let forms: [&[&str]; 2] = [
        &["peer", "status", "--handle", "matthew"],
        &["peer", "status"],
    ];
    for at in PLANTS {
        let dir = fixture();
        let keys = TempDir::new().unwrap();
        let root = dir.path();
        let (key_file, a) = device(&keys, "a");
        let config = keys.path().join("config");
        witness(root, SUBJECT, WITNESS, SESSION, BASIS, false, &a).unwrap();
        let without: Vec<Output> = forms
            .iter()
            .map(|f| peer(root, &key_file, &config, f))
            .collect();
        let (cid, zero, file) = plant(root, at);
        for (args, without) in forms.iter().zip(&without) {
            let out = peer(root, &key_file, &config, args);
            assert_eq!(
                out.status.code(),
                without.status.code(),
                "{at:?} {args:?}: the exit it has without the row: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            assert_answered(&out);
            assert_ignored_once(&out, &cid, &zero, file);
        }
    }

    let dir = fixture();
    let keys = TempDir::new().unwrap();
    let root = dir.path();
    let (key_file, a) = device(&keys, "a");
    let config = keys.path().join("config");
    witness(root, SUBJECT, WITNESS, SESSION, BASIS, false, &a).unwrap();
    let (cid, key) = plant_vouched_binding(root, &a);
    let out = peer(
        root,
        &key_file,
        &config,
        &["peer", "status", "--handle", "matthew"],
    );
    assert_answered(&out);
    assert_vouched_refused_once(&out, &cid, &key, &a.did_key());
}
