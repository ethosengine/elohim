//! `epr flow halt`, `halts` and `unhalt` through the real binary, and the stop between two real
//! peers. What `admit-update` answers is in `flow_carry_admit.rs`; the pure readings are in
//! `src/flow/carry/halt/tests.rs`.
//!
//! Every device here is a temp key file, a temp config home and a temp checkout, so no test reads or
//! writes this workspace's own log.
#![cfg(all(unix, feature = "peer"))]

use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::net::UdpSocket;
use std::os::fd::{FromRawFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

use cid::Cid;
use elohim_epr_cli::actor::{
    device_authorize, device_bind, device_endpoint, device_enroll, witness,
};
use elohim_epr_cli::device_key::{self, DeviceKey};
use elohim_epr_cli::flow::station_crossing::shape_registry;
use elohim_epr_rea::{FlowEvent, FlowRecord, FlowStore, SidecarFlowStore};
use eprfs_peer::{HeadTable, Rules, RulesState, StorePlace};
use serde_json::{json, Value};
use tempfile::TempDir;

const HANDLE: &str = "matthew";
const LOG: &str = ".eprfs/status/flows.jsonl";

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

struct Device {
    key_file: PathBuf,
    key: DeviceKey,
    config: TempDir,
    checkout: TempDir,
}

impl Device {
    fn new(keys: &TempDir, name: &str) -> Device {
        let key_file = keys.path().join(name).join("ed25519.seed");
        let key = DeviceKey::load_or_generate(&key_file).unwrap();
        let checkout = TempDir::new().unwrap();
        let root = checkout.path();
        std::fs::create_dir_all(root.join(".epr-meta")).unwrap();
        std::fs::write(
            root.join(".epr-meta/repository.yaml"),
            "version: 1\nagent: repo:ethosengine/elohim\n",
        )
        .unwrap();
        std::fs::write(root.join("README.md"), "fixture\n").unwrap();
        git(root, &["init", "-q"]);
        git(root, &["add", "-A"]);
        git(root, &["commit", "-q", "-m", "fixture"]);
        Device {
            key_file,
            key,
            config: TempDir::new().unwrap(),
            checkout,
        }
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_epr"));
        command
            .args(args)
            // An ordinary serve runs in the checkout it serves.
            .current_dir(self.root())
            .env(device_key::DEVICE_KEY_ENV, &self.key_file)
            .env("XDG_CONFIG_HOME", self.config.path())
            .env("XDG_CACHE_HOME", self.config.path().join("cache"))
            .env("EPR_STORE", self.config.path().join("epr-store"))
            .env("EPR_PAYLOAD_STORE", self.config.path().join("payload"))
            .env("EPR_BIN", env!("CARGO_BIN_EXE_epr"))
            .env_remove("EPR_PEER_RELAY_URL")
            .env_remove("EPR_PEER_RELAYS")
            .env_remove("CLAUDE_CODE_SESSION_ID")
            .env_remove("CLAUDE_SESSION_ID")
            .env_remove("ELOHIM_SESSION_ID")
            .stdin(Stdio::null());
        command
    }

    fn epr(&self, args: &[&str]) -> Output {
        self.command(args).output().expect("epr runs")
    }

    fn root(&self) -> &Path {
        self.checkout.path()
    }

    fn peer_dir(&self) -> PathBuf {
        self.config.path().join("epr/peer")
    }

    fn node_id(&self) -> String {
        let out = self.epr(&["peer", "id"]);
        assert_eq!(code(&out), 0, "{}", said(&out));
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    }

    /// A policy that lists neither `halt` nor `unhalt`, and waits `wait_s` for an announcement.
    fn policy(&self, wait_s: u32) -> PathBuf {
        self.policy_of(wait_s, &json!({"dev-berth-events@1": ["claim"]}))
    }

    fn policy_of(&self, wait_s: u32, crosses: &Value) -> PathBuf {
        let path = self.config.path().join("pool-policy.json");
        std::fs::write(
            &path,
            json!({"berth": {"channel": {
                "crosses": crosses,
                "confirm_wait_s": wait_s,
                "freshness_s": 90,
                "max_skew_s": 5,
            }}})
            .to_string(),
        )
        .unwrap();
        path
    }

    /// A head table as a daemon that serves this checkout would record it, and its empty log. With
    /// `stale`, the policy file has changed since that daemon loaded it.
    fn served(&self, stale: bool) {
        let policy = self.policy(1);
        let rules = Rules::from_policy_file(&policy, &shape_registry()).unwrap();
        if stale {
            std::fs::write(
                &policy,
                r#"{"berth":{"channel":{"crosses":{},"freshness_s":90}}}"#,
            )
            .unwrap();
        }
        let log = self.root().join(LOG);
        std::fs::create_dir_all(log.parent().unwrap()).unwrap();
        File::options().create(true).append(true).open(log).unwrap();
        let root = self.root().canonicalize().unwrap();
        let mut table = HeadTable {
            store: Some(StorePlace {
                log: root.join(LOG),
                root,
            }),
            rules: Some(RulesState {
                digest: rules.digest(),
                policy,
                loaded_at: 1,
                pending: None,
            }),
            ..HeadTable::default()
        };
        table.channel.unsettled = Some(Default::default());
        table.save(&self.peer_dir()).unwrap();
    }

    fn halt(&self, why: &str) -> (i32, Value) {
        let out = self.epr(&["flow", "halt", "--why", why, "--json"]);
        (code(&out), answer(&out))
    }

    fn halts(&self) -> (i32, Value) {
        let out = self.epr(&["flow", "halts", "--json"]);
        (code(&out), answer(&out))
    }

    /// `unhalt` with `typed` entered at a terminal.
    fn unhalt(&self, halt: &str, typed: &str) -> Output {
        let (mut person, terminal) = terminal();
        let child = self
            .command(&["flow", "unhalt", halt, "--why", "looked at it", "--json"])
            .stdin(Stdio::from(terminal))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        writeln!(person, "{typed}").unwrap();
        child.wait_with_output().unwrap()
    }

    fn events(&self) -> Vec<(Cid, FlowEvent)> {
        if !self.root().join(LOG).exists() {
            return Vec::new();
        }
        SidecarFlowStore::open(self.root())
            .unwrap()
            .events()
            .unwrap()
    }

    /// `epr flow fold` of `root` from `other`, which serves at `port`.
    fn folds_once(&self, other: &Device, port: u16, root: &str) -> Output {
        self.command(&["flow", "fold", "--from", &other.key.did_key()])
            .args(["--root", root, "--repo"])
            .arg(self.root())
            .arg("--policy")
            .arg(self.policy(1))
            .args(["--peer", &format!("{}@127.0.0.1:{port}", other.node_id())])
            .output()
            .unwrap()
    }

    /// Whether this device has folded whole at least `events` records from `other`.
    fn holds(&self, other: &Device, events: u64) -> Option<()> {
        let table = HeadTable::load(&self.peer_dir()).unwrap();
        let coverage = table.devices.get(&other.key.did_key())?.coverage?;
        (coverage.events >= events).then_some(())
    }

    fn serve(&self, port: u16, other: &Device, remote: u16) -> Serving {
        self.serve_by(&self.policy(30), port, other, remote)
    }

    fn serve_by(&self, policy: &Path, port: u16, other: &Device, remote: u16) -> Serving {
        let mut child = self
            .command(&["peer", "serve", "--root"])
            .arg(self.root())
            .arg("--policy")
            .arg(policy)
            .args(["--listen", &format!("127.0.0.1:{port}")])
            .args(["--peer", &format!("{}@127.0.0.1:{remote}", other.node_id())])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let serving = Serving(child);
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut line = String::new();
            let read = BufReader::new(stdout).read_line(&mut line);
            let _ = send.send(read.map(|_| line));
        });
        let line = receive.recv_timeout(Duration::from_secs(20));
        assert!(!line.unwrap().unwrap().is_empty(), "serve starts");
        serving
    }
}

/// A served peer, stopped when the test ends.
struct Serving(Child);

impl Drop for Serving {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Both ends of a new terminal: the one a person types at, and the one a program reads.
fn terminal() -> (File, OwnedFd) {
    let (mut person, mut program) = (-1, -1);
    // SAFETY: openpty writes one descriptor to each of the first two pointers, which are valid for
    // the call, and takes null for the rest.
    let opened = unsafe {
        libc::openpty(
            &mut person,
            &mut program,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    assert_eq!(opened, 0, "{}", std::io::Error::last_os_error());
    // SAFETY: openpty succeeded, so both descriptors are open and nothing else owns them.
    unsafe { (File::from_raw_fd(person), OwnedFd::from_raw_fd(program)) }
}

fn code(out: &Output) -> i32 {
    out.status.code().expect("an exit code")
}

fn said(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn answer(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|_| panic!("one JSON answer: {}", said(out)))
}

fn text<'a>(answer: &'a Value, field: &str) -> &'a str {
    answer[field]
        .as_str()
        .unwrap_or_else(|| panic!("`{field}` is text: {answer:#}"))
}

fn last(cid: &str) -> &str {
    &cid[cid.len() - 8..]
}

/// Devices A (the chain root) and B (bound), with one roster in both checkouts.
fn household() -> (TempDir, Device, Device) {
    let keys = TempDir::new().unwrap();
    let a = Device::new(&keys, "a");
    let b = Device::new(&keys, "b");
    let root = a.root();
    witness(
        root,
        "human:matthew",
        "agent:orchestrator@claude-opus-5-5",
        "s1",
        "operator of this stewarded device; present in this session",
        false,
        &a.key,
    )
    .unwrap();
    let request = device_enroll(root, HANDLE, &b.key).unwrap();
    let authorization =
        device_authorize(root, &serde_json::to_string(&request).unwrap(), &a.key).unwrap();
    device_bind(
        root,
        &serde_json::to_string(&authorization).unwrap(),
        &b.key,
    )
    .unwrap();
    device_endpoint(root, None, &a.node_id(), &a.key).unwrap();
    device_endpoint(root, None, &b.node_id(), &b.key).unwrap();
    let rel = format!(".eprfs/status/participants/{HANDLE}.jsonl");
    std::fs::create_dir_all(b.root().join(".eprfs/status/participants")).unwrap();
    std::fs::copy(root.join(&rel), b.root().join(&rel)).unwrap();
    (keys, a, b)
}

/// Without a store a daemon serves, the record would reach nobody: nothing is written.
#[test]
fn a_halt_with_no_served_store_is_not_recorded() {
    let (_keys, a, _b) = household();
    for table in [None, Some(HeadTable::default())] {
        if let Some(table) = table {
            table.save(&a.peer_dir()).unwrap();
        }
        let out = a.epr(&["flow", "halt", "--why", "a red ref moved"]);
        assert_eq!(code(&out), 2, "{}", said(&out));
        assert_eq!(a.events().len(), 0);
    }
}

/// A log begun again by the halt itself would hold it, and the daemon would not be serving that log.
#[test]
fn a_halt_where_the_served_log_is_gone_is_not_recorded() {
    let (_keys, a, _b) = household();
    a.served(false);
    let log = a.root().join(LOG);
    std::fs::remove_file(&log).unwrap();
    let out = a.epr(&["flow", "halt", "--why", "a red ref moved"]);
    assert_eq!(code(&out), 2, "{}", said(&out));
    assert!(!log.exists());
}

#[test]
fn a_halt_that_is_not_announced_is_recorded_and_says_so() {
    let (_keys, a, _b) = household();
    a.served(false);
    let (exit, unannounced) = a.halt("a red ref moved");
    assert_eq!(exit, 3, "{unannounced:#}");
    assert_eq!(unannounced["sent"], false);
    assert!(
        text(&unannounced, "notSent").contains("did not announce"),
        "{unannounced:#}"
    );

    // A daemon with other rules may withhold it, so nothing is waited for.
    a.served(true);
    let (exit, other_rules) = a.halt("a red ref moved");
    assert_eq!(exit, 3, "{other_rules:#}");
    assert!(
        text(&other_rules, "notSent").contains("other rules"),
        "{other_rules:#}"
    );

    let events = a.events();
    let cids: Vec<String> = events.iter().map(|(cid, _)| cid.to_string()).collect();
    assert_eq!(cids, [text(&unannounced, "cid"), text(&other_rules, "cid")]);
    let halt = &events[0].1;
    assert_eq!(halt.resource, halt.in_scope_of);
    assert_eq!(halt.provider.0, "human:matthew");
    // Two devices that write the same words in the same millisecond still write two records.
    let device = format!("env:device={}", a.key.did_key());
    for slot in [
        device.as_str(),
        "reason:halt",
        "measure:dev-landing@1",
        "env:why=a red ref moved",
    ] {
        assert!(
            halt.classified_as.iter().any(|held| held == slot),
            "{slot}: {:?}",
            halt.classified_as
        );
    }

    let (exit, halts) = a.halts();
    assert_eq!((exit, &halts["answer"]), (3, &"halted".into()), "{halts:#}");
    assert_eq!(halts["halts"].as_array().unwrap().len(), 2);
    assert_eq!(halts["halts"][0]["devices"][0]["state"], "waiting");
}

#[test]
fn a_why_that_is_not_one_plain_line_records_nothing() {
    let (_keys, a, _b) = household();
    a.served(false);
    let long = "x".repeat(501);
    for why in ["", "two\nlines", "\u{1b}[2J", &long] {
        let out = a.epr(&["flow", "halt", "--why", why]);
        assert_eq!(code(&out), 2, "{why:?}: {}", said(&out));
    }
    assert_eq!(code(&a.epr(&["flow", "halt"])), 2);
    assert_eq!(a.events().len(), 0);
}

/// Two halts in the same words within a second are two halts, and one unhalt lifts one.
#[test]
fn an_unhalt_takes_one_whole_cid_a_terminal_and_the_typed_code() {
    let (_keys, a, _b) = household();
    // Other rules, so that no record waits for an announcement.
    a.served(true);
    let (_, one) = a.halt("the same words");
    let (_, two) = a.halt("the same words");
    let (one, two) = (text(&one, "cid"), text(&two, "cid"));
    assert_ne!(one, two);

    let piped = a.epr(&["flow", "unhalt", one, "--why", "looked at it"]);
    assert_eq!(code(&piped), 2, "{}", said(&piped));
    assert!(said(&piped).contains("terminal"), "{}", said(&piped));
    for (target, typed) in [(one, "nonsense"), (one, last(two)), (last(one), last(one))] {
        let refused = a.unhalt(target, typed);
        assert_eq!(code(&refused), 2, "{target}: {}", said(&refused));
    }
    assert_eq!(a.events().len(), 2, "a refused unhalt records nothing");

    let lifted = a.unhalt(one, last(one));
    assert_eq!(code(&lifted), 3, "{}", said(&lifted));
    assert!(
        said(&lifted).contains("does not prove"),
        "{}",
        said(&lifted)
    );
    let (exit, halts) = a.halts();
    assert_eq!(exit, 3);
    assert_eq!(halts["halts"].as_array().unwrap().len(), 1);
    assert_eq!(halts["halts"][0]["cid"], two);

    // One already lifted cannot be lifted again.
    assert_eq!(code(&a.unhalt(one, last(one))), 2);
    assert_eq!(code(&a.unhalt(two, last(two))), 3);
    let (exit, halts) = a.halts();
    assert_eq!((exit, &halts["answer"]), (0, &"clear".into()), "{halts:#}");
}

#[test]
fn halts_says_unknown_when_this_device_cannot_tell_and_writes_nothing() {
    let (_keys, a, b) = household();
    a.served(false);
    let (exit, clear) = a.halts();
    assert_eq!(exit, 0, "{clear:#}");
    assert_eq!(clear["notHeard"][0]["device"], b.key.did_key());
    assert_eq!(clear["notHeard"][0]["since"], Value::Null);

    // B announced a head, and none was folded.
    let mut table = HeadTable::load(&a.peer_dir()).unwrap();
    table.channel.advertised.insert(b.key.did_key(), 1);
    table.channel.unsettled = Some([b.key.did_key()].into());
    table.save(&a.peer_dir()).unwrap();
    let (exit, unknown) = a.halts();
    assert_eq!(
        (exit, &unknown["answer"]),
        (1, &"unknown".into()),
        "{unknown:#}"
    );
    assert_eq!(unknown["unknown"][0]["device"], b.key.did_key());
    assert_eq!(a.events().len(), 0);
    assert!(!a.config.path().join("cache").exists());

    // Without the log no stop can be ruled out, and without the policy no silent device be named.
    let mut whole = HeadTable {
        channel: Default::default(),
        ..table.clone()
    };
    whole.save(&a.peer_dir()).unwrap();
    let (exit, old) = a.halts();
    assert_eq!(exit, 1, "{old:#}");
    assert!(old.to_string().contains("Restart `epr peer serve`"));
    whole.channel.unsettled = Some(Default::default());
    whole.save(&a.peer_dir()).unwrap();
    assert_eq!(a.halts().0, 0);
    for lost in [a.root().join(LOG), a.config.path().join("pool-policy.json")] {
        let kept = std::fs::read(&lost).unwrap();
        std::fs::remove_file(&lost).unwrap();
        let (exit, unknown) = a.halts();
        assert_eq!((exit, &unknown["answer"]), (1, &"unknown".into()));
        assert!(!lost.exists());
        std::fs::write(&lost, kept).unwrap();
    }
    table.save(&a.peer_dir()).unwrap();

    // A stop stands in the served store. With no table to name that store, another checkout's empty
    // log says nothing about it, though its roster is whole.
    a.halt("a red ref moved");
    let read = || {
        let out = a
            .command(&["flow", "halts", "--json"])
            .current_dir(b.root())
            .output()
            .unwrap();
        (code(&out), answer(&out)["answer"].clone())
    };
    assert_eq!(read(), (3, "halted".into()));
    std::fs::remove_file(a.peer_dir().join(HeadTable::FILE_NAME)).unwrap();
    assert_eq!(read(), (1, "unknown".into()));

    // A workspace on no roster cannot say whom to hear.
    let keys = TempDir::new().unwrap();
    let stranger = Device::new(&keys, "stranger");
    stranger.served(false);
    assert_eq!(stranger.halts().0, 1);
}

#[test]
fn a_note_may_not_write_a_stop() {
    let (_keys, a, _b) = household();
    let declared = a.root().join(".claude/epr-meta");
    std::fs::create_dir_all(&declared).unwrap();
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../.claude/epr-meta/measures.yaml"),
        declared.join("measures.yaml"),
    )
    .unwrap();
    for kind in ["halt", "unhalt", "grant-end", " halt "] {
        let out = a.epr(&[
            "flow",
            "note",
            "--subject",
            ".",
            "--kind",
            "observation",
            "--measure",
            "dev-landing@1",
            "--value",
            "1",
            "--reason",
            kind,
        ]);
        assert_eq!(code(&out), 2, "{kind}: {}", said(&out));
        let told = said(&out);
        let ends_one_grant = kind == "grant-end";
        assert_eq!(told.contains("epr flow halt"), !ends_one_grant, "{told}");
        assert_eq!(told.contains("epr flow grant-end"), ends_one_grant);
    }
    assert_eq!(a.events().len(), 0);
}

/// The mode of landing on `dev` is read from the daemon's file and from `dev` itself, and nothing is
/// written.
#[test]
fn the_landing_mode_is_read_where_a_move_asks_it() {
    let keys = TempDir::new().unwrap();
    let a = Device::new(&keys, "a");
    let mode = |a: &Device| {
        let out = a.epr(&["flow", "landing", "mode", "--json"]);
        (code(&out), answer(&out))
    };
    let unserved = a.epr(&["flow", "landing", "mode"]);
    assert_eq!(code(&unserved), 2, "{}", said(&unserved));

    a.served(false);
    let file = a.config.path().join("pool-policy.json");
    let old = std::fs::read(&file).unwrap();
    let on = json!({"berth": {
        "channel": {"crosses": {"dev-landing@1": ["landing-grant", "landing-offer"]}},
        "landing": {"mode": "on"},
    }})
    .to_string();
    let committed = a.root().join("genesis/agentic/pool-policy.json");
    std::fs::create_dir_all(committed.parent().unwrap()).unwrap();
    let commit = |text: &[u8]| {
        std::fs::write(&committed, text).unwrap();
        git(a.root(), &["add", "genesis"]);
        git(a.root(), &["commit", "-q", "-m", "policy"]);
    };

    // What a move and a later look at it answer about the same two policies.
    let reasons = |a: &Device| {
        let grant = "bafyreigkgejkb4jrbqg5igrbcdcvgqdhqp5r2ulz6dpspuwi7pexqzxpc4";
        let tip = text(&mode(a).1["devCommit"], "at").to_string();
        ["move", "stands"].map(|verb| {
            let out = a.epr(&[
                "flow",
                "landing",
                verb,
                "--lander",
                "did:key:zLander",
                "--grant",
                grant,
                "--ref",
                "refs/heads/dev",
                "--predecessor",
                &tip,
                "--candidate",
                &"b".repeat(40),
                "--json",
            ]);
            assert_eq!(code(&out), 1, "{}", said(&out));
            text(&answer(&out), "reason").to_string()
        })
    };

    // No dev here, then a dev without a policy.
    git(a.root(), &["branch", "-M", "work"]);
    let (exit, said) = mode(&a);
    assert_eq!(exit, 2, "{said}");
    assert!(text(&said["devCommit"], "unreadable").contains("refs/heads/dev"));
    git(a.root(), &["branch", "-M", "dev"]);
    assert_eq!(mode(&a).0, 2);

    commit(on.as_bytes());
    let (exit, said) = mode(&a);
    assert_eq!(exit, 1, "{said}");
    assert_eq!(said["on"], false);
    assert_eq!(reasons(&a), ["switched-off", "switched-off"]);
    let (home, dev) = (&said["policyFile"], &said["devCommit"]);
    assert_eq!(home["at"], file.display().to_string());
    assert_eq!(home["mode"], Value::Null);
    assert_eq!(text(dev, "at").len(), 40);
    assert_eq!(dev["mode"], "on");
    for (policy, yes) in [(home, false), (dev, true)] {
        assert_eq!(policy["on"], yes, "{said}");
        assert_eq!(policy["grantCrosses"], yes, "{said}");
        assert_eq!(policy["offerCrosses"], yes, "{said}");
    }
    assert_eq!(home["rulesDigest"], said["rulesDigest"]);
    assert_ne!(dev["rulesDigest"], said["rulesDigest"]);

    std::fs::write(&file, &on).unwrap();
    let (exit, said) = mode(&a);
    assert_eq!((exit, &said["on"]), (0, &Value::Bool(true)), "{said}");
    // Both go on to the next question, which this device without a roster fails.
    assert_eq!(reasons(&a), ["not-a-device", "not-a-device"]);
    // The daemon that wrote this table has not loaded the file as it is now.
    assert_ne!(said["policyFile"]["rulesDigest"], said["rulesDigest"]);

    // The word beside rules that cannot be read is off for all three.
    let broken = on.replace(r#"["landing-grant","landing-offer"]"#, "7");
    assert_ne!(broken, on);
    std::fs::write(&file, broken).unwrap();
    let (exit, said) = mode(&a);
    assert_eq!((exit, &said["on"]), (2, &Value::Bool(false)), "{said}");
    assert_eq!(reasons(&a), ["switched-off", "switched-off"]);
    std::fs::write(&file, &on).unwrap();

    commit(&old);
    assert_eq!(mode(&a).0, 1, "dev itself says nothing");
    commit(on.as_bytes());
    std::fs::write(&file, "{").unwrap();
    let (exit, said) = mode(&a);
    assert_eq!(exit, 2);
    assert!(text(&said["policyFile"], "unreadable").contains("JSON"));
    let extra = a.epr(&["flow", "landing", "mode", "--ref", "refs/heads/dev"]);
    assert_eq!(code(&extra), 2);
    assert_eq!(a.events().len(), 0);
}

/// `/dev/full` takes no byte, as a terminal that is gone does.
#[test]
fn a_move_whose_answer_cannot_be_printed_ends_with_its_own_exit() {
    let keys = TempDir::new().unwrap();
    let a = Device::new(&keys, "a");
    let grant = "bafyreigkgejkb4jrbqg5igrbcdcvgqdhqp5r2ulz6dpspuwi7pexqzxpc4";
    let (from, to) = ("a".repeat(40), "b".repeat(40));
    let mut command = a.command(&[
        "flow",
        "landing",
        "move",
        "--lander",
        "did:key:zLander",
        "--grant",
        grant,
        "--ref",
        "refs/trial/one",
        "--predecessor",
        &from,
        "--candidate",
        &to,
    ]);
    let out = command.output().unwrap();
    assert_eq!(code(&out), 1, "{}", said(&out));
    let full = std::fs::File::options().write(true).open("/dev/full");
    let out = command.stdout(full.unwrap()).output().unwrap();
    assert_eq!(code(&out), 1, "{}", said(&out));
    assert!(said(&out).contains("the answer could not be printed"));
}

/// An end names a grant that is known here, by either CID, and says what its own device called it.
#[test]
fn a_grant_end_names_a_known_landing_grant_and_nothing_else() {
    let (_keys, a, _b) = household();
    a.served(false);
    // A stop is the one landing record a command can write here; a grant is made from its shape.
    a.halt("a shape");
    let (halt, shape) = a.events().remove(0);
    let commitment = Cid::try_from("bafyreigkgejkb4jrbqg5igrbcdcvgqdhqp5r2ulz6dpspuwi7pexqzxpc4");
    let mut grant = shape.clone();
    grant.resource = commitment.unwrap();
    for slot in &mut grant.classified_as {
        if slot == "reason:halt" {
            *slot = "reason:landing-grant".into();
        }
    }
    let written = FlowRecord::Event(grant.clone()).cid().unwrap();
    grant.classified_as.push("via:did:key:other".into());
    let folded = SidecarFlowStore::open(a.root())
        .unwrap()
        .append(FlowRecord::Event(grant.clone()))
        .unwrap();
    assert_ne!(written, folded);

    let end = |target: &str| {
        a.epr(&[
            "flow",
            "grant-end",
            target,
            "--why",
            "no longer needed",
            "--json",
        ])
    };
    for unknown in [halt.to_string(), "not-a-cid".into(), String::new()] {
        let refused = end(&unknown);
        assert_eq!(code(&refused), 2);
        assert!(said(&refused).contains("nothing was ended"), "{unknown}");
    }
    assert_eq!(a.events().len(), 2, "a refused end records nothing");

    for (target, named) in [
        (written, written),
        (folded, written),
        (grant.resource, grant.resource),
    ] {
        let out = end(&target.to_string());
        // No daemon runs here, so it is recorded and not sent.
        assert_eq!(code(&out), 3, "{}", said(&out));
        assert_eq!(answer(&out)["kind"], "grant-end");
        let (cid, event) = a.events().pop().unwrap();
        assert_eq!(answer(&out)["cid"], cid.to_string());
        assert_eq!(event.resource, named);
        assert!(event.classified_as.contains(&"reason:grant-end".into()));
    }
    // It neither stops landing nor lifts a stop.
    assert_eq!(a.halts().1["halts"].as_array().unwrap().len(), 1);
}

fn until<T>(what: &str, mut ready: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(value) = ready() {
            return value;
        }
        assert!(Instant::now() < deadline, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(300));
    }
}

/// Announced, and still sent to nobody: `halt` and `unhalt` both say so.
#[test]
fn a_record_no_other_device_would_take_is_not_sent() {
    let port = || {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        socket.local_addr().unwrap().port()
    };
    let refused_both = |a: &Device, cause: &str| {
        let (exit, halt) = a.halt("a red ref moved");
        assert_eq!((exit, &halt["sent"]), (3, &false.into()), "{halt:#}");
        assert!(text(&halt, "notSent").contains(cause), "{halt:#}");
        let cid = text(&halt, "cid");
        let lifted = a.unhalt(cid, last(cid));
        assert_eq!(code(&lifted), 3, "{}", said(&lifted));
        assert!(said(&lifted).contains(cause), "{}", said(&lifted));
    };

    let (keys, a, b) = household();
    let _a_serves = a.serve(port(), &b, port());
    let roster = format!(".eprfs/status/participants/{HANDLE}.jsonl");
    std::fs::write(a.root().join(roster), "{not a roster\n").unwrap();
    refused_both(&a, "stands on no roster");

    let lone = Device::new(&keys, "lone");
    witness(
        lone.root(),
        "human:matthew",
        "agent:orchestrator@claude-opus-5-5",
        "s1",
        "operator of this stewarded device; present in this session",
        false,
        &lone.key,
    )
    .unwrap();
    device_endpoint(lone.root(), None, &lone.node_id(), &lone.key).unwrap();
    let _lone_serves = lone.serve(port(), &b, port());
    refused_both(&lone, "no other device");
}

/// One cut short could bring a lift and not the stop beside it, so it is refused where a daemon folds.
#[test]
fn nothing_is_folded_by_hand_on_a_device_that_has_served() {
    let (_keys, a, b) = household();
    let [pa, pb] = two_ports();
    drop(b.serve(pb, &a, pa));
    let root = eprfs_core::BlobCid::compute_bytes(b"a root of A's").to_string();
    let refused = b.folds_once(&a, pa, &root);
    assert_ne!(code(&refused), 0);
    assert!(said(&refused).contains("by hand"), "{}", said(&refused));
}

fn two_ports() -> [u16; 2] {
    let ports = [0; 2].map(|_| UdpSocket::bind("127.0.0.1:0").unwrap());
    ports.map(|port| port.local_addr().unwrap().port())
}

/// `halt` cannot know yet whether a device takes the record. `halts` says so once that device has
/// answered. B announces a refusal such as an older `epr` would record: this one refuses no stop.
#[test]
fn halt_says_who_has_not_answered_and_halts_shows_a_later_refusal() {
    let (_keys, a, b) = household();
    let [pa, pb] = two_ports();
    let _a_serves = a.serve(pa, &b, pb);
    {
        let _b_serves = b.serve(pb, &a, pa);
        until("A has folded B's head", || a.holds(&b, 0));
        until("B has folded A's head", || b.holds(&a, 0));
    }
    let out = a.epr(&["flow", "halt", "--why", "a red ref moved"]);
    assert_eq!(code(&out), 0, "{}", said(&out));
    let waiting = format!(
        "  {}  waiting\n    it has not answered yet; ",
        b.key.did_key()
    );
    let later = "`epr flow halts` shows later whether it took or refused the record";
    assert!(said(&out).contains(&(waiting + later)), "{}", said(&out));
    let halt = text(&a.halts().1["halts"][0], "cid").to_string();

    let mut table = HeadTable::load(&b.peer_dir()).unwrap();
    let nacks = table.nacks.entry(a.key.did_key()).or_default();
    // Listed so, it stays refused though this `epr` could take it.
    nacks.quarantined.insert(halt.clone());
    table.save(&b.peer_dir()).unwrap();
    let _b_serves = b.serve(pb, &a, pa);
    let halts = until("A hears the refusal", || {
        let halts = a.halts().1;
        (halts["halts"][0]["devices"][0]["state"] == "refused").then_some(halts)
    });
    assert_eq!(halts["halts"][0]["cid"], halt);
    assert_eq!(halts["halts"][0]["devices"][0]["device"], b.key.did_key());
    let told = said(&a.epr(&["flow", "halts"]));
    let refused = format!("  {}  refused\n", b.key.did_key());
    assert!(told.contains(&refused), "{told}");

    // An unhalt ends the halt here, so only the other device can say how it stands there.
    let mut lift = a.command(&["flow", "unhalt", &halt, "--why", "looked at it"]);
    let (mut person, terminal) = terminal();
    let child = lift
        .stdin(Stdio::from(terminal))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(person, "{}", last(&halt)).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(
        said(&out).contains("`epr flow halts` on that device shows whether the stop still stands"),
        "{}",
        said(&out)
    );
}

/// One device stops the other, and the other lifts it, under a policy that lists neither kind.
#[test]
fn a_halt_reaches_the_other_device_which_may_lift_it() {
    let (_keys, a, b) = household();
    let ports: Vec<UdpSocket> = (0..2)
        .map(|_| UdpSocket::bind("127.0.0.1:0").unwrap())
        .collect();
    let [pa, pb] = [0, 1].map(|n: usize| ports[n].local_addr().unwrap().port());
    drop(ports);

    // A serves alone: the record is announced, and nobody has been heard.
    let _a_serves = a.serve(pa, &b, pb);
    let (exit, alone) = a.halt("pulled while cut off");
    assert_eq!(exit, 3, "{alone:#}");
    assert!(text(&alone, "notSent").contains("cut off"), "{alone:#}");
    assert_eq!(alone["devices"][0]["state"], "waiting");

    let _b_serves = b.serve(pb, &a, pa);
    let halts = until("B holds A's halt", || {
        let (exit, halts) = b.halts();
        (exit == 3).then_some(halts)
    });
    let first = text(&alone, "cid");
    assert_eq!(halts["halts"][0]["cid"], first, "{halts:#}");
    assert_eq!(halts["halts"][0]["device"], a.key.did_key());
    let status = b.epr(&["peer", "status", "--root", b.root().to_str().unwrap()]);
    assert!(
        said(&status).contains("peer landing HALTED"),
        "{}",
        said(&status)
    );
    until("A sees B hold it", || {
        let (_, halts) = a.halts();
        (halts["halts"][0]["devices"][0]["state"] == "folded").then_some(())
    });

    // The CID B's log holds is not the one an unhalt names.
    let folded = b.events()[0].0.to_string();
    assert_ne!(folded, first);
    assert_eq!(code(&b.unhalt(&folded, last(&folded))), 2);
    let lifted = b.unhalt(first, last(first));
    assert_eq!(code(&lifted), 0, "{}", said(&lifted));
    until("A folds the lift", || (a.halts().0 == 0).then_some(()));

    let (exit, sent) = a.halt("pulled while both are heard");
    assert_eq!(exit, 0, "{sent:#}");
    assert_eq!(sent["notHeard"], Value::Array(Vec::new()));
}

/// A landing that moved the ref on A may be published until B, which offered it, pulls a stop.
#[test]
fn an_accepted_landing_stands_until_the_other_device_pulls_a_stop() {
    const REF: &str = "refs/trial/one";
    let (_keys, a, b) = household();
    let commit = |message: &str| {
        git(a.root(), &["add", "-A", "-f", ".eprfs"]);
        git(a.root(), &["commit", "-q", "--allow-empty", "-m", message]);
        let head = std::process::Command::new("git")
            .args(["rev-parse", "HEAD"])
            .current_dir(a.root())
            .output()
            .unwrap();
        String::from_utf8(head.stdout).unwrap().trim().to_string()
    };
    // The roster has to stand in the commit that the landing builds on.
    let (before, candidate) = (commit("with the roster"), commit("the change"));
    git(a.root(), &["update-ref", REF, &candidate]);

    // This pins the root of the roster on each device.
    for device in [&a, &b] {
        let pinned = device.epr(&["actor", "current", "--device"]);
        assert_eq!(code(&pinned), 0, "{}", said(&pinned));
    }
    let crosses = json!({"dev-landing@1": ["landing-grant", "landing-offer"]});
    let [pa, pb] = two_ports();
    let _a_serves = a.serve_by(&a.policy_of(30, &crosses), pa, &b, pb);
    let _b_serves = b.serve_by(&b.policy_of(30, &crosses), pb, &a, pa);
    until("A has folded B's head", || a.holds(&b, 0));

    let lander = b.key.did_key();
    let granted = a.epr(&[
        "flow", "landing", "grant", "--lander", &lander, "--ref", REF, "--for", "6h", "--json",
    ]);
    assert_eq!(code(&granted), 0, "{}", said(&granted));
    let grant = text(&answer(&granted), "grant").to_string();
    let landing = |candidate: &str| {
        [
            "--grant",
            &grant,
            "--ref",
            REF,
            "--predecessor",
            &before,
            "--candidate",
            candidate,
            "--json",
        ]
        .map(str::to_string)
    };
    let offer = |candidate: &str| {
        let landing = landing(candidate);
        let asked = ["flow", "landing", "offer"]
            .into_iter()
            .chain(landing.iter().map(String::as_str));
        let asked: Vec<_> = asked.collect();
        until("B may offer it", || {
            (code(&b.epr(&asked)) == 0).then_some(())
        });
    };
    offer(&candidate);
    let stands = |candidate: &str| {
        let landing = landing(candidate);
        let asked = ["flow", "landing", "stands", "--lander", &lander]
            .into_iter()
            .chain(landing.iter().map(String::as_str));
        a.epr(&asked.collect::<Vec<_>>())
    };
    let refused_for = |candidate: &str, reason: &str| {
        until(reason, || {
            let out = stands(candidate);
            let said = answer(&out);
            (said["reason"] == reason).then(|| {
                assert_eq!((code(&out), &said["stands"]), (1, &json!(false)), "{said}");
                said["why"].to_string()
            })
        })
    };
    let refused = |reason: &str| refused_for(&candidate, reason);
    refused("not-recorded");

    // The record that a move writes, made from the offer.
    let accept = |candidate: &str, seen: &str| {
        let named = format!("env:candidate={candidate}");
        let (_, mut record) = a
            .events()
            .into_iter()
            .find(|(_, event)| {
                event.classified_as.contains(&"reason:landing-offer".into())
                    && event.classified_as.contains(&named)
            })
            .unwrap();
        record
            .classified_as
            .retain(|slot| !slot.starts_with("via:"));
        for slot in &mut record.classified_as {
            if slot == "reason:landing-offer" {
                *slot = "reason:accepted".into();
            }
        }
        record.classified_as.extend([
            format!("env:lander={lander}"),
            format!("env:grant={grant}"),
            format!("env:seen={seen}"),
        ]);
        SidecarFlowStore::open(a.root())
            .unwrap()
            .append(FlowRecord::Event(record))
            .unwrap();
    };
    accept(&candidate, "moved");
    let events = a.events().len();
    until("it stands", || {
        let out = stands(&candidate);
        (code(&out) == 0).then(|| assert_eq!(answer(&out), json!({"stands": true})))
    });
    assert_eq!(a.events().len(), events, "it writes nothing");

    // One whose move outlasted the lock on the log is no yes, whatever else holds.
    let other = commit("another change");
    offer(&other);
    refused_for(&other, "not-recorded");
    accept(&other, "moved-unlocked");
    git(a.root(), &["update-ref", REF, &other]);
    let why = refused_for(&other, "moved-unlocked");
    assert!(why.contains("let go before the move had ended"), "{why}");

    git(a.root(), &["update-ref", REF, &before]);
    assert!(refused("ref-moved").contains("the predecessor"));
    git(a.root(), &["update-ref", REF, &candidate]);

    assert_eq!(b.halt("the candidate is wrong").0, 0);
    let why = refused("landing-halted");
    assert!(why.contains("a stop on peer landing stands: "), "{why}");
    assert!(why.contains("the candidate is wrong"), "{why}");

    // What cannot be read is no answer, and no yes.
    std::fs::write(a.peer_dir().join("heads.json"), "{").unwrap();
    let out = stands(&candidate);
    assert_eq!((code(&out), out.stdout.is_empty()), (2, true));
}
