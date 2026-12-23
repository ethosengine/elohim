//! `epr actor device signer` through the built binary, on a temp checkout with temp keys. A
//! stand-in `brit-build-ref` answers `signer --json`, so no real key is ever opened.
#![cfg(unix)]

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use elohim_epr::proof::{sign, AgentKeypair};
use elohim_epr_cli::actor::{witness, BritKey};
use elohim_epr_cli::device_key::{self, DeviceKey};
use elohim_epr_rea::{participants::verify_signer_binding, ParticipantRow};
use tempfile::TempDir;

const BRIT_SEED: [u8; 32] = [42; 32];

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

/// A committed checkout whose tracked roster this device founded, and that clone's Brit key.
struct Clone {
    dir: TempDir,
    device: DeviceKey,
}

impl Clone {
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        let root = dir.path().join("checkout");
        std::fs::create_dir_all(root.join(".epr-meta")).unwrap();
        std::fs::write(
            root.join(".epr-meta/repository.yaml"),
            "version: 1\nagent: repo:ethosengine/elohim\n",
        )
        .unwrap();
        git(&root, &["init", "-q"]);
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-q", "-m", "fixture"]);
        let device = DeviceKey::load_or_generate(&dir.path().join("key/ed25519.seed")).unwrap();
        witness(
            &root,
            "human:matthew",
            "agent:orchestrator@sample-model",
            "session",
            "present",
            false,
            &device,
        )
        .unwrap();
        git(&root, &["add", "-f", ".eprfs/status/participants"]);
        git(&root, &["commit", "-q", "-m", "roster"]);
        std::fs::create_dir_all(root.join(".git/brit")).unwrap();
        std::fs::write(root.join(".git/brit/agent-key"), BRIT_SEED).unwrap();
        Self { dir, device }
    }

    fn root(&self) -> PathBuf {
        self.dir.path().join("checkout")
    }

    fn brit(&self) -> BritKey {
        BritKey::load(&self.root().join(".git/brit/agent-key")).unwrap()
    }

    /// Run the verb in `root` while Brit answers `agent` as the clone's signer.
    fn signer(&self, root: &Path, agent: &str, key_file: &Path, args: &[&str]) -> Output {
        let stub = self.dir.path().join("brit-build-ref");
        std::fs::write(
            &stub,
            format!("#!/bin/sh\necho '{{\"agentId\":{agent}}}'\n"),
        )
        .unwrap();
        std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
        Command::new(env!("CARGO_BIN_EXE_epr"))
            .args(["actor", "device", "signer"])
            .args(args)
            .arg("--root")
            .arg(root)
            .env(device_key::DEVICE_KEY_ENV, key_file)
            .env("BRIT_BUILD_REF_BIN", &stub)
            .output()
            .expect("epr runs")
    }

    fn run(&self, args: &[&str]) -> Output {
        self.signer(&self.root(), &agent(BRIT_SEED), self.device.path(), args)
    }
}

/// The public half of `seed` as `brit-build-ref signer --json` prints it.
fn agent(seed: [u8; 32]) -> String {
    let key = AgentKeypair::from_secret(&seed).unwrap();
    format!("\"{}\"", hex(&key.public_key_bytes()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// Every file of the checkout outside `.git`, and the Brit directory, with its bytes.
fn files(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, out);
            } else {
                out.insert(path.clone(), std::fs::read(&path).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    for dir in [".eprfs", ".epr-meta", ".git/brit"].map(|dir| root.join(dir)) {
        // A linked worktree's `.git` is a file.
        if dir.is_dir() {
            walk(&dir, &mut out);
        }
    }
    out
}

fn assert_refused(out: &Output, why: &str) {
    let stderr = text(&out.stderr);
    assert!(!out.status.success(), "{stderr}");
    assert!(out.stdout.is_empty(), "no row is printed: {stderr}");
    assert!(stderr.contains(why), "{stderr}");
}

#[test]
fn the_verb_prints_a_row_without_its_signatures_and_leaves_the_checkout_as_it_was() {
    let clone = Clone::new();
    let before = files(&clone.root());
    let linked = clone.dir.path().join("linked");
    git(
        &clone.root(),
        &["worktree", "add", "-q", linked.to_str().unwrap()],
    );
    // A linked worktree is the same clone, so it signs with the same key.
    let before_linked = files(&linked);
    assert!(!before_linked.is_empty());
    for root in [clone.root(), linked.clone()] {
        let out = clone.signer(&root, &agent(BRIT_SEED), clone.device.path(), &[]);
        let (stdout, stderr) = (text(&out.stdout), text(&out.stderr));
        assert!(out.status.success(), "{stderr}");
        let outcome: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(outcome["act"], "not-written");
        assert_eq!(outcome["device"], clone.device.did_key());
        assert_eq!(outcome["signer"], clone.brit().did_key());
        let row: ParticipantRow = serde_json::from_value(outcome["row"].clone()).unwrap();
        assert!(verify_signer_binding(&row, &device_key::verify).is_err());
        assert!(outcome["rowCid"].is_null());
        assert!(stderr.contains("signatures were not kept"), "{stderr}");
        // Ed25519 gives one signature per key and message, so these are the two it made.
        let message = row.signing_message().unwrap();
        let brit = AgentKeypair::from_secret(&BRIT_SEED).unwrap();
        for secret in [
            hex(&clone.device.sign(&message)),
            hex(&sign(&brit, &message)),
            hex(&BRIT_SEED),
            "agent-key".into(),
            "ed25519.seed".into(),
        ] {
            assert!(!stdout.contains(&secret) && !stderr.contains(&secret));
        }
    }
    assert_eq!(files(&clone.root()), before);
    assert_eq!(files(&linked), before_linked);
}

/// The rosters lie in no checkout, behind a link: the built binary appends there no more than here.
#[test]
fn append_is_refused_on_a_roster_in_no_checkout_too() {
    let clone = Clone::new();
    let (inside, outside) = (clone.root().join(".eprfs"), clone.dir.path().join("eprfs"));
    std::fs::rename(&inside, &outside).unwrap();
    std::os::unix::fs::symlink(&outside, &inside).unwrap();
    let before = files(&clone.root());
    assert_refused(&clone.run(&["--append"]), "F6-signer-read");
    assert_eq!(files(&clone.root()), before);
}

#[test]
fn append_is_refused_on_a_checkout_and_names_the_station_that_opens_it() {
    let clone = Clone::new();
    let before = files(&clone.root());
    assert_refused(&clone.run(&["--append"]), "F6-signer-read");
    assert_eq!(files(&clone.root()), before);
}

#[test]
fn a_clone_without_a_brit_key_or_with_another_is_refused_and_no_key_is_made() {
    let clone = Clone::new();
    let before = files(&clone.root());
    let as_named = |agent: &str| clone.signer(&clone.root(), agent, clone.device.path(), &[]);
    assert_refused(&as_named(&agent([9; 32])), "not the one Brit says");
    assert_eq!(files(&clone.root()), before);

    let key = clone.root().join(".git/brit/agent-key");
    std::fs::remove_file(&key).unwrap();
    assert_refused(&as_named("null"), "no Brit key");
    assert!(!key.exists());
}

#[test]
fn a_missing_device_key_is_not_made() {
    let clone = Clone::new();
    let absent = clone.dir.path().join("none/ed25519.seed");
    let out = clone.signer(&clone.root(), &agent(BRIT_SEED), &absent, &[]);
    assert_refused(
        &out,
        "this device has no key, and this verb never makes one",
    );
    assert!(!text(&out.stderr).contains("ed25519.seed"));
    assert!(!absent.exists());
}
