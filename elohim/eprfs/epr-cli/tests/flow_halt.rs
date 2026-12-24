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
use eprfs_peer::{via_device, HeadTable, Rules, RulesState, StorePlace, MAX_FOLD_EVENTS};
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
        let path = self.config.path().join("pool-policy.json");
        std::fs::write(
            &path,
            json!({"berth": {"channel": {
                "crosses": {"dev-berth-events@1": ["claim"]},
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
        let table = HeadTable {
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
        let policy = self.policy(30);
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
    let whole = HeadTable {
        channel: Default::default(),
        ..table.clone()
    };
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
        assert_eq!(told.contains("ends one carry grant"), ends_one_grant);
    }
    assert_eq!(a.events().len(), 0);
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

/// `epr flow fold`, cut short at its event limit, brings the other device's unhalt and not the halt it
/// pulled beside it. The first halt stands until the daemon folds the rest, and then the second does.
#[test]
fn a_one_shot_fold_cut_short_lifts_no_stop() {
    let (_keys, a, b) = household();
    let ports: Vec<UdpSocket> = (0..2)
        .map(|_| UdpSocket::bind("127.0.0.1:0").unwrap())
        .collect();
    let [pa, pb] = [0, 1].map(|n: usize| ports[n].local_addr().unwrap().port());
    drop(ports);
    let _a_serves = a.serve(pa, &b, pb);
    let (_, first) = a.halt("the first");
    let first = text(&first, "cid");
    let standing = |halts: &Value| -> Vec<String> {
        let halts = halts["halts"].as_array().unwrap();
        halts.iter().map(|halt| text(halt, "cid").into()).collect()
    };
    {
        let _b_serves = b.serve(pb, &a, pa);
        until("B has folded the first halt whole", || {
            let table = HeadTable::load(&b.peer_dir()).unwrap();
            let head = table.devices.get(&a.key.did_key())?;
            head.coverage.filter(|coverage| coverage.events == 1)
        });
    }

    // More than one fold takes, in the order of their names: the unhalt early, the second halt late.
    let template = a.events().remove(0).1;
    let named = |kind: &str, on: Cid, n: usize| {
        let mut event = template.clone();
        event.resource = on;
        event.classified_as = vec![
            format!("dev-landing:{kind}"),
            String::new(),
            format!("reason:{kind}"),
            "measure:dev-landing@1".into(),
            format!("env:dseq={n}"),
        ];
        event
    };
    let cid = |event: &FlowEvent| elohim_epr_rea::atom_cid(event).unwrap().to_string();
    let others: Vec<FlowEvent> = (0..MAX_FOLD_EVENTS + 100)
        .map(|n| {
            let mut event = named("claim", template.in_scope_of, n);
            event.classified_as[3] = "measure:dev-berth-events@1".into();
            event
        })
        .collect();
    let mut names: Vec<String> = others.iter().map(cid).collect();
    names.sort();
    let unhalt = (0..)
        .map(|n| named("unhalt", first.parse().unwrap(), n))
        .find(|event| cid(event) < names[100])
        .unwrap();
    let second = (0..)
        .map(|n| named("halt", template.in_scope_of, n))
        .find(|event| cid(event) > names[MAX_FOLD_EVENTS + 20])
        .unwrap();
    let second_cid = cid(&second);
    let mut all = others;
    all.extend([unhalt, second]);
    SidecarFlowStore::open(a.root())
        .unwrap()
        .append_batch(all.into_iter().map(FlowRecord::Event).collect())
        .unwrap();
    let root = until("A announces them", || {
        let table = HeadTable::load(&a.peer_dir()).unwrap();
        let last = table.own_log.last()?;
        (last.last.as_ref() == Some(&second_cid)).then(|| last.root.to_string())
    });

    let fold = b.folds_once(&a, pa, &root);
    let from_a = b.events();
    let from_a = from_a
        .iter()
        .filter(|(_, event)| via_device(event).is_some());
    assert_eq!(from_a.count(), 1 + MAX_FOLD_EVENTS, "{}", said(&fold));
    let (exit, halts) = b.halts();
    assert_eq!(
        (exit, standing(&halts)),
        (3, vec![first.into()]),
        "{halts:#}"
    );
    assert_eq!(halts["halts"][0]["liftNotCounted"], a.key.did_key());
    let stops_in_status = || {
        let status = said(&b.epr(&["peer", "status", "--root", b.root().to_str().unwrap()]));
        assert!(status.contains("1 stop(s) stand"), "{status}");
    };
    stops_in_status();

    let _b_serves = b.serve(pb, &a, pa);
    until("the rest is folded, and the second halt stands", || {
        (standing(&b.halts().1) == [second_cid.clone()]).then_some(())
    });
    stops_in_status();
}

fn two_ports() -> [u16; 2] {
    let ports = [0; 2].map(|_| UdpSocket::bind("127.0.0.1:0").unwrap());
    ports.map(|port| port.local_addr().unwrap().port())
}

/// A one-shot fold that was cut short may have missed a stop, though this device knows of none.
#[test]
fn after_a_one_shot_fold_cut_short_no_view_is_clear_until_a_whole_fold() {
    let (_keys, a, b) = household();
    let [pa, pb] = two_ports();
    let claim = |n: usize| {
        let (_, mut event) = a.events().remove(0);
        event.classified_as = vec![
            "dev-landing:claim".into(),
            String::new(),
            "reason:claim".into(),
            "measure:dev-berth-events@1".into(),
            format!("env:dseq={n}"),
        ];
        FlowRecord::Event(event)
    };
    let _a_serves = a.serve(pa, &b, pb);
    let (_, lifted) = a.halt("only to have one record");
    let lifted = text(&lifted, "cid").to_string();
    assert_eq!(code(&a.unhalt(&lifted, last(&lifted))), 3);
    {
        let _b_serves = b.serve(pb, &a, pa);
        until("B has folded A whole", || b.holds(&a, 2));
    }
    assert_eq!(b.halts().0, 0);

    let more: Vec<_> = (0..MAX_FOLD_EVENTS + 100).map(claim).collect();
    let crossing = more.len() as u64 + 2;
    SidecarFlowStore::open(a.root())
        .unwrap()
        .append_batch(more)
        .unwrap();
    // The device's own services may write records too.
    let events = a.events().len() as u64;
    let root = until("A announces them", || {
        let table = HeadTable::load(&a.peer_dir()).unwrap();
        let last = table.own_log.last()?;
        (last.events >= events).then(|| last.root.to_string())
    });
    let fold = b.folds_once(&a, pa, &root);
    assert!(said(&fold).contains("more remain"), "{}", said(&fold));
    let (exit, halts) = b.halts();
    assert_eq!(
        (exit, &halts["answer"]),
        (1, &"unknown".into()),
        "{halts:#}"
    );
    assert_eq!(halts["unknown"][0]["device"], a.key.did_key());

    {
        let _b_serves = b.serve(pb, &a, pa);
        until("B has folded the rest", || b.holds(&a, crossing));
        let (exit, halts) = b.halts();
        assert_eq!((exit, &halts["answer"]), (0, &"clear".into()), "{halts:#}");
    }

    // One that ends with an error says so too: the mark is there before the fold begins.
    let absent = eprfs_core::BlobCid::compute_bytes(b"no root of A's").to_string();
    assert_ne!(code(&b.folds_once(&a, pa, &absent)), 0);
    let (exit, halts) = b.halts();
    assert_eq!(
        (exit, &halts["answer"]),
        (1, &"unknown".into()),
        "{halts:#}"
    );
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
