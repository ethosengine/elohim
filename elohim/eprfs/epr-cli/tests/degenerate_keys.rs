//! RUSTSEC-2026-0620 follow-up: a key that cannot be used to sign safely (small-order, the
//! identity, the all-zero key) is refused where it ENTERS a device verb, and a roster whose chain
//! needs a row naming one is refused rather than read with a different root.
//!
//! Each verb runs through the built `epr` binary with the device key named on the CHILD only (as
//! `tests/actor_witness.rs` does), and each refusal is checked three ways: a non-zero exit, a
//! message naming the key and why, and the `.eprfs/` tree byte for byte unchanged.
//!
//! What is not driven here, and why: this device's OWN key cannot be degenerate (its point is a
//! clamped scalar times the base point, so no seed file yields a small-order key), so the
//! own-key refusals in `enroll`, `authorize`, `bind`, `endpoint` and `actor claim` (the last
//! through `RecordSignature::new`) are proved at the predicate (`elohim-epr` `proof` tests and
//! `elohim-epr-rea`'s `a_record_signature_refuses_a_degenerate_signer`), not through a key file.
//!
//! The read verbs (`actor current`, `witness`, `contest`, `device contest`, `device endpoint`,
//! `peer status`; `device status` in `tests/device_arrival.rs`) are driven twice: over a chain a
//! refused row takes down (a refusal that says why, once, and never "unwitnessed"), and over a
//! standing chain with a refused peer endpoint beside it (one warning, then the verb's answer).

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

/// A genesis row under a degenerate key, shape-valid, as a future import could carry it.
fn degenerate_genesis_line(key: &str) -> (String, String) {
    let row = ParticipantRow::Genesis {
        handle: "matthew".into(),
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

#[test]
fn enroll_refuses_a_roster_whose_genesis_names_a_degenerate_key() {
    let dir = fixture();
    let keys = TempDir::new().unwrap();
    let root = dir.path();
    let (key_file_b, _) = device(&keys, "b");
    let zero = degenerate(false);
    let (cid, line) = degenerate_genesis_line(&zero);
    std::fs::create_dir_all(root.join(".eprfs/status/participants")).unwrap();
    std::fs::write(root.join(ROSTER), format!("{line}\n")).unwrap();
    let before = eprfs_tree(root);
    let out = epr(
        root,
        &key_file_b,
        &["actor", "device", "enroll", "--handle", "matthew"],
    );
    assert_refused(&out, &[&zero, &cid, "chain root"]);
    assert_eq!(eprfs_tree(root), before, "no pending enrolment written");
}

#[test]
fn endpoint_refuses_a_chain_that_needs_a_degenerate_row_and_appends_nothing() {
    let dir = fixture();
    let keys = TempDir::new().unwrap();
    let root = dir.path();
    let (key_file, a) = device(&keys, "a");
    witness(root, SUBJECT, WITNESS, SESSION, BASIS, false, &a).unwrap();
    // A degenerate genesis ahead of the honest one: read without it, the root would be A's.
    let zero = degenerate(true);
    let (cid, line) = degenerate_genesis_line(&zero);
    let honest = std::fs::read_to_string(root.join(ROSTER)).unwrap();
    std::fs::write(root.join(ROSTER), format!("{line}\n{honest}")).unwrap();
    let before = eprfs_tree(root);
    // Named and found: the handle given, and the one roster this device would stand on.
    for args in [
        &[
            "actor",
            "device",
            "endpoint",
            "--node-id",
            NODE_A,
            "--handle",
            "matthew",
        ][..],
        &["actor", "device", "endpoint", "--node-id", NODE_A][..],
    ] {
        let out = epr(root, &key_file, args);
        assert_refused(&out, &[&zero, &cid, "chain root"]);
        assert_eq!(eprfs_tree(root), before, "{args:?}: nothing appended");
    }
}

// ---------------------------------------------------------------------------
// Read verbs: a refused chain says why; a refused row off the chain is a warning.
// ---------------------------------------------------------------------------

const NODE_B: &str = "b1b2b3b4b5b6b7b8b9c0c1c2c3c4c5c6c7c8c9d0d1d2d3d4d5d6d7d8d9e0e1e2";

/// A peer endpoint under a degenerate device key, filed under the honest lineage `chain_root`:
/// a row the chain-root computation never reads.
fn degenerate_endpoint_line(chain_root: &str, key: &str) -> (String, String) {
    let row = ParticipantRow::PeerEndpoint {
        handle: "matthew".into(),
        chain_root: chain_root.into(),
        device: key.into(),
        node_id: NODE_B.into(),
        seq: 1,
        nonce: "cd".repeat(16),
        signature: "01".repeat(64),
    };
    (
        row.cid().unwrap().to_string(),
        Roster::line_for(&row).unwrap(),
    )
}

/// The roster `endpoint_refuses_a_chain_that_needs_a_degenerate_row_and_appends_nothing`
/// builds: a degenerate genesis ahead of A's honest one. Returns the refused row and its key.
fn refused_chain(root: &Path, a: &DeviceKey) -> (String, String) {
    witness(root, SUBJECT, WITNESS, SESSION, BASIS, false, a).unwrap();
    let zero = degenerate(true);
    let (cid, line) = degenerate_genesis_line(&zero);
    let honest = std::fs::read_to_string(root.join(ROSTER)).unwrap();
    std::fs::write(root.join(ROSTER), format!("{line}\n{honest}")).unwrap();
    (cid, zero)
}

/// A's honest roster with one degenerate peer endpoint appended. Returns that row and its key.
fn refused_endpoint(root: &Path, a: &DeviceKey) -> (String, String) {
    if !root.join(ROSTER).is_file() {
        witness(root, SUBJECT, WITNESS, SESSION, BASIS, false, a).unwrap();
    }
    let zero = degenerate(false);
    let (cid, line) = degenerate_endpoint_line(&a.did_key(), &zero);
    let mut roster = std::fs::read_to_string(root.join(ROSTER)).unwrap();
    roster.push_str(&line);
    roster.push('\n');
    std::fs::write(root.join(ROSTER), roster).unwrap();
    (cid, zero)
}

/// A refused chain: a non-zero exit, nothing on stdout, the reason naming the row and the key,
/// and never the word for "nobody signed".
fn assert_chain_refused(out: &Output, cid: &str, key: &str) {
    assert_refused(out, &[cid, key, "chain root"]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !stderr.contains("unwitnessed"),
        "a refusal, not unwitnessed: {stderr}"
    );
    assert_eq!(
        stderr.matches(cid).count(),
        1,
        "the reason is said once: {stderr}"
    );
}

/// A refused row off the chain: the verb answered (exit 0) and one warning names the row and
/// its key.
fn assert_warned_once(out: &Output, cid: &str, key: &str) {
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "the verb answers: {stderr}\n{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let warnings: Vec<&str> = stderr
        .lines()
        .filter(|line| line.starts_with("warning: roster row"))
        .collect();
    assert_eq!(warnings.len(), 1, "one warning: {stderr}");
    for needle in [
        cid,
        key,
        "cannot be used to sign safely",
        "the chain stands",
    ] {
        assert!(warnings[0].contains(needle), "names {needle}: {stderr}");
    }
}

#[test]
fn current_says_why_a_chain_is_refused_and_never_unwitnessed() {
    let dir = fixture();
    let keys = TempDir::new().unwrap();
    let root = dir.path();
    let (key_file, a) = device(&keys, "a");
    let (cid, zero) = refused_chain(root, &a);
    let before = eprfs_tree(root);
    for args in [
        &["actor", "current", "--device"][..],
        &["actor", "current", "--device", "--json"][..],
        &["actor", "current", "--session", "a-fresh-session"][..],
    ] {
        let out = epr(root, &key_file, args);
        assert_chain_refused(&out, &cid, &zero);
        assert_eq!(
            out.status.code(),
            Some(2),
            "{args:?}: the actor refusal exit"
        );
        if args.contains(&"--device") {
            assert_eq!(eprfs_tree(root), before, "{args:?}: a read writes nothing");
        }
    }
}

#[test]
fn current_warns_once_of_a_refused_endpoint_and_still_answers() {
    let dir = fixture();
    let keys = TempDir::new().unwrap();
    let root = dir.path();
    let (key_file, a) = device(&keys, "a");
    let (cid, zero) = refused_endpoint(root, &a);
    let out = epr(root, &key_file, &["actor", "current", "--device"]);
    assert_warned_once(&out, &cid, &zero);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("standing human:matthew"), "{stdout}");
    assert!(!stdout.contains("unwitnessed"), "{stdout}");
}

#[test]
fn witness_refuses_a_refused_chain_and_writes_nothing() {
    let dir = fixture();
    let keys = TempDir::new().unwrap();
    let root = dir.path();
    let (_, a) = device(&keys, "a");
    let (key_file_b, _) = device(&keys, "b");
    // Only the degenerate genesis: read without it the roster would look empty, and a witness
    // would found a second chain beside the refused one.
    let zero = degenerate(false);
    let (cid, line) = degenerate_genesis_line(&zero);
    std::fs::create_dir_all(root.join(".eprfs/status/participants")).unwrap();
    std::fs::write(root.join(ROSTER), format!("{line}\n")).unwrap();
    let before = eprfs_tree(root);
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
    let out = epr(root, &key_file_b, &witness_args);
    assert_chain_refused(&out, &cid, &zero);
    assert_eq!(
        eprfs_tree(root),
        before,
        "no genesis, no witness, no sidecar"
    );

    // The same verb over a chain that stands, with a refused endpoint beside it: it answers.
    let dir = fixture();
    let root = dir.path();
    let (cid, zero) = refused_endpoint(root, &a);
    let out = epr(root, &key_file_b, &witness_args);
    assert_warned_once(&out, &cid, &zero);
    assert!(String::from_utf8_lossy(&out.stdout).contains("unbound"));
}

#[test]
fn contest_refuses_a_refused_chain_and_warns_of_a_refused_endpoint() {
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
    let dir = fixture();
    let keys = TempDir::new().unwrap();
    let root = dir.path();
    let (key_file, a) = device(&keys, "a");
    let (cid, zero) = refused_chain(root, &a);
    let before = eprfs_tree(root);
    let out = epr(root, &key_file, &contest_args);
    assert_chain_refused(&out, &cid, &zero);
    assert_eq!(eprfs_tree(root), before, "no contest appended");

    let dir = fixture();
    let root = dir.path();
    let (cid, zero) = refused_endpoint(root, &a);
    let out = epr(root, &key_file, &contest_args);
    assert_warned_once(&out, &cid, &zero);
    assert!(String::from_utf8_lossy(&out.stdout).contains("contest"));
}

#[test]
fn device_contest_refuses_a_refused_chain_and_warns_of_a_refused_endpoint() {
    let dir = fixture();
    let keys = TempDir::new().unwrap();
    let root = dir.path();
    let (key_file, a) = device(&keys, "a");
    let (_, b) = device(&keys, "b");
    let (cid, zero) = refused_chain(root, &a);
    let before = eprfs_tree(root);
    let target = b.did_key();
    for args in [
        &[
            "actor", "device", "contest", "--device", &target, "--basis", BASIS, "--handle",
            "matthew",
        ][..],
        &[
            "actor", "device", "contest", "--device", &target, "--basis", BASIS,
        ][..],
    ] {
        let out = epr(root, &key_file, args);
        assert_chain_refused(&out, &cid, &zero);
        assert_eq!(eprfs_tree(root), before, "{args:?}: nothing appended");
    }

    // B bound to A's lineage, then a refused endpoint beside it: A retires B and is warned.
    let dir = fixture();
    let root = dir.path();
    witness(root, SUBJECT, WITNESS, SESSION, BASIS, false, &a).unwrap();
    let request = device_enroll(root, "matthew", &b).unwrap();
    let authorization =
        device_authorize(root, &serde_json::to_string(&request).unwrap(), &a).unwrap();
    device_bind(root, &serde_json::to_string(&authorization).unwrap(), &b).unwrap();
    let (cid, zero) = refused_endpoint(root, &a);
    let out = epr(
        root,
        &key_file,
        &[
            "actor", "device", "contest", "--device", &target, "--basis", BASIS,
        ],
    );
    assert_warned_once(&out, &cid, &zero);
}

#[test]
fn endpoint_warns_once_of_a_refused_endpoint_and_appends_its_own() {
    let dir = fixture();
    let keys = TempDir::new().unwrap();
    let root = dir.path();
    let (key_file, a) = device(&keys, "a");
    let (cid, zero) = refused_endpoint(root, &a);
    let out = epr(
        root,
        &key_file,
        &["actor", "device", "endpoint", "--node-id", NODE_A],
    );
    assert_warned_once(&out, &cid, &zero);
    assert!(String::from_utf8_lossy(&out.stdout).contains("\"appended\": true"));
}

#[cfg(feature = "peer")]
#[test]
fn peer_status_refuses_a_refused_chain_and_warns_of_a_refused_endpoint() {
    let dir = fixture();
    let keys = TempDir::new().unwrap();
    let root = dir.path();
    let (key_file, a) = device(&keys, "a");
    let config = keys.path().join("config");
    let peer = |root: &Path, args: &[&str]| -> Output {
        Command::new(env!("CARGO_BIN_EXE_epr"))
            .args(args)
            .arg("--root")
            .arg(root)
            .env(device_key::DEVICE_KEY_ENV, &key_file)
            .env("XDG_CONFIG_HOME", &config)
            .env("XDG_CACHE_HOME", config.join("cache"))
            .env_remove("CLAUDE_CODE_SESSION_ID")
            .env_remove("CLAUDE_SESSION_ID")
            .env_remove("ELOHIM_SESSION_ID")
            .output()
            .expect("epr runs")
    };
    let (cid, zero) = refused_chain(root, &a);
    let before = eprfs_tree(root);
    for args in [
        &["peer", "status", "--handle", "matthew"][..],
        &["peer", "status"][..],
    ] {
        let out = peer(root, args);
        assert_chain_refused(&out, &cid, &zero);
        assert_eq!(
            out.status.code(),
            Some(2),
            "{args:?}: the peer refusal exit"
        );
        assert_eq!(eprfs_tree(root), before, "{args:?}: a read writes nothing");
    }

    let dir = fixture();
    let root = dir.path();
    let (cid, zero) = refused_endpoint(root, &a);
    let out = peer(root, &["peer", "status", "--handle", "matthew"]);
    assert_warned_once(&out, &cid, &zero);
}
